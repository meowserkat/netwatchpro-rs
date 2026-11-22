# NetWatch Pro 3.0 (Rust)

A native Windows internet / LAN / GPS monitor — a Rust port of the Python v2.8.1 app.
One self-contained `NetWatchPro.exe` (no Python, no runtime, no DLLs to ship),
hand-written Win32 UI (custom-drawn dark main window, native Settings dialog, tray icon,
deskband strip), SChannel TLS for the public-IP lookup and SMTP.

Existing `config.json` files from v2.x load unchanged.

## Build (on Windows)

Prerequisites: Rust (MSVC toolchain, https://rustup.rs) and Visual Studio Build Tools
("Desktop development with C++"). NSIS is only needed for the installer.

```
build.bat            :: cargo build --release -> dist\NetWatchPro.exe
build_installer.bat  :: NSIS -> dist\NetWatchProSetup.exe
```

The first build needs internet access to fetch crates (`native-tls`, `lettre`,
`embed-resource`). Build without TLS/SMTP: `cargo build --release --no-default-features`
(public-IP lookup and e-mail submission are then disabled; UNC submission still works).

## Install / deploy

Same installer switches as v2.x — see `PDQ_DEPLOY_GUIDE.md`:

```
NetWatchProSetup.exe /S
NetWatchProSetup.exe /S /CONFIG=\\server\share\netwatchpro_config.json
```

## Layout

| Path | Purpose |
|---|---|
| `src/json.rs config.rs` | JSON parser/writer, config load/sanitize/atomic save |
| `src/engine.rs ping.rs` | parallel ping engine, ICMP via `IcmpSendEcho` |
| `src/gps.rs` | Cradlepoint NMEA-over-UDP listener (shared-port bind) |
| `src/logging.rs submit.rs zip.rs` | rotating logs, syslog, Submit Logs (zip/UNC/SMTP) |
| `src/win32.rs`, `src/ui/` | Win32 FFI and the whole UI (Windows only) |
| `assets/` | icon, manifest (Common Controls v6, per-monitor DPI), resource script |

The core (everything except `win32.rs`/`ui/`) is platform-neutral and unit-tested:
`cargo test` runs on any OS. On non-Windows, `NetWatchPro --headless [secs]` runs the
monitoring loop without a UI.
