//! The interactive side: tray icon, Control Panel window and its commands.

use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::image::Image;
use tauri::menu::{IconMenuItem, Menu, MenuItem, PredefinedMenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use tauri::{
    AppHandle, Emitter, Manager, PhysicalPosition, PhysicalSize, RunEvent, State, WebviewUrl,
    WebviewWindow, WebviewWindowBuilder, WindowEvent,
};
use tauri_plugin_dialog::{DialogExt, MessageDialogButtons, MessageDialogKind};

use crate::config::{self, Config};
use crate::logs::{self, Received};
use crate::scm::{self, Status};
use crate::{admin, net, service, win, INSTALL_DIR};

const WINDOW: &str = "panel";
const MENU: &str = "tray-menu";
/// Matches `.margin` in TrayMenu.svelte.
const MENU_WIDTH: f64 = 300.0;
const LOG_FIRST_READ: u64 = 64 * 1024;
const LOG_MAX_READ: u64 = 1024 * 1024;

#[derive(Clone, Copy, PartialEq)]
pub enum Mode {
    Panel,
    Tray,
    Uninstaller,
}

struct Panel {
    mode: Mode,
    dir: PathBuf,
    /// Not running from the install folder: show the setup screen, no tray.
    setup: bool,
    /// --data-dir: settings are written directly, without the service.
    detached: bool,
    /// Started with admin rights. Without them the panel is view-only.
    elevated: bool,
}

impl Panel {
    fn can_edit(&self) -> bool {
        self.elevated || self.detached
    }
}

#[derive(Default)]
struct Flyout {
    /// Where the tray icon was clicked.
    anchor: Mutex<PhysicalPosition<f64>>,
    /// Asked to open, not on screen yet.
    waiting: AtomicBool,
}

const NEEDS_ADMIN: &str = "Open the Control Panel as administrator to do this.";

pub fn run(mode: Mode, data_dir: Option<PathBuf>) {
    let uninstaller = mode == Mode::Uninstaller;
    let installed_copy =
        service::exe_dir().to_string_lossy().eq_ignore_ascii_case(INSTALL_DIR);
    let panel = Panel {
        mode,
        setup: data_dir.is_none() && !installed_copy && !uninstaller,
        detached: data_dir.is_some(),
        dir: data_dir.unwrap_or_else(|| INSTALL_DIR.into()),
        elevated: win::is_elevated(),
    };
    let setup = panel.setup;
    // "Run as administrator" is a window of its own next to the normal tray
    // icon. Where UAC is off there is no such split.
    let tray = !setup && !uninstaller && (mode == Mode::Tray || !win::elevated_by_uac());

    let mut context = tauri::generate_context!();
    if panel.elevated {
        // The identifier names both the single-instance lock and the WebView2
        // data folder, and neither can be shared with a non-elevated copy.
        context.config_mut().identifier += ".admin";
    }
    if uninstaller {
        context.config_mut().identifier += ".uninstall";
    }

    let mut builder = tauri::Builder::default();
    if !setup {
        // Must be registered first. A second launch just opens the panel.
        builder = builder.plugin(tauri_plugin_single_instance::init(|app, args, _| {
            if !args.iter().any(|a| a == "--tray") {
                open_panel(app, "overview");
            }
        }));
    }
    let app = builder
        .plugin(tauri_plugin_dialog::init())
        .manage(panel)
        .manage(Flyout::default())
        .invoke_handler(tauri::generate_handler![
            get_state,
            get_received,
            read_log,
            service_action,
            save_settings,
            pick_folder,
            downloads_folder,
            open_location,
            open_as_admin,
            open_uninstaller,
            uninstall,
            quit,
            place_menu,
            hide_menu,
            menu_action,
            finish_setup
        ])
        .setup(move |app| {
            if tray {
                build_tray(app.handle())?;
            }
            if mode != Mode::Tray {
                open_panel(app.handle(), "overview");
            }
            Ok(())
        })
        .build(context);

    match app {
        Ok(app) => app.run(move |app, event| {
            // Closing the window frees the web view; the tray icon stays.
            if let RunEvent::ExitRequested { code: None, api, .. } = event {
                if tray {
                    api.prevent_exit();
                } else if uninstaller {
                    // The window is gone; tidy up behind it, then leave.
                    api.prevent_exit();
                    let app = app.clone();
                    std::thread::spawn(move || {
                        remove_soon(&[uninstaller_cache()]);
                        app.exit(0);
                    });
                }
            }
        }),
        Err(e) => {
            // No place to show a window: leave a trace the user can write to.
            let _ = std::fs::write(
                std::env::temp_dir().join("tagpoint-panel-error.txt"),
                format!("{e:#}"),
            );
        }
    }
}

fn open_panel(app: &AppHandle, view: &str) {
    if let Some(window) = app.get_webview_window(WINDOW) {
        let _ = window.unminimize();
        let _ = window.show();
        let _ = window.set_focus();
        let _ = window.emit("navigate", view);
        return;
    }
    let (app, view) = (app.clone(), view.to_string());
    let (uninstaller, stays) = {
        let panel = app.state::<Panel>();
        (panel.mode == Mode::Uninstaller, !panel.setup && panel.mode != Mode::Uninstaller)
    };
    let title = if uninstaller {
        "Uninstall TagPoint"
    } else if app.state::<Panel>().elevated {
        "TagPoint Control Panel (Administrator)"
    } else {
        "TagPoint Control Panel"
    };
    // Building a window inside an event handler can deadlock on Windows.
    std::thread::spawn(move || {
        let url = WebviewUrl::App(format!("index.html#{view}").into());
        let builder = WebviewWindowBuilder::new(&app, WINDOW, url).title(title).center();
        let built = if uninstaller {
            // Its web cache can't live where it is about to clean up.
            builder
                .data_directory(uninstaller_cache())
                .inner_size(500.0, 540.0)
                .resizable(false)
                .maximizable(false)
        } else {
            builder.inner_size(960.0, 660.0).min_inner_size(560.0, 480.0)
        }
        .build();
        match built {
            Ok(window) => {
                let _ = window.set_focus();
            }
            // Removing the program has to work without web views too.
            Err(_) if uninstaller => uninstall_plainly(&app),
            Err(e) => app
                .dialog()
                .message(format!(
                    "The Control Panel couldn't open. It needs the Microsoft Edge WebView2 Runtime, \
                     which you can get from microsoft.com.\n\nReceiving files is not affected.\n\n{e}"
                ))
                .title("TagPoint Service")
                .kind(MessageDialogKind::Error)
                .show({
                    let app = app.clone();
                    move |_| {
                        if !stays {
                            app.exit(1);
                        }
                    }
                }),
        }
    });
}

// ------------------------------------------------------------------ uninstall

fn uninstaller_cache() -> PathBuf {
    std::env::temp_dir().join("TagPointUninstall")
}

/// Web views let go of their folders shortly after their window is gone.
fn remove_soon(dirs: &[PathBuf]) {
    for _ in 0..40 {
        let mut left = false;
        for dir in dirs {
            let _ = std::fs::remove_dir_all(dir);
            left |= dir.exists();
        }
        if !left {
            return;
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}

#[derive(Serialize)]
#[serde(rename_all = "snake_case")]
enum Uninstalled {
    Declined,
    Done,
    /// Done, but the program folder still has something in it.
    FolderLeft,
}

fn uninstall_now(owner: isize, keep_data: bool) -> anyhow::Result<Uninstalled> {
    let options = admin::Uninstall::json(keep_data);
    if !admin::request(owner, "uninstall", Some(&options))? {
        return Ok(Uninstalled::Declined);
    }
    // What belongs to this user is out of the elevated part's reach.
    win::forget_tray_icon(&admin::installed_exe());
    if let Some(local) = dirs::data_local_dir() {
        remove_soon(&["com.tagpoint.service", "com.tagpoint.service.admin"].map(|d| local.join(d)));
    }
    let left = !keep_data && Path::new(INSTALL_DIR).exists();
    Ok(if left { Uninstalled::FolderLeft } else { Uninstalled::Done })
}

fn uninstall_plainly(app: &AppHandle) {
    let sure = app
        .dialog()
        .message("This PC stops receiving files. Settings, logs and history are deleted. Files already received stay.")
        .title("Uninstall TagPoint?")
        .buttons(MessageDialogButtons::OkCancelCustom("Uninstall".into(), "Cancel".into()))
        .blocking_show();
    if sure {
        let result = match uninstall_now(0, false) {
            Ok(Uninstalled::Declined) => "Nothing was changed.".to_string(),
            Ok(_) => "TagPoint was removed from this PC.".to_string(),
            Err(e) => text(e),
        };
        app.dialog().message(result).title("Uninstall TagPoint").blocking_show();
    }
    app.exit(0);
}

#[tauri::command(async)]
fn uninstall(window: WebviewWindow, keep_data: bool) -> Reply<Uninstalled> {
    uninstall_now(owner(&window), keep_data).map_err(text)
}

/// Its own process: the panel and tray icon get closed along the way.
#[tauri::command(async)]
fn open_uninstaller() -> Reply<()> {
    let start = || -> std::io::Result<()> {
        let installed = admin::uninstaller();
        let exe = if installed.exists() { installed } else { std::env::current_exe()? };
        Command::new(exe).arg("--uninstall").spawn().map(|_| ())
    };
    start().map_err(|e| e.to_string())
}

#[tauri::command]
fn quit(window: WebviewWindow) {
    let _ = window.destroy();
}

// ----------------------------------------------------------------------- tray

fn build_tray(app: &AppHandle) -> tauri::Result<()> {
    let on = Image::from_bytes(include_bytes!("../icons/tray-on.png"))?;
    let off = Image::from_bytes(include_bytes!("../icons/tray-off.png"))?;

    let elevated = app.state::<Panel>().elevated;
    let shield = Image::from_bytes(include_bytes!("../icons/shield.png"))?;
    let item = |id: &str, text: &str| MenuItem::with_id(app, id, text, true, None::<&str>);
    let shielded = |id: &str, text: &str| {
        IconMenuItem::with_id(app, id, text, true, Some(shield.clone()), None::<&str>)
    };
    let separator = || PredefinedMenuItem::separator(app);

    let status =
        IconMenuItem::with_id(app, "open", "Checking status...", true, Some(dot(GREY)), None::<&str>)?;
    let start = item("start", "Start service")?;
    let stop = item("stop", "Stop service")?;
    let restart = item("restart", "Restart service")?;

    let menu = Menu::new(app)?;
    menu.append_items(&[
        &status,
        &separator()?,
        &item("open", "Open Control Panel")?,
        &item("folder", "Open received files")?,
        &separator()?,
    ])?;
    // Only offer what works: these need admin rights, which the icon has only
    // on PCs where UAC is off. Everyone else gets the administrator panel.
    if elevated {
        menu.append_items(&[&start, &stop, &restart])?;
    } else {
        menu.append(&shielded("open-admin", "Open Control Panel as administrator")?)?;
    }
    menu.append_items(&[
        &separator()?,
        &item("about", "About TagPoint")?,
        &shielded("exit", "Exit and stop service")?,
    ])?;

    let tray = TrayIconBuilder::with_id("main")
        .icon(off.clone())
        .tooltip("TagPoint Service")
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| on_menu(app, event.id().as_ref()))
        .on_tray_icon_event(|tray, event| {
            match event {
                TrayIconEvent::DoubleClick { button: MouseButton::Left, .. } => {
                    open_panel(tray.app_handle(), "overview");
                }
                TrayIconEvent::Click {
                    button: MouseButton::Right,
                    button_state: MouseButtonState::Up,
                    position,
                    ..
                } => open_flyout(tray.app_handle(), position),
                _ => {}
            }
        })
        .build(app)?;
    prepare_flyout(app, tray.clone(), menu);

    let app = app.clone();
    std::thread::spawn(move || {
        let mut shown = None;
        let mut absent = 0;
        loop {
            win::pin_tray_icon();
            let now = scm::status();
            // After an uninstall there is nothing left to show, once no
            // window is open any more.
            absent = if now == Status::NotInstalled { absent + 1 } else { 0 };
            if absent > 3 && app.get_webview_window(WINDOW).is_none() {
                app.exit(0);
                return;
            }
            if shown != Some(now) {
                shown = Some(now);
                let label = label(now);
                let _ = status.set_text(format!("TagPoint: {label}"));
                let _ = status.set_icon(Some(dot(match now {
                    Status::Running => GREEN,
                    Status::Stopped => RED,
                    Status::Starting | Status::Stopping => AMBER,
                    Status::NotInstalled | Status::Unknown => GREY,
                })));
                let _ = tray.set_tooltip(Some(format!("TagPoint Service: {label}")));
                let icon = if now == Status::Running { &on } else { &off };
                let _ = tray.set_icon(Some(icon.clone()));
                let _ = start.set_enabled(now == Status::Stopped);
                let _ = stop.set_enabled(now == Status::Running);
                let _ = restart.set_enabled(now == Status::Running);
            }
            std::thread::sleep(Duration::from_secs(2));
        }
    });
    Ok(())
}

/// Builds the hidden menu window up front so that it opens at once. If web
/// views don't work on this PC, the plain Windows menu takes over.
fn prepare_flyout(app: &AppHandle, tray: TrayIcon, plain: Menu<tauri::Wry>) {
    let app = app.clone();
    std::thread::spawn(move || {
        let url = WebviewUrl::App("index.html#tray-menu".into());
        let built = WebviewWindowBuilder::new(&app, MENU, url)
            .title("TagPoint menu")
            .inner_size(MENU_WIDTH, 340.0)
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .resizable(false)
            .skip_taskbar(true)
            .always_on_top(true)
            .visible(false)
            .focused(false)
            .build();
        if let Ok(window) = built {
            let menu = window.clone();
            window.on_window_event(move |event| match event {
                WindowEvent::Focused(false) => {
                    let _ = menu.emit_to(MENU, "menu-close", ());
                }
                // Alt+F4 must not take the menu away for good.
                WindowEvent::CloseRequested { api, .. } => {
                    api.prevent_close();
                    let _ = menu.emit_to(MENU, "menu-close", ());
                }
                _ => {}
            });
            // Fine until it is asked to open and doesn't manage to.
            let flyout = app.state::<Flyout>();
            loop {
                std::thread::sleep(Duration::from_millis(500));
                if flyout.waiting.load(Ordering::Relaxed) {
                    std::thread::sleep(Duration::from_secs(3));
                    if flyout.waiting.load(Ordering::Relaxed) {
                        break;
                    }
                }
            }
            let _ = window.destroy();
        }
        let _ = tray.set_menu(Some(plain));
    });
}

fn open_flyout(app: &AppHandle, at: PhysicalPosition<f64>) {
    if app.get_webview_window(MENU).is_some() {
        let flyout = app.state::<Flyout>();
        *flyout.anchor.lock().unwrap() = at;
        flyout.waiting.store(true, Ordering::Relaxed);
        let _ = app.emit_to(MENU, "menu-open", ());
    }
}

const GREEN: [u8; 3] = [46, 174, 96];
const AMBER: [u8; 3] = [230, 160, 40];
const RED: [u8; 3] = [222, 72, 60];
const GREY: [u8; 3] = [140, 150, 160];

/// A smooth round status light for the menu.
fn dot([r, g, b]: [u8; 3]) -> Image<'static> {
    const SIZE: u32 = 32;
    let center = (SIZE as f32 - 1.0) / 2.0;
    let rgba = (0..SIZE * SIZE)
        .flat_map(|i| {
            let (x, y) = ((i % SIZE) as f32 - center, (i / SIZE) as f32 - center);
            let cover = (10.5 - x.hypot(y)).clamp(0.0, 1.0);
            [r, g, b, (cover * 255.0) as u8]
        })
        .collect();
    Image::new_owned(rgba, SIZE, SIZE)
}

fn label(status: Status) -> &'static str {
    match status {
        Status::Running => "Running",
        Status::Stopped => "Stopped",
        Status::Starting => "Starting...",
        Status::Stopping => "Stopping...",
        Status::NotInstalled => "Not installed",
        Status::Unknown => "Status unavailable",
    }
}

fn on_menu(app: &AppHandle, id: &str) {
    match id {
        "open" => open_panel(app, "overview"),
        "open-admin" => {
            let app = app.clone();
            std::thread::spawn(move || {
                if let Err(e) = admin::open_panel(0) {
                    show_error(&app, &e);
                }
            });
        }
        "exit" => exit_and_stop(app),
        "about" => open_panel(app, "about"),
        "folder" => {
            let dir = app.state::<Panel>().dir.clone();
            let _ = open_path(&dir, "uploads");
        }
        "start" | "stop" | "restart" => tray_action(app, id.into()),
        _ => {}
    }
}

/// Windows asks for an administrator first. Declined or failed: nothing changes.
/// The service stays set to start with Windows.
fn exit_and_stop(app: &AppHandle) {
    let app = app.clone();
    std::thread::spawn(move || {
        // Without UAC there is no Windows prompt to catch a slip of the mouse.
        if app.state::<Panel>().elevated {
            let sure = app
                .dialog()
                .message("This PC stops receiving files until the service or Windows is started again.")
                .title("Exit TagPoint?")
                .buttons(MessageDialogButtons::OkCancelCustom("Exit".into(), "Cancel".into()))
                .blocking_show();
            if !sure {
                return;
            }
        }
        match admin::request(0, "stop", None) {
            Ok(true) => app.exit(0),
            Ok(false) => {}
            Err(e) => show_error(&app, &e),
        }
    });
}

fn tray_action(app: &AppHandle, operation: String) {
    let app = app.clone();
    std::thread::spawn(move || {
        if let Err(e) = admin::request(0, &operation, None) {
            show_error(&app, &e);
        }
    });
}

fn show_error(app: &AppHandle, e: &anyhow::Error) {
    app.dialog()
        .message(format!("{e:#}"))
        .title("TagPoint Service")
        .kind(MessageDialogKind::Error)
        .show(|_| {});
}

// ------------------------------------------------------------------- commands
// `(async)` runs them off the UI thread, since several wait on Windows.

type Reply<T> = Result<T, String>;

fn text(e: anyhow::Error) -> String {
    format!("{e:#}")
}

#[derive(Serialize)]
struct PanelState {
    setup: bool,
    uninstaller: bool,
    /// There is something to uninstall.
    present: bool,
    status: Status,
    /// May start, stop and uninstall the service.
    elevated: bool,
    /// May change settings.
    can_edit: bool,
    config: Config,
    config_error: Option<String>,
    default_upload_dir: &'static str,
    ips: Vec<String>,
    install_dir: String,
    version: &'static str,
}

#[tauri::command(async)]
fn get_state(panel: State<Panel>) -> PanelState {
    let status = scm::status();
    let (config, config_error) = match Config::load(&panel.dir) {
        Ok(cfg) => (cfg, None),
        Err(e) => (Config::default(), Some(text(e))),
    };
    PanelState {
        setup: panel.setup,
        uninstaller: panel.mode == Mode::Uninstaller,
        present: status != Status::NotInstalled
            || admin::installed_exe().exists()
            || admin::uninstaller().exists(),
        status,
        elevated: panel.elevated,
        can_edit: panel.can_edit(),
        config,
        config_error,
        default_upload_dir: config::DEFAULT_UPLOAD_DIR,
        ips: net::local_ips(),
        install_dir: panel.dir.to_string_lossy().into_owned(),
        version: env!("CARGO_PKG_VERSION"),
    }
}

#[tauri::command(async)]
fn get_received(panel: State<Panel>) -> Vec<Received> {
    logs::read_received(&panel.dir, 500)
}

#[derive(Serialize)]
struct LogChunk {
    text: String,
    offset: u64,
    /// The file was replaced or trimmed: drop what's on screen.
    reset: bool,
}

/// Whole lines written since `offset`. An offset of 0 starts near the end.
#[tauri::command(async)]
fn read_log(panel: State<Panel>, offset: u64) -> LogChunk {
    read_log_from(&panel.dir.join(logs::ACTIVITY_FILE), offset)
        .unwrap_or(LogChunk { text: String::new(), offset: 0, reset: offset != 0 })
}

fn read_log_from(path: &Path, offset: u64) -> std::io::Result<LogChunk> {
    let mut file = std::fs::File::open(path)?;
    let len = file.metadata()?.len();
    let reset = offset == 0 || offset > len;
    let from = if reset { len.saturating_sub(LOG_FIRST_READ) } else { offset };
    file.seek(SeekFrom::Start(from))?;
    let mut data = Vec::new();
    file.take(LOG_MAX_READ).read_to_end(&mut data)?;

    let end = data.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
    let start = if reset && from > 0 {
        data[..end].iter().position(|b| *b == b'\n').map_or(0, |i| i + 1)
    } else {
        0
    };
    Ok(LogChunk {
        text: String::from_utf8_lossy(&data[start..end]).into_owned(),
        offset: from + end as u64,
        reset,
    })
}

fn owner(window: &WebviewWindow) -> isize {
    window.hwnd().map_or(0, |h| h.0 as isize)
}

/// False if the person declined the Windows permission prompt.
#[tauri::command(async)]
fn service_action(window: WebviewWindow, panel: State<Panel>, operation: String) -> Reply<bool> {
    const ALLOWED: [&str; 4] = ["install", "start", "stop", "restart"];
    if !ALLOWED.contains(&operation.as_str()) {
        return Err(format!("unknown operation {operation}"));
    }
    // Installing is offered to everyone and asks for permission itself.
    if operation != "install" && !panel.elevated {
        return Err(NEEDS_ADMIN.into());
    }
    admin::request(owner(&window), &operation, None).map_err(text)
}

#[tauri::command(async)]
fn save_settings(window: WebviewWindow, panel: State<Panel>, mut config: Config) -> Reply<bool> {
    if !panel.can_edit() {
        return Err(NEEDS_ADMIN.into());
    }
    config.upload_dir = config.upload_dir.trim().into();
    config.pc_name = Some(config.name());
    config.validate().map_err(text)?;
    // Checked here because only the signed-in user's session knows its drives.
    if win::is_mapped_drive(Path::new(&config.upload_dir)) {
        return Err("That's a mapped network drive, which a background service can't see. \
                    Choose a folder on this PC."
            .into());
    }
    if panel.detached {
        return config.save(&panel.dir).map(|_| true).map_err(text);
    }
    let json = serde_json::to_string(&config).map_err(|e| e.to_string())?;
    admin::request(owner(&window), "save-config", Some(&json)).map_err(text)
}

#[tauri::command(async)]
fn pick_folder(window: WebviewWindow, current: String) -> Option<String> {
    let mut dialog = window
        .dialog()
        .file()
        .set_parent(&window)
        .set_title("Choose where received files are saved");
    if Path::new(&current).is_dir() {
        dialog = dialog.set_directory(&current);
    }
    let path = dialog.blocking_pick_folder()?.into_path().ok()?;
    Some(path.to_string_lossy().into_owned())
}

/// The panel always runs as the person using it, so this is their folder.
#[tauri::command(async)]
fn downloads_folder() -> Option<String> {
    dirs::download_dir().map(|p| p.to_string_lossy().into_owned())
}

#[tauri::command(async)]
fn open_location(panel: State<Panel>, which: String) -> Reply<()> {
    open_path(&panel.dir, &which).map_err(text)
}

fn open_path(dir: &Path, which: &str) -> anyhow::Result<()> {
    let (program, path) = match which {
        "uploads" => ("explorer.exe", PathBuf::from(Config::load(dir)?.upload_dir)),
        "logs" => ("explorer.exe", dir.join(logs::LOGS_DIR)),
        "log" => ("notepad.exe", dir.join(logs::ACTIVITY_FILE)),
        other => anyhow::bail!("unknown location {other}"),
    };
    if which == "uploads" {
        let _ = std::fs::create_dir_all(&path);
    }
    if !path.exists() {
        anyhow::bail!("{} doesn't exist yet.", path.display());
    }
    Command::new(program).arg(path).spawn()?;
    Ok(())
}

/// Swaps this view-only window for one with admin rights.
#[tauri::command(async)]
fn open_as_admin(window: WebviewWindow) -> Reply<bool> {
    let opened = admin::open_panel(owner(&window)).map_err(text)?;
    if opened {
        let _ = window.close();
    }
    Ok(opened)
}

/// The menu has laid itself out: show it above the tray icon, inside the
/// part of the screen that the taskbar leaves free.
#[tauri::command(async)]
fn place_menu(app: AppHandle, window: WebviewWindow, flyout: State<Flyout>, height: f64) -> Reply<()> {
    let at = *flyout.anchor.lock().unwrap();
    let place = || -> tauri::Result<()> {
        let monitor = match app.monitor_from_point(at.x, at.y)? {
            Some(monitor) => Some(monitor),
            None => app.primary_monitor()?,
        };
        if let Some(monitor) = monitor {
            let scale = monitor.scale_factor();
            let (w, h) = ((MENU_WIDTH * scale).round() as i32, (height * scale).round() as i32);
            let area = monitor.work_area();
            let (left, top) = (area.position.x, area.position.y);
            let (right, bottom) = (left + area.size.width as i32, top + area.size.height as i32);
            let x = (at.x as i32 - w / 2).min(right - w).max(left);
            let y = (at.y as i32 - h).min(bottom - h).max(top);
            // Move first: crossing to a monitor with another scale resizes the window.
            window.set_position(PhysicalPosition::new(x, y))?;
            window.set_size(PhysicalSize::new(w as u32, h as u32))?;
        }
        window.show()?;
        window.set_focus()
    };
    let result = place().map_err(|e| e.to_string());
    if result.is_ok() {
        flyout.waiting.store(false, Ordering::Relaxed);
    }
    result
}

#[tauri::command(async)]
fn hide_menu(window: WebviewWindow) {
    let _ = window.hide();
}

#[tauri::command(async)]
fn menu_action(app: AppHandle, id: String) {
    on_menu(&app, &id);
}

/// After setup: hand over to the installed copy, as the normal user.
#[tauri::command(async)]
fn finish_setup(app: AppHandle, panel: State<Panel>) -> Reply<()> {
    let mut command = if panel.elevated {
        // Explorer starts it without passing on this process's admin rights.
        let mut explorer = Command::new("explorer.exe");
        explorer.arg(admin::installed_exe());
        explorer
    } else {
        Command::new(admin::installed_exe())
    };
    command
        .current_dir(INSTALL_DIR)
        .spawn()
        .map_err(|e| format!("Couldn't open the installed Control Panel: {e}"))?;
    app.exit(0);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_reads_continue_and_detect_resets() {
        let path = std::env::temp_dir().join(format!("tagpoint-log-{}", std::process::id()));
        std::fs::write(&path, "one\r\ntwo\r\npart").unwrap();
        let first = read_log_from(&path, 0).unwrap();
        assert_eq!((first.text.as_str(), first.offset, first.reset), ("one\r\ntwo\r\n", 10, true));

        std::fs::write(&path, "one\r\ntwo\r\npartial\r\n").unwrap();
        let next = read_log_from(&path, first.offset).unwrap();
        assert_eq!((next.text.as_str(), next.reset), ("partial\r\n", false));

        std::fs::write(&path, "new\r\n").unwrap();
        let after = read_log_from(&path, next.offset).unwrap();
        assert_eq!((after.text.as_str(), after.reset), ("new\r\n", true));
        std::fs::remove_file(&path).unwrap();
    }
}
