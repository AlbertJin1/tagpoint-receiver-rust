//! One exe, several roles:
//!   (no arguments)   Control Panel + tray icon; the setup screen if not installed yet
//!   --tray           tray icon only (used at sign-in)
//!   --service        the Windows service (started by the service manager)
//!   --console        the receiver in the foreground, for troubleshooting
//!   --uninstall      the uninstaller window (used by Windows' list of installed apps)
//!   --install / --uninstall --quiet [--keep-data]   for scripted deployment
//!   --admin <op>     internal: one elevated change on behalf of the Control Panel
//! Installed as Uninstall.exe, it is the uninstaller without being told so.
//! `--data-dir <folder>` makes --console and the panel use that folder instead.

#![windows_subsystem = "windows"]

mod admin;
mod config;
mod discovery;
mod firewall;
mod http;
mod logs;
mod net;
mod panel;
mod scm;
mod service;
mod win;

pub const SERVICE_NAME: &str = "TagPointService";
pub const INSTALL_DIR: &str = r"C:\TagPointService";
pub const EXE_NAME: &str = "TagPointTray.exe";
/// A second copy of the exe, which acts as the uninstaller because of its name.
pub const UNINSTALLER_NAME: &str = "Uninstall.exe";

fn main() {
    let mut args: Vec<String> = std::env::args().skip(1).collect();
    let named_uninstaller = std::env::current_exe().is_ok_and(|exe| {
        exe.file_name().is_some_and(|name| name.eq_ignore_ascii_case(UNINSTALLER_NAME))
    });
    // Its elevated helper is this same exe, started with --admin.
    if named_uninstaller && args.first().is_none_or(|a| a != "--admin") {
        args.insert(0, "--uninstall".into());
    }
    let has = |flag: &str| args.iter().any(|a| a == flag);
    let data_dir = args
        .iter()
        .position(|a| a == "--data-dir")
        .and_then(|i| args.get(i + 1))
        .map(|dir| std::path::absolute(dir).unwrap_or_else(|_| dir.into()));
    // A process keeps its working folder locked, and this must not be the
    // program folder when that gets uninstalled.
    let _ = std::env::set_current_dir(win::system_root());

    let code = match args.first().map(String::as_str) {
        Some("--service") => exit_code(service::run_dispatcher()),
        // A service registration without arguments, as the C# version made.
        None if win::in_service_session() => exit_code(service::run_dispatcher()),
        Some("--console") => {
            exit_code(service::run_console(&data_dir.unwrap_or_else(service::exe_dir)))
        }
        Some("--install") => admin::main("install", None, has("--elevated")),
        Some("--uninstall") if has("--quiet") => {
            let options = admin::to_hex(&admin::Uninstall::json(has("--keep-data")));
            admin::main("uninstall", Some(&options), has("--elevated"))
        }
        Some("--uninstall") => {
            panel::run(panel::Mode::Uninstaller, None);
            0
        }
        Some("--admin") => {
            let payload = args.get(2).filter(|a| !a.starts_with("--"));
            let operation = args.get(1).map_or("", String::as_str);
            admin::main(operation, payload.map(String::as_str), has("--elevated"))
        }
        _ => {
            let mode = if has("--tray") { panel::Mode::Tray } else { panel::Mode::Panel };
            panel::run(mode, data_dir);
            0
        }
    };
    std::process::exit(code);
}

fn exit_code(result: anyhow::Result<()>) -> i32 {
    match result {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{e:#}");
            1
        }
    }
}
