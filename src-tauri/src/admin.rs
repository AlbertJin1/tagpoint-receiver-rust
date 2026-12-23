//! Everything that needs administrator rights. The Control Panel runs as the
//! signed-in user and starts this same exe with `--admin <operation>`, so
//! Windows asks for permission only when something is actually changed.

use std::path::{Path, PathBuf};
use std::time::Duration;

use anyhow::{bail, Context, Result};
use serde::{Deserialize, Serialize};
use winreg::enums::HKEY_LOCAL_MACHINE;
use winreg::RegKey;

use crate::config::Config;
use crate::logs::{self, LOGS_DIR};
use crate::win::{self, hidden_command, Elevated};
use crate::{firewall, scm, EXE_NAME, INSTALL_DIR, UNINSTALLER_NAME};

const RUN_KEY: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion\Run";
const UNINSTALL_KEY: &str =
    r"SOFTWARE\Microsoft\Windows\CurrentVersion\Uninstall\TagPointService";
const RUN_VALUE: &str = "TagPointTray";
const SHORTCUT: &str = "TagPoint Control Panel.lnk";
const ERROR_FILE: &str = "last-admin-error.txt";

#[derive(Serialize, Deserialize)]
pub struct Uninstall {
    /// Leave settings, logs and history for a later reinstall.
    pub keep_data: bool,
    /// The process that is waiting for the result, not to be closed.
    pub caller: u32,
}

impl Uninstall {
    pub fn json(keep_data: bool) -> String {
        let options = Self { keep_data, caller: std::process::id() };
        serde_json::to_string(&options).expect("options always serialize")
    }
}

pub fn installed_exe() -> PathBuf {
    Path::new(INSTALL_DIR).join(EXE_NAME)
}

pub fn uninstaller() -> PathBuf {
    Path::new(INSTALL_DIR).join(UNINSTALLER_NAME)
}

fn error_file() -> PathBuf {
    Path::new(INSTALL_DIR).join(LOGS_DIR).join(ERROR_FILE)
}

// ---------------------------------------------------------------- caller side

/// Ok(false) if the person declined the Windows permission prompt.
pub fn request(owner: isize, operation: &str, payload: Option<&str>) -> Result<bool> {
    let args = match payload {
        Some(data) => format!("--admin {operation} {} --elevated", to_hex(data)),
        None => format!("--admin {operation} --elevated"),
    };
    match win::run_self_elevated(owner, &args, true)? {
        Elevated::Declined => Ok(false),
        Elevated::Exited(0) => Ok(true),
        Elevated::Exited(code) => {
            let message = std::fs::read_to_string(error_file()).unwrap_or_default();
            if message.trim().is_empty() {
                bail!("The change didn't go through (code {code}).");
            }
            bail!("{}", message.trim());
        }
    }
}

/// Opens the Control Panel with admin rights, in its own process.
/// Ok(false) if the person declined the Windows permission prompt.
pub fn open_panel(owner: isize) -> Result<bool> {
    Ok(matches!(win::run_self_elevated(owner, "", false)?, Elevated::Exited(_)))
}

// -------------------------------------------------------------- elevated side

/// Entry point for `--admin`, `--install` and `--uninstall --quiet`. `payload`
/// is hex. Returns the exit code.
pub fn main(operation: &str, payload: Option<&str>, already_elevated: bool) -> i32 {
    if !win::is_elevated() && !already_elevated {
        let args = format!("--admin {operation} {} --elevated", payload.unwrap_or_default());
        return match win::run_self_elevated(0, &args, true) {
            Ok(Elevated::Exited(code)) => code as i32,
            _ => 1,
        };
    }
    let _ = std::fs::remove_file(error_file());
    match perform(operation, payload) {
        Ok(()) => 0,
        Err(e) => {
            let _ = std::fs::create_dir_all(Path::new(INSTALL_DIR).join(LOGS_DIR));
            let _ = std::fs::write(error_file(), format!("{e:#}"));
            1
        }
    }
}

fn perform(operation: &str, payload: Option<&str>) -> Result<()> {
    match operation {
        "install" => install(),
        "uninstall" => {
            let options = from_hex(payload.context("no options were passed")?)?;
            uninstall(&serde_json::from_str(&options)?)
        }
        "start" => scm::start(),
        "stop" => scm::stop(),
        "restart" => scm::stop().and_then(|_| scm::start()),
        "save-config" => save_config(payload.context("no settings were passed")?),
        other => bail!("unknown operation {other}"),
    }
}

fn save_config(hex: &str) -> Result<()> {
    let cfg: Config = serde_json::from_str(&from_hex(hex)?)?;
    cfg.validate()?;
    std::fs::create_dir_all(&cfg.upload_dir)
        .with_context(|| format!("Couldn't create {}", cfg.upload_dir))?;
    cfg.save(Path::new(INSTALL_DIR))?;
    if scm::status() == scm::Status::Running {
        scm::stop()?;
        scm::start()?;
    }
    Ok(())
}

fn install() -> Result<()> {
    let source = std::env::current_exe()?;
    let dir = Path::new(INSTALL_DIR);
    let dest = installed_exe();
    let moving = !source.to_string_lossy().eq_ignore_ascii_case(&dest.to_string_lossy());

    std::fs::create_dir_all(dir).with_context(|| format!("Couldn't create {INSTALL_DIR}"))?;
    scm::stop()?;
    protect(dir)?;

    if moving {
        win::kill_processes_at(&dest, 0);
        copy_with_retry(&source, &dest)?;
        // Lets IT ship a prepared config.json next to the exe.
        let config = source.with_file_name("config.json");
        if config.is_file() {
            copy_with_retry(&config, &dir.join("config.json"))?;
        }
    }

    win::kill_processes_at(&uninstaller(), 0);
    copy_with_retry(&source, &uninstaller())?;

    let cfg = Config::load_or_create(dir)?;
    std::fs::create_dir_all(&cfg.upload_dir)
        .with_context(|| format!("Couldn't create {}", cfg.upload_dir))?;

    scm::install(&dest)?;
    set_autostart(true)?;
    let link = win::public_desktop()?.join(SHORTCUT);
    win::create_shortcut(&link, &dest, "Open the TagPoint Control Panel")?;
    // Scheduled tasks registered by older versions.
    for task in ["TagPointTrayAutostart", "TagPointControlPanel"] {
        let _ = hidden_command("schtasks").args(["/delete", "/tn", task, "/f"]).output();
    }
    register_app(&dest, &uninstaller())?;
    scm::start()
}

/// The entry in Windows' own list of installed apps.
fn register_app(exe: &Path, uninstaller: &Path) -> Result<()> {
    let (key, _) = RegKey::predef(HKEY_LOCAL_MACHINE)
        .create_subkey(UNINSTALL_KEY)
        .context("Couldn't add TagPoint to the list of installed apps")?;
    let remove = uninstaller.display();
    let size: u64 =
        [exe, uninstaller].iter().flat_map(std::fs::metadata).map(|m| m.len() / 1024).sum();
    for (name, value) in [
        ("DisplayName", "TagPoint Service".to_string()),
        ("DisplayVersion", env!("CARGO_PKG_VERSION").to_string()),
        ("Publisher", "Store Support (WVM)".to_string()),
        ("DisplayIcon", format!("{},0", exe.display())),
        ("InstallLocation", INSTALL_DIR.to_string()),
        ("InstallDate", chrono::Local::now().format("%Y%m%d").to_string()),
        ("UninstallString", format!("\"{remove}\"")),
        ("QuietUninstallString", format!("\"{remove}\" --quiet")),
    ] {
        key.set_value(name, &value)?;
    }
    key.set_value("EstimatedSize", &(size as u32))?;
    key.set_value("NoModify", &1u32)?;
    key.set_value("NoRepair", &1u32)?;
    Ok(())
}

fn uninstall(options: &Uninstall) -> Result<()> {
    scm::uninstall()?;
    firewall::remove_rules();
    let _ = set_autostart(false);
    if let Ok(desktop) = win::public_desktop() {
        let _ = std::fs::remove_file(desktop.join(SHORTCUT));
    }
    for exe in [installed_exe(), uninstaller()] {
        win::kill_processes_at(&exe, options.caller);
    }
    remove_files(Path::new(INSTALL_DIR), options.keep_data)?;
    let _ = RegKey::predef(HKEY_LOCAL_MACHINE).delete_subkey_all(UNINSTALL_KEY);
    Ok(())
}

/// Never touches the folder that received files are saved to, unless someone
/// put that inside the program folder: then the files in it stay.
fn remove_files(dir: &Path, keep_data: bool) -> Result<()> {
    let uploads = Config::load(dir).map(|cfg| PathBuf::from(cfg.upload_dir)).unwrap_or_default();
    for name in [EXE_NAME, UNINSTALLER_NAME] {
        win::remove_exe(&dir.join(name))
            .with_context(|| format!("Couldn't remove {name} from {}", dir.display()))?;
    }
    if keep_data {
        return Ok(());
    }
    for name in [
        "config.json", "config.json.tmp", logs::ACTIVITY_FILE, logs::RECEIVED_FILE,
        "tagpoint_receiver.txt", "tray-crash.log",
    ] {
        let _ = std::fs::remove_file(dir.join(name));
    }
    let inside = |path: &Path| {
        let lower = |p: &Path| PathBuf::from(p.to_string_lossy().to_lowercase());
        lower(&uploads).starts_with(lower(path))
    };
    if !inside(&dir.join(LOGS_DIR)) {
        let _ = std::fs::remove_dir_all(dir.join(LOGS_DIR));
    }
    // Only if nothing else is in there. A window that is still closing can hold
    // on to the folder for a moment.
    for _ in 0..10 {
        match std::fs::remove_dir(dir) {
            Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
                std::thread::sleep(Duration::from_millis(200));
            }
            _ => break,
        }
    }
    Ok(())
}

/// Folders created directly under C:\ are writable by every user by default.
/// This one holds a program that runs as LocalSystem, so only administrators
/// may change it; everyone else can read (the Control Panel needs that).
fn protect(dir: &Path) -> Result<()> {
    let dir = dir.to_string_lossy();
    let children = format!(r"{dir}\*");
    let steps: [&[&str]; 3] = [
        &[&dir, "/setowner", "*S-1-5-32-544", "/T", "/C", "/Q"],
        &[
            &dir, "/inheritance:r", "/grant:r",
            "*S-1-5-18:(OI)(CI)F", "*S-1-5-32-544:(OI)(CI)F", "*S-1-5-32-545:(OI)(CI)RX", "/Q",
        ],
        &[&children, "/reset", "/T", "/C", "/Q"],
    ];
    for (i, args) in steps.iter().enumerate() {
        let output = hidden_command("icacls").args(*args).output()?;
        // Step 3 reports an error when the folder is still empty.
        if i == 1 && !output.status.success() {
            bail!("Couldn't protect {dir}: {}", String::from_utf8_lossy(&output.stderr).trim());
        }
    }
    Ok(())
}

/// The old exe can stay locked for a moment after its process ends.
fn copy_with_retry(from: &Path, to: &Path) -> Result<()> {
    let mut attempt = 1;
    loop {
        match std::fs::copy(from, to) {
            Ok(_) => return Ok(()),
            Err(_) if attempt < 8 => {
                attempt += 1;
                std::thread::sleep(Duration::from_millis(500));
            }
            Err(e) => return Err(e).with_context(|| format!("Couldn't copy to {}", to.display())),
        }
    }
}

fn set_autostart(on: bool) -> Result<()> {
    let (key, _) = RegKey::predef(HKEY_LOCAL_MACHINE)
        .create_subkey(RUN_KEY)
        .context("Couldn't change the Windows startup setting")?;
    if on {
        key.set_value(RUN_VALUE, &format!("\"{}\" --tray", installed_exe().display()))?;
    } else if let Err(e) = key.delete_value(RUN_VALUE) {
        if e.kind() != std::io::ErrorKind::NotFound {
            return Err(e.into());
        }
    }
    Ok(())
}

pub fn to_hex(text: &str) -> String {
    text.bytes().map(|b| format!("{b:02x}")).collect()
}

fn from_hex(hex: &str) -> Result<String> {
    let bytes = hex
        .as_bytes()
        .chunks(2)
        .map(|pair| Ok(u8::from_str_radix(std::str::from_utf8(pair)?, 16)?))
        .collect::<Result<Vec<u8>>>()?;
    Ok(String::from_utf8(bytes)?)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn fake_install(name: &str, upload_dir: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("tagpoint-rm-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join(LOGS_DIR)).unwrap();
        let upload_dir = upload_dir.replace("<dir>", &dir.to_string_lossy());
        Config { upload_dir, ..Config::default() }.save(&dir).unwrap();
        for file in [
            EXE_NAME, UNINSTALLER_NAME, logs::ACTIVITY_FILE, logs::RECEIVED_FILE,
            r"Logs\service_x.log",
        ] {
            std::fs::write(dir.join(file), "x").unwrap();
        }
        dir
    }

    #[test]
    fn full_uninstall_leaves_no_folder() {
        let dir = fake_install("full", r"C:\RSC\New");
        remove_files(&dir, false).unwrap();
        assert!(!dir.exists());
    }

    #[test]
    fn keeping_data_removes_only_the_program() {
        let dir = fake_install("keep", r"C:\RSC\New");
        remove_files(&dir, true).unwrap();
        assert!(!dir.join(EXE_NAME).exists() && !dir.join(UNINSTALLER_NAME).exists());
        for file in ["config.json", logs::RECEIVED_FILE, r"Logs\service_x.log"] {
            assert!(dir.join(file).exists(), "{file}");
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn received_files_inside_the_program_folder_survive() {
        // The C# version's default save folder.
        let dir = fake_install("saved", r"<dir>\Saved");
        std::fs::create_dir(dir.join("Saved")).unwrap();
        std::fs::write(dir.join(r"Saved\EAN001.csv"), "x").unwrap();
        remove_files(&dir, false).unwrap();
        assert!(dir.join(r"Saved\EAN001.csv").exists());
        assert!(!dir.join("config.json").exists());
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn payload_round_trips() {
        let text = r#"{"upload_dir":"C:\\Año \"x\" & y"}"#;
        assert_eq!(from_hex(&to_hex(text)).unwrap(), text);
        assert!(from_hex("zz").is_err());
    }
}
