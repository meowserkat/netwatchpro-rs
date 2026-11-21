# NetWatch Pro – PDQ Deploy & Enterprise Deployment Guide

## Quick reference

| Goal | Command |
|---|---|
| Silent install, default path | `NetWatchProSetup.exe /S` |
| Silent install, custom path | `NetWatchProSetup.exe /S /D=C:\Tools\NetWatchPro` |
| Silent install + predefined config | `NetWatchProSetup.exe /S /CONFIG=\\server\share\netwatchpro_config.json` |
| Silent uninstall | `"%ProgramFiles%\NetWatchPro\Uninstall.exe" /S` |

---

## PDQ Deploy — step by step

### 1. Basic silent install package

1. Open PDQ Deploy → **New Package**
2. Add a **Install** step:
   - **Install File:** `NetWatchProSetup.exe`
   - **Parameters:** `/S`
3. Set **Run As:** `Logged on User` or `Local System` (admin rights required)
4. Deploy to target computers

### 2. Silent install with a predefined config

This is the recommended approach for managed deployments — every workstation
gets identical monitoring targets (your gateway, domain controllers, file servers,
etc.) pre-configured without users having to set anything up.

**Steps:**

1. Customise `deploy_config.json` (included in the zip) with your internal targets,
   syslog server, check intervals, etc.
2. Place the customised config somewhere accessible from the target machines:
   - A network share: `\\fileserver\IT\NetWatchPro\config.json`
   - Or include it as a **File** in the PDQ package and reference the local copy
3. In PDQ Deploy, add a **Install** step:
   - **Install File:** `NetWatchProSetup.exe`
   - **Parameters:** `/S /CONFIG=\\fileserver\IT\NetWatchPro\config.json`

> **Note:** The config is **copied** into the install directory during setup.
> After install the app reads its local copy — the network share is only needed
> during the install process itself.

### 3. Bundle config inside the PDQ package (no network share needed)

1. In PDQ Deploy, add a **File** step before the Install step:
   - Copy `deploy_config.json` to `C:\Windows\Temp\nwp_config.json`
2. Add the **Install** step:
   - **Parameters:** `/S /CONFIG=C:\Windows\Temp\nwp_config.json`
3. Add a **Command** step after install to clean up:
   - `del /q C:\Windows\Temp\nwp_config.json`

---

## Silent install switches

### `/S` — Silent mode
Suppresses all installer UI and prompts. The installer:
- Uses the default install path (`C:\Program Files\NetWatchPro\`) unless `/D=` is specified
- Automatically upgrades any existing installation without asking
- Preserves existing `config\` and `logs\` folders during upgrade (users keep *Modify* rights on them)
- Creates Desktop and Start Menu shortcuts silently
- Returns exit code 0 on success, non-zero on failure

### `/D=<path>` — Custom install directory
Overrides the default install location.
- **Must be the last argument** on the command line
- **No quotes** around the path, even if it contains spaces
- Examples:
  - `/S /D=C:\Tools\NetWatchPro`
  - `/S /CONFIG=\\server\config.json /D=C:\NetWatchPro`

### `/CONFIG=<path>` — Pre-deploy configuration file
Path to a `config.json` to deploy alongside the application.
- Can be a UNC path: `/CONFIG=\\server\share\config.json`
- Can be a local path: `/CONFIG=C:\Temp\nwp_config.json`
- If the path is unreachable or the file is missing, the installer logs a warning
  and continues — the app generates its own default config on first run
- The config is copied to `<InstallDir>\config\config.json`

---

## Silent uninstall

```
"%ProgramFiles%\NetWatchPro\Uninstall.exe" /S
```

Silent uninstall **preserves** `config\` and `logs\` folders by design —
this allows upgrades to be done as uninstall + reinstall without losing
user settings or log history.

If you want to fully remove everything including data (e.g. decommissioning):

```
"%ProgramFiles%\NetWatchPro\Uninstall.exe" /S
rmdir /s /q "%ProgramFiles%\NetWatchPro"
```

---

## PDQ Deploy — upgrade workflow

For rolling out a new version to workstations that already have NetWatch Pro:

```
NetWatchProSetup.exe /S
```

That's it. The installer:
1. Detects the existing version
2. Kills any running instance of `NetWatchPro.exe`
3. Overwrites the EXE
4. Updates the registry version and Add/Remove Programs entry
5. Leaves `config\` and `logs\` untouched

If you also want to push a new config (e.g. you've added a new internal target):

```
NetWatchProSetup.exe /S /CONFIG=\\server\share\newconfig.json
```

> **Warning:** This **overwrites** `config\config.json`. Any local customisations
> made by the user will be lost. Use this intentionally, not by default.

---

## Exit codes

| Code | Meaning |
|---|---|
| 0 | Success |
| 1 | Installation aborted by user (interactive mode only) |
| 2 | Windows version too old (requires Windows 10+) |
| other | Installer internal error — check PDQ Deploy logs |

---

## Customising `deploy_config.json`

Edit the included `deploy_config.json` before deploying. Key fields:

| Field | Description |
|---|---|
| `check_interval_sec` | How often to ping (seconds). Default: 5 |
| `ping_timeout_sec` | Ping timeout before marking down. Default: 2 |
| `log_to_syslog` | Set `true` and fill `syslog_host`/`syslog_port` to forward events |
| `log_max_mb` | Max disk space for local logs. Set 0 for unlimited. Default: 25 |
| `mute_all_public` | `true` to silence all WAN disconnect/reconnect sounds |
| `mute_all_internal` | `true` to silence all internal host sounds |
| `public_targets` | Hosts used to determine WAN online/offline state |
| `internal_targets` | Your internal hosts (gateways, DCs, file servers, etc.) |
| `gps_enabled` / `gps_udp_port` / `gps_timeout_sec` | Cradlepoint GPS listener (default on, UDP 17335, 10 s) |
| `gps_source_ip` | Router IP(s) allowed to supply GPS data (comma-separated). Blank = accept any sender |
| `log_submit.*` | Where *Submit Logs* sends the bundle (UNC share and/or SMTP). `smtp_password` is stored in **plaintext** — use a dedicated low-privilege mail account |
| `log_submit.smtp_verify_tls` | `true` (default) verifies the mail server certificate; `false` only for a self-signed internal relay |

For each internal target, set `"mute": true` on both `sound_down` and `sound_up`
if you don't want audio alerts for that host.

### Gateway auto-detection note
If you leave the Default Gateway host as `192.168.1.1` in the deployed config,
it will use that fixed address on all workstations. If workstations are on
different subnets, either:
- Remove the Default Gateway entry from the deploy config (the app will
  auto-detect it per-machine on first run only when no config exists — so
  use a PDQ command step to delete `config.json` before installing if you
  want auto-detect per-machine), or
- Add a post-install PDQ command step to run the app once and let it update
  the config, or
- Use separate configs per subnet in PDQ Deploy conditions
