//! The receiver itself: runs under the Service Control Manager, or in a
//! console with --console.

use std::ffi::OsString;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use anyhow::{Context, Result};
use tokio::sync::{oneshot, watch};
use windows_service::service::{
    ServiceControl, ServiceControlAccept, ServiceExitCode, ServiceState, ServiceStatus, ServiceType,
};
use windows_service::service_control_handler::{self, ServiceControlHandlerResult};
use windows_service::{define_windows_service, service_dispatcher};

use crate::config::Config;
use crate::http::{self, App};
use crate::logs::{Logger, Tag};
use crate::{discovery, firewall, win, SERVICE_NAME};

define_windows_service!(ffi_service_main, service_main);

pub fn run_dispatcher() -> Result<()> {
    service_dispatcher::start(SERVICE_NAME, ffi_service_main)
        .context("This mode is only for the Windows service manager")
}

fn service_main(_args: Vec<OsString>) {
    let dir = exe_dir();
    let log = Arc::new(Logger::new(&dir, false));
    if let Err(e) = run_as_service(&dir, log.clone()) {
        log.detail("ERROR", &format!("service host: {e:#}"));
    }
}

pub fn exe_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|exe| exe.parent().map(Path::to_path_buf))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn run_as_service(dir: &Path, log: Arc<Logger>) -> Result<()> {
    let panic_log = log.clone();
    std::panic::set_hook(Box::new(move |info| panic_log.detail("PANIC", &info.to_string())));

    let (stop_tx, stop_rx) = oneshot::channel();
    let stop_tx = std::sync::Mutex::new(Some(stop_tx));
    let status = service_control_handler::register(SERVICE_NAME, move |control| match control {
        ServiceControl::Stop | ServiceControl::Shutdown => {
            if let Some(tx) = stop_tx.lock().unwrap().take() {
                let _ = tx.send(());
            }
            ServiceControlHandlerResult::NoError
        }
        ServiceControl::Interrogate => ServiceControlHandlerResult::NoError,
        _ => ServiceControlHandlerResult::NotImplemented,
    })?;

    let report = |state: ServiceState, exit: u32| {
        let accepts = if state == ServiceState::Running {
            ServiceControlAccept::STOP | ServiceControlAccept::SHUTDOWN
        } else {
            ServiceControlAccept::empty()
        };
        let pending = matches!(state, ServiceState::StartPending | ServiceState::StopPending);
        status.set_service_status(ServiceStatus {
            service_type: ServiceType::OWN_PROCESS,
            current_state: state,
            controls_accepted: accepts,
            exit_code: match exit {
                0 => ServiceExitCode::Win32(0),
                code => ServiceExitCode::ServiceSpecific(code),
            },
            checkpoint: 0,
            wait_hint: Duration::from_secs(if pending { 20 } else { 0 }),
            process_id: None,
        })
    };

    report(ServiceState::StartPending, 0)?;
    let runtime = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build()?;
    let result = runtime.block_on(serve(
        dir,
        log,
        true,
        async {
            let _ = stop_rx.await;
            let _ = report(ServiceState::StopPending, 0);
        },
        || {
            let _ = report(ServiceState::Running, 0);
        },
    ));
    runtime.shutdown_timeout(Duration::from_secs(2));
    // A non-zero code makes the service manager apply the restart-on-failure policy.
    report(ServiceState::Stopped, u32::from(result.is_err()))?;
    Ok(())
}

/// Development/troubleshooting: the same receiver in the foreground.
pub fn run_console(dir: &Path) -> Result<()> {
    let log = Arc::new(Logger::new(dir, true));
    tokio::runtime::Runtime::new()?.block_on(serve(
        dir,
        log,
        win::is_elevated(),
        std::future::pending(),
        || {},
    ))
}

async fn serve(
    dir: &Path,
    log: Arc<Logger>,
    manage_firewall: bool,
    stop: impl Future<Output = ()>,
    on_ready: impl FnOnce(),
) -> Result<()> {
    let cfg = Arc::new(Config::load_or_create(dir).unwrap_or_else(|e| {
        log.problem(Tag::Error, "config.json couldn't be used, so default settings are in effect.", &format!("{e:#}"));
        Config::default()
    }));

    log.activity(
        Tag::Start,
        &format!(
            "TagPoint Service is starting as \"{}\". Files will be saved to: {}",
            cfg.name(),
            cfg.upload_dir
        ),
    );
    if let Err(e) = std::fs::create_dir_all(&cfg.upload_dir) {
        log.problem(Tag::Error, &format!("Can't open the save folder {}.", cfg.upload_dir), &e);
    }

    let listener = match tokio::net::TcpListener::bind(("0.0.0.0", cfg.http_port)).await {
        Ok(listener) => listener,
        Err(e) => {
            log.problem(
                Tag::Error,
                &format!("Couldn't start: port {} is unavailable, probably used by another program.", cfg.http_port),
                &e,
            );
            return Err(e.into());
        }
    };

    if manage_firewall {
        let (cfg, log) = (cfg.clone(), log.clone());
        tokio::task::spawn_blocking(move || firewall::ensure_rules(&cfg, &log));
    }
    let discovery = tokio::spawn(discovery::run(cfg.clone(), log.clone()));

    let (closing, mut closed) = watch::channel(false);
    let app = http::router(App { cfg, log: log.clone() });
    let mut server = tokio::spawn(async move {
        axum::serve(listener, app)
            .with_graceful_shutdown(async move {
                let _ = closed.wait_for(|c| *c).await;
            })
            .await
    });
    on_ready();

    tokio::select! {
        ended = &mut server => {
            let error = anyhow::anyhow!("HTTP server ended unexpectedly: {ended:?}");
            log.problem(Tag::Error, "The receiver stopped unexpectedly.", &error);
            return Err(error);
        }
        _ = stop => {}
    }
    discovery.abort();
    let _ = closing.send(true);
    // Let an upload that is nearly done finish, but don't hold up a shutdown.
    let _ = tokio::time::timeout(Duration::from_secs(8), server).await;
    log.activity(Tag::Ok, "TagPoint Service stopped.");
    Ok(())
}
