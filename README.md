# NetWatch Pro

**A native Windows internet connection monitor** combining the best features of
*Internet Connection Monitor* (Chrome extension) and *Net Uptime Monitor*.

Runs as a standalone Python app — no browser required. Minimizes to a dynamic
system tray icon, and can be installed to launch at Windows startup (registry)
or as a persistent Windows service (via NSSM).

---

## Quick Start

### 1. Install Python (if not already)
Download **Python 3.10+** from https://python.org.  
☑ Check **"Add Python to PATH"** during install.

### 2. Install NetWatch Pro
Double-click **`install.bat`** — it will:
- Install Python dependencies (`pystray`, `pillow`, `requests`, `ping3`, `pywin32`)
- Create Start Menu and Desktop shortcuts
- Optionally enable Windows startup (registry autorun)

### 3. Run manually any time
```
python NetWatchPro.py
```

---

## Features

| Feature | Details |
|---|---|
| **Public IP display** | Fetched from `api.ipify.org`, auto-refreshes (configurable interval) |
| **Uptime since last disconnect** | Live counter, resets on each reconnect |
| **Latency (ping)** | To configurable primary host; color-coded green/amber/red |
| **Disconnect count** | Session counter + full timestamped event log |
| **Ping targets** | Monitor multiple IPs/hostnames; per-target latency in table |
| **Disconnect log** | Shows #, start time, duration of every outage |
| **System tray icon** | Dynamic: green=online, red=offline; latency number overlay |
| **Auto-popup on outage** | Window surfaces from tray when internet drops |
| **Sound alerts** | Beep on disconnect and reconnect (toggleable) |
| **Local log files** | Daily rotating logs in the `logs\` folder next to the app (30 days kept) |
| **Syslog (UDP)** | Forward log events to any syslog server |
| **Autostart (login)** | Registry HKCU Run key — no admin required |
| **Windows Service** | Via NSSM — survives logout, starts before login |
| **Session reset** | Clear counters without restarting the app |
| **Live log viewer** | In-app scrolling terminal showing all events |
| **GPS monitor** | Listens for Cradlepoint NMEA over UDP; GPS Online/Offline status, position data, logging, sounds |

---

## Settings

Click **⚙ Settings** in the app header or right-click the tray icon.

### General
- **Check interval** — how often to probe connectivity (1–60 sec)
- **Primary ping host** — the host used for online/offline detection (default: `8.8.8.8`)
- **Ping timeout** — seconds before a probe is counted as failed
- **IP refresh interval** — how often to re-fetch your public IP
- **Sound alerts** — toggle beeps on state changes

### Logging
- **Log to file** — `netwatchpro.log`, rotated daily to `netwatchpro_YYYY-MM-DD.log` in the `logs\` folder
- **Log to syslog** — UDP syslog target (e.g. a local Graylog, Splunk, or rsyslog)

### Ping Targets
Add any number of hosts you want to monitor (one per line, format: `Label,host`):
```
Google DNS,8.8.8.8
Cloudflare,1.1.1.1
My Router,192.168.1.1
My Server,myserver.example.com
```

### Startup
- **Autostart on login** — adds/removes the Windows registry Run key
- **Install as Windows Service** — requires [NSSM](https://nssm.cc) on PATH

---

## Installing as a Windows Service

For always-on monitoring that runs even when no user is logged in:

1. Download **nssm.exe** from https://nssm.cc and place it somewhere on your PATH  
   (e.g. `C:\Windows\System32\` or `C:\tools\`)
2. Open Settings → Startup → click **"Install as Windows Service"**
3. The service `NetWatchProSvc` will be created and started automatically

To remove:  Settings → Startup → **"Uninstall Windows Service"**

---

## Log File Format

```
2025-09-12 14:03:22 [INFO]    Monitoring started | primary=8.8.8.8
2025-09-12 14:03:22 [INFO]    Public IP: 203.0.113.45
2025-09-12 14:17:41 [ERROR]   OFFLINE – disconnect #1 at 14:17:41
2025-09-12 14:19:03 [WARNING] ONLINE restored after 1m 22s | IP may have changed
2025-09-12 14:19:03 [INFO]    Public IP: 203.0.113.45
```

Logs rotate at midnight and 30 days of history are kept.

---

## GPS monitoring (Cradlepoint)

NetWatch Pro listens on a UDP port (default **17335**) for NMEA sentences from the router
and shows **GPS Online** / **GPS Offline** next to the host pills. GPS is *Online* only while
the router is delivering a valid position fix; it goes *Offline* when no fix arrives for the
timeout (default 10 s). Every transition is logged and can play its own sound.

Settings -> **GPS**: enable, UDP port, offline timeout, **Only accept from IP**, sounds.
The GPS tab in the main window shows position, speed, heading, fix type, UTC time and device.

- Set **Only accept from IP** to the router's address so other devices on the LAN cannot
  feed fake position data. Blank accepts any sender.
- To share the feed with other software (e.g. CAD) have the router send to the subnet
  **broadcast address**; both programs can then bind the port. The app sets `SO_REUSEADDR`
  and `SO_BROADCAST` for this.

---

## Security notes

- `config.json` holds the SMTP password (if you use email log submission) in **plaintext**.
  Use a dedicated mail account that can only send to your help-desk address. Standard users
  can edit `config\config.json` (the app must be able to save settings), so treat the
  workstation's local users accordingly.
- SMTP connections verify the server certificate. For a self-signed internal relay set
  `"smtp_verify_tls": false` in `log_submit` (not recommended).
- Exported configs omit the SMTP password.

---

## Data & Privacy

- All data stays **100% local** on your machine.
- Public IP is fetched from [ipify.org](https://www.ipify.org) — no data is stored there.
- No telemetry, no analytics, no cloud sync.

---

## Troubleshooting

**Tray icon doesn't appear**  
Make sure `pystray` installed correctly: `pip install pystray`

**Ping always shows timeout even when online**  
Some corporate firewalls block ICMP. Try changing the primary ping host to a
hostname your network allows. The app uses ICMP echo (raw ping).

**"Access denied" on service install**  
NSSM service install requires Administrator. Run `install.bat` as Administrator,
or right-click → "Run as administrator" when installing the service.

**Sounds not playing**  
`winsound` is a built-in Windows module; it requires a physical speaker or audio
device. Works only on Windows.
