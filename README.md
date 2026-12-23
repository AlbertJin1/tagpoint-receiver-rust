# TagPoint Service (Rust)

One exe, `TagPointTray.exe`, that receives files from the TagPoint app over the
local network. It is the Windows service, the tray icon and the Control Panel.
It replaces the C# version and keeps its service name, ports, HTTP/UDP protocol
and `config.json`, so the app needs no changes.

- **Receiver:** Rust, `tokio` + `axum`, hosted by the `windows-service` crate
- **Control Panel:** Tauri 2 with Svelte 5 and TypeScript

## Install

Double-click `TagPointTray.exe` and choose **Install**. Windows asks for an
administrator's permission once. It then:

1. copies itself to `C:\TagPointService` (writable by administrators only)
2. registers and starts `TagPointService`: starts with Windows, restarts after a crash
3. opens the two firewall ports
4. shows the tray icon at sign-in and adds a **TagPoint Control Panel** desktop shortcut

Over an existing C# install it takes over the same service and keeps its settings.

For scripted rollouts, put `install_service.bat` next to the exe, with a
prepared `config.json` if you want one, and run it.

## Uninstall

Windows **Settings > Apps > Installed apps > TagPoint Service > Uninstall**, or
**Settings > Uninstall** in the Control Panel, or `C:\TagPointService\Uninstall.exe`.
All three open the same uninstaller. Windows asks for an administrator.
It removes the service, firewall rules, sign-in entry, desktop shortcut, tray
icon and `C:\TagPointService`. Received files always stay, and settings, logs and
history can be kept for a later reinstall.

Scripted: `uninstall_service.bat`, or `Uninstall.exe --quiet`,
with `--keep-data` to keep settings, logs and history.

Windows can't delete a program while it runs, so the exe is moved to
`C:\Windows\Temp` and disappears from there at the next restart.

The Control Panel needs the Microsoft Edge WebView2 Runtime, which Windows 11
and updated Windows 10 already have. The service itself doesn't need it.

## Settings

`C:\TagPointService\config.json`, normally edited in the Control Panel:

| Key | Default | |
|---|---|---|
| `pc_name` | Windows PC name | Name shown in the app |
| `upload_dir` | `C:\RSC\New` | Where files are saved; created if missing |
| `http_port` | `5050` | Uploads |
| `udp_port` | `41235` | Discovery |
| `discover_message` | `TAGPOINT_DISCOVER` | |

## Who can do what

| | Normal user | Administrator |
|---|---|---|
| See status, received files, activity and settings | Yes | Yes |
| Start, stop, restart; change settings | No | Yes |
| Exit the tray icon (stops the service) | Windows asks for an administrator (UAC) | Yes |
| Install, uninstall | Windows asks for an administrator (UAC) | Yes |

Opened normally, the Control Panel is view-only, also for people whose account
is an administrator. To get full control, right-click the tray icon and choose
**Open Control Panel as administrator**, use the button in the panel, or
right-click the desktop shortcut and choose **Run as administrator**.

## Tray icon

The icon appears for everyone who signs in. **Exit and stop service** needs an
administrator (UAC); it stops the service and closes the icon until the next
sign-in. The service starts again with Windows, or from the Control Panel. On
Windows 11 it stays next to the clock: if someone hides it in the taskbar
settings, it is back within two seconds. Windows 10 doesn't let apps do that;
there, drag the icon out of the `^` menu once per user. Ending the process in
Task Manager hides it until the next sign-in. Receiving files is not affected.

## Protocol

| Request | Answer |
|---|---|
| UDP `TAGPOINT_DISCOVER` | `{"type":"TAGPOINT_RECEIVER","name","ip","ips","http_port"}` |
| `GET /ping` | `{"status":"ok","name"}` |
| `GET /check_filename?filename=` | `{"exists":true}` |
| `POST /upload` (multipart `file`, optional `device_name`) | `{"status":"ok","saved_as"}` |

Files are never overwritten (`name_1.csv`, `name_2.csv`, ...) and only appear
under their real name once complete. The limit is 100 MB per upload.

```powershell
curl.exe -F "file=@test.csv" -F "device_name=test" http://<pc-ip>:5050/upload
```

## Files in `C:\TagPointService`

| | |
|---|---|
| `tagpoint_service.log` | Plain-English activity, shown in the Control Panel |
| `received.jsonl` | History behind the Received files list |
| `Logs\service_<date>.log` | Technical detail, kept 60 days |

## Develop

Needs Node.js 20+ and Rust (MSVC toolchain).

```powershell
.\build.bat                      # publish\TagPointTray.exe
npm run check                    # frontend types
cargo test --manifest-path src-tauri\Cargo.toml
node tests\e2e.mjs               # real exe, temporary folder, own ports
```

`TagPointTray.exe --console --data-dir <folder>` runs just the receiver from any
folder; `TagPointTray.exe --data-dir <folder>` opens the panel on that folder.
