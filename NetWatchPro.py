"""
NetWatch Pro v2.8.1
===================
Changes from v2.8.0 (security / reliability / performance release):
  - SMTP: TLS certificate verification, implicit-SSL (465) support, connection cleanup
  - GPS: optional source-IP allow-list, offline detection fixed (needs a real fix,
    and fires at startup), stale speed/heading cleared, restart race fixed
  - Config: atomic save, corrupt-file backup, value clamping, deep-copied defaults,
    SMTP password redacted on export
  - Engine: monitor-thread leak on Apply Settings fixed; targets pinged concurrently;
    sounds no longer block monitoring
  - Logging: file handles closed on reconfigure; correct daily rotation/naming; 30-day purge
  - Sounds: MP3/AAC via built-in Windows MCI (no pygame/playsound dependency)
  - Submit Logs: wmic replaced (removed in Windows 11 24H2); sysinfo no longer touches disk
  - UI: tray icon cached, redundant text redraws skipped, live-log widget capped
"""

import os, sys, json, time, logging, logging.handlers, threading
import datetime, subprocess, ctypes, winreg, socket, zipfile, shutil, smtplib
import re, ssl, copy, ipaddress, tempfile
import email.mime.multipart, email.mime.text, email.mime.base, email.encoders
from collections import deque
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

# Hostname included in all log output
_HOSTNAME = socket.gethostname()

import tkinter as tk
from tkinter import ttk, messagebox, scrolledtext, filedialog

try:
    import pystray
    from pystray import MenuItem as item
    from PIL import Image, ImageDraw, ImageFont
    import requests
    import ping3
    ping3.EXCEPTIONS = True
except ImportError as e:
    ctypes.windll.user32.MessageBoxW(
        0,
        f"Missing dependency: {e}\n\nRun:\n  pip install pystray pillow requests ping3 pywin32",
        "NetWatch Pro – Setup Error", 0x10)
    sys.exit(1)

# ─────────────────────────────────────────────────────────────────────────────
# Paths
# Priority:
#   1. Registry key written by NSIS installer  →  installed location
#   2. Folder next to the running EXE / script →  portable / dev mode
# ─────────────────────────────────────────────────────────────────────────────
APP_NAME  = "NetWatch Pro"
VERSION   = "2.8.1"

_REG_INSTALL_KEY = r"Software\NetWatchPro"
_REG_INSTALL_VAL = "InstallPath"

def _get_install_dir() -> Path:
    """Return the install directory from registry, or fall back to exe/script dir."""
    try:
        with winreg.OpenKey(winreg.HKEY_LOCAL_MACHINE, _REG_INSTALL_KEY) as k:
            val, _ = winreg.QueryValueEx(k, _REG_INSTALL_VAL)
            p = Path(val)
            if p.is_dir():
                return p
    except Exception:
        pass
    # Fallback: directory of the running EXE (frozen) or script
    if getattr(sys, "frozen", False):
        return Path(sys.executable).parent
    return Path(__file__).resolve().parent

APP_DIR  = _get_install_dir()
CFG_DIR  = APP_DIR / "config"
LOG_DIR  = APP_DIR / "logs"
CONFIG_F = CFG_DIR / "config.json"

# These may be read-only if installed to Program Files and run without admin.
# We create them here; NSIS also pre-creates them with full-user permissions.
try:
    CFG_DIR.mkdir(parents=True, exist_ok=True)
    LOG_DIR.mkdir(parents=True, exist_ok=True)
except PermissionError:
    # Last-resort fallback: user's AppData
    _fallback = Path(os.environ.get("APPDATA", Path.home())) / "NetWatchPro"
    CFG_DIR  = _fallback / "config"
    LOG_DIR  = _fallback / "logs"
    CONFIG_F = CFG_DIR / "config.json"
    CFG_DIR.mkdir(parents=True, exist_ok=True)
    LOG_DIR.mkdir(parents=True, exist_ok=True)

# ─────────────────────────────────────────────────────────────────────────────
C = {
    "bg":      "#0d1520", "panel":    "#112030", "panel2":   "#0f1c2c",
    "hdr":     "#091828", "accent":   "#1a7fc4",
    "green":   "#28c850", "red":      "#e03030", "amber":    "#e09020",
    "fg":      "#d8eeff", "dim":      "#5a8aaa", "lbl":      "#7aaece",
    "db_bg":   "#08111c", "db_border":"#1a3a5a",
}
FONTS = {
    "mono":   ("Consolas", 9),
    "mono10": ("Consolas", 10),
    "med":    ("Consolas", 12, "bold"),
    "small":  ("Consolas", 8),
    "h":      ("Consolas", 9, "bold"),
    "h8":     ("Consolas", 8, "bold"),
    "db":     ("Consolas", 9, "bold"),
    "db_sm":  ("Consolas", 8),
}

# ─────────────────────────────────────────────────────────────────────────────
# Sound system
# ─────────────────────────────────────────────────────────────────────────────
SOUND_PRESETS = {
    "None (silent)":           None,
    "High beep (reconnect)":   (880, 200),
    "Double beep (reconnect)": (880, 120),
    "Low beep (disconnect)":   (300, 500),
    "Triple low (disconnect)": (300, 150),
    "Ascending (online)":      "asc",
    "Descending (offline)":    "desc",
    "Custom audio file":       "wav",
}

_AUDIO_EXTS = (".wav", ".mp3", ".aac")
_MCI_ALIAS  = "nwp_notify"
_mci_lock   = threading.Lock()    # MCI alias is shared; serialise open/close/play
_beep_lock  = threading.Lock()    # winsound.Beep is blocking; keep patterns from interleaving

def _mci(cmd: str) -> int:
    """Send a command string to Windows MCI (winmm). Returns the error code, 0 = OK."""
    try:
        buf = ctypes.create_unicode_buffer(128)
        return int(ctypes.windll.winmm.mciSendStringW(cmd, buf, 127, 0))
    except Exception:
        return -1

def _play_audio_file(path: str) -> bool:
    """
    Play a .wav / .mp3 / .aac file asynchronously using only built-in Windows APIs
    (no pygame / playsound dependency, nothing extra to bundle in the EXE).
      .wav       -> winsound
      .mp3/.aac  -> MCI (winmm); uses the codecs shipped with Windows 10/11
    Returns True if playback started.
    """
    ext = os.path.splitext(path)[1].lower()
    if ext not in _AUDIO_EXTS or not os.path.isfile(path):
        return False
    try:
        if ext == ".wav":
            import winsound
            winsound.PlaySound(path, winsound.SND_FILENAME | winsound.SND_ASYNC)
            return True
        with _mci_lock:
            _mci(f"close {_MCI_ALIAS}")
            opened = (_mci(f'open "{path}" type mpegvideo alias {_MCI_ALIAS}') == 0 or
                      _mci(f'open "{path}" alias {_MCI_ALIAS}') == 0)
            return opened and _mci(f"play {_MCI_ALIAS}") == 0
    except Exception:
        return False

def _play_sound_def_sync(sd):
    if sd is None: return
    try:
        if isinstance(sd, dict):
            if sd.get("mute"): return
            wav = sd.get("wav", "")
            if wav and _play_audio_file(wav):
                return
            preset = sd.get("preset", "None (silent)")
            if wav and SOUND_PRESETS.get(preset) == "wav":
                # "Custom audio file" was chosen but it won't play (missing file, no codec...).
                # An alert that silently does nothing is worse than a generic one.
                import winsound
                with _beep_lock: winsound.MessageBeep()
                return
            _play_preset(preset)
        elif isinstance(sd, tuple):
            import winsound
            with _beep_lock: winsound.Beep(*sd)
    except Exception: pass

def _play_sound_def(sd):
    """Fire-and-forget. Beeps are blocking calls, so they must never run on the
    ping engine or GPS receive thread (they would delay detection / drop packets)."""
    threading.Thread(target=_play_sound_def_sync, args=(sd,), daemon=True).start()

def _play_preset(name):
    try:
        import winsound
        val = SOUND_PRESETS.get(name)
        if val is None: return
        with _beep_lock:
            if isinstance(val, tuple): winsound.Beep(*val)
            elif val == "asc":
                for f in (440, 550, 660, 880): winsound.Beep(f, 80)
            elif val == "desc":
                for f in (880, 660, 440, 300): winsound.Beep(f, 100)
    except Exception: pass

def _default_sound(preset): return {"preset": preset, "wav": "", "mute": False}
def _default_pub_target(label, host):
    # Public targets have no individual sounds — WAN-level sounds handle online/offline
    return {"label": label, "host": host}
def _default_int_target(label, host):
    return {"label": label, "host": host,
            "sound_down": _default_sound("Low beep (disconnect)"),
            "sound_up":   _default_sound("None (silent)")}

# ─────────────────────────────────────────────────────────────────────────────
# Detect default gateway from active network interface
# ─────────────────────────────────────────────────────────────────────────────
def _sys32(exe: str) -> str:
    """Absolute path to a System32 tool, so a bare name is never resolved against the
    current directory / user-writable PATH entries.  Falls back to the bare name."""
    p = os.path.join(os.environ.get("SystemRoot", r"C:\Windows"), "System32", exe)
    return p if os.path.isfile(p) else exe

def _get_default_gateway() -> str:
    """
    Returns the default gateway IP of the active network interface.
    Tries three methods in order:
      1. Parse 'route print 0.0.0.0' (most reliable on Windows)
      2. Parse 'ipconfig' output for Default Gateway
      3. Socket connect trick (gets local IP, derives likely gateway)
    Falls back to '192.168.1.1' if all methods fail.
    """
    # ── Method 1: route print ──────────────────────────────────────────────
    try:
        out = subprocess.check_output(
            [_sys32("route.exe"), "print", "0.0.0.0"],
            stderr=subprocess.DEVNULL,
            creationflags=subprocess.CREATE_NO_WINDOW if hasattr(subprocess, "CREATE_NO_WINDOW") else 0
        ).decode(errors="ignore")
        # Look for lines like:  0.0.0.0   0.0.0.0   192.168.1.1   192.168.1.x   35
        for line in out.splitlines():
            m = re.match(
                r"\s*0\.0\.0\.0\s+0\.0\.0\.0\s+(\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3})", line)
            if m:
                gw = m.group(1)
                if not gw.startswith("127."):
                    return gw
    except Exception:
        pass

    # ── Method 2: ipconfig ─────────────────────────────────────────────────
    try:
        out = subprocess.check_output(
            [_sys32("ipconfig.exe")],
            stderr=subprocess.DEVNULL,
            creationflags=subprocess.CREATE_NO_WINDOW if hasattr(subprocess, "CREATE_NO_WINDOW") else 0
        ).decode(errors="ignore")
        # Find first non-loopback Default Gateway entry
        for line in out.splitlines():
            m = re.search(r"Default Gateway[^:]*:\s*(\d{1,3}\.\d{1,3}\.\d{1,3}\.\d{1,3})", line)
            if m:
                gw = m.group(1)
                if not gw.startswith("127.") and gw != "0.0.0.0":
                    return gw
    except Exception:
        pass

    # ── Method 3: socket connect trick ────────────────────────────────────
    try:
        import socket
        s = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        s.connect(("8.8.8.8", 80))
        local_ip = s.getsockname()[0]
        s.close()
        # Assume gateway is .1 on the same /24 subnet
        parts = local_ip.rsplit(".", 1)
        if len(parts) == 2:
            return parts[0] + ".1"
    except Exception:
        pass

    # ── Fallback ──────────────────────────────────────────────────────────
    return "192.168.1.1"

# ─────────────────────────────────────────────────────────────────────────────
DEFAULT_CONFIG = {
    "check_interval_sec":      3,
    "ping_timeout_sec":        2,
    "ip_refresh_interval_sec": 300,
    "latency_history_max":     120,
    "log_to_file":             True,
    "log_to_syslog":           False,
    "syslog_host":             "localhost",
    "syslog_port":             514,
    "log_max_mb":              50,
    "last_layout":             "main",   # "main" | "deskband-row" | "deskband-col"
    "public_targets": [
        _default_pub_target("Google DNS",     "8.8.8.8"),
        _default_pub_target("Cloudflare DNS", "1.1.1.1"),
        _default_pub_target("OpenDNS",        "208.67.222.222"),
    ],
    "internal_targets": [
        _default_int_target("Default Gateway", _get_default_gateway()),
    ],
    "mute_all_public":   False,
    "mute_all_internal": False,
    # WAN-level (internet) online/offline sounds — independent of target groups
    "wan_sound_offline": {"preset": "Descending (offline)", "wav": "", "mute": False},
    "wan_sound_online":  {"preset": "Ascending (online)",   "wav": "", "mute": False},
    # GPS monitoring — NMEA sentences over UDP
    "gps_enabled":       True,
    "gps_udp_port":      17335,
    "gps_timeout_sec":   10,      # seconds without a valid FIX before GPS → Offline
    "gps_source_ip":     "",      # optional: only accept GPS from these IPs (comma-separated). "" = any
    "gps_sound_offline": {"preset": "Descending (offline)", "wav": "", "mute": False},
    "gps_sound_online":  {"preset": "Ascending (online)",   "wav": "", "mute": False},
    # ── Log submission destination (config.json only — not exposed in GUI) ──────
    # Set "enabled": true and fill in the fields you want to use.
    # UNC share: the zip is copied to this folder.  Leave "" to skip.
    # SMTP: fill all fields to enable email delivery.  Leave "host": "" to skip.
    # smtp_password is stored in PLAINTEXT in config.json (there is no hashing: an SMTP
    # server needs the real password).  Use a dedicated low-privilege mail account, and
    # keep config.json readable only by the people who need it.
    "log_submit": {
        "unc_path":      "",
        "smtp_host":     "",
        "smtp_port":     587,
        "smtp_tls":      True,
        "smtp_verify_tls": True,   # set false ONLY for an internal relay with a self-signed cert
        "smtp_user":     "",
        "smtp_password": "",
        "smtp_from":     "",
        "smtp_to":       ""
    }
}

# ─────────────────────────────────────────────────────────────────────────────
# Log helpers
# ─────────────────────────────────────────────────────────────────────────────
def _log_dir_bytes():
    total = 0
    for f in LOG_DIR.glob("*.log"):
        try: total += f.stat().st_size
        except: pass
    return total

def _fmt_bytes(b):
    if b < 1024:    return f"{b} B"
    if b < 1048576: return f"{b/1024:.1f} KB"
    return f"{b/1048576:.1f} MB"

_LOG_RETENTION_DAYS = 30

def _purge_logs_if_needed(max_mb):
    """Delete logs past the retention window, then oldest-first until under max_mb."""
    try:
        cutoff = time.time() - _LOG_RETENTION_DAYS * 86400
        for f in LOG_DIR.glob("*.log"):
            try:
                if f.stat().st_mtime < cutoff: f.unlink()
            except Exception: pass
        if not max_mb or max_mb <= 0: return
        max_bytes = max_mb * 1048576
        logs  = sorted(LOG_DIR.glob("*.log"), key=lambda f: f.stat().st_mtime)
        total = sum(f.stat().st_size for f in logs)
        while total > max_bytes and len(logs) > 1:
            victim = logs.pop(0)
            try:
                sz = victim.stat().st_size; victim.unlink(); total -= sz
            except Exception: break
    except Exception:
        pass

# ─────────────────────────────────────────────────────────────────────────────
# Log submission — collect sysinfo + recent logs, zip, send to share / email
# ─────────────────────────────────────────────────────────────────────────────

_NO_WINDOW = getattr(subprocess, "CREATE_NO_WINDOW", 0)
_PS_EXE    = os.path.join(os.environ.get("SystemRoot", r"C:\Windows"),
                          "System32", "WindowsPowerShell", "v1.0", "powershell.exe")

# One PowerShell call replaces the eight wmic.exe launches used before.
# (wmic.exe is deprecated and not installed by default on Windows 11 24H2+.)
_PS_SYSINFO = r"""
$ErrorActionPreference = 'SilentlyContinue'
[Console]::OutputEncoding = [Text.Encoding]::UTF8
$o = Get-CimInstance Win32_OperatingSystem
$c = Get-CimInstance Win32_Processor | Select-Object -First 1
$b = Get-CimInstance Win32_BIOS
$s = Get-CimInstance Win32_ComputerSystem
$n = @(Get-CimInstance Win32_NetworkAdapter -Filter 'NetEnabled=TRUE' | ForEach-Object {
    [pscustomobject]@{ name=$_.Name; mac=$_.MACAddress; conn=$_.NetConnectionID } })
$d = @(Get-CimInstance Win32_LogicalDisk -Filter 'DriveType=3' | ForEach-Object {
    [pscustomobject]@{ id=$_.DeviceID; size=$_.Size; free=$_.FreeSpace } })
[pscustomobject]@{
    os=$o.Caption; version=$o.Version; build=$o.BuildNumber
    free_kb=$o.FreePhysicalMemory; total_kb=$o.TotalVisibleMemorySize
    cpu=$c.Name; cores=$c.NumberOfCores; logical=$c.NumberOfLogicalProcessors; load=$c.LoadPercentage
    serial=$b.SerialNumber; model=$s.Model; manufacturer=$s.Manufacturer
    nics=$n; disks=$d
} | ConvertTo-Json -Compress -Depth 4
"""


def _native_sysinfo() -> dict:
    """Baseline facts that need no external process (used alone if PowerShell is blocked)."""
    import platform
    d = {"os": f"{platform.system()} {platform.release()}",
         "version": platform.version(), "cpu": platform.processor() or None,
         "logical": os.cpu_count(), "disks": []}
    try:
        class _MEMSTAT(ctypes.Structure):
            _fields_ = [("dwLength", ctypes.c_ulong), ("dwMemoryLoad", ctypes.c_ulong),
                        ("ullTotalPhys", ctypes.c_ulonglong), ("ullAvailPhys", ctypes.c_ulonglong),
                        ("ullTotalPageFile", ctypes.c_ulonglong), ("ullAvailPageFile", ctypes.c_ulonglong),
                        ("ullTotalVirtual", ctypes.c_ulonglong), ("ullAvailVirtual", ctypes.c_ulonglong),
                        ("ullAvailExtendedVirtual", ctypes.c_ulonglong)]
        ms = _MEMSTAT(); ms.dwLength = ctypes.sizeof(_MEMSTAT)
        if ctypes.windll.kernel32.GlobalMemoryStatusEx(ctypes.byref(ms)):
            d["total_kb"] = ms.ullTotalPhys // 1024
            d["free_kb"]  = ms.ullAvailPhys // 1024
    except Exception:
        pass
    try:
        for letter in "CDEFGHIJKLMNOPQRSTUVWXYZ":
            root = f"{letter}:\\"
            if os.path.exists(root) and ctypes.windll.kernel32.GetDriveTypeW(root) == 3:
                u = shutil.disk_usage(root)
                d["disks"].append({"id": f"{letter}:", "size": u.total, "free": u.free})
    except Exception:
        pass
    return d


def _format_sysinfo(d: dict) -> str:
    """Render the collected facts in the same layout earlier versions produced."""
    def g(k, default="(unavailable)"):
        v = d.get(k)
        return default if v in (None, "") else v

    L = ["=" * 60,
         "NetWatch Pro – System Information Report",
         f"Generated: {datetime.datetime.now():%Y-%m-%d %H:%M:%S}",
         f"App version: {VERSION}",
         "=" * 60,
         f"Hostname:          {_HOSTNAME}",
         f"OS:                {g('os')}",
         f"OS Version:        {g('version')} (Build {g('build', '?')})",
         f"CPU:               {g('cpu')}",
         f"CPU Cores/Threads: {g('cores', '?')} cores / {g('logical', '?')} logical"]
    if d.get("load") is not None:
        L.append(f"CPU Load:          {d['load']}%")
    try:
        total_kb, free_kb = int(d["total_kb"]), int(d["free_kb"])
        used_kb  = total_kb - free_kb
        used_pct = round(used_kb * 100 / total_kb) if total_kb else 0
        L.append(f"RAM Total:         {total_kb // 1024 / 1024:.1f} GB")
        L.append(f"RAM Used:          {used_kb  // 1024 / 1024:.1f} GB  ({used_pct}%)")
    except Exception:
        L.append("RAM:               (unavailable)")

    L.append("Storage:")
    disks = d.get("disks") or []
    if isinstance(disks, dict): disks = [disks]
    shown = False
    for dk in disks:
        try:
            total, free = int(dk.get("size") or 0), int(dk.get("free") or 0)
            if total > 0:
                used = total - free
                L.append(f"  {dk.get('id', '?')}  {used / 1_073_741_824:.1f} / "
                         f"{total / 1_073_741_824:.1f} GB  ({round(used * 100 / total)}% used)")
                shown = True
        except Exception:
            pass
    if not shown:
        L.append("  (unavailable)")

    if d.get("serial"): L.append(f"Serial Number:     {d['serial']}")
    if d.get("model") or d.get("manufacturer"):
        L.append(f"System Model:      {g('manufacturer', '')} {g('model', '')}".rstrip())

    L.append("Network Adapters:")
    nics = d.get("nics") or []
    if isinstance(nics, dict): nics = [nics]
    if nics:
        for n in nics:
            L.append(f"  [{n.get('conn') or '-'}] {n.get('name') or '?'}  MAC: {n.get('mac') or '?'}")
    else:
        L.append("  (unavailable)")
    return "\n".join(L)


def _collect_sysinfo() -> str:
    """Gather system information and return it as a formatted text block."""
    data = _native_sysinfo()
    try:
        out = subprocess.check_output(
            [_PS_EXE, "-NoProfile", "-NonInteractive", "-Command", _PS_SYSINFO],
            stderr=subprocess.DEVNULL, creationflags=_NO_WINDOW, timeout=45
        ).decode("utf-8", errors="ignore")
        ps = json.loads(out)
        if isinstance(ps, dict):
            data.update({k: v for k, v in ps.items() if v not in (None, "", [])})
    except Exception:
        pass   # native baseline above is still reported

    text = _format_sysinfo(data)
    ip_text = "  (unavailable)"
    try:
        ip_text = subprocess.check_output(
            [_sys32("ipconfig.exe"), "/all"], stderr=subprocess.DEVNULL,
            creationflags=_NO_WINDOW, timeout=15
        ).decode(errors="ignore").rstrip()
    except Exception:
        pass
    return f"{text}\nIP Configuration:\n{ip_text}\n{'=' * 60}"


def _build_log_bundle(cfg: dict) -> Path:
    """
    Collect sysinfo + last 48-hour log files into a zip archive.
    Returns the Path to the zip in LOG_DIR.  Raises on failure.
    The sysinfo report is written straight into the archive — it is never left
    on disk as a loose file (it contains serial numbers, MACs and ipconfig output).
    """
    ts        = datetime.datetime.now().strftime("%Y%m%d_%H%M%S")
    safe_host = re.sub(r"[^A-Za-z0-9._-]", "_", _HOSTNAME)
    zip_path  = LOG_DIR / f"NetWatchPro_{safe_host}_{ts}.zip"
    cutoff    = datetime.datetime.now() - datetime.timedelta(hours=48)

    # Old bundles are only ever needed briefly; don't let them pile up in logs\
    try:
        week_ago = time.time() - 7 * 86400
        for old in LOG_DIR.glob("NetWatchPro_*.zip"):
            try:
                if old.stat().st_mtime < week_ago: old.unlink()
            except Exception: pass
    except Exception:
        pass

    def _mtime(p):
        try:    return datetime.datetime.fromtimestamp(p.stat().st_mtime)
        except Exception: return datetime.datetime.min

    all_logs = sorted(LOG_DIR.glob("*.log"))
    recent   = [f for f in all_logs if _mtime(f) >= cutoff]
    chosen   = recent or all_logs      # fresh install: fall back to everything

    sysinfo_text = _collect_sysinfo()
    try:
        with zipfile.ZipFile(zip_path, "w", compression=zipfile.ZIP_DEFLATED) as zf:
            zf.writestr("sysinfo.txt", sysinfo_text)
            for log_f in chosen:
                try: zf.write(log_f, arcname=f"logs/{log_f.name}")
                except Exception: pass
    except Exception:
        try: zip_path.unlink()
        except Exception: pass
        raise
    return zip_path


def _submit_to_unc(zip_path: Path, unc_path: str) -> str:
    """Copy zip to a UNC / network share path.  Returns status message."""
    dest_dir = Path(unc_path)
    if not dest_dir.is_absolute():
        raise ValueError(f"unc_path must be an absolute or UNC path: {unc_path}")
    if not dest_dir.is_dir():
        raise FileNotFoundError(f"UNC path not reachable: {unc_path}")
    dest = dest_dir / zip_path.name
    shutil.copy2(str(zip_path), str(dest))
    return f"Copied to: {dest}"


_CRLF_RE = re.compile(r"[\r\n]+")

def _clean_hdr(s) -> str:
    """Strip CR/LF so a config value can never inject extra mail headers."""
    return _CRLF_RE.sub(" ", str(s or "")).strip()


def _submit_via_email(zip_path: Path, log_cfg: dict) -> str:
    """Send zip as an email attachment via SMTP.  Returns status message.

    - STARTTLS (587) or implicit SSL (465) with certificate + hostname verification.
      Set "smtp_verify_tls": false only for an internal relay with a self-signed cert.
    - Credentials are never sent over an unencrypted connection.
    """
    host       = _clean_hdr(log_cfg.get("smtp_host", ""))
    port       = int(log_cfg.get("smtp_port", 587))
    use_tls    = bool(log_cfg.get("smtp_tls", True))
    verify_tls = bool(log_cfg.get("smtp_verify_tls", True))
    user       = log_cfg.get("smtp_user", "") or ""
    password   = log_cfg.get("smtp_password", "") or ""
    frm        = _clean_hdr(log_cfg.get("smtp_from", "") or user)
    recipients = [a.strip() for a in re.split(r"[;,]", _clean_hdr(log_cfg.get("smtp_to", "")))
                  if a.strip()]

    if not host or not recipients:
        raise ValueError("smtp_host and smtp_to must be set in config.json log_submit section")

    msg = email.mime.multipart.MIMEMultipart()
    msg["From"]    = frm
    msg["To"]      = ", ".join(recipients)
    msg["Subject"] = _clean_hdr(f"NetWatch Pro Log Bundle – {_HOSTNAME} – "
                                f"{datetime.datetime.now():%Y-%m-%d %H:%M:%S}")
    body = (f"NetWatch Pro log submission from {_HOSTNAME}\n"
            f"Timestamp: {datetime.datetime.now():%Y-%m-%d %H:%M:%S}\n"
            f"App version: {VERSION}\n\n"
            f"Log bundle attached: {zip_path.name}")
    msg.attach(email.mime.text.MIMEText(body, "plain"))
    with open(zip_path, "rb") as fh:
        part = email.mime.base.MIMEBase("application", "zip")
        part.set_payload(fh.read())
    email.encoders.encode_base64(part)
    part.add_header("Content-Disposition", f'attachment; filename="{zip_path.name}"')
    msg.attach(part)

    ctx = ssl.create_default_context()
    if not verify_tls:
        ctx.check_hostname = False
        ctx.verify_mode    = ssl.CERT_NONE
        logging.getLogger("netwatchpro").warning(
            "SMTP TLS certificate verification is DISABLED (smtp_verify_tls=false)")

    encrypted = use_tls or port == 465
    if user and password and not encrypted:
        raise ValueError("Refusing to send SMTP credentials without TLS "
                         "(set smtp_tls to true or use port 465)")

    server = None
    try:
        if port == 465:
            server = smtplib.SMTP_SSL(host, port, timeout=30, context=ctx)
        else:
            server = smtplib.SMTP(host, port, timeout=30)
            server.ehlo()
            if use_tls:
                server.starttls(context=ctx)
                server.ehlo()
        if user and password:
            server.login(user, password)
        server.sendmail(frm, recipients, msg.as_string())
    finally:
        if server is not None:
            try: server.quit()
            except Exception:
                try: server.close()
                except Exception: pass
    return f"Email sent to: {', '.join(recipients)}"


def submit_logs(cfg: dict, parent_window=None) -> None:
    """
    Entry point for the Submit Logs button.
    Runs in a background thread to avoid freezing the UI.
    Shows a progress dialog and result message.
    """
    import tkinter as tk_mod

    # ── Progress dialog ───────────────────────────────────────────────────
    dlg = tk_mod.Toplevel(parent_window)
    dlg.title("Submit Logs"); dlg.configure(bg=C["bg"])
    dlg.resizable(False, False)
    if parent_window:
        dlg.transient(parent_window)
    dlg.grab_set()

    tk_mod.Label(dlg, text="Collecting system information and logs…",
                 bg=C["bg"], fg=C["fg"], font=FONTS["mono"],
                 padx=20, pady=16).pack()
    status_var = tk_mod.StringVar(value="Starting…")
    status_lbl = tk_mod.Label(dlg, textvariable=status_var, bg=C["bg"],
                               fg=C["lbl"], font=FONTS["small"], padx=20, pady=4)
    status_lbl.pack()
    progress = ttk.Progressbar(dlg, mode="indeterminate", length=320)
    progress.pack(padx=20, pady=(0, 16))
    progress.start(12)

    results = []
    errors  = []
    zip_ref = [None]

    def _worker():
        log_cfg = cfg.get("log_submit", {})
        try:
            status_var.set("Building log bundle…")
            z = _build_log_bundle(cfg)
            zip_ref[0] = z
            results.append(f"Bundle created: {z.name}")
        except Exception as e:
            errors.append(f"Bundle error: {e}")
            dlg.after(0, _done)
            return

        unc = log_cfg.get("unc_path", "").strip()
        if unc:
            try:
                status_var.set(f"Copying to {unc}…")
                msg = _submit_to_unc(zip_ref[0], unc)
                results.append(msg)
            except Exception as e:
                errors.append(f"UNC error: {e}")

        smtp = log_cfg.get("smtp_host", "").strip()
        if smtp:
            try:
                status_var.set(f"Sending email via {smtp}…")
                msg = _submit_via_email(zip_ref[0], log_cfg)
                results.append(msg)
            except Exception as e:
                errors.append(f"Email error: {e}")

        if not unc and not smtp:
            results.append("No destinations configured in config.json log_submit section.")
            results.append("Bundle saved locally — open Logs folder to retrieve it.")

        dlg.after(0, _done)

    def _done():
        progress.stop(); dlg.destroy()
        summary = "\n".join(results)
        if errors:
            summary += "\n\nErrors:\n" + "\n".join(errors)
            messagebox.showwarning("Submit Logs — Partial", summary, parent=parent_window)
        else:
            messagebox.showinfo("Submit Logs — Done", summary, parent=parent_window)

    threading.Thread(target=_worker, daemon=True).start()


# ─────────────────────────────────────────────────────────────────────────────
# Memory log handler
# ─────────────────────────────────────────────────────────────────────────────
class _MemoryLogHandler(logging.Handler):
    _inst = None
    @classmethod
    def instance(cls):
        if cls._inst is None: cls._inst = cls()
        return cls._inst
    def __init__(self):
        super().__init__(); self.records = deque(maxlen=500); self._cbs = []
    def emit(self, record):
        msg = self.format(record); self.records.append(msg)
        for cb in self._cbs:
            try: cb(msg)
            except: pass
    def add_callback(self, fn): self._cbs.append(fn)

def _daily_log_namer(default_name):
    """TimedRotatingFileHandler produces 'netwatchpro.log.2026-11-21'. Rename that to
    'netwatchpro_2026-11-21.log' so it still matches the *.log globs used by the
    size/age purge and by Submit Logs (the old scheme was invisible to both)."""
    d, n = os.path.split(default_name)
    m = re.match(r"^(.*)\.log\.(\d{4}-\d{2}-\d{2})$", n)
    return os.path.join(d, f"{m.group(1)}_{m.group(2)}.log") if m else default_name

def _setup_logging(cfg):
    root = logging.getLogger("netwatchpro")
    root.setLevel(logging.DEBUG)
    # Close old handlers before dropping them — .clear() alone leaked a file handle
    # (and a syslog socket) every time Settings were applied.
    for h in list(root.handlers):
        root.removeHandler(h)
        if not isinstance(h, _MemoryLogHandler):
            try: h.close()
            except Exception: pass
    fmt = logging.Formatter(
        f"%(asctime)s [{_HOSTNAME}] [%(levelname)s] %(message)s",
        datefmt="%Y-%m-%d %H:%M:%S")
    if cfg["log_to_file"]:
        # One stable base filename + midnight rotation.  The previous code baked
        # today's date into the filename, so on a machine left running past midnight
        # new entries kept going into yesterday's file.
        fh = logging.handlers.TimedRotatingFileHandler(
            LOG_DIR / "netwatchpro.log", when="midnight", backupCount=0, encoding="utf-8")
        fh.namer = _daily_log_namer
        fh.setFormatter(fmt); root.addHandler(fh)
        _purge_logs_if_needed(cfg.get("log_max_mb", 50))
    if cfg["log_to_syslog"]:
        try:
            sl = logging.handlers.SysLogHandler(
                address=(cfg["syslog_host"], cfg["syslog_port"]))
            # Include hostname in syslog ident so receivers can filter per-host
            sl_fmt = logging.Formatter(
                f"NetWatchPro[{_HOSTNAME}]: %(asctime)s [%(levelname)s] %(message)s",
                datefmt="%Y-%m-%d %H:%M:%S")
            sl.setFormatter(sl_fmt); root.addHandler(sl)
        except Exception: pass
    root.addHandler(_MemoryLogHandler.instance())

# ─────────────────────────────────────────────────────────────────────────────
# Target state
# ─────────────────────────────────────────────────────────────────────────────
class TargetState:
    def __init__(self, cfg_entry, history_max=120):
        self.cfg = cfg_entry; self.host = cfg_entry["host"]
        self.label = cfg_entry["label"]; self.up = None
        self.latency_ms = None; self.history = deque(maxlen=history_max)
        self.down_events = []; self._down_start = None
        self.down_count = 0; self.last_up_ts = time.time()

    def update(self, latency_ms, global_mute, log):
        was_up = self.up
        if latency_ms is not None:
            self.latency_ms = latency_ms; self.history.append(latency_ms); self.up = True
            if was_up is False:
                dur = time.time() - self._down_start
                self.down_events.append({"start": self._down_start,
                                         "end": time.time(), "duration": dur})
                self._down_start = None; self.last_up_ts = time.time()
                log.warning(f"[{self.label}] UP after {_fmt_dur(dur)} | {latency_ms:.0f}ms")
                if not global_mute: _play_sound_def(self.cfg.get("sound_up"))
                return True
            elif was_up is None:
                self.last_up_ts = time.time(); return True
        else:
            self.latency_ms = None; self.up = False
            if was_up is True or was_up is None:
                self.down_count += 1; self._down_start = time.time()
                log.error(f"[{self.label}] DOWN #{self.down_count} at "
                          f"{datetime.datetime.now():%H:%M:%S}")
                if not global_mute: _play_sound_def(self.cfg.get("sound_down"))
                return True
        return False

    def uptime_since_last_down(self):
        return time.time() - self.last_up_ts if (self.up and self.last_up_ts) else 0.0

# ─────────────────────────────────────────────────────────────────────────────
# Monitor engine
# ─────────────────────────────────────────────────────────────────────────────
class MonitorEngine:
    def __init__(self, cfg):
        self.cfg = cfg; self.log = logging.getLogger("netwatchpro")
        self._stop = threading.Event(); self._ip_ts = 0
        self.public_ip = "..."; self.session_start = time.time()
        self.pub_states = [TargetState(t, cfg["latency_history_max"])
                           for t in cfg["public_targets"]]
        self.int_states = [TargetState(t, cfg["latency_history_max"])
                           for t in cfg["internal_targets"]]
        self.wan_online = None; self.wan_last_online = time.time()
        self.wan_disc_count = 0; self.wan_disc_events = []
        self._wan_down_start = None
        self.callbacks_tick = []; self.callbacks_wan = []

    def start(self):
        # Every run gets its OWN stop event, handed to its thread.  Previously Apply
        # Settings swapped self._stop for a fresh Event; the old thread then re-read
        # self._stop, saw the new (unset) event and never exited — each save leaked a
        # monitor thread and multiplied ping traffic and duplicate log entries.
        self._stop = threading.Event()
        self._t = threading.Thread(target=self._loop, args=(self._stop,),
                                   daemon=True, name="MonitorEngine")
        self._t.start()

    def stop(self, join_timeout=3.0):
        self._stop.set()
        t = getattr(self, "_t", None)
        if join_timeout and t is not None and t.is_alive() and t is not threading.current_thread():
            t.join(join_timeout)

    def _ping(self, host):
        try:
            d = ping3.ping(host, timeout=self.cfg["ping_timeout_sec"], unit="ms")
            if d and d > 0: return round(d, 1)
        except Exception: pass
        return None

    def _ping_many(self, hosts):
        """Ping every host in parallel -> {host: latency_ms or None}.
        Sequential pinging meant N dead targets cost N x timeout per cycle and delayed
        outage detection; now a cycle costs about one timeout regardless of N."""
        if not hosts: return {}
        with ThreadPoolExecutor(max_workers=min(len(hosts), 16)) as ex:
            return dict(zip(hosts, ex.map(self._ping, hosts)))

    def _loop(self, stop):
        last_purge = time.time()
        while not stop.is_set():
            try:
                self._poll_all()
                self._maybe_refresh_ip()
            except Exception as e:
                # One bad poll must not silently end monitoring for the rest of the session.
                self.log.error(f"Monitor loop error: {e!r}")
            for cb in self.callbacks_tick:
                try: cb()
                except Exception: pass
            # Size/age limits were only enforced at startup; keep enforcing on 24/7 machines.
            if time.time() - last_purge > 3600:
                last_purge = time.time()
                _purge_logs_if_needed(self.cfg.get("log_max_mb", 50))
            stop.wait(max(1, self.cfg["check_interval_sec"]))

    def _poll_all(self):
        pub  = list(self.pub_states); intl = list(self.int_states)   # snapshot: Apply Settings swaps these lists
        res  = self._ping_many(list({st.host for st in pub + intl}))
        self._poll_public(pub, res)
        self._poll_internal(intl, res)

    def _poll_public(self, pub, res):
        up_count = 0
        for st in pub:
            lat = res.get(st.host)
            st.update(lat, True, self.log)  # public target sounds disabled; WAN sounds handle alerts
            if st.up: up_count += 1
        was = self.wan_online; new = up_count > 0
        if new != was or was is None:
            self.wan_online = new
            if new:
                if was is False:
                    dur = time.time() - self._wan_down_start
                    self.wan_disc_events.append({"start": self._wan_down_start,
                                                  "end": time.time(), "duration": dur})
                    self._wan_down_start = None; self.wan_last_online = time.time()
                    self.log.warning(f"WAN ONLINE restored after {_fmt_dur(dur)}")
                    # Off-thread: the lookup can take up to 5 s and must not stall pinging
                    threading.Thread(target=self._refresh_public_ip, daemon=True).start()
                    _play_sound_def(self.cfg.get("wan_sound_online"))
                elif was is None:
                    self.wan_last_online = time.time(); self.log.info("WAN monitoring started")
                for cb in self.callbacks_wan:
                    try: cb(True)
                    except: pass
            else:
                if was is True or was is None:
                    self.wan_disc_count += 1; self._wan_down_start = time.time()
                    self.log.error(f"WAN OFFLINE – disconnect #{self.wan_disc_count}")
                    _play_sound_def(self.cfg.get("wan_sound_offline"))
                for cb in self.callbacks_wan:
                    try: cb(False)
                    except: pass

    def _poll_internal(self, intl, res):
        for st in intl:
            st.update(res.get(st.host), self.cfg.get("mute_all_internal", False), self.log)

    def _maybe_refresh_ip(self):
        if time.time() - self._ip_ts > self.cfg["ip_refresh_interval_sec"]:
            self._refresh_public_ip()

    def _refresh_public_ip(self):
        ip = "unavailable"
        try:
            r = requests.get("https://api.ipify.org?format=json", timeout=5)
            # Must parse as a real IP address: this string is shown in the UI and written
            # to the log, so never trust arbitrary text from the network there.
            ip = str(ipaddress.ip_address(str(r.json().get("ip", "")).strip()))
        except Exception:
            pass
        if ip != self.public_ip and ip != "unavailable":
            self.log.info(f"Public IP: {ip}")
        self.public_ip = ip
        self._ip_ts = time.time()

    def wan_uptime(self):
        return time.time() - self.wan_last_online if (self.wan_online and self.wan_last_online) else 0.0

    def best_public_latency(self):
        lats = [s.latency_ms for s in self.pub_states if s.latency_ms]
        return min(lats) if lats else None

    def wan_disc_log(self):
        lines = [f"{'#':<4} {'Start':<22} {'Duration':<14}", "─" * 42]
        for i, ev in enumerate(reversed(self.wan_disc_events[-60:]), 1):
            t = datetime.datetime.fromtimestamp(ev["start"]).strftime("%Y-%m-%d %H:%M:%S")
            lines.append(f"{i:<4} {t:<22} {_fmt_dur(ev['duration']):<14}")
        return "\n".join(lines)

# ─────────────────────────────────────────────────────────────────────────────
# NMEA helpers
# ─────────────────────────────────────────────────────────────────────────────
def _nmea_checksum_ok(sentence: str) -> bool:
    """Verify NMEA checksum: XOR of bytes between $ and * must equal the hex suffix."""
    try:
        if "*" not in sentence: return True   # no checksum field — accept
        body, chk = sentence.strip().lstrip("$").rsplit("*", 1)
        calc = 0
        for c in body: calc ^= ord(c)
        return calc == int(chk[:2], 16)
    except Exception:
        return False

def _parse_nmea_coord(value: str, hemi: str) -> float | None:
    """Convert NMEA ddmm.mmmm / dddmm.mmmm + hemisphere to decimal degrees."""
    try:
        if not value: return None
        dot = value.index(".")
        deg = float(value[:dot - 2])
        mins = float(value[dot - 2:])
        dd = deg + mins / 60.0
        if hemi in ("S", "W"): dd = -dd
        return round(dd, 6)
    except Exception:
        return None

class GpsState:
    """Holds the latest parsed GPS data from NMEA sentences."""
    def __init__(self):
        self.online       = None    # True / False / None(unknown)
        self.lat          = None    # float decimal degrees
        self.lon          = None    # float decimal degrees
        self.speed_knots  = None    # float
        self.heading      = None    # float degrees true
        self.altitude_m   = None    # float
        self.satellites   = None    # int
        self.fix_quality  = None    # 0=no fix, 1=GPS, 2=DGPS
        self.fix_type     = None    # "None" / "2D" / "3D"
        self.utc_time     = None    # "HH:MM:SS"
        self.device_id    = None    # from $PCPTI (e.g. "IBR900-236")
        self.last_rx      = 0.0     # time of last valid sentence of ANY kind (incl. $PCPTI)
        self.last_fix     = 0.0     # time of last sentence carrying a VALID position fix
        self._disc_count  = 0
        self._disc_events = []      # list of {"start":t,"end":t,"duration":s}
        self._down_start  = None

    def lat_str(self) -> str:
        if self.lat is None: return "—"
        d, m = divmod(abs(self.lat) * 60, 60)
        h = "N" if self.lat >= 0 else "S"
        return f"{int(d):02d}°{m:07.4f}' {h}"

    def lon_str(self) -> str:
        if self.lon is None: return "—"
        d, m = divmod(abs(self.lon) * 60, 60)
        h = "E" if self.lon >= 0 else "W"
        return f"{int(d):03d}°{m:07.4f}' {h}"

    def speed_mph(self) -> float | None:
        return round(self.speed_knots * 1.15078, 1) if self.speed_knots is not None else None

    def disc_log(self) -> str:
        lines = [f"{'#':<4} {'Start':<22} {'Duration':<14}", "─" * 42]
        for i, ev in enumerate(reversed(self._disc_events[-60:]), 1):
            t = datetime.datetime.fromtimestamp(ev["start"]).strftime("%Y-%m-%d %H:%M:%S")
            lines.append(f"{i:<4} {t:<22} {_fmt_dur(ev['duration']):<14}")
        return "\n".join(lines)


class GpsMonitor:
    """
    Listens on a UDP socket for NMEA sentences broadcast by the Cradlepoint router.
    Parses GGA, RMC, GSA, GSV, VTG (+ Cradlepoint's proprietary $PCPTI) into GpsState.
    Fires online/offline callbacks when GPS state transitions.

    GPS is "Online" only while the router is delivering a VALID POSITION FIX.  A router
    that is up and broadcasting but has no fix (RMC status V) is "Offline" — exactly what
    a dispatcher needs to know.  Runs entirely in a daemon thread.
    """
    _SEP_RE           = re.compile(r"\.\.\s*")   # Cradlepoint joins sentences with ".." not CR/LF
    _MAX_SENTENCES    = 16     # per datagram — bounds work done for any one packet
    _MAX_SENTENCE_LEN = 200    # NMEA 0183 max is 82; proprietary/extended sentences run a bit longer
    _BIND_RETRY_SEC   = 10     # how often to retry if another program owns the UDP port

    def __init__(self, cfg: dict):
        self.cfg      = cfg
        self.state    = GpsState()
        self.log      = logging.getLogger("netwatchpro")
        self._stop    = threading.Event()
        self._thread  = None
        self._started_at   = time.time()
        self._active_key   = None
        self._bad_cs_logged = set()
        self._rogue_logged  = set()
        self.callbacks_gps = []   # called with (online: bool) on state change

    @staticmethod
    def _key(cfg: dict):
        """The settings that require a restart of the listener (and a fresh state) if changed."""
        try:    port = int(cfg.get("gps_udp_port", 17335))
        except Exception: port = 17335
        return (bool(cfg.get("gps_enabled", True)), port, str(cfg.get("gps_source_ip", "") or "").strip())

    def start(self):
        # Fresh stop event per run, handed to the thread (see MonitorEngine.start for why).
        self._stop = threading.Event()
        self._started_at = time.time()
        self._active_key = self._key(self.cfg)
        self._thread = threading.Thread(target=self._run, args=(self._stop,),
                                        daemon=True, name="GpsMonitor")
        self._thread.start()

    def stop(self, join_timeout=2.5):
        self._stop.set()
        t = self._thread
        if join_timeout and t is not None and t.is_alive() and t is not threading.current_thread():
            t.join(join_timeout)

    def reconfigure(self, cfg: dict):
        """Hot-reload settings: stop the listener, apply, restart.  History is kept unless
        the port / source filter / enabled flag actually changed."""
        changed = self._key(cfg) != self._active_key
        self.stop()
        self.cfg = cfg
        if changed:
            self.state = GpsState()
        if cfg.get("gps_enabled", True):
            self.start()

    # ── Socket loop ──────────────────────────────────────────────────────────
    def _allowed_sources(self):
        """None = accept from anyone.  Otherwise a set of permitted sender IPs.
        If the setting is non-empty but contains no valid address we fail CLOSED
        (accept nothing) and say so, rather than silently accepting everyone."""
        tokens = [t for t in re.split(r"[,\s;]+", str(self.cfg.get("gps_source_ip", "") or "")) if t]
        if not tokens:
            return None
        out = set()
        for tok in tokens:
            try:    out.add(str(ipaddress.ip_address(tok)))
            except ValueError:
                self.log.error(f"GPS: invalid source IP in settings: {tok!r}")
        return out

    def _bind(self, port):
        sock = socket.socket(socket.AF_INET, socket.SOCK_DGRAM)
        try:
            sock.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)   # lets CAD share the port
            sock.setsockopt(socket.SOL_SOCKET, socket.SO_BROADCAST, 1)
            sock.bind(("", port))
            sock.settimeout(1.0)
            return sock
        except Exception:
            sock.close()
            raise

    def _run(self, stop):
        try:    port = int(self.cfg.get("gps_udp_port", 17335))
        except Exception: port = 17335
        try:    timeout = max(3, int(self.cfg.get("gps_timeout_sec", 10)))
        except Exception: timeout = 10
        allowed = self._allowed_sources()

        # Bind, retrying if another program currently owns the port.  While we can't
        # listen, GPS is (correctly) reported Offline once the timeout elapses.
        sock, err_logged = None, False
        while sock is None and not stop.is_set():
            try:
                sock = self._bind(port)
            except Exception as e:
                if not err_logged:
                    self.log.error(f"GPS: cannot listen on UDP port {port}: {e} (will keep retrying)")
                    err_logged = True
                self._check_offline(timeout)
                stop.wait(self._BIND_RETRY_SEC)
        if sock is None:
            return
        extra = f", accepting only {', '.join(sorted(allowed)) or 'nothing (invalid source list)'}" \
                if allowed is not None else ""
        self.log.info(f"GPS monitoring started on UDP port {port}{extra}")

        try:
            while not stop.is_set():
                data = addr = None
                try:
                    data, addr = sock.recvfrom(4096)
                except socket.timeout:
                    pass
                except OSError:
                    stop.wait(0.2)      # transient socket error — don't spin
                try:
                    if data:
                        self._handle_datagram(data, addr, allowed)
                    self._check_offline(timeout)
                except Exception as e:
                    self.log.debug(f"GPS loop error: {e!r}")
        finally:
            sock.close()

    def _handle_datagram(self, data: bytes, addr, allowed):
        src = addr[0] if addr else "?"
        if allowed is not None and src not in allowed:
            # Anyone on the LAN can send UDP to this port; this keeps spoofed "GPS Online"
            # packets out when the router's address is known.
            if src not in self._rogue_logged and len(self._rogue_logged) < 20:
                self._rogue_logged.add(src)
                self.log.warning(f"GPS: ignoring datagram from unexpected source {src}")
            return
        text = self._SEP_RE.sub("\n", data.decode("ascii", errors="ignore"))
        for raw in text.splitlines()[: self._MAX_SENTENCES]:
            raw = raw.strip()
            if not raw.startswith("$") or len(raw) > self._MAX_SENTENCE_LEN:
                continue
            if _nmea_checksum_ok(raw):
                self._parse(raw)
            else:
                typ = raw.split(",")[0].lstrip("$")
                if typ not in self._bad_cs_logged and len(self._bad_cs_logged) < 20:
                    self._bad_cs_logged.add(typ)
                    self.log.debug(f"GPS: checksum fail [{typ}]: {raw[:60]}")

    def _check_offline(self, timeout):
        st  = self.state
        now = time.time()
        ref = st.last_fix or self._started_at
        if now - ref > timeout and st.online is not False:
            if st.last_rx and now - st.last_rx <= timeout:
                why = "router is broadcasting but reports no GPS fix"
            elif st.last_rx:
                why = f"no data from router for {int(now - st.last_rx)}s"
            else:
                why = "no GPS data received"
            self._set_online(False, why)

    # ── Sentence parsing ─────────────────────────────────────────────────────
    def _parse(self, sentence: str):
        """Dispatch to per-sentence-type parsers."""
        try:
            fields = sentence.split(",")
            if not fields: return
            typ = fields[0].lstrip("$").upper()
            # Strip checksum from last field
            if "*" in fields[-1]:
                fields[-1] = fields[-1].split("*")[0]

            if   typ in ("GNGGA", "GPGGA", "GLGGA", "GAGGA"):
                self._parse_gga(fields)
            elif typ in ("GNRMC", "GPRMC", "GLRMC", "GARMC"):
                self._parse_rmc(fields)
            elif typ in ("GNGSA", "GPGSA", "GLGSA", "GAGSA"):
                self._parse_gsa(fields)
            elif typ in ("GNGSV", "GPGSV", "GLGSV", "GAGSV"):
                self._parse_gsv(fields)
            elif typ in ("GNVTG", "GPVTG", "GLVTG", "GAVTG"):
                self._parse_vtg(fields)
            elif typ == "PCPTI":
                self._parse_pcpti(fields)
        except Exception as e:
            self.log.debug(f"GPS parse error: {e} — sentence: {sentence[:60]}")

    @staticmethod
    def _hms(utc: str):
        utc = utc.strip()
        if len(utc) >= 6 and utc[:6].isdigit():
            return f"{utc[:2]}:{utc[2:4]}:{utc[4:6]}"
        return None

    def _mark_fix(self):
        """A sentence just confirmed a valid position."""
        now = time.time()
        self.state.last_rx  = now
        self.state.last_fix = now
        if self.state.online is not True:
            self._set_online(True)

    def _parse_gga(self, f):
        """GGA: fix data — lat, lon, fix quality, satellite count, altitude, UTC."""
        # $xGGA,hhmmss.ss,llll.ll,a,yyyyy.yy,a,q,nn,p.p,alt,M,geoid,M,dgps,ref*cs
        # idx:   0         1        2 3         4 5 6 7   8   9   10  11 12  ...
        if len(f) < 10: return
        self.state.last_rx = time.time()
        t = self._hms(f[1])
        if t: self.state.utc_time = t
        lat = _parse_nmea_coord(f[2], f[3])
        lon = _parse_nmea_coord(f[4], f[5])
        if lat is not None: self.state.lat = lat      # never overwrite a good position with "no data"
        if lon is not None: self.state.lon = lon
        try:    self.state.fix_quality = int(f[6].strip()) if f[6].strip() else 0
        except Exception: self.state.fix_quality = 0
        try:    self.state.satellites = int(f[7].strip()) if f[7].strip() else None
        except Exception: self.state.satellites = None
        try:    self.state.altitude_m = float(f[9].strip()) if f[9].strip() else None
        except Exception: self.state.altitude_m = None
        if (self.state.fix_quality or 0) > 0 and lat is not None and lon is not None:
            self._mark_fix()

    def _parse_rmc(self, f):
        """RMC: recommended minimum — status, speed, heading, UTC.
        Handles standard NMEA 2.3 (12 fields) and extended NMEA 4.1 (14 fields).
        f[12] = FAA mode indicator (A/D/E/N/S) in NMEA 4.1
        f[13] = nav status in NMEA 4.1 (informational; 'V' just means "not provided")
        """
        if len(f) < 9: return
        self.state.last_rx = time.time()
        status = f[2].strip().upper()   # A=active, V=void
        t = self._hms(f[1])
        if t: self.state.utc_time = t

        try:
            v = f[7].strip()
            self.state.speed_knots = float(v) if v else None
        except Exception:
            self.state.speed_knots = None
        try:
            v = f[8].strip()
            self.state.heading = float(v) if v else None
        except Exception:
            self.state.heading = None

        # NMEA 4.1 FAA mode: A=Autonomous, D=Differential, E=Estimated, N=Not valid, S=Simulated
        _faa_fix_quality = {"A": 1, "D": 2, "E": 6, "N": 0, "S": 0}
        _faa_fix_label   = {"A": "GPS", "D": "DGPS", "E": "Estimated", "N": "No fix", "S": "Simulated"}
        if len(f) >= 13:
            faa = f[12].strip().upper()
            if faa in _faa_fix_quality:
                self.state.fix_quality = _faa_fix_quality[faa]
                if self.state.fix_type not in ("2D", "3D"):
                    self.state.fix_type = _faa_fix_label.get(faa, "—")
                if faa == "N":
                    status = "V"          # receiver itself says the data is not valid

        if status == "A":
            lat = _parse_nmea_coord(f[3], f[4])
            lon = _parse_nmea_coord(f[5], f[6])
            if lat is not None: self.state.lat = lat
            if lon is not None: self.state.lon = lon
            if lat is not None and lon is not None:
                self._mark_fix()
        else:
            # Void fix — speed/heading are unreliable, don't show stale values
            self.state.speed_knots = None
            self.state.heading     = None

    def _parse_gsa(self, f):
        """GSA: DOP and active satellites — fix mode (2D/3D)."""
        # $xGSA,a,m,sv,sv,...,sv,pdop,hdop,vdop[,system]*cs
        # f[1] = selection mode (A=auto, M=manual);  f[2] = fix type: 1=none, 2=2D, 3=3D
        if len(f) < 3: return
        fix_map = {"1": "None", "2": "2D", "3": "3D"}
        raw = f[2].strip()
        if raw in fix_map:
            self.state.fix_type = fix_map[raw]
        if self.state.satellites is None:
            sats = [x.strip() for x in f[3:15] if x.strip()]
            if sats:
                self.state.satellites = len(sats)

    def _parse_gsv(self, f):
        """GSV: satellites in view — extract total satellite count."""
        # $xGSV,msgs,msgno,numsv,...*cs
        if len(f) < 4: return
        try:
            numsv = int(f[3].strip())
            if self.state.satellites is None or numsv > (self.state.satellites or 0):
                self.state.satellites = numsv
        except Exception:
            pass

    def _parse_vtg(self, f):
        """VTG: track made good and ground speed — heading and speed backup."""
        # $xVTG,hdg_true,T,hdg_mag,M,spd_knots,N,spd_kph,K[,mode]*cs
        if len(f) < 7: return
        try:
            v = f[1].strip()
            if v and self.state.heading is None:
                self.state.heading = float(v)
        except Exception:
            pass
        try:
            v = f[5].strip()  # speed in knots
            if v and self.state.speed_knots is None:
                self.state.speed_knots = float(v)
        except Exception:
            pass

    def _parse_pcpti(self, f):
        """Cradlepoint proprietary sentence: $PCPTI,<device_id>,<utc>,<utc2>*cs
        Identifies the transmitting router.  It proves the router is alive but says
        nothing about GPS validity, so it does NOT count as a fix (see _check_offline)."""
        # $PCPTI,IBR900-236,164201,164201*08
        if len(f) < 3: return
        self.state.last_rx = time.time()
        dev = f[1].strip()[:48]
        if dev and self.state.device_id != dev:
            self.log.info(f"GPS: Cradlepoint device identified: {dev}")
            self.state.device_id = dev
        if self.state.utc_time is None:
            t = self._hms(f[2])
            if t: self.state.utc_time = t

    # ── State transitions ────────────────────────────────────────────────────
    def _set_online(self, online: bool, reason: str = ""):
        st   = self.state
        prev = st.online
        st.online = online
        if online:
            if prev is False:
                started = st._down_start or time.time()
                dur = time.time() - started
                st._disc_events.append({"start": started, "end": time.time(), "duration": dur})
                st._down_start = None
                self.log.warning(f"GPS ONLINE restored after {_fmt_dur(dur)}")
                _play_sound_def(self.cfg.get("gps_sound_online"))
            else:
                self.log.info("GPS monitoring started — signal acquired")
        else:
            st._disc_count += 1
            st._down_start = st.last_fix or self._started_at   # outage began at the last good fix
            st.speed_knots = None
            st.heading     = None
            self.log.error(f"GPS OFFLINE – signal lost (#{st._disc_count})"
                           + (f" – {reason}" if reason else ""))
            _play_sound_def(self.cfg.get("gps_sound_offline"))
        for cb in self.callbacks_gps:
            try: cb(online)
            except Exception: pass


# ─────────────────────────────────────────────────────────────────────────────
# Helpers
# ─────────────────────────────────────────────────────────────────────────────
def _fmt_dur(sec):
    sec = int(sec); h, r = divmod(sec, 3600); m, s = divmod(r, 60)
    return f"{h}h {m}m {s}s" if h else (f"{m}m {s}s" if m else f"{s}s")

def _clr_lat(ms):
    if ms is None: return C["dim"]
    if ms < 60:    return C["green"]
    if ms < 150:   return C["amber"]
    return C["red"]

# ─────────────────────────────────────────────────────────────────────────────
# Icon generation – Option D "Monitor Eye"
# ─────────────────────────────────────────────────────────────────────────────
import math

def _draw_eye_icon(draw, size, online, latency=None):
    """
    Monitor Eye icon — v2.6 revision: larger iris fills more of the canvas,
    rounder eye shape, bolder crosshair, better visibility at 16-32px tray sizes.
    online=True  → green status dot, blue iris
    online=False → red status dot, dim iris
    """
    cx, cy = size // 2, size // 2

    # ── Palette ───────────────────────────────────────────────────────────────
    bg        = (10, 16, 26, 255)
    iris_fill = (18, 38, 62, 255)
    iris_ring = (26, 127, 196, 255) if online else (80, 24, 24, 255)
    eye_ring  = (26, 127, 196, 255) if online else (100, 30, 30, 255)
    dot_col   = (40, 200, 80, 255)  if online else (220, 50, 50, 255)
    cross_col = (40, 160, 220, 220) if online else (160, 50, 50, 220)

    # ── Outer eye oval — less squashed, 1px border padding ───────────────────
    pad = max(1, size // 32)
    ew  = size - 2 * pad
    eh  = int(ew * 0.65)          # taller than before (was 0.55)
    ex  = pad
    ey  = cy - eh // 2
    lw_eye = max(1, size // 18)   # bolder outline
    draw.ellipse([ex, ey, ex + ew, ey + eh], fill=bg, outline=eye_ring, width=lw_eye)

    # ── Iris — 0.42 of canvas (bumped from 0.36 in v2.7) ───────────────────────
    ir  = int(size * 0.42)
    lw_iris = max(2, size // 14)  # bolder ring
    draw.ellipse([cx - ir, cy - ir, cx + ir, cy + ir],
                 fill=iris_fill, outline=iris_ring, width=lw_iris)

    # ── Pupil ─────────────────────────────────────────────────────────────────
    pr = int(size * 0.16)
    draw.ellipse([cx - pr, cy - pr, cx + pr, cy + pr], fill=bg)

    # ── Crosshair — longer arms, bolder lines ─────────────────────────────────
    stub = int(size * 0.12)       # longer than before (was 0.08)
    lw_cross = max(1, size // 16) # bolder (was size//24)
    for dx, dy in [(0,-1),(0,1),(-1,0),(1,0)]:
        x0 = cx + dx * (pr + 1)
        y0 = cy + dy * (pr + 1)
        x1 = cx + dx * (pr + stub)
        y1 = cy + dy * (pr + stub)
        draw.line([x0, y0, x1, y1], fill=cross_col, width=lw_cross)

    # ── Status dot — larger, centered ────────────────────────────────────────
    dr = max(3, size // 12)       # bigger (was size//16)
    draw.ellipse([cx - dr, cy - dr, cx + dr, cy + dr], fill=dot_col)

    # ── Corner brackets on the eye bounding box ───────────────────────────────
    bx1 = ex + lw_eye; by1 = ey + lw_eye
    bx2 = ex + ew - lw_eye; by2 = ey + eh - lw_eye
    bl  = max(3, size // 8)       # longer arms (was size//10)
    blw = max(1, size // 16)
    bc  = iris_ring
    draw.line([bx1, by1 + bl, bx1, by1, bx1 + bl, by1], fill=bc, width=blw)
    draw.line([bx2 - bl, by1, bx2, by1, bx2, by1 + bl], fill=bc, width=blw)
    draw.line([bx1, by2 - bl, bx1, by2, bx1 + bl, by2], fill=bc, width=blw)
    draw.line([bx2 - bl, by2, bx2, by2, bx2, by2 - bl], fill=bc, width=blw)

    # ── Latency text overlay (only at ≥48px) ──────────────────────────────────
    if latency is not None and online and size >= 48:
        lbl = f"{int(latency)}"
        font_size = max(8, size // 6)
        try:    font = ImageFont.truetype("arial.ttf", font_size)
        except: font = ImageFont.load_default()
        bb = draw.textbbox((0, 0), lbl, font=font)
        tw, th = bb[2] - bb[0], bb[3] - bb[1]
        tx = cx - tw // 2
        ty = cy - th // 2
        draw.rectangle([tx - 2, ty - 1, tx + tw + 2, ty + th + 1], fill=(0,0,0,190))
        draw.text((tx, ty), lbl, fill=(255,255,255,240), font=font)


def _make_icon(online, latency=None):
    """96×96 tray icon — Monitor Eye (50% larger canvas than v2.6)."""
    size = 96
    img  = Image.new("RGBA", (size, size), (0, 0, 0, 0))
    draw = ImageDraw.Draw(img)
    _draw_eye_icon(draw, size, online, latency)
    return img


def _make_app_ico_path() -> Path:
    """
    Generate a multi-resolution .ico file (16/32/48/64/128/256) next to the
    script / EXE and return its Path.  Returns None on failure.
    """
    ico_path = APP_DIR / "NetWatchPro.ico"
    try:
        sizes  = [16, 32, 48, 64, 128, 256]
        frames = []
        for s in sizes:
            img  = Image.new("RGBA", (s, s), (0, 0, 0, 0))
            draw = ImageDraw.Draw(img)
            _draw_eye_icon(draw, s, online=True)   # icon = "online" state
            frames.append(img)
        # Save multi-resolution ICO
        frames[0].save(
            ico_path, format="ICO",
            sizes=[(s, s) for s in sizes],
            append_images=frames[1:],
        )
        return ico_path
    except Exception:
        return None

# ─────────────────────────────────────────────────────────────────────────────
# 3-dot vertical menu
# ─────────────────────────────────────────────────────────────────────────────
class DotMenu(tk.Frame):
    def __init__(self, parent, entries, **kw):
        super().__init__(parent, bg=kw.pop("bg", C["hdr"]), **kw)
        self._entries = entries; self._menu = None
        self._btn = tk.Label(self, text="⋮", bg=C["hdr"], fg=C["fg"],
                             font=("Consolas", 14, "bold"), cursor="hand2", padx=6, pady=0)
        self._btn.pack()
        self._btn.bind("<Button-1>", self._show_menu)
        self._btn.bind("<Enter>", lambda e: self._btn.config(fg=C["accent"]))
        self._btn.bind("<Leave>", lambda e: self._btn.config(fg=C["fg"]))

    def _show_menu(self, event=None):
        if self._menu:
            try: self._menu.destroy()
            except: pass
        m = tk.Toplevel(self); m.overrideredirect(True)
        m.configure(bg=C["db_border"]); m.attributes("-topmost", True); self._menu = m
        inner = tk.Frame(m, bg=C["panel"], padx=1, pady=1); inner.pack(fill="both", expand=True)
        for entry in self._entries:
            if entry is None:
                tk.Frame(inner, bg=C["dim"], height=1).pack(fill="x", padx=4, pady=2)
            else:
                lbl_txt, cmd = entry
                row = tk.Label(inner, text=lbl_txt, bg=C["panel"], fg=C["fg"],
                               font=FONTS["mono"], anchor="w", padx=14, pady=5, cursor="hand2")
                row.pack(fill="x")
                def _click(e, c=cmd, win=m):
                    win.destroy(); self._menu = None; c()
                row.bind("<Button-1>", _click)
                row.bind("<Enter>", lambda e, r=row: r.config(bg="#1a3a5a"))
                row.bind("<Leave>", lambda e, r=row: r.config(bg=C["panel"]))
        self.update_idletasks()
        x = self._btn.winfo_rootx(); y = self._btn.winfo_rooty() + self._btn.winfo_height()
        m.geometry(f"+{x}+{y}")
        m.bind("<FocusOut>", lambda e: self._close_menu()); m.focus_set()

    def _close_menu(self):
        if self._menu:
            try: self._menu.destroy()
            except: pass
            self._menu = None

# ─────────────────────────────────────────────────────────────────────────────
# About window
# ─────────────────────────────────────────────────────────────────────────────
class AboutWindow(tk.Toplevel):
    def __init__(self, parent):
        super().__init__(parent)
        self.title(f"About {APP_NAME}")
        self.configure(bg=C["bg"]); self.resizable(False, False); self.grab_set()
        self._build()

    def _build(self):
        tk.Frame(self, bg=C["accent"], height=4).pack(fill="x")
        body = tk.Frame(self, bg=C["bg"], padx=28, pady=20); body.pack(fill="both", expand=True)
        tk.Label(body, text="◉", bg=C["bg"], fg=C["accent"],
                 font=("Consolas", 32)).pack()
        tk.Label(body, text=APP_NAME, bg=C["bg"], fg=C["fg"],
                 font=("Consolas", 16, "bold")).pack(pady=(4, 0))
        tk.Label(body, text=f"Version {VERSION}", bg=C["bg"], fg=C["dim"],
                 font=FONTS["mono"]).pack()
        tk.Frame(body, bg=C["dim"], height=1).pack(fill="x", pady=14)
        lines = [
            ("Monitors your WAN connectivity and internal", C["dim"]),
            ("network hosts with per-target latency,",      C["dim"]),
            ("disconnect tracking, and configurable alerts.",C["dim"]),
            ("", C["bg"]),
            ("Public IP via ipify.org  ·  Ping via ping3",  C["dim"]),
            ("Tray via pystray  ·  Icons via Pillow",        C["dim"]),
            ("", C["bg"]),
            ("All data stays local. No telemetry.",          C["lbl"]),
        ]
        for txt, fg in lines:
            tk.Label(body, text=txt, bg=C["bg"], fg=fg, font=FONTS["mono"]).pack()
        tk.Frame(body, bg=C["dim"], height=1).pack(fill="x", pady=14)

        def _clickable_path(parent, prefix, path):
            f = tk.Frame(parent, bg=C["bg"]); f.pack()
            tk.Label(f, text=prefix, bg=C["bg"], fg=C["dim"], font=FONTS["small"]).pack(side="left")
            lbl = tk.Label(f, text=str(path), bg=C["bg"], fg=C["accent"],
                           font=FONTS["small"], cursor="hand2")
            lbl.pack(side="left")
            lbl.bind("<Button-1>", lambda e: os.startfile(str(path.parent if path.is_file() else path)))
            lbl.bind("<Enter>",    lambda e: lbl.config(fg=C["fg"]))
            lbl.bind("<Leave>",    lambda e: lbl.config(fg=C["accent"]))

        _clickable_path(body, "Config:  ", CONFIG_F)
        _clickable_path(body, "Logs:    ", LOG_DIR)

        tk.Button(body, text="Close", command=self.destroy,
                  bg=C["accent"], fg="white", relief="flat",
                  font=FONTS["mono10"], padx=20, pady=5, cursor="hand2").pack(pady=(18, 0))

# ─────────────────────────────────────────────────────────────────────────────
# Sound picker
# ─────────────────────────────────────────────────────────────────────────────
class SoundPickerFrame(tk.LabelFrame):
    def __init__(self, parent, label, sound_def, **kw):
        super().__init__(parent, text=label, bg=C["panel"], fg=C["lbl"],
                         font=FONTS["small"], relief="flat",
                         highlightbackground=C["accent"], highlightthickness=1, **kw)
        self._sd = dict(sound_def) if sound_def else _default_sound("None (silent)")
        self._build()

    def _build(self):
        row = tk.Frame(self, bg=C["panel"]); row.pack(fill="x", padx=6, pady=4)
        self._mute   = tk.BooleanVar(value=self._sd.get("mute", False))
        self._preset = tk.StringVar(value=self._sd.get("preset", "None (silent)"))
        tk.Checkbutton(row, text="Mute", variable=self._mute, bg=C["panel"], fg=C["lbl"],
                       selectcolor=C["bg"], activebackground=C["panel"], font=FONTS["small"],
                       command=self._on_change).pack(side="left")
        om = tk.OptionMenu(row, self._preset, *list(SOUND_PRESETS.keys()), command=self._on_preset)
        om.config(bg=C["bg"], fg=C["fg"], activebackground=C["accent"], relief="flat",
                  font=FONTS["small"], width=22, highlightthickness=0)
        om["menu"].config(bg=C["bg"], fg=C["fg"], activebackground=C["accent"], font=FONTS["small"])
        om.pack(side="left", padx=6)
        tk.Button(row, text="▶", command=self._test, bg=C["accent"], fg="white",
                  relief="flat", font=FONTS["small"], cursor="hand2", padx=4).pack(side="left")
        self._wav_row = tk.Frame(self, bg=C["panel"])
        self._wav_var = tk.StringVar(value=self._sd.get("wav", ""))
        tk.Entry(self._wav_row, textvariable=self._wav_var, bg=C["bg"], fg=C["fg"],
                 insertbackground=C["fg"], relief="flat", font=FONTS["small"],
                 width=32).pack(side="left", padx=(6, 2))
        tk.Button(self._wav_row, text="Browse…", command=self._browse, bg=C["panel"],
                  fg=C["lbl"], relief="flat", font=FONTS["small"], cursor="hand2").pack(side="left")
        self._toggle_wav()

    def _on_preset(self, _=None): self._toggle_wav(); self._on_change()
    def _toggle_wav(self):
        if self._preset.get() == "Custom audio file": self._wav_row.pack(fill="x", padx=6, pady=(0, 4))
        else: self._wav_row.pack_forget()
    def _browse(self):
        f = filedialog.askopenfilename(filetypes=[("Audio files", "*.wav *.mp3 *.aac"),
                                                   ("WAV", "*.wav"), ("MP3", "*.mp3"),
                                                   ("AAC", "*.aac"), ("All", "*.*")])
        if f: self._wav_var.set(f)
    def _on_change(self):
        self._sd = {"preset": self._preset.get(), "wav": self._wav_var.get(), "mute": self._mute.get()}
    def _test(self): _play_sound_def(self.get())
    def get(self): self._on_change(); return dict(self._sd)

# ─────────────────────────────────────────────────────────────────────────────
# Target editor dialog
# ─────────────────────────────────────────────────────────────────────────────
class TargetEditorDialog(tk.Toplevel):
    def __init__(self, parent, target_cfg, title="Edit Target", callback=None, show_sounds=True):
        super().__init__(parent)
        self.title(title); self.configure(bg=C["bg"]); self.resizable(False, False)
        self._callback = callback; self._t = dict(target_cfg)
        self._show_sounds = show_sounds; self._build(); self.grab_set()

    def _build(self):
        pad = {"padx": 10, "pady": 4}
        lkw = {"bg": C["bg"], "fg": C["lbl"], "font": FONTS["small"], "anchor": "w"}
        ekw = {"bg": C["panel"], "fg": C["fg"], "insertbackground": C["fg"],
               "relief": "flat", "font": FONTS["mono10"]}
        tk.Label(self, text="Label:", **lkw).pack(fill="x", **pad)
        self._lbl = tk.StringVar(value=self._t.get("label", ""))
        tk.Entry(self, textvariable=self._lbl, width=36, **ekw).pack(fill="x", **pad)
        tk.Label(self, text="Host / IP:", **lkw).pack(fill="x", **pad)
        self._host = tk.StringVar(value=self._t.get("host", ""))
        tk.Entry(self, textvariable=self._host, width=36, **ekw).pack(fill="x", **pad)
        if self._show_sounds:
            tk.Label(self, text="Sounds:", **lkw).pack(fill="x", padx=10, pady=(8, 2))
            self._spk_down = SoundPickerFrame(self, "DOWN / Unreachable",
                self._t.get("sound_down", _default_sound("Low beep (disconnect)")))
            self._spk_down.pack(fill="x", padx=10, pady=2)
            self._spk_up = SoundPickerFrame(self, "UP / Restored",
                self._t.get("sound_up", _default_sound("High beep (reconnect)")))
            self._spk_up.pack(fill="x", padx=10, pady=2)
        bf = tk.Frame(self, bg=C["bg"]); bf.pack(fill="x", padx=10, pady=10)
        tk.Button(bf, text="Save", command=self._save, bg="#2a8a5a", fg="white",
                  relief="flat", font=FONTS["mono10"], padx=14, pady=5, cursor="hand2").pack(side="right", padx=4)
        tk.Button(bf, text="Cancel", command=self.destroy, bg="#3a4a5a", fg="white",
                  relief="flat", font=FONTS["mono10"], padx=14, pady=5, cursor="hand2").pack(side="right")

    def _save(self):
        self._t.update({"label": self._lbl.get().strip(), "host": self._host.get().strip()})
        if self._show_sounds:
            self._t.update({"sound_down": self._spk_down.get(), "sound_up": self._spk_up.get()})
        if self._callback: self._callback(dict(self._t))
        self.destroy()

# ─────────────────────────────────────────────────────────────────────────────
# Target list panel
# ─────────────────────────────────────────────────────────────────────────────
class TargetListPanel(tk.Frame):
    def __init__(self, parent, targets, default_fn, title="Targets", show_sounds=True, **kw):
        super().__init__(parent, bg=C["bg"], **kw)
        self._targets = [dict(t) for t in targets]; self._default_fn = default_fn
        self._title = title; self._show_sounds = show_sounds; self._build()

    def _build(self):
        hdr = tk.Frame(self, bg=C["bg"]); hdr.pack(fill="x", pady=(6, 2))
        tk.Label(hdr, text=self._title, bg=C["bg"], fg=C["lbl"],
                 font=FONTS["h"]).pack(side="left", padx=6)
        tk.Button(hdr, text="+ Add", command=self._add, bg=C["accent"], fg="white",
                  relief="flat", font=FONTS["small"], cursor="hand2", padx=6).pack(side="right", padx=4)
        if self._show_sounds:
            cols = ("Label", "Host", "Down Sound", "Up Sound")
            col_widths = (120, 130, 150, 150)
        else:
            cols = ("Label", "Host")
            col_widths = (200, 300)
        st = ttk.Style()
        st.configure("TL.Treeview", background=C["panel"], foreground=C["fg"],
                     fieldbackground=C["panel"], rowheight=24, font=FONTS["small"])
        st.configure("TL.Treeview.Heading", background="#1a3a5a", foreground=C["lbl"], font=FONTS["h"])
        st.map("TL.Treeview", background=[("selected", "#2a5a8a")])
        self._tree = ttk.Treeview(self, columns=cols, show="headings", height=6, style="TL.Treeview")
        for c, w in zip(cols, col_widths):
            self._tree.heading(c, text=c); self._tree.column(c, width=w, anchor="w")
        self._tree.pack(fill="both", expand=True, padx=6, pady=2)
        self._tree.bind("<Double-1>", lambda e: self._edit())
        br = tk.Frame(self, bg=C["bg"]); br.pack(fill="x", padx=6, pady=(2, 6))
        for txt, cmd, bg in [("Edit", self._edit, "#1a3a5a"), ("Delete", self._delete, "#5a2a2a"),
                              ("▲", lambda: self._move(-1), "#2a3a4a"),
                              ("▼", lambda: self._move(1),  "#2a3a4a")]:
            tk.Button(br, text=txt, command=cmd, bg=bg, fg="white", relief="flat",
                      font=FONTS["small"], cursor="hand2", padx=6).pack(side="left", padx=2)
        self._refresh_tree()

    def _refresh_tree(self):
        for r in self._tree.get_children(): self._tree.delete(r)
        for t in self._targets:
            if self._show_sounds:
                sd = t.get("sound_down", {}).get("preset", "—"); su = t.get("sound_up", {}).get("preset", "—")
                if t.get("sound_down", {}).get("mute"): sd = "🔇 " + sd
                if t.get("sound_up",   {}).get("mute"): su = "🔇 " + su
                self._tree.insert("", "end", values=(t["label"], t["host"], sd, su))
            else:
                self._tree.insert("", "end", values=(t["label"], t["host"]))

    def _selected_idx(self):
        sel = self._tree.selection(); return self._tree.index(sel[0]) if sel else None

    def _add(self):
        new = self._default_fn("New Target", "0.0.0.0")
        def _cb(t): self._targets.append(t); self._refresh_tree()
        TargetEditorDialog(self, new, "Add Target", callback=_cb, show_sounds=self._show_sounds)

    def _edit(self):
        idx = self._selected_idx()
        if idx is None: return
        def _cb(t): self._targets[idx] = t; self._refresh_tree()
        TargetEditorDialog(self, self._targets[idx], "Edit Target", callback=_cb, show_sounds=self._show_sounds)

    def _delete(self):
        idx = self._selected_idx()
        if idx is None: return
        if len(self._targets) <= 1:
            messagebox.showwarning("Cannot delete", "Keep at least one target.", parent=self); return
        if messagebox.askyesno("Delete", f"Remove '{self._targets[idx]['label']}'?", parent=self):
            del self._targets[idx]; self._refresh_tree()

    def _move(self, delta):
        idx = self._selected_idx()
        if idx is None: return
        ni = idx + delta
        if 0 <= ni < len(self._targets):
            self._targets[idx], self._targets[ni] = self._targets[ni], self._targets[idx]
            self._refresh_tree()
            ch = self._tree.get_children()
            if 0 <= ni < len(ch): self._tree.selection_set(ch[ni])

    def get(self): return [dict(t) for t in self._targets]

# ─────────────────────────────────────────────────────────────────────────────
# Settings window
# ─────────────────────────────────────────────────────────────────────────────
class SettingsWindow(tk.Toplevel):
    def __init__(self, parent, cfg, on_save):
        super().__init__(parent); self.cfg = cfg; self.on_save = on_save
        self.title(f"{APP_NAME} – Settings")
        self.configure(bg=C["bg"]); self.geometry("680x580"); self.resizable(True, True)
        self._build()

    def _build(self):
        nb = ttk.Notebook(self); nb.pack(fill="both", expand=True, padx=10, pady=10)
        st = ttk.Style(); st.theme_use("clam")
        st.configure("TNotebook", background=C["bg"], borderwidth=0)
        st.configure("TNotebook.Tab", background=C["panel"], foreground=C["dim"],
                     padding=[12, 5], font=FONTS["small"])
        st.map("TNotebook.Tab", background=[("selected", "#1a3a5a")],
               foreground=[("selected", C["fg"])])
        st.configure("TFrame", background=C["bg"])
        for tab_name, build_fn in [("General",          self._build_general),
                                    ("Public Targets",   self._build_pub),
                                    ("Internal Targets", self._build_int),
                                    ("GPS",              self._build_gps),
                                    ("Logging",          self._build_log),
                                    ("Startup",          self._build_startup)]:
            f = ttk.Frame(nb); nb.add(f, text=tab_name); build_fn(f)
        bar = tk.Frame(self, bg=C["bg"]); bar.pack(fill="x", padx=10, pady=(0, 10))
        tk.Button(bar, text="Save & Apply", command=self._save, bg="#2a8a5a", fg="white",
                  relief="flat", font=FONTS["mono10"], padx=16, pady=6,
                  cursor="hand2").pack(side="right", padx=4)
        tk.Button(bar, text="Cancel", command=self.destroy, bg="#3a4a5a", fg="white",
                  relief="flat", font=FONTS["mono10"], padx=16, pady=6,
                  cursor="hand2").pack(side="right")

    def _lrow(self, parent, label, var, width=14):
        f = tk.Frame(parent, bg=C["bg"]); f.pack(fill="x", padx=10, pady=3)
        tk.Label(f, text=label, bg=C["bg"], fg=C["lbl"], font=FONTS["small"],
                 anchor="w", width=30).pack(side="left")
        tk.Entry(f, textvariable=var, width=width, bg=C["panel"], fg=C["fg"],
                 insertbackground=C["fg"], relief="flat", font=FONTS["mono10"]).pack(side="left", padx=4)

    def _chk(self, parent, text, var):
        f = tk.Frame(parent, bg=C["bg"]); f.pack(fill="x", padx=10, pady=3)
        tk.Checkbutton(f, text=text, variable=var, bg=C["bg"], fg=C["lbl"],
                       selectcolor=C["panel"], activebackground=C["bg"],
                       font=FONTS["small"]).pack(side="left")

    def _sect(self, parent, text):
        tk.Label(parent, text=text, bg=C["bg"], fg=C["accent"],
                 font=FONTS["h"]).pack(anchor="w", padx=10, pady=(12, 4))

    def _build_general(self, f):
        self._interval = tk.StringVar(value=str(self.cfg["check_interval_sec"]))
        self._timeout  = tk.StringVar(value=str(self.cfg["ping_timeout_sec"]))
        self._ip_ref   = tk.StringVar(value=str(self.cfg["ip_refresh_interval_sec"]))
        self._mute_pub = tk.BooleanVar(value=self.cfg.get("mute_all_public", False))
        self._mute_int = tk.BooleanVar(value=self.cfg.get("mute_all_internal", False))
        self._sect(f, "Global Settings")
        self._lrow(f, "Check interval (sec):", self._interval)
        self._lrow(f, "Ping timeout (sec):", self._timeout)
        self._lrow(f, "IP refresh interval (sec):", self._ip_ref)
        self._sect(f, "WAN (Internet) Status Sounds")
        tk.Label(f, text="Plays when the WAN goes offline or comes back online.",
                 bg=C["bg"], fg=C["dim"], font=FONTS["small"]).pack(anchor="w", padx=12, pady=(0,4))
        self._wan_snd_off = SoundPickerFrame(
            f, "WAN Offline (disconnect)",
            self.cfg.get("wan_sound_offline", _default_sound("Descending (offline)")))
        self._wan_snd_off.pack(fill="x", padx=10, pady=2)
        self._wan_snd_on = SoundPickerFrame(
            f, "WAN Online (reconnect)",
            self.cfg.get("wan_sound_online", _default_sound("Ascending (online)")))
        self._wan_snd_on.pack(fill="x", padx=10, pady=2)
        self._sect(f, "Global Mutes")
        self._chk(f, "Mute ALL Internal group sounds", self._mute_int)

    def _build_pub(self, f):
        tk.Label(f, text="PUBLIC GROUP – determines WAN online/offline state",
                 bg=C["bg"], fg=C["accent"], font=FONTS["h"]).pack(anchor="w", padx=10, pady=(8, 2))
        tk.Label(f, text="If ANY target responds → WAN is Online.  Tracks uptime & disconnect events.",
                 bg=C["bg"], fg=C["dim"], font=FONTS["small"]).pack(anchor="w", padx=10, pady=(0, 6))
        self._pub_panel = TargetListPanel(f, self.cfg["public_targets"], _default_pub_target, show_sounds=False)
        self._pub_panel.pack(fill="both", expand=True, padx=4)

    def _build_int(self, f):
        tk.Label(f, text="INTERNAL GROUP – independent host monitoring",
                 bg=C["bg"], fg=C["accent"], font=FONTS["h"]).pack(anchor="w", padx=10, pady=(8, 2))
        tk.Label(f, text="Any public or private IP/hostname.  Each target has its own alert sounds.",
                 bg=C["bg"], fg=C["dim"], font=FONTS["small"]).pack(anchor="w", padx=10, pady=(0, 6))
        self._int_panel = TargetListPanel(f, self.cfg["internal_targets"], _default_int_target)
        self._int_panel.pack(fill="both", expand=True, padx=4)

    def _build_gps(self, f):
        self._gps_enabled = tk.BooleanVar(value=self.cfg.get("gps_enabled", True))
        self._gps_port    = tk.StringVar(value=str(self.cfg.get("gps_udp_port", 17335)))
        self._gps_timeout = tk.StringVar(value=str(self.cfg.get("gps_timeout_sec", 10)))

        self._sect(f, "GPS Reception")
        self._chk(f, "Enable GPS monitoring (NMEA over UDP)", self._gps_enabled)
        self._lrow(f, "UDP listen port:", self._gps_port, width=8)
        self._lrow(f, "Offline timeout (sec):", self._gps_timeout, width=8)
        self._gps_src = tk.StringVar(value=self.cfg.get("gps_source_ip", ""))
        self._lrow(f, "Only accept from IP:", self._gps_src, width=24)
        tk.Label(f, text="GPS Offline fires when the router stops delivering a valid position\n"
                         "fix for the timeout period.  Enter the Cradlepoint's IP (comma-separate\n"
                         "several) to ignore GPS data from any other device; blank accepts all.",
                 bg=C["bg"], fg=C["dim"], font=FONTS["small"],
                 justify="left").pack(anchor="w", padx=12, pady=(0, 4))

        self._sect(f, "GPS Status Sounds")
        tk.Label(f, text="Plays when GPS signal is acquired or lost.",
                 bg=C["bg"], fg=C["dim"], font=FONTS["small"]).pack(anchor="w", padx=12, pady=(0,4))
        self._gps_snd_off = SoundPickerFrame(
            f, "GPS Offline (signal lost)",
            self.cfg.get("gps_sound_offline", _default_sound("Descending (offline)")))
        self._gps_snd_off.pack(fill="x", padx=10, pady=2)
        self._gps_snd_on = SoundPickerFrame(
            f, "GPS Online (signal acquired)",
            self.cfg.get("gps_sound_online", _default_sound("Ascending (online)")))
        self._gps_snd_on.pack(fill="x", padx=10, pady=2)

    def _build_log(self, f):
        self._log_file   = tk.BooleanVar(value=self.cfg["log_to_file"])
        self._log_syslog = tk.BooleanVar(value=self.cfg["log_to_syslog"])
        self._sl_host    = tk.StringVar(value=self.cfg["syslog_host"])
        self._sl_port    = tk.StringVar(value=str(self.cfg["syslog_port"]))
        self._log_max    = tk.StringVar(value=str(self.cfg.get("log_max_mb", 50)))
        self._sect(f, "Local File Logging")
        self._chk(f, "Enable local log files", self._log_file)
        pf = tk.Frame(f, bg=C["bg"]); pf.pack(fill="x", padx=10, pady=(0, 4))
        path_lbl = tk.Label(pf, text=str(LOG_DIR), bg=C["bg"], fg=C["accent"],
                            font=FONTS["small"], cursor="hand2", anchor="w")
        path_lbl.pack(side="left", padx=(20, 0))
        path_lbl.bind("<Button-1>", lambda e: os.startfile(str(LOG_DIR)))
        path_lbl.bind("<Enter>", lambda e: path_lbl.config(fg=C["fg"]))
        path_lbl.bind("<Leave>", lambda e: path_lbl.config(fg=C["accent"]))
        used = _log_dir_bytes(); max_mb = self.cfg.get("log_max_mb", 50); max_bytes = max_mb * 1048576
        usage_txt = f"Used: {_fmt_bytes(used)}"
        if max_mb > 0: usage_txt += f"  /  Limit: {max_mb} MB  ({used*100//max_bytes if max_bytes else 0}%)"
        else:          usage_txt += "  /  No limit"
        self._usage_lbl = tk.Label(f, text=usage_txt, bg=C["bg"], fg=C["dim"], font=FONTS["small"])
        self._usage_lbl.pack(anchor="w", padx=30, pady=(0, 4))
        self._lrow(f, "Max log storage (MB, 0=unlimited):", self._log_max, width=8)
        pr_f = tk.Frame(f, bg=C["bg"]); pr_f.pack(fill="x", padx=10, pady=2)
        tk.Button(pr_f, text="Purge oldest logs now", command=self._purge_now,
                  bg="#5a3a1a", fg="white", relief="flat", font=FONTS["small"],
                  cursor="hand2", padx=8, pady=3).pack(side="left")

        # ── Submit Logs button ────────────────────────────────────────────
        self._sect(f, "Submit Logs")
        sub_f = tk.Frame(f, bg=C["bg"]); sub_f.pack(fill="x", padx=10, pady=2)
        self._submit_btn = tk.Button(
            sub_f, text="📤  Submit Logs Now",
            command=self._do_submit_logs,
            bg=C["accent"], fg="white", relief="flat",
            font=FONTS["mono10"], cursor="hand2", padx=12, pady=5)
        self._submit_btn.pack(side="left")
        tk.Label(sub_f,
                 text="  Bundle saved to logs\\ regardless of destination",
                 bg=C["bg"], fg=C["dim"], font=FONTS["small"]).pack(side="left", padx=8)

        self._sect(f, "Syslog (UDP)")
        self._chk(f, "Forward logs to syslog server", self._log_syslog)
        self._lrow(f, "Syslog host:", self._sl_host)
        self._lrow(f, "Syslog port:", self._sl_port, width=8)

    def _purge_now(self):
        try: max_mb = int(self._log_max.get())
        except: max_mb = 50
        if max_mb <= 0: max_mb = 1
        _purge_logs_if_needed(max_mb)
        self._usage_lbl.config(text=f"Used: {_fmt_bytes(_log_dir_bytes())}  (after purge)")

    def _do_submit_logs(self):
        """Disable button, run submit_logs(), re-enable when done."""
        self._submit_btn.config(state="disabled", text="Working…")
        def _after():
            try: self._submit_btn.config(state="normal", text="📤  Submit Logs Now")
            except: pass
        # submit_logs shows its own progress dialog and result message
        submit_logs(self.cfg, parent_window=self)
        self.after(500, _after)

    def _build_startup(self, f):
        self._autostart = tk.BooleanVar(value=_get_autostart())
        self._sect(f, "Windows Autostart")
        self._chk(f, "Launch on Windows login (HKCU Run registry key)", self._autostart)
        tk.Label(f, text="Tip: use NetWatchPro.pyw to launch without a console window.",
                 bg=C["bg"], fg=C["dim"], font=FONTS["small"]).pack(anchor="w", padx=12, pady=(0, 4))
        self._sect(f, "Windows Service (survives logout)")
        tk.Label(f, text="Requires NSSM (nssm.cc) on PATH",
                 bg=C["bg"], fg=C["dim"], font=FONTS["small"]).pack(anchor="w", padx=10, pady=(0, 6))
        bf = tk.Frame(f, bg=C["bg"]); bf.pack(anchor="w", padx=10)
        tk.Button(bf, text="Install as Windows Service", command=_install_as_service,
                  bg="#2a5a8a", fg="white", relief="flat", font=FONTS["small"],
                  cursor="hand2", padx=10, pady=4).pack(side="left", padx=(0, 8))
        tk.Button(bf, text="Uninstall Service", command=_uninstall_service,
                  bg="#5a2a2a", fg="white", relief="flat", font=FONTS["small"],
                  cursor="hand2", padx=10, pady=4).pack(side="left")

    def _save(self):
        try:
            self.cfg.update({
                "check_interval_sec":      max(1, int(self._interval.get())),
                "ping_timeout_sec":        float(self._timeout.get()),
                "ip_refresh_interval_sec": int(self._ip_ref.get()),
                "mute_all_public":         self._mute_pub.get(),
                "mute_all_internal":       self._mute_int.get(),
                "wan_sound_offline":       self._wan_snd_off.get(),
                "wan_sound_online":        self._wan_snd_on.get(),
                "gps_enabled":             self._gps_enabled.get(),
                "gps_udp_port":            int(self._gps_port.get()),
                "gps_timeout_sec":         int(self._gps_timeout.get()),
                "gps_source_ip":           self._gps_src.get().strip(),
                "gps_sound_offline":       self._gps_snd_off.get(),
                "gps_sound_online":        self._gps_snd_on.get(),
                "log_to_file":             self._log_file.get(),
                "log_to_syslog":           self._log_syslog.get(),
                "syslog_host":             self._sl_host.get().strip(),
                "syslog_port":             int(self._sl_port.get()),
                "log_max_mb":              int(self._log_max.get()),
                "public_targets":          self._pub_panel.get(),
                "internal_targets":        self._int_panel.get(),
            })
            _sanitize_config(self.cfg)       # clamp out-of-range values (e.g. interval 0, port 99999)
            _save_config(self.cfg)
            _set_autostart(self._autostart.get())
            _purge_logs_if_needed(self.cfg.get("log_max_mb", 50))
            self.on_save()
            self.destroy()
        except ValueError as e:
            messagebox.showerror("Invalid value", str(e), parent=self)

# ─────────────────────────────────────────────────────────────────────────────
# Deskband window
# ─────────────────────────────────────────────────────────────────────────────
class DeskbandWindow(tk.Toplevel):
    PILL_PAD_X = 10
    PILL_PAD_Y = 6

    def __init__(self, parent, engine, on_close, layout="row"):
        super().__init__(parent)
        self.engine = engine; self._on_close = on_close
        self._layout = layout; self._pills = {}
        self._drag_x = 0; self._drag_y = 0
        self.overrideredirect(True)
        self.attributes("-topmost", True)
        self.configure(bg=C["db_bg"])
        self._build()
        self._position_top_right()
        engine.callbacks_tick.append(self._schedule_update)
        self.after(400, self._update)

    # ── Build ─────────────────────────────────────────────────────────────────
    def _build(self):
        border = tk.Frame(self, bg=C["db_border"], padx=1, pady=1)
        border.pack(fill="both", expand=True)
        inner = tk.Frame(border, bg=C["db_bg"])
        inner.pack(fill="both", expand=True)
        # Bind drag to the outer frames only (NOT to interactive buttons/labels with handlers)
        self._bind_drag(border, inner)
        if self._layout == "row":
            self._build_row(inner)
        else:
            self._build_col(inner)

    def _build_row(self, parent):
        # ── WAN pill ──
        wan_f = tk.Frame(parent, bg=C["db_bg"], padx=self.PILL_PAD_X, pady=self.PILL_PAD_Y)
        wan_f.pack(side="left")
        self._wan_dot = tk.Label(wan_f, text="●", bg=C["db_bg"], fg=C["dim"],
                                  font=("Consolas", 11, "bold"))
        self._wan_dot.pack(side="left")
        self._wan_lbl = tk.Label(wan_f, text="…", bg=C["db_bg"], fg=C["dim"], font=FONTS["db"])
        self._wan_lbl.pack(side="left", padx=(3, 0))
        # Drag on WAN area (no click handler needed here)
        self._bind_drag(wan_f, self._wan_dot, self._wan_lbl)

        tk.Frame(parent, bg=C["db_border"], width=1).pack(side="left", fill="y", pady=4)

        # ── Internal pills ──
        self._pills_frame = tk.Frame(parent, bg=C["db_bg"])
        self._pills_frame.pack(side="left", fill="y")
        self._bind_drag(self._pills_frame)
        self._rebuild_pills_row()

        # ── Controls – built LAST so they pack to the right correctly ──
        # Use tk.Button so they get proper focus and click handling
        ctrl = tk.Frame(parent, bg=C["db_bg"], padx=6, pady=self.PILL_PAD_Y)
        ctrl.pack(side="right")

        # Restore (⊡) button
        self._restore_btn = tk.Label(ctrl, text="⊡", bg=C["db_bg"], fg=C["dim"],
                                      font=("Consolas", 10), cursor="hand2")
        self._restore_btn.pack(side="left", padx=(0, 3))
        self._restore_btn.bind("<Button-1>", lambda e: self._restore_main())
        self._restore_btn.bind("<Enter>",    lambda e: self._restore_btn.config(fg=C["accent"]))
        self._restore_btn.bind("<Leave>",    lambda e: self._restore_btn.config(fg=C["dim"]))

        # Close (✕) button
        self._close_btn = tk.Label(ctrl, text="✕", bg=C["db_bg"], fg=C["dim"],
                                    font=("Consolas", 9), cursor="hand2")
        self._close_btn.pack(side="left")
        self._close_btn.bind("<Button-1>", lambda e: self._close())
        self._close_btn.bind("<Enter>",    lambda e: self._close_btn.config(fg=C["red"]))
        self._close_btn.bind("<Leave>",    lambda e: self._close_btn.config(fg=C["dim"]))

        # NOTE: Do NOT bind drag to ctrl or its children — that would eat the Button-1 clicks

    def _build_col(self, parent):
        # ── WAN row ──
        wan_f = tk.Frame(parent, bg=C["db_bg"], padx=self.PILL_PAD_X, pady=self.PILL_PAD_Y)
        wan_f.pack(fill="x")
        self._wan_dot = tk.Label(wan_f, text="●", bg=C["db_bg"], fg=C["dim"],
                                  font=("Consolas", 11, "bold"))
        self._wan_dot.pack(side="left")
        self._wan_lbl = tk.Label(wan_f, text="…", bg=C["db_bg"], fg=C["dim"], font=FONTS["db"])
        self._wan_lbl.pack(side="left", padx=(3, 0))
        self._bind_drag(wan_f, self._wan_dot, self._wan_lbl)

        # Controls in wan row, right side
        ctrl = tk.Frame(wan_f, bg=C["db_bg"]); ctrl.pack(side="right")

        self._restore_btn = tk.Label(ctrl, text="⊡", bg=C["db_bg"], fg=C["dim"],
                                      font=("Consolas", 9), cursor="hand2")
        self._restore_btn.pack(side="left")
        self._restore_btn.bind("<Button-1>", lambda e: self._restore_main())
        self._restore_btn.bind("<Enter>",    lambda e: self._restore_btn.config(fg=C["accent"]))
        self._restore_btn.bind("<Leave>",    lambda e: self._restore_btn.config(fg=C["dim"]))

        self._close_btn = tk.Label(ctrl, text="✕", bg=C["db_bg"], fg=C["dim"],
                                    font=("Consolas", 9), cursor="hand2")
        self._close_btn.pack(side="left", padx=(3, 0))
        self._close_btn.bind("<Button-1>", lambda e: self._close())
        self._close_btn.bind("<Enter>",    lambda e: self._close_btn.config(fg=C["red"]))
        self._close_btn.bind("<Leave>",    lambda e: self._close_btn.config(fg=C["dim"]))

        tk.Frame(parent, bg=C["db_border"], height=1).pack(fill="x", padx=4)

        self._pills_frame = tk.Frame(parent, bg=C["db_bg"])
        self._pills_frame.pack(fill="x")
        self._bind_drag(self._pills_frame)
        self._rebuild_pills_col()

    def _rebuild_pills_row(self):
        for w in self._pills_frame.winfo_children(): w.destroy()
        self._pills.clear()
        for st in self.engine.int_states:
            pf = tk.Frame(self._pills_frame, bg=C["db_bg"], padx=8, pady=self.PILL_PAD_Y)
            pf.pack(side="left")
            tk.Frame(pf, bg=C["db_border"], width=1).pack(side="left", fill="y", pady=2, padx=(0, 6))
            dot = tk.Label(pf, text="●", bg=C["db_bg"], fg=C["dim"], font=("Consolas", 9, "bold"))
            dot.pack(side="left")
            lbl = tk.Label(pf, text=st.label, bg=C["db_bg"], fg=C["dim"], font=FONTS["db_sm"])
            lbl.pack(side="left", padx=(3, 0))
            self._pills[st.host] = (pf, dot, lbl)
            self._bind_drag(pf, dot, lbl)

    def _rebuild_pills_col(self):
        for w in self._pills_frame.winfo_children(): w.destroy()
        self._pills.clear()
        for st in self.engine.int_states:
            pf = tk.Frame(self._pills_frame, bg=C["db_bg"], padx=self.PILL_PAD_X, pady=3)
            pf.pack(fill="x")
            dot = tk.Label(pf, text="●", bg=C["db_bg"], fg=C["dim"], font=("Consolas", 9, "bold"))
            dot.pack(side="left")
            lbl = tk.Label(pf, text=st.label, bg=C["db_bg"], fg=C["dim"], font=FONTS["db_sm"])
            lbl.pack(side="left", padx=(4, 0))
            self._pills[st.host] = (pf, dot, lbl)
            self._bind_drag(pf, dot, lbl)

    # ── Drag — only binds to containers, never to buttons ─────────────────────
    def _bind_drag(self, *widgets):
        for w in widgets:
            w.bind("<ButtonPress-1>", self._drag_start)
            w.bind("<B1-Motion>",     self._drag_motion)

    def _drag_start(self, event):
        self._drag_x = event.x_root - self.winfo_x()
        self._drag_y = event.y_root - self.winfo_y()

    def _drag_motion(self, event):
        x = event.x_root - self._drag_x
        y = event.y_root - self._drag_y
        self.geometry(f"+{x}+{y}")

    def _position_top_right(self):
        self.update_idletasks()
        sw = self.winfo_screenwidth()
        w  = self.winfo_reqwidth()
        self.geometry(f"+{sw - w - 20}+30")

    # ── Update ────────────────────────────────────────────────────────────────
    def _schedule_update(self):
        try: self.after(0, self._update)
        except: pass

    def _update(self):
        eng = self.engine
        if eng.wan_online is True:
            self._wan_dot.config(fg=C["green"]); self._wan_lbl.config(text="Online", fg=C["green"])
        elif eng.wan_online is False:
            self._wan_dot.config(fg=C["red"]); self._wan_lbl.config(text="Offline", fg=C["red"])
        else:
            self._wan_dot.config(fg=C["amber"]); self._wan_lbl.config(text="…", fg=C["amber"])
        for st in eng.int_states:
            if st.host not in self._pills: continue
            _, dot, lbl = self._pills[st.host]
            if st.up is True:
                dot.config(fg=C["green"]); lbl.config(text=st.label, fg=C["lbl"])
            elif st.up is False:
                dot.config(fg=C["red"]); lbl.config(text=st.label, fg=C["red"])
            else:
                dot.config(fg=C["dim"]); lbl.config(text=st.label, fg=C["dim"])

    def _restore_main(self): self._on_close(restore=True)
    def _close(self):        self._on_close(restore=False)

    def destroy(self):
        try:
            self.engine.callbacks_tick = [cb for cb in self.engine.callbacks_tick
                                          if cb != self._schedule_update]
        except: pass
        super().destroy()

# ─────────────────────────────────────────────────────────────────────────────
# Main window
# ─────────────────────────────────────────────────────────────────────────────
class MainWindow(tk.Tk):
    _EXPANDED_H = 480
    _WIDTH      = 540

    def __init__(self, engine: MonitorEngine, cfg: dict, gps: "GpsMonitor"):
        super().__init__()
        self.engine = engine; self.cfg = cfg; self.gps = gps
        self._tray = None; self._ip_visible = False
        self._tabs_visible = True; self._deskband = None
        self._drag_x = 0; self._drag_y = 0
        self._resizing = False

        # ── Remove Windows title bar, keep taskbar presence ──────────────────
        # overrideredirect removes the frame entirely but also removes the
        # taskbar button. We use a two-step trick: hide, set overrideredirect,
        # then deiconify — this keeps the taskbar entry on most Windows versions.
        self.withdraw()
        self.overrideredirect(True)
        # Restore taskbar button via WM_EX_APPWINDOW trick (Windows API)
        try:
            import ctypes
            hwnd = ctypes.windll.user32.GetParent(self.winfo_id())
            style = ctypes.windll.user32.GetWindowLongW(hwnd, -20)  # GWL_EXSTYLE
            # Add WS_EX_APPWINDOW (0x40000), remove WS_EX_TOOLWINDOW (0x80)
            ctypes.windll.user32.SetWindowLongW(hwnd, -20, (style | 0x40000) & ~0x80)
        except Exception:
            pass
        self.deiconify()

        self.configure(bg=C["bg"])
        self.geometry(f"{self._WIDTH}x{self._EXPANDED_H}")
        self.minsize(420, 180)
        self._build_ui(); self._build_tray()
        engine.callbacks_tick.append(self._schedule_update)
        engine.callbacks_wan.append(self._on_wan_change)
        gps.callbacks_gps.append(self._on_gps_change)
        _MemoryLogHandler.instance().add_callback(self._append_log)
        self.protocol("WM_DELETE_WINDOW", self.hide_to_tray)
        for rec in _MemoryLogHandler.instance().records:
            self._append_log(rec)
        self.after(600, self._update_ui)

    # ── Custom window drag (replaces OS title bar drag) ───────────────────────
    def _start_drag(self, event):
        self._drag_x = event.x_root - self.winfo_x()
        self._drag_y = event.y_root - self.winfo_y()

    def _do_drag(self, event):
        x = event.x_root - self._drag_x
        y = event.y_root - self._drag_y
        self.geometry(f"+{x}+{y}")

    # ── Build ─────────────────────────────────────────────────────────────────
    def _build_ui(self):
        # ── Custom title bar / header (replaces OS chrome) ───────────────────
        hdr = tk.Frame(self, bg=C["hdr"], pady=6)
        hdr.pack(fill="x")

        # Title area — drag handle
        title_f = tk.Frame(hdr, bg=C["hdr"])
        title_f.pack(side="left", fill="x", expand=True)
        title_lbl = tk.Label(title_f, text="◉  NET WATCH PRO", bg=C["hdr"],
                             fg=C["accent"], font=("Consolas", 11, "bold"))
        title_lbl.pack(side="left", padx=12)
        ver_lbl = tk.Label(title_f, text=f"v{VERSION}", bg=C["hdr"],
                           fg=C["dim"], font=FONTS["small"])
        ver_lbl.pack(side="left")

        # Bind drag to header and title labels
        for w in (hdr, title_f, title_lbl, ver_lbl):
            w.bind("<ButtonPress-1>",   self._start_drag)
            w.bind("<B1-Motion>",       self._do_drag)
            w.bind("<Double-Button-1>", self._toggle_maximize)

        # Right-side window control buttons
        def _wbtn(parent, text, cmd, hover_col="#e03030"):
            lbl = tk.Label(parent, text=text, bg=C["hdr"], fg=C["dim"],
                           font=("Consolas", 11), cursor="hand2", padx=8, pady=4)
            lbl.pack(side="right")
            lbl.bind("<Button-1>", lambda e: cmd())
            lbl.bind("<Enter>", lambda e: lbl.config(bg=hover_col, fg="white"))
            lbl.bind("<Leave>", lambda e: lbl.config(bg=C["hdr"], fg=C["dim"]))
            return lbl

        # Close (×), Minimize (–), left of those: deskband + dot-menu
        _wbtn(hdr, "×", self.hide_to_tray, hover_col="#c0392b")
        _wbtn(hdr, "–", self.hide_to_tray, hover_col="#1a3a5a")

        self._db_btn = tk.Button(hdr, text="⊟", command=self._open_deskband_menu,
                                  bg="#1a3a5a", fg=C["fg"], relief="flat",
                                  font=("Consolas", 9), cursor="hand2", padx=7, pady=2)
        self._db_btn.pack(side="right", padx=3)

        DotMenu(hdr, entries=[("⚙  Settings", self._open_settings),
                               None,
                               ("ℹ  About",    self._open_about)]
                ).pack(side="right", padx=3)

        # Thin accent line under header
        tk.Frame(self, bg=C["accent"], height=1).pack(fill="x")

        # Row 1: WAN status
        row1 = tk.Frame(self, bg=C["panel"], pady=8); row1.pack(fill="x", padx=8, pady=(8, 2))
        self._dot = tk.Label(row1, text="●", bg=C["panel"], fg=C["dim"], font=("Consolas", 20))
        self._dot.pack(side="left", padx=(10, 4))
        self._status_lbl = tk.Label(row1, text="Initializing…", bg=C["panel"],
                                    fg=C["fg"], font=FONTS["med"], width=8, anchor="w")
        self._status_lbl.pack(side="left")
        tk.Label(row1, text="│", bg=C["panel"], fg=C["dim"], font=FONTS["mono"]).pack(side="left", padx=4)
        ip_f = tk.Frame(row1, bg=C["panel"]); ip_f.pack(side="left")
        tk.Label(ip_f, text="IP:", bg=C["panel"], fg=C["lbl"], font=FONTS["h8"]).pack(side="left")
        self._ip_lbl = tk.Label(ip_f, text="●●●.●●●.●", bg=C["panel"],
                                 fg=C["dim"], font=FONTS["mono"], cursor="hand2")
        self._ip_lbl.pack(side="left", padx=(2, 0))
        self._ip_lbl.bind("<Button-1>", self._toggle_ip)
        self._ip_lbl.bind("<Enter>",    lambda e: self._ip_lbl.config(fg=C["fg"]))
        self._ip_lbl.bind("<Leave>",    lambda e: self._ip_lbl.config(
            fg=C["fg"] if self._ip_visible else C["dim"]))
        tk.Label(row1, text="│", bg=C["panel"], fg=C["dim"], font=FONTS["mono"]).pack(side="left", padx=4)

        def mini_tile(parent, label):
            f = tk.Frame(parent, bg=C["panel2"], padx=8, pady=3)
            tk.Label(f, text=label, bg=C["panel2"], fg=C["lbl"],
                     font=("Consolas", 7, "bold")).pack(anchor="w")
            v = tk.Label(f, text="—", bg=C["panel2"], fg=C["fg"],
                         font=("Consolas", 11, "bold")); v.pack(anchor="w")
            return f, v

        f1, self._uptime_v = mini_tile(row1, "ONLINE SINCE")
        f2, self._lat_v    = mini_tile(row1, "LATENCY")
        f3, self._disc_v   = mini_tile(row1, "DISC#")
        for mf in (f1, f2, f3): mf.pack(side="left", padx=3)

        # Row 2: Internal pills + GPS pill
        pills_row = tk.Frame(self, bg=C["bg"])
        pills_row.pack(fill="x", padx=8, pady=(2, 2))

        self._int_pill_frame = tk.Frame(pills_row, bg=C["bg"])
        self._int_pill_frame.pack(side="left", fill="x", expand=True)
        self._int_pills = {}; self._rebuild_int_pills()

        # GPS pill — always visible, styled like internal pills
        gps_pf = tk.Frame(pills_row, bg=C["panel2"], padx=6, pady=3)
        gps_pf.pack(side="right", padx=(4, 0), pady=1)
        self._gps_pill_dot = tk.Label(gps_pf, text="●", bg=C["panel2"],
                                       fg=C["dim"], font=("Consolas", 9))
        self._gps_pill_dot.pack(side="left")
        self._gps_pill_lbl = tk.Label(gps_pf, text="GPS …", bg=C["panel2"],
                                       fg=C["dim"], font=FONTS["h8"])
        self._gps_pill_lbl.pack(side="left", padx=(2, 0))

        # Toggle bar
        self._tabs_toggle_bar = tk.Frame(self, bg=C["hdr"], pady=3, cursor="hand2")
        self._tabs_toggle_bar.pack(fill="x", padx=8, pady=(4, 0))
        self._tabs_toggle_bar.bind("<Button-1>", self._toggle_tabs)
        self._tabs_arrow = tk.Label(self._tabs_toggle_bar, text="▼  DETAILS",
                                    bg=C["hdr"], fg=C["dim"], font=FONTS["h8"], cursor="hand2")
        self._tabs_arrow.pack(side="left", padx=8)
        self._tabs_arrow.bind("<Button-1>", self._toggle_tabs)

        # Tabs container
        self._tabs_container = tk.Frame(self, bg=C["bg"])
        self._tabs_container.pack(fill="both", expand=True, padx=8, pady=(2, 4))
        self._build_tabs(self._tabs_container)

        # Status bar
        sb = tk.Frame(self, bg=C["hdr"], pady=3); sb.pack(fill="x", side="bottom")
        self._sb_lbl = tk.Label(sb, text="", bg=C["hdr"], fg=C["dim"], font=FONTS["small"])
        self._sb_lbl.pack(side="left", padx=10)

    def _toggle_maximize(self, event=None):
        """Double-click header to toggle maximized state."""
        if self.winfo_width() >= self.winfo_screenwidth() - 20:
            self.geometry(f"{self._WIDTH}x{self._EXPANDED_H}")
        else:
            sw = self.winfo_screenwidth()
            sh = self.winfo_screenheight()
            self.geometry(f"{sw}x{sh}+0+0")

    def _rebuild_int_pills(self):
        for w in self._int_pill_frame.winfo_children(): w.destroy()
        self._int_pills.clear()
        for st in self.engine.int_states:
            pf = tk.Frame(self._int_pill_frame, bg=C["panel2"], padx=6, pady=3)
            pf.pack(side="left", padx=(0, 4), pady=1)
            dot = tk.Label(pf, text="●", bg=C["panel2"], fg=C["dim"], font=("Consolas", 9))
            dot.pack(side="left")
            slbl = tk.Label(pf, text=st.label, bg=C["panel2"], fg=C["lbl"], font=FONTS["h8"])
            slbl.pack(side="left", padx=(2, 0))
            self._int_pills[st.host] = (pf, dot, slbl)

    def _build_tabs(self, parent):
        style = ttk.Style(); style.theme_use("clam")
        style.configure("TNotebook", background=C["bg"], borderwidth=0)
        style.configure("TNotebook.Tab", background=C["panel"], foreground=C["dim"],
                         padding=[10, 4], font=FONTS["small"])
        style.map("TNotebook.Tab", background=[("selected", "#1a3a5a")],
                  foreground=[("selected", C["fg"])])
        style.configure("TFrame", background=C["bg"])
        nb = ttk.Notebook(parent); nb.pack(fill="both", expand=True); self._nb = nb

        pub_tab = ttk.Frame(nb); nb.add(pub_tab, text="🌐 Public")
        self._pub_tree = self._make_tree(pub_tab, ("Label","Host","Latency","● Status","Uptime"))
        self._pub_tree.pack(fill="both", expand=True, padx=4, pady=4)

        int_tab = ttk.Frame(nb); nb.add(int_tab, text="🔒 Internal")
        self._int_tree = self._make_tree(int_tab, ("Label","Host","Latency","● Status","Down#"))
        self._int_tree.pack(fill="both", expand=True, padx=4, pady=4)

        dis_tab = ttk.Frame(nb); nb.add(dis_tab, text="📋 WAN Log")
        self._dis_txt = scrolledtext.ScrolledText(dis_tab, bg=C["panel"], fg=C["fg"],
            font=FONTS["mono"], relief="flat", state="disabled", height=8)
        self._dis_txt.pack(fill="both", expand=True, padx=4, pady=4)
        br = tk.Frame(dis_tab, bg=C["bg"]); br.pack(fill="x", padx=4, pady=(0, 4))
        tk.Button(br, text="Reset Session", command=self._reset_session,
                  bg="#5a2a2a", fg="white", relief="flat", font=FONTS["small"],
                  cursor="hand2", padx=8, pady=3).pack(side="left")
        tk.Button(br, text="Open Logs", command=self._open_log_folder,
                  bg="#1a3a5a", fg="white", relief="flat", font=FONTS["small"],
                  cursor="hand2", padx=8, pady=3).pack(side="left", padx=6)

        # GPS tab
        gps_tab = ttk.Frame(nb); nb.add(gps_tab, text="📡 GPS")
        self._build_gps_tab(gps_tab)

        log_tab = ttk.Frame(nb); nb.add(log_tab, text="⚡ Live Log")
        self._log_txt = scrolledtext.ScrolledText(log_tab, bg="#050d14", fg="#60e060",
            font=FONTS["mono"], relief="flat", state="disabled", height=8)
        self._log_txt.pack(fill="both", expand=True, padx=4, pady=4)

    def _make_tree(self, parent, cols):
        st = ttk.Style()
        st.configure("MT.Treeview", background=C["panel"], foreground=C["fg"],
                     fieldbackground=C["panel"], rowheight=22, font=FONTS["small"])
        st.configure("MT.Treeview.Heading", background="#1a3a5a", foreground=C["lbl"], font=FONTS["h"])
        st.map("MT.Treeview", background=[("selected", "#2a5a8a")])
        tree = ttk.Treeview(parent, columns=cols, show="headings", height=6, style="MT.Treeview")
        tree.tag_configure("up", foreground=C["green"])
        tree.tag_configure("down", foreground=C["red"])
        tree.tag_configure("unk", foreground=C["dim"])
        widths = {"Label":90,"Host":120,"Latency":72,"● Status":78,"Uptime":100,"Down#":50}
        for c in cols:
            tree.heading(c, text=c); tree.column(c, width=widths.get(c, 80), anchor="center")
        return tree

    def _build_gps_tab(self, parent):
        """GPS detail tab: live NMEA data grid + disconnect log."""
        ekw = {"bg": C["panel"], "fg": C["fg"], "font": FONTS["mono"], "relief": "flat"}
        lkw = {"bg": C["bg"],    "fg": C["lbl"], "font": FONTS["h8"],   "anchor": "w"}

        top = tk.Frame(parent, bg=C["bg"]); top.pack(fill="x", padx=8, pady=(6, 2))

        def _field(row, col, label):
            tk.Label(top, text=label, **lkw).grid(row=row, column=col*2,
                     sticky="w", padx=(8 if col else 4, 2), pady=3)
            v = tk.Label(top, text="—", **ekw, width=22, anchor="w")
            v.grid(row=row, column=col*2+1, sticky="w", padx=(0, 12), pady=3)
            return v

        top.columnconfigure(1, weight=1); top.columnconfigure(3, weight=1)
        self._gv_status   = _field(0, 0, "Status:")
        self._gv_fix      = _field(0, 1, "Fix type:")
        self._gv_lat      = _field(1, 0, "Latitude:")
        self._gv_lon      = _field(1, 1, "Longitude:")
        self._gv_speed    = _field(2, 0, "Speed:")
        self._gv_heading  = _field(2, 1, "Heading:")
        self._gv_alt      = _field(3, 0, "Altitude:")
        self._gv_sats     = _field(3, 1, "Satellites:")
        self._gv_utc      = _field(4, 0, "UTC time:")
        self._gv_quality  = _field(4, 1, "Fix quality:")
        self._gv_device   = _field(5, 0, "Device ID:")

        tk.Frame(parent, bg=C["dim"], height=1).pack(fill="x", padx=8, pady=(4, 4))

        tk.Label(parent, text="GPS Disconnect Log", bg=C["bg"], fg=C["accent"],
                 font=FONTS["h"]).pack(anchor="w", padx=10, pady=(0, 2))
        self._gps_log_txt = scrolledtext.ScrolledText(parent, bg=C["panel"], fg=C["fg"],
            font=FONTS["mono"], relief="flat", state="disabled", height=5)
        self._gps_log_txt.pack(fill="both", expand=True, padx=4, pady=(0, 4))

    def _update_gps_tab(self):
        """Refresh GPS tab fields from GpsState."""
        gs = self.gps.state

        # Status field with colour
        if gs.online is True:
            self._gv_status.config(text="● GPS Online", fg=C["green"])
        elif gs.online is False:
            self._gv_status.config(text="● GPS Offline", fg=C["red"])
        else:
            self._gv_status.config(text="Waiting for signal…", fg=C["amber"])

        fix_qual_map = {0: "No fix", 1: "GPS", 2: "DGPS", 3: "PPS",
                        4: "RTK", 5: "Float RTK", 6: "Estimated"}
        self._gv_fix.config(     text=gs.fix_type or "—",                       fg=C["fg"])
        self._gv_lat.config(     text=gs.lat_str(),                              fg=C["fg"])
        self._gv_lon.config(     text=gs.lon_str(),                              fg=C["fg"])
        spd = gs.speed_mph()
        self._gv_speed.config(
            text=f"{spd} mph" if spd is not None else "—", fg=C["fg"])
        self._gv_heading.config( text=f"{gs.heading:.1f}°" if gs.heading is not None else "—", fg=C["fg"])
        self._gv_alt.config(     text=f"{gs.altitude_m:.1f} m" if gs.altitude_m is not None else "—", fg=C["fg"])
        self._gv_sats.config(    text=str(gs.satellites) if gs.satellites is not None else "—", fg=C["fg"])
        self._gv_utc.config(     text=gs.utc_time or "—",                       fg=C["fg"])
        self._gv_quality.config( text=fix_qual_map.get(gs.fix_quality or 0, "—"), fg=C["fg"])
        self._gv_device.config(  text=gs.device_id or "—",                        fg=C["fg"])

        # Disconnect log
        self._set_text(self._gps_log_txt, gs.disc_log())

    def _build_tray(self):
        menu = pystray.Menu(
            item("Show / Hide",     self._toggle_window, default=True),
            item("Deskband Row",    lambda: self._launch_deskband("row")),
            item("Deskband Column", lambda: self._launch_deskband("col")),
            pystray.Menu.SEPARATOR,
            item("Settings",        self._open_settings),
            item("About",           self._open_about),
            pystray.Menu.SEPARATOR,
            item("Reset Session",   self._reset_session),
            item("Open Log Folder", self._open_log_folder),
            pystray.Menu.SEPARATOR,
            item("Exit",            self._exit_app),
        )
        self._tray = pystray.Icon(APP_NAME, _make_icon(False), APP_NAME, menu)
        threading.Thread(target=self._tray.run, daemon=True).start()

    # ── Deskband ──────────────────────────────────────────────────────────────
    def _open_deskband_menu(self, event=None):
        m = tk.Toplevel(self); m.overrideredirect(True)
        m.configure(bg=C["db_border"]); m.attributes("-topmost", True)
        inner = tk.Frame(m, bg=C["panel"], padx=1, pady=1); inner.pack(fill="both", expand=True)
        def _pick(layout):
            m.destroy(); self._launch_deskband(layout)
        for lbl, layout in [("⊟  Deskband – Row layout",    "row"),
                             ("⊟  Deskband – Column layout", "col")]:
            row = tk.Label(inner, text=lbl, bg=C["panel"], fg=C["fg"],
                           font=FONTS["mono"], anchor="w", padx=14, pady=6, cursor="hand2")
            row.pack(fill="x")
            row.bind("<Button-1>", lambda e, l=layout: _pick(l))
            row.bind("<Enter>",    lambda e, r=row: r.config(bg="#1a3a5a"))
            row.bind("<Leave>",    lambda e, r=row: r.config(bg=C["panel"]))
        self._db_btn.update_idletasks()
        x = self._db_btn.winfo_rootx(); y = self._db_btn.winfo_rooty() + self._db_btn.winfo_height()
        m.geometry(f"+{x}+{y}"); m.focus_set()
        m.bind("<FocusOut>", lambda e: m.destroy())

    def _launch_deskband(self, layout):
        if self._deskband:
            try: self._deskband.destroy()
            except: pass
            self._deskband = None
        # Save layout before hiding
        self.cfg["last_layout"] = f"deskband-{layout}"
        _save_config(self.cfg)
        self.hide_to_tray()
        self._deskband = DeskbandWindow(self, self.engine,
                                         on_close=self._deskband_closed,
                                         layout=layout)

    def _deskband_closed(self, restore=True):
        if self._deskband:
            try: self._deskband.destroy()
            except: pass
            self._deskband = None
        self.cfg["last_layout"] = "main"
        _save_config(self.cfg)
        if restore: self.show_window()

    # ── Updates ───────────────────────────────────────────────────────────────
    def _schedule_update(self): self.after(0, self._update_ui)

    def _update_ui(self):
        eng = self.engine
        if eng.wan_online is True:
            self._dot.config(fg=C["green"]); self._status_lbl.config(text="Online", fg=C["green"])
        elif eng.wan_online is False:
            self._dot.config(fg=C["red"]); self._status_lbl.config(text="OFFLINE", fg=C["red"])
        else:
            self._dot.config(fg=C["amber"]); self._status_lbl.config(text="Checking…", fg=C["amber"])

        self._ip_lbl.config(
            text=eng.public_ip if self._ip_visible else "●●●.●●●.●",
            fg=C["fg"] if self._ip_visible else C["dim"])

        self._uptime_v.config(text=_fmt_dur(eng.wan_uptime()) if eng.wan_uptime() else "—")
        lat = eng.best_public_latency()
        self._lat_v.config(text=f"{int(lat)}ms" if lat else "—", fg=_clr_lat(lat))
        self._disc_v.config(text=str(eng.wan_disc_count))

        for st in eng.int_states:
            if st.host in self._int_pills:
                _, dot, slbl = self._int_pills[st.host]
                if st.up is True:
                    dot.config(fg=C["green"]); slbl.config(text=f"{st.label}  Up", fg=C["lbl"])
                elif st.up is False:
                    dot.config(fg=C["red"]); slbl.config(text=f"{st.label}  Down", fg=C["red"])
                else:
                    dot.config(fg=C["dim"]); slbl.config(text=st.label, fg=C["dim"])

        for i, st in enumerate(eng.pub_states):
            rid = f"pub_{i}"
            lat_s = f"{int(st.latency_ms)} ms" if st.latency_ms else "—"
            up_s  = _fmt_dur(st.uptime_since_last_down()) if st.up else "offline"
            if st.up is True:    status, tag = "● Up",   "up"
            elif st.up is False: status, tag = "● Down", "down"
            else:                status, tag = "?",      "unk"
            vals = (st.label, st.host, lat_s, status, up_s)
            try:    self._pub_tree.item(rid, values=vals, tags=(tag,))
            except: self._pub_tree.insert("","end", iid=rid, values=vals, tags=(tag,))

        for i, st in enumerate(eng.int_states):
            rid = f"int_{i}"
            lat_s = f"{int(st.latency_ms)} ms" if st.latency_ms else "—"
            if st.up is True:    status, tag = "● Up",   "up"
            elif st.up is False: status, tag = "● Down", "down"
            else:                status, tag = "?",      "unk"
            vals = (st.label, st.host, lat_s, status, str(st.down_count))
            try:    self._int_tree.item(rid, values=vals, tags=(tag,))
            except: self._int_tree.insert("","end", iid=rid, values=vals, tags=(tag,))

        self._set_text(self._dis_txt, eng.wan_disc_log())

        # GPS pill update
        gs = self.gps.state
        if not self.cfg.get("gps_enabled", True):
            self._gps_pill_dot.config(fg=C["dim"])
            self._gps_pill_lbl.config(text="GPS Disabled", fg=C["dim"])
        elif gs.online is True:
            self._gps_pill_dot.config(fg=C["green"])
            self._gps_pill_lbl.config(text="GPS Online", fg=C["lbl"])
        elif gs.online is False:
            self._gps_pill_dot.config(fg=C["red"])
            self._gps_pill_lbl.config(text="GPS Offline", fg=C["red"])
        else:
            self._gps_pill_dot.config(fg=C["amber"])
            self._gps_pill_lbl.config(text="GPS …", fg=C["dim"])

        # GPS detail tab
        self._update_gps_tab()

        dur = time.time() - eng.session_start
        self._sb_lbl.config(
            text=(f"Session: {_fmt_dur(dur)}  |  "
                  f"Pub: {len(eng.pub_states)}  Int: {len(eng.int_states)}  |  "
                  f"Interval: {self.cfg['check_interval_sec']}s"))
        if self._tray:
            # Rendering a 96px icon and pushing it to the shell every tick was wasted work;
            # only rebuild when what it shows (state / whole-ms latency) actually changed.
            key = (bool(eng.wan_online), int(lat) if lat else None)
            if key != self.__dict__.get("_tray_icon_key"):
                try:
                    self._tray.icon = _make_icon(key[0], key[1])
                    self._tray_icon_key = key
                except Exception: pass

    def _on_wan_change(self, online):
        if not online and not self._deskband: self.after(0, self.show_window)

    def _on_gps_change(self, online):
        # Trigger a UI refresh when GPS state changes
        self.after(0, self._update_ui)

    _LIVE_LOG_MAX_LINES = 1000

    def _append_log(self, msg):
        def _do():
            self._log_txt.config(state="normal"); self._log_txt.insert("end", msg+"\n")
            # The widget used to grow forever; on a machine left running for weeks that is a
            # slow memory leak.  Keep the most recent lines only.
            try:
                if int(self._log_txt.index("end-1c").split(".")[0]) > self._LIVE_LOG_MAX_LINES:
                    self._log_txt.delete("1.0", f"{self._LIVE_LOG_MAX_LINES // 5 + 1}.0")
            except Exception: pass
            self._log_txt.see("end"); self._log_txt.config(state="disabled")
        try: self.after(0, _do)
        except Exception: pass

    def _set_text(self, widget, text):
        """Rewrite a read-only Text widget only if its content changed — avoids flicker,
        lost selections and pointless redraws on every refresh tick."""
        cache = self.__dict__.setdefault("_text_cache", {})
        if cache.get(widget) == text: return
        cache[widget] = text
        widget.config(state="normal"); widget.delete("1.0", "end")
        widget.insert("end", text);    widget.config(state="disabled")

    # ── Toggles ───────────────────────────────────────────────────────────────
    def _toggle_ip(self, event=None):
        self._ip_visible = not self._ip_visible

    def _toggle_tabs(self, event=None):
        self._tabs_visible = not self._tabs_visible
        if self._tabs_visible:
            self._tabs_container.pack(fill="both", expand=True, padx=8, pady=(2,4))
            self._tabs_arrow.config(text="▼  DETAILS")
            self.update_idletasks()
            self.geometry(f"{self._WIDTH}x{self._EXPANDED_H}")
            self.resizable(True, True)
        else:
            self._tabs_container.pack_forget()
            self._tabs_arrow.config(text="▶  DETAILS")
            self.update_idletasks()
            self.geometry(f"{self._WIDTH}x1")
            self.update_idletasks()
            h = self.winfo_reqheight()
            self.geometry(f"{self._WIDTH}x{h}")
            self.resizable(False, False)

    # ── Actions ───────────────────────────────────────────────────────────────
    def _open_settings(self, *_): SettingsWindow(self, self.cfg, on_save=self._apply_settings)
    def _open_about(self, *_):    AboutWindow(self)

    def _apply_settings(self):
        eng = self.engine; eng.stop(); eng.cfg = self.cfg
        eng.pub_states = [TargetState(t, self.cfg["latency_history_max"])
                          for t in self.cfg["public_targets"]]
        eng.int_states = [TargetState(t, self.cfg["latency_history_max"])
                          for t in self.cfg["internal_targets"]]
        for tree in (self._pub_tree, self._int_tree):
            for r in tree.get_children(): tree.delete(r)
        self._rebuild_int_pills()
        if self._deskband:
            try:
                if self._deskband._layout == "row": self._deskband._rebuild_pills_row()
                else: self._deskband._rebuild_pills_col()
            except: pass
        _setup_logging(self.cfg)
        eng.start()                      # start() makes its own stop event (see MonitorEngine.start)
        self.gps.reconfigure(self.cfg)

    def _reset_session(self, *_):
        if messagebox.askyesno("Reset Session", "Clear WAN disconnect count and log?", parent=self):
            e = self.engine
            e.wan_disc_count = 0; e.wan_disc_events = []
            e.session_start = time.time(); e.wan_last_online = time.time()
            for st in e.pub_states + e.int_states:
                st.down_count = 0; st.down_events = []; st.last_up_ts = time.time()

    def _open_log_folder(self, *_): os.startfile(str(LOG_DIR))

    def hide_to_tray(self):  self.withdraw()
    def show_window(self):   self.deiconify(); self.lift(); self.focus_force()
    def _toggle_window(self, *_):
        if self.winfo_viewable(): self.hide_to_tray()
        else: self.show_window()

    def _exit_app(self, *_):
        self.cfg["last_layout"] = "main"; _save_config(self.cfg)
        self.engine.stop(join_timeout=0)     # exiting: don't wait for in-flight pings
        self.gps.stop(join_timeout=0)
        if self._tray: self._tray.stop()
        if self._deskband:
            try: self._deskband.destroy()
            except: pass
        self.destroy()

# ─────────────────────────────────────────────────────────────────────────────
# Config / autostart / service
# ─────────────────────────────────────────────────────────────────────────────
_CONFIG_LOAD_WARNING = ""     # set if config.json was unreadable; logged once logging is up

def _deep_merge(base: dict, over: dict) -> dict:
    """base updated with over.  Nested dicts merge key-by-key, so a config.json written
    by an older version still receives defaults for sub-keys added since (e.g. new
    log_submit options) instead of replacing the whole sub-dict."""
    out = copy.deepcopy(base)
    for k, v in over.items():
        if isinstance(v, dict) and isinstance(out.get(k), dict):
            out[k] = _deep_merge(out[k], v)
        else:
            out[k] = v
    return out

def _clamp(v, lo, hi, default, cast=float):
    try:    v = cast(v)
    except (TypeError, ValueError): return default
    return max(lo, min(hi, v))

def _sanitize_targets(lst, label_default="Target"):
    out = []
    if not isinstance(lst, list): return out
    for t in lst:
        if not isinstance(t, dict): continue
        host = str(t.get("host", "")).strip()[:253]
        if not host: continue
        t = dict(t)
        t["host"]  = host
        t["label"] = (str(t.get("label") or host).strip() or label_default)[:64]
        out.append(t)
    return out

def _sanitize_config(cfg: dict) -> dict:
    """Clamp / type-check values that arrive from config.json or an imported file.
    A hand-edited `check_interval_sec: 0`, for instance, used to turn the monitor
    into a busy loop; a non-numeric port crashed the settings dialog."""
    cfg["check_interval_sec"]      = _clamp(cfg.get("check_interval_sec"),      1, 3600,  3,   int)
    cfg["ping_timeout_sec"]        = _clamp(cfg.get("ping_timeout_sec"),        0.5, 30,  2,   float)
    cfg["ip_refresh_interval_sec"] = _clamp(cfg.get("ip_refresh_interval_sec"), 30, 86400, 300, int)
    cfg["latency_history_max"]     = _clamp(cfg.get("latency_history_max"),     10, 2000, 120, int)
    cfg["log_max_mb"]              = _clamp(cfg.get("log_max_mb"),              0, 10240, 50,  int)
    cfg["syslog_port"]             = _clamp(cfg.get("syslog_port"),             1, 65535, 514, int)
    cfg["gps_udp_port"]            = _clamp(cfg.get("gps_udp_port"),            1, 65535, 17335, int)
    cfg["gps_timeout_sec"]         = _clamp(cfg.get("gps_timeout_sec"),         3, 600,   10,  int)
    for k in ("log_to_file", "log_to_syslog", "gps_enabled", "mute_all_public", "mute_all_internal"):
        if not isinstance(cfg.get(k), bool): cfg[k] = DEFAULT_CONFIG[k]
    for k in ("syslog_host", "gps_source_ip"):
        cfg[k] = str(cfg.get(k) or "").strip()
    if not isinstance(cfg.get("log_submit"), dict):
        cfg["log_submit"] = copy.deepcopy(DEFAULT_CONFIG["log_submit"])
    cfg["public_targets"]   = _sanitize_targets(cfg.get("public_targets"))
    cfg["internal_targets"] = _sanitize_targets(cfg.get("internal_targets"))
    if not cfg["public_targets"]:
        # With no public targets WAN would read "OFFLINE" forever
        cfg["public_targets"] = copy.deepcopy(DEFAULT_CONFIG["public_targets"])
    return cfg

def _load_config():
    global _CONFIG_LOAD_WARNING
    cfg = copy.deepcopy(DEFAULT_CONFIG)      # deep copy: the nested dicts/lists must not be shared
    if CONFIG_F.exists():
        try:
            with open(CONFIG_F, "r", encoding="utf-8") as f: saved = json.load(f)
            if not isinstance(saved, dict):
                raise ValueError("top level of config.json is not an object")
            cfg = _deep_merge(cfg, saved)
        except Exception as e:
            # main() immediately re-saves the config; keep a copy of the unreadable file
            # so a typo doesn't silently wipe every setting (incl. SMTP details).
            try:
                bad = CONFIG_F.with_name(f"{CONFIG_F.name}.bad-{time.strftime('%Y%m%d-%H%M%S')}")
                shutil.copy2(CONFIG_F, bad)
                _CONFIG_LOAD_WARNING = f"config.json unreadable ({e}); defaults used, original kept as {bad.name}"
            except Exception:
                _CONFIG_LOAD_WARNING = f"config.json unreadable ({e}); defaults used"
    return _sanitize_config(cfg)

def _save_config(cfg):
    """Write atomically (temp file + replace): a power loss or crash mid-write can no
    longer leave a truncated config.json — relevant on vehicle/CAD hardware."""
    tmp = CONFIG_F.with_name(CONFIG_F.name + ".tmp")
    with open(tmp, "w", encoding="utf-8") as f:
        json.dump(cfg, f, indent=2)
        f.flush(); os.fsync(f.fileno())
    os.replace(tmp, CONFIG_F)

_REG_KEY = r"Software\Microsoft\Windows\CurrentVersion\Run"
_REG_VAL = "NetWatchPro"

def _get_autostart():
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, _REG_KEY) as k:
            winreg.QueryValueEx(k, _REG_VAL); return True
    except FileNotFoundError: return False

def _set_autostart(enabled):
    # If running as a frozen (installed) EXE, point directly to it.
    # Otherwise use pythonw.exe (no console) with the script path.
    if getattr(sys, "frozen", False):
        cmd = f'"{sys.executable}"'
    else:
        pydir   = Path(sys.executable).parent
        pythonw = pydir / "pythonw.exe"
        exe     = str(pythonw) if pythonw.exists() else sys.executable
        script  = Path(__file__).resolve()
        cmd     = f'"{exe}" "{script}"'
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, _REG_KEY, 0, winreg.KEY_SET_VALUE) as k:
            if enabled: winreg.SetValueEx(k, _REG_VAL, 0, winreg.REG_SZ, cmd)
            else:
                try: winreg.DeleteValue(k, _REG_VAL)
                except FileNotFoundError: pass
    except Exception as e: messagebox.showerror("Registry Error", str(e))

_SVC = "NetWatchProSvc"

def _find_nssm():
    """Absolute path to a working nssm.exe, or None.  Using the resolved absolute path
    means every later service command runs exactly the binary that was just verified."""
    p = shutil.which("nssm")
    if p:
        try:
            r = subprocess.run([p, "version"], capture_output=True, timeout=5,
                               creationflags=_NO_WINDOW)
            if r.returncode == 0: return p
        except Exception: pass
    return None

def _run_quiet(cmd):
    """Run without flashing a console window; returns the CompletedProcess."""
    return subprocess.run(cmd, capture_output=True, creationflags=_NO_WINDOW)

def _install_as_service(*_):
    nssm = _find_nssm()
    if not nssm:
        messagebox.showwarning("NSSM not found",
            "Download nssm.exe from https://nssm.cc and add to PATH, then retry.")
        return
    if getattr(sys, "frozen", False):
        install_cmd = f'"{nssm}" install {_SVC} "{sys.executable}"'
    else:
        # Running from source: the service must launch the interpreter, not the .py file
        pyw = Path(sys.executable).parent / "pythonw.exe"
        interp = str(pyw if pyw.exists() else sys.executable)
        install_cmd = f'"{nssm}" install {_SVC} "{interp}" "{Path(__file__).resolve()}"'
    steps = [install_cmd,
             [nssm, "set", _SVC, "DisplayName", APP_NAME],
             [nssm, "set", _SVC, "Start", "SERVICE_AUTO_START"],
             [nssm, "start", _SVC]]
    failed = []
    for cmd in steps:
        try:
            r = _run_quiet(cmd)
            if r.returncode != 0:
                detail = (r.stdout or r.stderr or b"").decode(errors="ignore").strip()
                failed.append(detail[:200] or "command failed")
        except Exception as e:
            failed.append(str(e))
    if failed:
        messagebox.showerror("Service install problem",
            "NSSM reported a problem (administrator rights are required):\n\n" + "\n".join(failed))
    else:
        messagebox.showinfo("Service installed", f"'{_SVC}' installed via NSSM.")

def _uninstall_service(*_):
    nssm = _find_nssm()
    try:
        if nssm:
            _run_quiet([nssm, "stop", _SVC])
            r = _run_quiet([nssm, "remove", _SVC, "confirm"])
        else:
            _run_quiet([_sys32("sc.exe"), "stop", _SVC])
            r = _run_quiet([_sys32("sc.exe"), "delete", _SVC])
        ok = (r.returncode == 0)
    except Exception:
        ok = False
    if ok: messagebox.showinfo("Service removed", f"'{_SVC}' removed.")
    else:  messagebox.showwarning("Service not removed",
              f"Could not remove '{_SVC}'. It may not exist, or administrator rights are required.")

# ─────────────────────────────────────────────────────────────────────────────
# Single-instance mutex
# ─────────────────────────────────────────────────────────────────────────────
_MUTEX_NAME = "Global\\NetWatchPro_SingleInstance"
_mutex_handle = None

def _acquire_single_instance() -> bool:
    """
    Create a named Windows mutex. Returns True if this is the first instance,
    False if another instance already holds it.
    On success, stores the handle globally so it stays alive for the process.
    """
    global _mutex_handle
    try:
        import ctypes
        import ctypes.wintypes
        kernel32 = ctypes.windll.kernel32
        handle = kernel32.CreateMutexW(None, True, _MUTEX_NAME)
        last_err = kernel32.GetLastError()
        if last_err == 183:   # ERROR_ALREADY_EXISTS
            kernel32.CloseHandle(handle)
            return False
        _mutex_handle = handle   # keep alive
        return True
    except Exception:
        return True   # if we can't check, allow launch


def _focus_existing_instance():
    """Try to bring the already-running window to the foreground."""
    try:
        import ctypes
        user32 = ctypes.windll.user32
        hwnd = user32.FindWindowW(None, "NetWatch Pro")
        if hwnd:
            user32.ShowWindow(hwnd, 9)   # SW_RESTORE
            user32.SetForegroundWindow(hwnd)
    except Exception:
        pass


# ─────────────────────────────────────────────────────────────────────────────
# Config export / import
# ─────────────────────────────────────────────────────────────────────────────
def _export_config(cfg, parent_window):
    """Save current config to a user-chosen JSON file."""
    path = filedialog.asksaveasfilename(
        parent=parent_window,
        title="Export Configuration",
        defaultextension=".json",
        filetypes=[("JSON config", "*.json"), ("All files", "*.*")],
        initialfile="NetWatchPro_config.json",
    )
    if not path:
        return
    try:
        out = copy.deepcopy(cfg)
        # Exported files get emailed and parked on shares — never include the credential.
        had_pw = bool((out.get("log_submit") or {}).get("smtp_password"))
        if had_pw: out["log_submit"]["smtp_password"] = ""
        with open(path, "w", encoding="utf-8") as f:
            json.dump(out, f, indent=2)
        note = ("\n\nThe SMTP password was NOT included — add it to the file (or re-enter "
                "it on the target machine) if you need it." if had_pw else "")
        messagebox.showinfo("Export complete",
                            f"Configuration saved to:\n{path}{note}", parent=parent_window)
    except Exception as e:
        messagebox.showerror("Export failed", str(e), parent=parent_window)


def _import_config(cfg, parent_window, on_apply):
    """Load config from a user-chosen JSON file, merge into running config."""
    path = filedialog.askopenfilename(
        parent=parent_window,
        title="Import Configuration",
        filetypes=[("JSON config", "*.json"), ("All files", "*.*")],
    )
    if not path:
        return
    try:
        with open(path, "r", encoding="utf-8") as f:
            imported = json.load(f)
        if not isinstance(imported, dict):
            raise ValueError("This file is not a NetWatch Pro configuration.")

        # log_submit decides where system info + logs get sent.  If the file changes
        # those destinations, make the user look at them before accepting.
        old_ls = cfg.get("log_submit") or {}
        new_ls = imported.get("log_submit") if isinstance(imported.get("log_submit"), dict) else {}
        dest_keys = ("unc_path", "smtp_host", "smtp_to", "smtp_from", "smtp_user")
        changed = [k for k in dest_keys if new_ls.get(k) and str(new_ls.get(k)) != str(old_ls.get(k, ""))]
        if changed and not messagebox.askyesno(
                "Import — log destinations",
                "This file changes where Submit Logs sends data:\n\n"
                + "\n".join(f"  {k}: {new_ls.get(k)}" for k in changed)
                + "\n\nOnly continue if you trust this file.  Apply it?",
                parent=parent_window):
            return

        # Merge: imported values override current, unknown keys are ignored
        for key in DEFAULT_CONFIG:
            if key in imported:
                if key == "log_submit" and isinstance(imported[key], dict):
                    merged = _deep_merge(old_ls, imported[key])
                    if not imported[key].get("smtp_password"):     # exports omit it — keep ours
                        merged["smtp_password"] = old_ls.get("smtp_password", "")
                    cfg[key] = merged
                else:
                    cfg[key] = imported[key]
        _sanitize_config(cfg)
        _save_config(cfg)
        messagebox.showinfo("Import complete",
                            "Configuration imported and applied.", parent=parent_window)
        on_apply()
    except Exception as e:
        messagebox.showerror("Import failed", str(e), parent=parent_window)


# ─────────────────────────────────────────────────────────────────────────────
# Entry
# ─────────────────────────────────────────────────────────────────────────────
def main():
    # ── Single instance check ────────────────────────────────────────────────
    if not _acquire_single_instance():
        _focus_existing_instance()
        ctypes.windll.user32.MessageBoxW(
            0,
            "NetWatch Pro is already running.\n\nCheck the system tray.",
            "NetWatch Pro", 0x40)   # MB_ICONINFORMATION
        sys.exit(0)

    cfg = _load_config(); _save_config(cfg); _setup_logging(cfg)
    if _CONFIG_LOAD_WARNING:
        logging.getLogger("netwatchpro").warning(_CONFIG_LOAD_WARNING)
    engine = MonitorEngine(cfg); engine.start()
    gps = GpsMonitor(cfg)
    if cfg.get("gps_enabled", True):
        gps.start()
    app = MainWindow(engine, cfg, gps)

    # ── Set window icon (.ico) ───────────────────────────────────────────────
    ico = _make_app_ico_path()
    if ico and ico.exists():
        try:
            app.iconbitmap(str(ico))
        except Exception:
            pass

    # ── Wire config export/import into the dot-menu ──────────────────────────
    # The DotMenu was already built in MainWindow.__init__; we patch its entries
    # by rebuilding the header dot-menu with the extra items.
    # Easier: MainWindow._build_ui is called in __init__, so we hook via after().
    def _patch_dotmenu():
        try:
            # Find the DotMenu widget in the header frame
            hdr = app.winfo_children()[0]
            for child in hdr.winfo_children():
                if isinstance(child, DotMenu):
                    child._entries = [
                        ("⚙  Settings",       app._open_settings),
                        ("ℹ  About",          app._open_about),
                        None,
                        ("📤  Export config", lambda: _export_config(app.cfg, app)),
                        ("📥  Import config", lambda: _import_config(
                            app.cfg, app, app._apply_settings)),
                        None,
                        ("✕   Exit",          app._exit_app),
                    ]
                    break
        except Exception:
            pass
    app.after(100, _patch_dotmenu)

    # ── Restore last layout ───────────────────────────────────────────────────
    last = cfg.get("last_layout", "main")
    if last in ("deskband-row", "deskband-col"):
        layout = last.replace("deskband-", "")
        app.after(300, lambda: app._launch_deskband(layout))

    app.mainloop()

if __name__ == "__main__":
    main()
