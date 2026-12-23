//! Three files, three audiences:
//!  - tagpoint_service.log        short plain-English lines (Activity view)
//!  - received.jsonl              one record per received file (Overview)
//!  - Logs\service_YYYY-MM-DD.log full technical detail for troubleshooting

use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

use chrono::{DateTime, Local};
use serde::{Deserialize, Serialize};

pub const ACTIVITY_FILE: &str = "tagpoint_service.log";
pub const RECEIVED_FILE: &str = "received.jsonl";
pub const LOGS_DIR: &str = "Logs";

const ACTIVITY_MAX_BYTES: usize = 1024 * 1024;
const RECEIVED_MAX_BYTES: usize = 512 * 1024;
const KEEP_DETAIL_DAYS: u64 = 60;

#[derive(Clone, Copy)]
pub enum Tag {
    Ok,
    Start,
    File,
    Found,
    Warn,
    Error,
}

impl Tag {
    fn text(self) -> &'static str {
        match self {
            Tag::Ok => "OK",
            Tag::Start => "START",
            Tag::File => "FILE",
            Tag::Found => "FOUND",
            Tag::Warn => "WARN",
            Tag::Error => "ERROR",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Received {
    pub time: DateTime<Local>,
    pub name: String,
    pub device: String,
    pub size: u64,
}

pub struct Logger {
    dir: PathBuf,
    echo: bool,
    lock: Mutex<()>,
}

impl Logger {
    pub fn new(dir: &Path, echo: bool) -> Self {
        let _ = fs::create_dir_all(dir.join(LOGS_DIR));
        trim_to_half(&dir.join(ACTIVITY_FILE), ACTIVITY_MAX_BYTES);
        trim_to_half(&dir.join(RECEIVED_FILE), RECEIVED_MAX_BYTES);
        prune_old_details(&dir.join(LOGS_DIR));
        Self { dir: dir.into(), echo, lock: Mutex::new(()) }
    }

    /// A line for people. Also copied into the technical log.
    pub fn activity(&self, tag: Tag, message: &str) {
        let line = format!(
            "{}  [{}]  {}",
            Local::now().format("%Y-%m-%d %-I:%M:%S %p"),
            tag.text(),
            message
        );
        if self.echo {
            println!("{line}");
        }
        self.append(&self.dir.join(ACTIVITY_FILE), &line);
        self.detail(tag.text(), message);
    }

    /// A problem: plain words in the activity log, the cause in the technical log.
    pub fn problem(&self, tag: Tag, message: &str, cause: &dyn std::fmt::Display) {
        self.activity(tag, &format!("{message}  (see the Logs folder for full details)"));
        self.detail(tag.text(), &format!("cause: {cause:#}"));
    }

    pub fn detail(&self, level: &str, message: &str) {
        let now = Local::now();
        let path = self
            .dir
            .join(LOGS_DIR)
            .join(format!("service_{}.log", now.format("%Y-%m-%d")));
        self.append(&path, &format!("{} [{level}] {message}", now.format("%Y-%m-%d %H:%M:%S%.3f")));
    }

    pub fn received(&self, record: &Received) {
        if let Ok(json) = serde_json::to_string(record) {
            self.append(&self.dir.join(RECEIVED_FILE), &json);
        }
    }

    /// Best effort: a failed log write must never take the service down.
    fn append(&self, path: &Path, line: &str) {
        let _guard = self.lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
            let _ = file.write_all(format!("{line}\r\n").as_bytes());
        }
    }
}

fn trim_to_half(path: &Path, max: usize) {
    let Ok(data) = fs::read(path) else { return };
    if data.len() <= max {
        return;
    }
    let from = data.len() - max / 2;
    let start = data[from..].iter().position(|b| *b == b'\n').map_or(from, |i| from + i + 1);
    let _ = fs::write(path, &data[start..]);
}

fn prune_old_details(dir: &Path) {
    let max_age = std::time::Duration::from_secs(KEEP_DETAIL_DAYS * 24 * 3600);
    for entry in fs::read_dir(dir).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let old = entry
            .metadata()
            .and_then(|m| m.modified())
            .is_ok_and(|t| t.elapsed().is_ok_and(|age| age > max_age));
        if old && name.starts_with("service_") && name.ends_with(".log") {
            let _ = fs::remove_file(entry.path());
        }
    }
}

/// Newest first.
pub fn read_received(dir: &Path, limit: usize) -> Vec<Received> {
    let data = fs::read(dir.join(RECEIVED_FILE)).unwrap_or_default();
    String::from_utf8_lossy(&data)
        .lines()
        .rev()
        .filter_map(|line| serde_json::from_str(line).ok())
        .take(limit)
        .collect()
}
