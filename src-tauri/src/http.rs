//! The HTTP API the TagPoint app talks to: /ping, /check_filename, /upload.

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

use axum::extract::multipart::{Field, Multipart, MultipartError, MultipartRejection};
use axum::extract::{DefaultBodyLimit, Query, Request, State};
use axum::http::{header, HeaderValue, Method, StatusCode};
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::{Json, Router};
use serde::{Deserialize, Serialize};
use serde_json::json;
use tokio::io::AsyncWriteExt;

use crate::config::Config;
use crate::logs::{Logger, Received, Tag};
use crate::win;

const MAX_UPLOAD_BYTES: usize = 100 * 1024 * 1024;
const NO_FILE: &str = "no file field named 'file' in request";

#[derive(Clone)]
pub struct App {
    pub cfg: Arc<Config>,
    pub log: Arc<Logger>,
}

pub fn router(app: App) -> Router {
    Router::new()
        .route("/ping", get(ping))
        .route("/check_filename", get(check_filename))
        .route("/upload", post(upload))
        .layer(DefaultBodyLimit::max(MAX_UPLOAD_BYTES))
        .layer(middleware::from_fn_with_state(app.clone(), cors_and_log))
        .with_state(app)
}

/// Open CORS: this is only meant to be reachable on the local network.
async fn cors_and_log(State(app): State<App>, request: Request, next: Next) -> Response {
    let line = format!("{} {}", request.method(), request.uri().path());
    let mut response = if request.method() == Method::OPTIONS {
        StatusCode::NO_CONTENT.into_response()
    } else {
        next.run(request).await
    };
    let headers = response.headers_mut();
    headers.insert(header::ACCESS_CONTROL_ALLOW_ORIGIN, HeaderValue::from_static("*"));
    headers.insert(
        header::ACCESS_CONTROL_ALLOW_METHODS,
        HeaderValue::from_static("GET, POST, OPTIONS"),
    );
    headers.insert(header::ACCESS_CONTROL_ALLOW_HEADERS, HeaderValue::from_static("*"));
    app.log.detail("HTTP", &format!("{line} -> {}", response.status().as_u16()));
    response
}

fn error(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

#[derive(Serialize)]
struct Ping {
    status: &'static str,
    name: String,
}

async fn ping(State(app): State<App>) -> Json<Ping> {
    Json(Ping { status: "ok", name: app.cfg.name() })
}

#[derive(Deserialize)]
struct CheckQuery {
    #[serde(default)]
    filename: String,
}

async fn check_filename(State(app): State<App>, Query(query): Query<CheckQuery>) -> Response {
    if query.filename.is_empty() {
        return error(StatusCode::BAD_REQUEST, "filename query param is required");
    }
    let exists = safe_name(&query.filename)
        .is_some_and(|name| Path::new(&app.cfg.upload_dir).join(name).is_file());
    Json(json!({ "exists": exists })).into_response()
}

#[derive(Serialize)]
struct Saved {
    status: &'static str,
    saved_as: String,
}

async fn upload(
    State(app): State<App>,
    form: Result<Multipart, MultipartRejection>,
) -> Response {
    let Ok(form) = form else {
        return error(StatusCode::BAD_REQUEST, NO_FILE);
    };
    match receive(&app, form).await {
        Ok(saved) => Json(saved).into_response(),
        Err(Failure::Rejected(message)) => error(StatusCode::BAD_REQUEST, message),
        Err(Failure::Transfer(e)) => {
            app.log.problem(Tag::Warn, "A file didn't finish sending, so it wasn't saved.", &e.body_text());
            error(e.status(), "the upload was incomplete or too large")
        }
        Err(Failure::Disk(e)) => {
            app.log.problem(
                Tag::Error,
                &format!("Couldn't save a file to {}.", app.cfg.upload_dir),
                &e,
            );
            error(StatusCode::INTERNAL_SERVER_ERROR, "could not save the file on this PC")
        }
    }
}

enum Failure {
    Rejected(&'static str),
    Transfer(MultipartError),
    Disk(std::io::Error),
}

impl From<MultipartError> for Failure {
    fn from(e: MultipartError) -> Self {
        Failure::Transfer(e)
    }
}

impl From<std::io::Error> for Failure {
    fn from(e: std::io::Error) -> Self {
        Failure::Disk(e)
    }
}

async fn receive(app: &App, mut form: Multipart) -> Result<Saved, Failure> {
    let dir = PathBuf::from(&app.cfg.upload_dir);
    let mut device = String::new();
    let mut file: Option<(String, PartFile)> = None;

    while let Some(field) = form.next_field().await? {
        match field.name() {
            Some("file") if file.is_none() && field.file_name().is_some() => {
                let name = field.file_name().unwrap_or_default().to_string();
                std::fs::create_dir_all(&dir)?;
                file = Some((name, PartFile::write(&dir, field).await?));
            }
            // Only used for the log, never for the file name.
            Some("device_name") => device = clean_label(&field.text().await?),
            _ => {}
        }
    }

    let Some((sent_name, part)) = file.filter(|(_, part)| part.size > 0) else {
        return Err(Failure::Rejected(NO_FILE));
    };
    let name = safe_name(&sent_name).ok_or(Failure::Rejected("empty filename"))?;
    if device.is_empty() {
        device = "unknown_device".into();
    }

    let size = part.size;
    let dest = part.finish(&dir, &name)?;
    let saved_name = dest.file_name().unwrap_or_default().to_string_lossy().into_owned();
    app.log.received(&Received {
        time: chrono::Local::now(),
        name: saved_name.clone(),
        device: device.clone(),
        size,
    });
    app.log.activity(Tag::File, &format!("Received a file from \"{device}\": {saved_name}"));
    Ok(Saved { status: "ok", saved_as: dest.to_string_lossy().into_owned() })
}

/// An upload in progress. Whatever watches the folder only ever sees the real
/// name once the file is complete; an interrupted upload leaves nothing behind.
struct PartFile {
    path: PathBuf,
    size: u64,
}

impl PartFile {
    async fn write(dir: &Path, mut field: Field<'_>) -> Result<Self, Failure> {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let stamp = chrono::Local::now().timestamp_millis();
        let mut part = PartFile { path: dir.join(format!("~tagpoint-{stamp}-{id}.part")), size: 0 };
        let mut out = tokio::fs::File::create_new(&part.path).await?;
        while let Some(chunk) = field.chunk().await? {
            out.write_all(&chunk).await?;
            part.size += chunk.len() as u64;
        }
        out.flush().await?;
        out.sync_all().await?;
        drop(out.into_std().await); // closed for sure before the rename
        Ok(part)
    }

    /// Renames to `name`, or `name_1`, `name_2`... Never replaces a file.
    fn finish(self, dir: &Path, name: &str) -> std::io::Result<PathBuf> {
        let (stem, ext) = match name.rfind('.') {
            Some(dot) => name.split_at(dot),
            None => (name, ""),
        };
        let mut dest = dir.join(name);
        let mut counter = 1;
        while !win::rename_no_replace(&self.path, &dest)? {
            dest = dir.join(format!("{stem}_{counter}{ext}"));
            counter += 1;
        }
        Ok(dest)
    }
}

impl Drop for PartFile {
    fn drop(&mut self) {
        let _ = std::fs::remove_file(&self.path); // already gone after finish()
    }
}

/// Reduces whatever the client sent to a plain Windows file name.
fn safe_name(sent: &str) -> Option<String> {
    let last = sent.rsplit(['/', '\\']).next().unwrap_or_default();
    let name: String = last
        .chars()
        .map(|c| if c.is_control() || r#"<>:"|?*"#.contains(c) { '_' } else { c })
        .collect();
    let name = name.trim().trim_end_matches(['.', ' ']);
    if name.is_empty() {
        return None;
    }
    let stem = name.split('.').next().unwrap_or_default().trim_end().to_uppercase();
    let numbered = |prefix: &str| {
        stem.strip_prefix(prefix)
            .is_some_and(|n| n.chars().count() == 1 && n != "0")
    };
    let reserved = matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL")
        || numbered("COM")
        || numbered("LPT");
    Some(if reserved { format!("_{name}") } else { name.to_string() })
}

/// Keeps a client-supplied label from faking extra log lines.
fn clean_label(text: &str) -> String {
    let clean: String = text.chars().filter(|c| !c.is_control()).take(100).collect();
    clean.trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_are_reduced_to_plain_file_names() {
        assert_eq!(safe_name("EAN001.csv").as_deref(), Some("EAN001.csv"));
        assert_eq!(safe_name(r"..\..\Windows\evil.dll").as_deref(), Some("evil.dll"));
        assert_eq!(safe_name("/etc/a.txt").as_deref(), Some("a.txt"));
        assert_eq!(safe_name("a.csv:stream").as_deref(), Some("a.csv_stream"));
        assert_eq!(safe_name("con.txt").as_deref(), Some("_con.txt"));
        assert_eq!(safe_name("COMMON.csv").as_deref(), Some("COMMON.csv"));
        assert_eq!(safe_name("a.csv. ").as_deref(), Some("a.csv"));
        for bad in ["", "..", "x/", " . "] {
            assert_eq!(safe_name(bad), None, "{bad:?}");
        }
    }

    #[test]
    fn labels_cannot_add_log_lines() {
        assert_eq!(clean_label(" Till 1\r\n[ERROR] x "), "Till 1[ERROR] x");
    }
}
