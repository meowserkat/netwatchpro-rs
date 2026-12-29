# NetWatch Pro – Changelog

All notable changes to this project are documented here.
Format: `[Version] – Summary` followed by categorised bullet points.
Versions 1.0.0 – 2.8.1 below are the original Python releases; 3.0.0 is the Rust rewrite.

---

## [3.2.0] – Audit fixes

### Security
- Setup removes a `config\` or `logs\` folder that was turned into a link, so it can't grant users
  rights on the folder it points to.
- `deploy_config.json` no longer names a real mail domain or share.

### Removed
- The optional Windows service. It ran where nobody could see or hear it. Upgrading deletes it;
  use **Launch on Windows login** instead.

### Fixed
- Setup exits with code 3 when the `/CONFIG=` file can't be applied, instead of reporting success.
- Save & Apply asks before dropping target changes that were not added with Add or Update.
- "Custom audio file" with no file beeps instead of staying silent.
- A slow or dead DNS server no longer delays the results for other hosts.

---

## [3.1.1] – Test data only

### Changed
- The GPS tests and the installer test use a made-up position. The program itself is unchanged.

---

## [3.1.0] – Bug, security and performance review

### Security
- **A single malformed UDP packet could stop GPS monitoring.** Any device on the network could
  send it; the GPS thread crashed and the status stayed frozen until a restart. GPS text is now
  handled as plain ASCII, coordinates are range-checked, and the listener survives any error.
- **Log entries can't be forged** through text received from the network: one entry is one line.
  Two routers on one subnet no longer write a log line per packet.
- **Import** now also asks before changing the SMTP port, TLS or certificate checking, the syslog
  server, or sounds on a network path, and says when the saved SMTP password will be used with a
  new server.
- **Installer:** Windows tools are run by full path, so a planted `icacls.exe` next to the setup
  file can't run as administrator. A custom `/D=` folder outside Program Files is locked down so
  users can't replace the program. Permission changes no longer follow links placed in `config\`
  or `logs\`. "Launch now" starts the app with normal instead of administrator rights.
- Installing the Windows service from a folder outside Program Files asks for confirmation.
- Log clean-up only deletes NetWatch Pro's own files.

### Fixed
- **Settings could be lost:** if `config.json` was locked by another program at startup, it was
  overwritten with defaults. It is now retried and never overwritten unread. UTF-16 files (as
  written by PowerShell 5) load.
- **A clock correction in Windows** could cause a false GPS OFFLINE, hide a real one, or distort
  uptimes and outage lengths. Timing no longer depends on the PC's clock.
- **mp3/aac alerts** could be cut off as soon as they started, because Windows ties playback to a
  thread that had already ended.
- **Silent upgrade reported success when the EXE could not be replaced.** It now retries, then
  exits with code 2. The Windows service is stopped during an upgrade and started again.
- **Shortcuts** are created for all users. Under PDQ Deploy they went to the Local System account.
- User permissions are set correctly on non-English Windows.
- Save & Apply no longer freezes the window while pings are in flight, and no longer interrupts
  GPS unless a GPS setting changed.
- Syslog by server name never started if DNS wasn't ready at logon. It now keeps trying and
  sends the messages logged meanwhile.
- Reset Session during an outage made that outage show as lasting decades.
- The tray icon could be missing after logon. It is now retried.
- The deskband strip could cut off its buttons once the status text grew.
- The Public and Internal tabs scroll; targets beyond about 11 were not visible.
- Sub-millisecond latency shows as "<1 ms" instead of "0 ms".
- The live log file is no longer deleted after 30 days without entries.
- With several default routes, the gateway with the lowest metric is used.
- The service no longer hangs on an invisible message box when the app is already running.
- `build_installer.bat` returns a proper exit code, and `build.bat` no longer continues with an
  old EXE when the new one can't be copied.

### Changed (performance)
- Startup no longer runs `route.exe` when internal targets are already configured, and
  `config.json` is only written when something changed.
- Checks keep to the configured interval even when hosts time out, and up to 32 hosts are pinged
  at once (was batches of 16, each waiting for its slowest host).
- The monitor sleeps between checks instead of waking 10 times a second. The window only prepares
  the visible tab, and the deskband repaints only after a check.
- When many hosts go down at once, at most three beeps are queued.

---

## [3.0.1] – One-click installer downloads

### Added
- Every new version is built on GitHub and published as a release with `NetWatchProSetup.exe`
  attached. One download link always serves the newest version.
- Before a release is published, its installer is installed, run, upgraded and uninstalled on a
  clean Windows machine, including the `/S`, `/D=` and `/CONFIG=` switches.
- `Cargo.lock`, so every build uses the same dependency versions.

### Changed
- README starts with the download link and short install steps. Build and release instructions
  moved to `BUILDING.md`.
- The C runtime is linked into the EXE, so it also runs on PCs without the Visual C++
  Redistributable. No other changes to the program.

---

## [3.0.0] – Rust rewrite

Full port of v2.8.1 to Rust with feature parity, including all v2.8.1 security fixes
(SMTP TLS verification, header-injection stripping, GPS source allow-list, password-free
export, validated public IP, absolute System32 tool paths, Modify-only ACLs).

### Changed
- Single native EXE: no Python, PyInstaller, tkinter, pystray, Pillow or requests.
  UI is hand-written Win32/GDI (custom-drawn dark main window, native Settings dialog,
  tray icon, deskband strip). TLS (public-IP lookup, SMTP) uses Windows SChannel.
- Config format, file locations, registry keys and installer switches are unchanged;
  existing `config.json` files load as-is.
- **Sound picker:** a custom `wav` path is kept only when the preset is
  "Custom audio file". v2.8.1 could keep a stale path and play it under another preset.
- ICMP latency has 1 ms resolution (`IcmpSendEcho`); sub-millisecond replies show 0.5 ms.
- Submit Logs zip uses stored (uncompressed) entries.
- Settings dialog uses native light-theme controls; the main window stays dark.
- Panics are written to the log before the process exits.
- Build is `cargo build --release` (`build.bat`); `get_version.py` reads Cargo.toml.
  `install.bat`, `requirements.txt` and the PyInstaller spec no longer apply.

### Added
- Unit tests for the platform-neutral core (JSON, config, GPS, engine, zip, submit).
- `--headless [secs]` monitoring loop on non-Windows builds (development aid).
- Optional `tls` cargo feature (default on); `--no-default-features` builds without
  public-IP lookup and e-mail submission.

---

## [2.8.1] – Security, reliability and performance review

### Security
- **SMTP now verifies the server certificate and hostname.** `starttls()` was called
  without a TLS context, which in Python does *not* validate certificates, so the login
  could be intercepted by anyone able to sit between the PC and the mail server.
  Implicit SSL (port 465) is supported. Credentials are refused over an unencrypted
  connection. For an internal relay with a self-signed certificate, set
  `"smtp_verify_tls": false` in `log_submit` (a warning is logged each time).
- **SMTP header injection closed:** CR/LF is stripped from From/To/Subject values and
  `smtp_to` may now hold several addresses separated by `,` or `;`.
- **GPS source allow-list** (Settings -> GPS -> "Only accept from IP", `gps_source_ip`):
  anyone on the LAN could previously send UDP to port 17335 and make GPS read "Online".
  Blank keeps the old accept-anything behaviour; an entry with no valid address blocks all
  traffic rather than silently allowing everyone. Datagrams are also bounded (16 sentences,
  200 chars each).
- **Config export no longer writes the SMTP password**; import keeps the existing password
  and asks for confirmation if the file changes the log-submission destinations.
- **Installer:** `config\` and `logs\` now grant Users *Modify* instead of *Full Control*
  (Full Control also allowed changing the folder ACL / taking ownership).
- **Public-IP response is validated** as a real IP address before it is displayed or logged.
- Windows tools (`route`, `ipconfig`, `sc`, `powershell`) are launched by absolute System32
  path; Submit Logs no longer writes the system-info report to disk as a loose file.
- Config values are range-checked on load/import/save (e.g. `check_interval_sec: 0` used to
  create a busy loop). Corrupt `config.json` is kept as `config.json.bad-<timestamp>` instead
  of being silently overwritten with defaults at startup, and saves are now atomic.

### Fixed
- **Monitor-thread leak:** every *Save & Apply* in Settings started another ping thread
  without stopping the old one (3 saves -> 4 threads, quadruple ping traffic and duplicate
  log lines). Each run now owns its stop signal and the old thread is joined.
- **GPS could never go Offline while the router had no fix.** The `$PCPTI` heartbeat added in
  2.8.0 reset the offline timer, so a router broadcasting without a position stayed "Online"
  with stale data. GPS is now Online only while a *valid position fix* is arriving.
- **GPS stayed at "GPS ..." forever** if no data ever arrived (or the UDP port was owned by
  another program). It now reports Offline after the timeout and keeps retrying the port.
- GPS stale speed/heading are cleared when GPS goes Offline (last position is kept);
  an empty GGA no longer wipes the last known position.
- GPS listener restart race (stop/start in the same second could leave two listeners).
- **Log rotation:** the filename contained the start-up date, so on a PC left running past
  midnight new entries kept going into yesterday's file, and rotated files had a name
  (`*.log.2026-..`) that the size purge and Submit Logs never saw. Logs are now
  `netwatchpro.log` rotating to `netwatchpro_YYYY-MM-DD.log`; the documented 30-day
  retention is actually enforced (hourly as well as at startup). Old file handles are
  closed when settings are re-applied (they leaked before).
- **Submit Logs on Windows 11 24H2+:** `wmic.exe` is no longer installed there, so system
  info came back "(unavailable)". It now uses one PowerShell query (with native fallbacks
  for OS/RAM/disks). Bundles older than 7 days are cleaned out of `logs\`.
- **Custom MP3/AAC sounds:** 2.7.3 relied on `pygame`/`playsound`, but `build.bat` never
  bundled them, so the built EXE could not play MP3/AAC. Playback now uses Windows' built-in
  MCI (no extra packages); if a custom file cannot be played a system beep is used instead
  of silence.
- Service install from source now launches `pythonw.exe <script>`, checks the result of each
  NSSM command and no longer flashes console windows.
- If one poll raised an exception the monitor thread died silently; it now logs and carries on.

### Changed (performance)
- Ping targets are probed **in parallel**: a cycle with several dead hosts used to take
  N x timeout, delaying outage detection.
- Sounds play on their own thread; a beep pattern no longer blocks pinging or GPS reception.
- The WAN-restored public-IP lookup runs off the monitor thread.
- UI: tray icon only rebuilt when state/latency changes; log text boxes only rewritten when
  their content changed; the live-log widget is capped at 1000 lines (it grew without limit).
- `pygame` and `playsound` removed from `requirements.txt`.

### Documentation corrections
- 2.7.2 described `smtp_password_hash` and a `--hash-password` flag. **They were never
  implemented** (and a hash could not log in to an SMTP server anyway). The SMTP password
  is stored in plaintext in `config.json`; use a dedicated low-privilege mail account.
- 2.7.3's pygame/playsound note is superseded by the MCI change above.

---

## [2.8.0] – GPS monitoring (Cradlepoint NMEA over UDP)

### Added
- **GPS monitoring engine (`GpsMonitor`):** listens on a configurable UDP port
  (default 17335) for NMEA sentences broadcast by the Cradlepoint router.
  Runs in a dedicated daemon thread — no UI impact.
- **NMEA sentence parsing:** GGA (position, fix quality, altitude, satellites),
  RMC (speed, heading, active/void status), GSA (2D/3D fix type). Checksum
  verification on every sentence.
- **GPS Online / GPS Offline status pill:** appears in the main window pill row
  (right-aligned, alongside internal host pills). Green = signal acquired,
  Red = signal lost, Amber = waiting.
- **📡 GPS detail tab** in the main window Details section:
  - Latitude and Longitude (degrees + decimal minutes + hemisphere)
  - Speed (mph, converted from knots)
  - Heading (degrees true)
  - Altitude (metres)
  - Satellite count
  - Fix quality (No fix / GPS / DGPS / PPS / RTK / Float RTK / Estimated)
  - Fix type (None / 2D / 3D)
  - UTC time from GPS
  - GPS disconnect log (same format as WAN disconnect log)
- **GPS tab in Settings:** enable/disable toggle, UDP port field, offline timeout
  (seconds without a valid sentence before GPS → Offline), and dedicated
  GPS Online / GPS Offline sound pickers (independent of WAN sounds).
- **GPS events logged:** `GPS monitoring started — signal acquired`,
  `GPS OFFLINE – signal lost (#N)`, `GPS ONLINE restored after Xm Ys` all
  appear in the Live Log tab and local log files.
- **GPS sounds:** separate sound pickers for GPS Online and GPS Offline,
  supporting the same presets and custom audio formats (.wav/.mp3/.aac) as
  other sounds in the app.
- **`gps_enabled`, `gps_udp_port`, `gps_timeout_sec`, `gps_sound_offline`,
  `gps_sound_online`** added to `config.json` and `deploy_config.json`.
- `GpsMonitor.reconfigure()` hot-reloads GPS settings when Settings → Save &
  Apply is pressed (stops and restarts the UDP listener on the new port).

### Changed
- `MainWindow.__init__` now takes a `GpsMonitor` parameter (wired in `main()`).
- `_apply_settings` calls `gps.reconfigure()` after restarting the ping engine.
- `_exit_app` calls `gps.stop()` for clean shutdown.

---

## [2.7.3] – UI cleanup, broader audio format support

### Changed
- **Public Targets tab:** sound configuration columns ("Down Sound", "Up Sound") removed
  from the target list. The Add/Edit dialog for public targets no longer shows sound
  pickers — public group online/offline state is handled by the WAN-level sounds in
  General settings.
- **Logging tab:** removed the explanatory text above the "Submit Logs Now" button.
- **Notification sounds:** custom audio files now accept `.wav`, `.mp3`, and `.aac`
  formats in addition to the previous WAV-only support. The file browser filter and
  preset label updated accordingly. MP3/AAC playback routes through `pygame`
  (preferred) or `playsound` as a fallback; WAV files continue to use `winsound`.
- **Preset label renamed:** "Custom .wav file" → "Custom audio file" to reflect
  expanded format support.

### Added
- `pygame` and `playsound` added to `requirements.txt` to support MP3/AAC playback.

---

## [2.7.2] – Submit Logs feature

### Added
- **Submit Logs button** (Settings → Logging tab):
  - Collects full system information: hostname, OS version and build, CPU name/cores/load,
    RAM total and % used, per-drive storage total and % used, system serial number,
    system model and manufacturer, active network adapters with MAC addresses,
    full `ipconfig /all` output.
  - Gathers all log files modified in the last 48 hours (falls back to all logs
    if none qualify, e.g. fresh install).
  - Packages everything into a zip file named
    `NetWatchPro_<HOSTNAME>_<TIMESTAMP>.zip` saved in the `logs\` folder.
  - Sends the bundle to configured destinations and shows a result dialog.
  - Button is disabled and labelled "Working…" during the operation.
  - Runs in a background thread — UI stays responsive.

- **Log submission destinations** (config.json only — not exposed in GUI):
  - `log_submit.unc_path`: UNC or network share path. The zip is copied here.
  - `log_submit.smtp_host/port/tls/user/smtp_password_hash/from/to`:
    send as email attachment via SMTP with STARTTLS and authentication.
  - Both destinations are optional and independent; either or both can be enabled.
  - If neither is configured, the bundle is still saved locally with a note.

- **SMTP password hashing**: passwords are stored as SHA-256 hex digests under
  `smtp_password_hash`. Use the CLI helper to generate:
  `python NetWatchPro.py --hash-password`
  For automated sending, also set `smtp_password` (plaintext fallback).

- **`--hash-password` CLI flag**: run `python NetWatchPro.py --hash-password`,
  enter the SMTP password, and get the hash string ready to paste into config.json.

---

## [2.7.1] – WAN sounds, hostname in logs, installer path fix, public alert removal

### Added
- **WAN online/offline sounds:** two new configurable alerts fired when the internet
  connection drops or is restored. Accessible in Settings → General under
  "WAN (Internet) Status Sounds". Each has a full preset picker, custom .wav
  browser, test button, and mute checkbox — same UI as internal target sounds.
- **Hostname in log output:** all local log file entries and syslog messages now
  include the hostname of the device, e.g.
  `2025-01-15 09:30:00 [WORKSTATION-01] [INFO] WAN monitoring started`.
  Syslog ident is set to `NetWatchPro[WORKSTATION-01]` for easy per-host
  filtering in Graylog, Splunk, rsyslog, etc.

### Changed
- **Public target sounds removed:** individual ping targets in the Public group
  no longer have sound configuration. WAN-level online/offline sounds replace
  them. The Public group now only drives online/offline state detection.
- **Version numbering:** switched to 3-position semver (MAJOR.MINOR.PATCH).
  Incremental fixes use the patch position going forward.

### Fixed
- **Installer welcome text:** `/CONFIG=\\server\\share` displayed with double
  backslashes. Corrected to `/CONFIG=\\server\share\config.json`.

---

## [2.7.0] – Larger tray icon, Programs and Features icon

### Changed
- **Tray icon canvas:** increased from 64×64 to 96×96 pixels (50% larger).
  Windows scales system tray icons down from the source image — a bigger canvas
  means more detail is preserved at 16×16 and 32×32 display sizes.
- **Iris radius:** increased from 0.36 to 0.42 of canvas width — the iris now
  fills more of the eye oval for a bolder, more recognisable silhouette.

### Fixed
- **Programs and Features (Control Panel) icon:** added `DisplayIcon` registry
  key during installation. When `NetWatchPro.ico` is present it is used directly;
  otherwise Windows extracts icon index 0 from the EXE. NetWatch Pro now shows
  its Monitor Eye icon in Add/Remove Programs / Apps & Features instead of a
  generic placeholder.

---

## [2.6.0] – Frameless window, larger tray icon, changelog

### Changed
- **Tray icon (Monitor Eye):** iris radius increased from 27% to 36% of canvas,
  eye oval less squashed (height ratio 0.65 vs 0.55), crosshair arms 50% longer,
  status dot 33% larger, outline strokes bolder — significantly more legible at
  16×16 and 32×32 system tray sizes
- **Application window:** Windows title bar removed (`overrideredirect`); replaced
  with a custom dark header bar matching the app theme. Header acts as a drag
  handle (click-and-drag to move window, double-click to toggle maximise).
  Custom `×` and `–` buttons replace OS chrome. Thin accent line separates
  header from content. Taskbar presence preserved via `WS_EX_APPWINDOW` trick.

### Added
- `CHANGELOG.md` — full version history, updated with each release

---

## [2.5.0] – Single instance, icon, exit menu, config import/export

### Added
- **Single-instance lock:** Windows named mutex (`Global\NetWatchPro_SingleInstance`)
  prevents more than one copy running simultaneously. Second launch focuses the
  existing window and exits cleanly.
- **Monitor Eye icon (Option D):** generated entirely in Pillow — no external image
  files. Multi-resolution `.ico` (16/32/48/64/128/256 px) written to disk by
  `build.bat` and embedded in the installer. Tray icon updates live per connection
  state. Window icon set via `iconbitmap`.
- **Exit option** in the ⋮ three-dot menu.
- **Config export** (⋮ → Export config): saves `config.json` to any user-chosen
  path for backup or transfer.
- **Config import** (⋮ → Import config): loads a previously exported JSON, merges
  it into the running config, saves, and applies without restart.

### Changed
- `_set_autostart()` uses the frozen EXE path when running installed, otherwise
  uses `pythonw.exe` (no console window).
- `_install_as_service()` uses frozen EXE path when installed.

---

## [2.4.0] – Installer-aware paths, registry integration

### Added
- **Registry-based install path:** NSIS installer writes
  `HKLM\Software\NetWatchPro\InstallPath`; app reads this at startup so
  `config\` and `logs\` always resolve to the correct installed location.
- **Fallback chain:** registry → EXE directory → `%APPDATA%\NetWatchPro`
  (last resort if Program Files is read-only without elevation).

### Changed
- Version constant and docstring updated to 2.4.0.
- Autostart and service install commands updated to use installed EXE path.

---

## [2.3.0] – Deskband button fix, portable paths, session restore, silent launch

### Fixed
- **Deskband row close/restore buttons:** drag bindings were overwriting
  `Button-1` on the control labels, making them unresponsive. Fixed by never
  passing interactive widgets to `_bind_drag()`.

### Changed
- **Paths:** config and logs now stored in `config\` and `logs\` subfolders
  next to the script/EXE instead of `%APPDATA%`. Makes the app fully portable.
- **Autostart registry entry** now points to `pythonw.exe` (no console window).

### Added
- **Session layout persistence:** `last_layout` key saved to config on every
  layout change. On next launch, app restores to `main`, `deskband-row`, or
  `deskband-col` automatically.
- **`NetWatchPro.pyw`** launcher — double-click to start without a console window.
- `install.bat` updated to use `pythonw.exe` for shortcuts and autostart.

### Removed
- "Internet Connection Monitor" subtitle from the About screen.

---

## [2.2.0] – Deskband, three-dot menu, About screen

### Added
- **Deskband window:** frameless always-on-top strip with two layout options:
  - **Row** — horizontal bar: `● Online/Offline | ● Target1 | ● Target2 …`
  - **Column** — vertical stack: WAN status + one pill per internal target
  - Draggable by clicking anywhere on the background
  - `⊡` restore button brings back main window; `×` closes deskband
  - Accessible from the `⊟` header button or system tray right-click menu
- **`⋮` three-dot menu** replacing the gear button:
  - Settings
  - About
- **About window:** app logo, version, description, config and log paths
  (clickable to open in Explorer)

### Fixed
- Deskband row buttons were broken in v2.1 due to drag binding eating `Button-1`.
  Fixed in this release.

---

## [2.1.0] – Compact layout, hidden IP, collapsible tabs, internal pills

### Changed
- **Status indicators:** `● Up` (green) / `● Down` (red) in both target tables,
  using Treeview tag-based colouring. Replaced text-only Up/Down labels.
- **Window size:** default reduced from 680×720 to 540×480.
- **Stat cards replaced** with a single compact row:
  `● Online/Offline | IP | ONLINE SINCE | LATENCY | DISC#`

### Added
- **Hidden public IP:** shown as `●●●.●●●.●` by default; click to reveal/hide.
- **Internal target pill row:** one pill per internal target below the status bar,
  showing `● Label  Up/Down` in green/red. Rebuilt automatically when targets change.
- **Collapsible tabs section:** `▼ DETAILS` bar collapses the notebook. Window
  snaps to minimum height using `winfo_reqheight()`. `▶ DETAILS` expands.
- **Log settings — disk usage:** used space, configurable max MB, purge-oldest
  button, auto-purge on startup and save. Log folder path is a clickable link.

### Fixed
- Collapse now correctly resizes window to exact content height (no dead space).
- `resizable(False, False)` set when collapsed to prevent accidental resize.

---

## [2.0.0] – Two target groups, per-target sound configuration

### Added
- **Public group** (new concept): set of ping targets that collectively determine
  WAN online/offline state. Any target responding = WAN online. Tracks uptime
  since last disconnect, disconnect count, and full event log.
- **Internal group** (new concept): arbitrary IPs/hostnames monitored
  independently. Each has its own up/down tracking and event count. Does not
  affect WAN state.
- **Per-target sound configuration:** every target in both groups has:
  - `sound_down` and `sound_up` definitions
  - Preset picker (8 built-in beep patterns)
  - Custom `.wav` file browser with `▶` test button
  - Per-sound mute checkbox
- **Global mutes** per group (override all per-target sounds for a whole group).
- **Target editor dialog:** double-click any row to open label, host, and sound
  pickers in one modal window.
- **Target list panel:** add, edit, delete, reorder (▲▼) targets in Settings.

### Changed
- Settings window restructured into 5 tabs: General, Public Targets, Internal
  Targets, Logging, Startup.
- `TargetState` class tracks per-host history, latency, and down events.
- `MonitorEngine` restructured around `pub_states` / `int_states` lists.

---

## [1.0.0] – Initial release

### Added
- **Public IP display** via `api.ipify.org`, auto-refreshed on configurable interval.
- **Uptime counter** — live "online since last disconnect" timer.
- **Latency monitoring** — ping to configurable primary host, colour-coded
  green/amber/red (<60ms / <150ms / ≥150ms).
- **Disconnect count and log** — session counter, full timestamped event history
  with duration per outage.
- **Configurable ping targets** — multiple hosts monitored; per-target latency
  shown in a table.
- **System tray icon** — dynamic green/red with latency number overlay.
  Double-click to show/hide main window.
- **Auto-popup on outage** — main window surfaces from tray when internet drops.
- **Sound alerts** — distinct beeps on disconnect and reconnect (toggleable).
- **Local log files** — daily rotating logs in configurable location.
- **Syslog (UDP)** — forward log events to any syslog server (Graylog, Splunk, rsyslog).
- **Windows autostart** — registry `HKCU\...\Run` key; no admin required.
- **Windows Service install** — via NSSM; survives logout.
- **Session reset** — clear counters without restarting the app.
- **Live in-app log viewer** — scrolling terminal tab showing all events.
- **Settings window** — check interval, ping host, timeout, IP refresh,
  sound toggle, log destinations, syslog target.
