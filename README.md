# NetWatch Pro

Watches your internet connection, the devices on your network and your Cradlepoint GPS, and
tells you the moment something drops. It runs quietly in the Windows system tray.

## [⬇ Download NetWatch Pro for Windows](https://github.com/meowserkat/claude-projects/releases/download/netwatchpro-latest/NetWatchProSetup.exe)

This link always gives you the newest version. You need Windows 10 or newer, 64-bit.

This project is private, so [sign in to GitHub](https://github.com/login) before you click. If
you don't have access yet, ask the owner to invite your GitHub account.

## Install

1. **Download** `NetWatchProSetup.exe` with the link above.
2. **Open it.** If Windows shows a blue "Windows protected your PC" box, click **More info**,
   then **Run anyway**. It appears because the installer isn't code-signed.
3. Click **Yes** when Windows asks for permission, then **Next**, **Install** and **Finish**.

NetWatch Pro opens and starts monitoring right away. There is nothing you have to set up.

**To update:** download the newest installer and run it. Your settings are kept.

**To uninstall:** Windows Settings → Apps → NetWatch Pro → Uninstall.

## First steps

- **Tray icon:** green means online, red means offline. Closing the window keeps NetWatch Pro
  running in the tray. To quit, right-click the icon and choose **Exit**.
- **Add your own devices:** right-click the tray icon → **Settings** → **Internal**, then add a
  name and an IP address for each device.
- **Start with Windows:** **Settings** → **Startup** → tick **Launch on Windows login**.
- **GPS:** set your Cradlepoint router to send NMEA over UDP to this PC on port 17335. See
  [GPS](#gps-cradlepoint).

## Troubleshooting

- **The download link says "404":** you aren't signed in to GitHub, or your account hasn't been
  invited to this project.
- **Can't find the icon:** click the **^** arrow next to the clock; Windows hides new tray icons there.
- **Pings always time out:** some networks block ICMP; pick a primary host that allows it.
- **Tray icon missing after an Explorer restart:** it is re-added automatically.
- **"Access denied" installing the service:** run the app as administrator.
- **No sound:** requires an audio device; mp3/aac use Windows Media playback.

---

# Reference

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

## Install on many PCs (PDQ Deploy, SCCM, command line)

| Goal | Command |
|---|---|
| Silent install or update | `NetWatchProSetup.exe /S` |
| Custom folder (`/D=` must be last, no quotes) | `NetWatchProSetup.exe /S /D=C:\Tools\NetWatchPro` |
| Install with a predefined config | `NetWatchProSetup.exe /S /CONFIG=\\server\share\netwatchpro_config.json` |
| Silent uninstall | `"%ProgramFiles%\NetWatchPro\Uninstall.exe" /S` |

`deploy_config.json` is a template for `/CONFIG=`. Silent uninstall keeps `config\` and
`logs\` so upgrades preserve settings; the interactive uninstaller asks. Details are in
[PDQ_DEPLOY_GUIDE.md](PDQ_DEPLOY_GUIDE.md). Older versions, with checksums, are on the
[releases page](https://github.com/meowserkat/claude-projects/releases?q=netwatchpro).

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

## For developers

NetWatch Pro is a single native EXE written in Rust. [BUILDING.md](BUILDING.md) covers building
it yourself, the project layout and how to release a new version. All changes are in
[CHANGELOG.md](CHANGELOG.md); `config.json` files from the Python 2.x versions load unchanged.
