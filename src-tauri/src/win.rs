//! Small wrappers around the Win32 calls the rest of the app needs.

use std::ffi::{OsStr, OsString};
use std::os::windows::ffi::{OsStrExt, OsStringExt};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, Result};
use windows::core::{w, Interface, HRESULT, PCWSTR, PWSTR};
use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, ERROR_CANCELLED, ERROR_FILE_EXISTS, HANDLE, HWND,
};
use windows::Win32::Security::{
    GetTokenInformation, TokenElevation, TokenElevationType, TokenElevationTypeFull, TOKEN_ELEVATION,
    TOKEN_ELEVATION_TYPE, TOKEN_INFORMATION_CLASS, TOKEN_QUERY,
};
use windows::Win32::Storage::FileSystem::{GetDriveTypeW, MoveFileExW, MOVEFILE_DELAY_UNTIL_REBOOT, MOVEFILE_WRITE_THROUGH};
use windows::Win32::System::Com::{
    CoCreateInstance, CoInitializeEx, CoTaskMemFree, IPersistFile, CLSCTX_INPROC_SERVER,
    COINIT_APARTMENTTHREADED,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::RemoteDesktop::ProcessIdToSessionId;
use windows::Win32::System::Threading::{
    GetCurrentProcess, GetExitCodeProcess, OpenProcess, OpenProcessToken,
    QueryFullProcessImageNameW, TerminateProcess, WaitForSingleObject, CREATE_NO_WINDOW, INFINITE,
    PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE, PROCESS_TERMINATE,
};
use windows::Win32::UI::Shell::{
    FOLDERID_PublicDesktop, IShellLinkW, SHGetKnownFolderPath, ShellExecuteExW, ShellLink,
    KF_FLAG_DEFAULT, SEE_MASK_NOASYNC, SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW,
};
use windows::Win32::UI::WindowsAndMessaging::{SW_HIDE, SW_SHOWNORMAL};
use winreg::enums::{HKEY_CURRENT_USER, KEY_ALL_ACCESS, KEY_READ, KEY_SET_VALUE};
use winreg::RegKey;

const DRIVE_REMOTE: u32 = 4;

fn wide(text: impl AsRef<OsStr>) -> Vec<u16> {
    text.as_ref().encode_wide().chain([0]).collect()
}

/// A console program without a console window popping up.
pub fn hidden_command(program: &str) -> Command {
    let mut command = Command::new(program);
    command.creation_flags(CREATE_NO_WINDOW.0);
    command
}

/// Atomic rename. Ok(false) if something with that name already exists.
pub fn rename_no_replace(from: &Path, to: &Path) -> std::io::Result<bool> {
    let (from, to) = (wide(from), wide(to));
    let result = unsafe {
        MoveFileExW(PCWSTR(from.as_ptr()), PCWSTR(to.as_ptr()), MOVEFILE_WRITE_THROUGH)
    };
    match result {
        Ok(()) => Ok(true),
        Err(e)
            if e.code() == HRESULT::from(ERROR_ALREADY_EXISTS)
                || e.code() == HRESULT::from(ERROR_FILE_EXISTS) =>
        {
            Ok(false)
        }
        Err(e) => Err(std::io::Error::other(e)),
    }
}

/// Keeps this app's tray icon next to the clock instead of in the overflow
/// menu, also after someone hides it. Windows 11 stores that per user and per
/// exe, and the taskbar follows changes at once. Windows 10 has no such value.
pub fn pin_tray_icon() {
    let Ok(exe) = std::env::current_exe() else { return };
    let Ok(icons) =
        RegKey::predef(HKEY_CURRENT_USER).open_subkey(r"Control Panel\NotifyIconSettings")
    else {
        return;
    };
    for id in icons.enum_keys().flatten() {
        let Ok(icon) = icons.open_subkey_with_flags(&id, KEY_READ | KEY_SET_VALUE) else { continue };
        let ours = icon
            .get_value::<String, _>("ExecutablePath")
            .is_ok_and(|path| path.eq_ignore_ascii_case(&exe.to_string_lossy()));
        if ours && icon.get_value::<u32, _>("IsPromoted").ok() != Some(1) {
            let _ = icon.set_value("IsPromoted", &1u32);
        }
    }
}

/// Forgets this exe's entry in the taskbar settings of the current user.
pub fn forget_tray_icon(exe: &Path) {
    let root = RegKey::predef(HKEY_CURRENT_USER);
    let Ok(icons) = root.open_subkey_with_flags(r"Control Panel\NotifyIconSettings", KEY_ALL_ACCESS)
    else {
        return;
    };
    let ids: Vec<String> = icons.enum_keys().flatten().collect();
    for id in ids {
        let ours = icons
            .open_subkey(&id)
            .and_then(|icon| icon.get_value::<String, _>("ExecutablePath"))
            .is_ok_and(|path| path.eq_ignore_ascii_case(&exe.to_string_lossy()));
        if ours {
            let _ = icons.delete_subkey_all(&id);
        }
    }
}

/// Removes an exe that may be running right now, this one included. Windows
/// can't delete a running exe, but it can move it: out of the way into its own
/// temp folder, to be deleted at the next restart.
pub fn remove_exe(exe: &Path) -> std::io::Result<()> {
    match std::fs::remove_file(exe) {
        Ok(()) => return Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(()),
        Err(_) => {}
    }
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |t| t.as_millis());
    // A fresh name each time: a later reinstall must not be hit by the delayed delete.
    let stem = exe.file_stem().unwrap_or_default().to_string_lossy();
    let name = format!("TagPoint-removed-{stem}-{stamp}.exe");
    let mut aside = system_root().join("Temp").join(&name);
    if std::fs::rename(exe, &aside).is_err() {
        // Windows on another drive than the program: stay on the same one.
        let parent = exe.parent().and_then(Path::parent).unwrap_or(Path::new("C:\\"));
        aside = parent.join(&name);
        std::fs::rename(exe, &aside)?;
    }
    let aside = wide(aside);
    unsafe {
        let _ = MoveFileExW(PCWSTR(aside.as_ptr()), PCWSTR::null(), MOVEFILE_DELAY_UNTIL_REBOOT);
    }
    Ok(())
}

pub fn system_root() -> PathBuf {
    std::env::var_os("SystemRoot").map_or_else(|| PathBuf::from(r"C:\Windows"), PathBuf::from)
}

/// Mapped drive letters exist only for the signed-in user, not for a service.
pub fn is_mapped_drive(path: &Path) -> bool {
    let text = path.to_string_lossy();
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(letter), Some(':')) => {
            let root = wide(format!("{letter}:\\"));
            unsafe { GetDriveTypeW(PCWSTR(root.as_ptr())) == DRIVE_REMOTE }
        }
        _ => false,
    }
}

/// Services live in session 0, people never do.
pub fn in_service_session() -> bool {
    let mut session = u32::MAX;
    unsafe { ProcessIdToSessionId(std::process::id(), &mut session).is_ok() && session == 0 }
}

/// T must be the type Windows documents for `class`.
unsafe fn token_info<T: Default>(class: TOKEN_INFORMATION_CLASS) -> Option<T> {
    unsafe {
        let mut token = HANDLE::default();
        OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token).ok()?;
        let mut info = T::default();
        let mut len = 0;
        let ok = GetTokenInformation(
            token,
            class,
            Some(&mut info as *mut _ as *mut _),
            size_of::<T>() as u32,
            &mut len,
        );
        let _ = CloseHandle(token);
        ok.ok().map(|_| info)
    }
}

/// Running with administrator rights right now.
pub fn is_elevated() -> bool {
    unsafe { token_info::<TOKEN_ELEVATION>(TokenElevation) }
        .is_some_and(|info| info.TokenIsElevated != 0)
}

/// Elevated through a UAC prompt, as opposed to a PC where UAC is off and
/// everything an administrator starts is elevated.
pub fn elevated_by_uac() -> bool {
    let kind = unsafe { token_info::<TOKEN_ELEVATION_TYPE>(TokenElevationType) };
    kind == Some(TokenElevationTypeFull)
}

pub enum Elevated {
    Exited(u32),
    /// The person said no at the Windows permission prompt.
    Declined,
}

/// Runs this exe again with admin rights. With `wait`, hidden and until it
/// ends; without, as a normal window. `args` must not need quoting
/// (operation names and hex only).
pub fn run_self_elevated(owner: isize, args: &str, wait: bool) -> Result<Elevated> {
    let exe = wide(std::env::current_exe()?);
    let args = wide(args);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS | SEE_MASK_NOASYNC,
        hwnd: HWND(owner as *mut _),
        lpVerb: w!("runas"),
        lpFile: PCWSTR(exe.as_ptr()),
        lpParameters: PCWSTR(args.as_ptr()),
        nShow: if wait { SW_HIDE.0 } else { SW_SHOWNORMAL.0 },
        ..Default::default()
    };
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        if let Err(e) = ShellExecuteExW(&mut info) {
            if e.code() == HRESULT::from(ERROR_CANCELLED) {
                return Ok(Elevated::Declined);
            }
            return Err(e).context("Windows couldn't ask for administrator permission");
        }
        if !wait {
            let _ = CloseHandle(info.hProcess);
            return Ok(Elevated::Exited(0));
        }
        let mut code = 1;
        WaitForSingleObject(info.hProcess, INFINITE);
        let result = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
        result?;
        Ok(Elevated::Exited(code))
    }
}

/// Ends every other process running from exactly this exe path, except `keep`.
pub fn kill_processes_at(exe: &Path, keep: u32) {
    let target = exe.to_string_lossy().to_lowercase();
    unsafe {
        let Ok(snapshot) = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) else { return };
        let mut entry = PROCESSENTRY32W {
            dwSize: size_of::<PROCESSENTRY32W>() as u32,
            ..Default::default()
        };
        let mut more = Process32FirstW(snapshot, &mut entry).is_ok();
        while more {
            let pid = entry.th32ProcessID;
            if pid != std::process::id() && pid != keep {
                let access =
                    PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_TERMINATE | PROCESS_SYNCHRONIZE;
                if let Ok(process) = OpenProcess(access, false, pid) {
                    let mut buf = [0u16; 1024];
                    let mut len = buf.len() as u32;
                    let named = QueryFullProcessImageNameW(
                        process,
                        PROCESS_NAME_WIN32,
                        PWSTR(buf.as_mut_ptr()),
                        &mut len,
                    );
                    let path = OsString::from_wide(&buf[..len as usize]);
                    if named.is_ok() && path.to_string_lossy().to_lowercase() == target {
                        let _ = TerminateProcess(process, 0);
                        WaitForSingleObject(process, 5000);
                    }
                    let _ = CloseHandle(process);
                }
            }
            more = Process32NextW(snapshot, &mut entry).is_ok();
        }
        let _ = CloseHandle(snapshot);
    }
}

pub fn public_desktop() -> Result<PathBuf> {
    unsafe {
        let raw = SHGetKnownFolderPath(&FOLDERID_PublicDesktop, KF_FLAG_DEFAULT, None)?;
        let path = PathBuf::from(OsString::from_wide(raw.as_wide()));
        CoTaskMemFree(Some(raw.0 as *const _));
        Ok(path)
    }
}

pub fn create_shortcut(link: &Path, target: &Path, description: &str) -> Result<()> {
    let target_dir = wide(target.parent().unwrap_or(target));
    let (link, target, description) = (wide(link), wide(target), wide(description));
    unsafe {
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
        shell.SetPath(PCWSTR(target.as_ptr()))?;
        shell.SetWorkingDirectory(PCWSTR(target_dir.as_ptr()))?;
        shell.SetIconLocation(PCWSTR(target.as_ptr()), 0)?;
        shell.SetDescription(PCWSTR(description.as_ptr()))?;
        shell.cast::<IPersistFile>()?.Save(PCWSTR(link.as_ptr()), true)?;
    }
    Ok(())
}
