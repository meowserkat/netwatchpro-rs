# NetWatch Pro

A native Windows internet, LAN and GPS connection monitor, written in Rust.
It ships as one self-contained `NetWatchPro.exe` with no Python, runtime or DLLs to
install, lives in the system tray, and deploys silently through PDQ Deploy, SCCM or any
other tool that can run an NSIS installer.

This is version 3.0.0, a rewrite of the Python 2.x application. Existing `config.json`
files from 2.x load unchanged. See [CHANGELOG.md](CHANGELOG.md) for the full history.

> **Status:** the 3.0.0 Windows build is new. Build it and smoke-test it on one machine
> before rolling it out widely.

## Features

| Feature | Details |
|---|---|
| WAN status | Online if any public target answers a ping; uptime since last disconnect, disconnect count, timestamped outage log |
| Public IP | Looked up from `api.ipify.org` over HTTPS, refreshed on a timer, validated before display |
| Latency | Per-target ICMP latency, colour-coded green / amber / red |
| Ping targets | Separate **Public** and **Internal** groups; per-target sounds on internal hosts; default gateway auto-detected |
| GPS monitor | Listens for Cradlepoint NMEA over UDP (default port 17335). **GPS Online** only while a valid fix arrives; position, speed, heading, fix type and UTC time shown on the GPS tab |
| Tray icon | Dynamic "Monitor Eye" icon: green online, red offline |
| Auto-popup | Window surfaces when the WAN drops |
| Sound alerts | wav, mp3, aac or built-in presets, per target and for WAN up/down, each with mute |
| Deskband | Compact always-on-top strip (row or column) |
| Logging | Daily rotating log files (30 days plus size cap), optional UDP syslog, live in-app log |
| Submit Logs | Bundles system info and the last 48 hours of logs, then copies to a UNC share and/or e-mails via SMTP with TLS |
| Config import / export | Export omits the SMTP password; import confirms changes to log destinations |
| Startup | Autostart on login (HKCU Run) or install as a Windows service via NSSM |
| Single instance | A second launch does nothing; DPI-aware, per-monitor |

## Requirements

**To run:** Windows 10 or newer, 64-bit. Nothing else.
Windows service mode additionally needs [NSSM](https://nssm.cc) on `PATH`.

**To build:**

| Tool | Notes |
|---|---|
| Rust (stable, MSVC toolchain) | https://rustup.rs. Choose the `x86_64-pc-windows-msvc` toolchain |
| Visual Studio Build Tools | Workload "Desktop development with C++" (provides the linker and `rc.exe`) |
| Internet access | The first `cargo build` downloads crates (`native-tls`, `lettre`, `embed-resource`) |
| NSIS 3.x | Only for the installer: https://nsis.sourceforge.io |
| Python 3 | Optional; only `get_version.py` uses it, and `build_installer.bat` does not need it |

## Build

From the project folder:

```
build.bat
```

This runs `cargo build --release` and copies the result to `dist\NetWatchPro.exe`.
Or run `cargo build --release` yourself; the EXE is `target\release\NetWatchPro.exe`.

Build without TLS (no public-IP lookup, no e-mail submission; UNC submission still works):

```
cargo build --release --no-default-features
```

## Build the installer

After `build.bat` has produced `dist\NetWatchPro.exe`:

```
build_installer.bat
```

The script reads the version from `Cargo.toml`, finds `makensis.exe`, embeds
`assets\netwatchpro.ico`, and writes **`dist\NetWatchProSetup.exe`**. To bump the version,
edit `version` in `Cargo.toml` (and `assets\app.manifest` if you want it to match), then
rebuild both steps.

## Run

- Double-click `NetWatchPro.exe` (or use the Start Menu / Desktop shortcut the installer makes).
- Closing the window minimises to the tray; right-click the tray icon for the menu, including Exit.
- Settings: the gear/`...` menu in the header or the tray menu. Tabs: General, Public,
  Internal, GPS, Logging, Startup.

## Install

**Interactively:** run `NetWatchProSetup.exe`. It detects an existing install and offers to
upgrade or repair, lets you choose the folder (default `C:\Program Files\NetWatchPro`),
creates Desktop and Start Menu shortcuts, and registers an uninstaller in Apps & Features.

**Silently (PDQ Deploy / SCCM / command line):**

| Goal | Command |
|---|---|
| Silent install | `NetWatchProSetup.exe /S` |
| Custom folder (`/D=` must be last, no quotes) | `NetWatchProSetup.exe /S /D=C:\Tools\NetWatchPro` |
| Install with a predefined config | `NetWatchProSetup.exe /S /CONFIG=\\server\share\netwatchpro_config.json` |
| Silent uninstall | `"%ProgramFiles%\NetWatchPro\Uninstall.exe" /S` |

`deploy_config.json` is a template for `/CONFIG=`. Silent uninstall keeps `config\` and
`logs\` so upgrades preserve settings; the interactive uninstaller asks. Details are in
[PDQ_DEPLOY_GUIDE.md](PDQ_DEPLOY_GUIDE.md).

## Files and locations

`config\config.json` and `logs\` sit in the install folder (the installer grants Users
*Modify* on them). If that folder is not writable the app falls back to
`%APPDATA%\NetWatchPro`. The install path is read from `HKLM\Software\NetWatchPro`.

Log lines look like:

```
2026-11-22 14:17:41 [ERROR]   OFFLINE - disconnect #1 at 14:17:41
2026-11-22 14:19:03 [WARNING] ONLINE restored after 1m 22s | IP may have changed
```

## GPS (Cradlepoint)

Point the router's NMEA-over-UDP output at the PC on port 17335 (configurable in
Settings -> GPS). GPS goes Offline when no valid fix arrives within the timeout (default
10 s); each transition is logged and can play a sound. Set **Only accept from IP** to the
router's address so other LAN devices cannot spoof position data (blank accepts anyone;
an invalid entry blocks everything). To share the feed with other software such as a CAD
program, have the router send to the subnet broadcast address: the app binds with
`SO_REUSEADDR` and `SO_BROADCAST` so both programs can use the port.

## Windows service (optional)

Install [NSSM](https://nssm.cc) on `PATH`, then Settings -> Startup -> **Install as Windows
Service** (administrator required). The service is `NetWatchProSvc`; use the matching
button to remove it.

## Security and privacy

- `config.json` stores the SMTP password in plaintext if you use e-mail submission. Use a
  dedicated send-only mailbox.
- SMTP verifies the server certificate and refuses credentials over an unencrypted
  connection. For a self-signed internal relay set `"smtp_verify_tls": false` in `log_submit`.
- Everything stays local. The only outbound lookup is the public IP from ipify.org; there
  is no telemetry.

## Troubleshooting

- **Pings always time out:** some networks block ICMP; pick a primary host that allows it.
- **Tray icon missing after an Explorer restart:** it is re-added automatically.
- **"Access denied" installing the service:** run the app as administrator.
- **Build error about `link.exe` or `rc.exe`:** install the C++ Build Tools workload.
- **No sound:** requires an audio device; mp3/aac use Windows Media playback.

## Project layout

| Path | Purpose |
|---|---|
| `src/json.rs`, `config.rs` | JSON parser/writer, config load, sanitise, atomic save |
| `src/engine.rs`, `ping.rs` | Parallel ping engine, ICMP via `IcmpSendEcho` |
| `src/gps.rs` | NMEA-over-UDP listener |
| `src/logging.rs`, `submit.rs`, `zip.rs` | Logs, syslog, Submit Logs |
| `src/win32.rs`, `src/ui/` | Win32 bindings and the UI (Windows only) |
| `assets/` | Icon, manifest (Common Controls v6, per-monitor DPI), resource script |
| `build.rs`, `build.bat`, `build_installer.bat`, `NetWatchProInstaller.nsi` | Build and packaging |

The core is platform-neutral: `cargo test` runs the unit tests on any OS.
