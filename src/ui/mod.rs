//! Windows shell: custom-drawn main window + deskband, native Settings window, tray icon.
//! Everything runs on the single UI thread; engine/GPS threads only post messages.

pub mod canvas;
pub mod deskband;
pub mod icons;
pub mod main_win;
pub mod settings;

use crate::config::Config;
use crate::engine::Engine;
use crate::gps::GpsMonitor;
use crate::win32::*;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

pub const APP_NAME: &str = "NetWatch Pro";

pub struct App {
    pub cfg: Mutex<Config>,
    pub engine: Arc<Engine>,
    pub gps: Arc<GpsMonitor>,
    pub hostname: String,
    /// False while config.json could not be read and we run on defaults: only an explicit Save or
    /// Import may then replace it, not a remembered window layout.
    pub cfg_on_disk: AtomicBool,
}

static APP: OnceLock<Arc<App>> = OnceLock::new();
pub fn app() -> &'static Arc<App> { APP.get().expect("app not initialised") }
pub fn cfg() -> Config { app().cfg.lock().unwrap_or_else(|e| e.into_inner()).clone() }

/// Messages posted to the main window from other threads.
pub const WM_ENGINE: u32 = WM_APP + 2; // engine tick / GPS change: repaint
pub const WM_APPLIED: u32 = WM_APP + 3; // settings were applied: rebuild
pub const WM_TRAY: u32 = WM_APP + 1;

/// Persist `new`, then push it to logging / engine / GPS.  Used by Settings, Import and layout changes.
pub fn apply_config(new: Config) -> Result<(), String> {
    let a = app();
    let p = crate::paths::paths();
    crate::config::save(&p.config_file, &new).map_err(|e| format!("could not save config.json: {}", e))?;
    a.cfg_on_disk.store(true, Ordering::SeqCst);
    *a.cfg.lock().unwrap_or_else(|e| e.into_inner()) = new.clone();
    crate::logging::configure(new.log_to_file, new.log_to_syslog.then(|| (new.syslog_host.as_str(), new.syslog_port)), new.log_max_mb);
    a.engine.reconfigure(&new);
    a.gps.reconfigure(&new);
    main_win::notify_applied();
    Ok(())
}

/// Save only (no restart of anything) — for the remembered layout.
pub fn save_layout(layout: &str) {
    let mut c = cfg();
    if c.last_layout == layout { return; }
    c.last_layout = layout.into();
    if app().cfg_on_disk.load(Ordering::SeqCst) { let _ = crate::config::save(&crate::paths::paths().config_file, &c); }
    *app().cfg.lock().unwrap_or_else(|e| e.into_inner()) = c;
}

// ── DPI + fonts ────────────────────────────────────────────────────────────────

pub struct Fonts {
    pub mono: isize, pub mono_b: isize, pub small: isize, pub small_b: isize, pub med: isize, pub title: isize,
    pub dot: isize, pub tile_lbl: isize, pub tile_val: isize, pub ui: isize, pub ui_b: isize, pub big: isize,
}
static FONTS: OnceLock<Fonts> = OnceLock::new();
static DPI: OnceLock<i32> = OnceLock::new();

pub fn dpi() -> i32 { *DPI.get_or_init(|| unsafe { let dc = GetDC(0); let d = GetDeviceCaps(dc, LOGPIXELSX); ReleaseDC(0, dc); if d <= 0 { 96 } else { d } }) }
/// Scale a 96-dpi measurement to device pixels.
pub fn s(v: i32) -> i32 { (v as i64 * dpi() as i64 / 96) as i32 }

fn font(face: &str, pt: i32, bold: bool) -> isize {
    unsafe {
        CreateFontW(-(pt * dpi() / 72), 0, 0, 0, if bold { FW_BOLD } else { FW_NORMAL }, 0, 0, 0, DEFAULT_CHARSET, 0, 0,
                    CLEARTYPE_QUALITY, 0, wide(face).as_ptr())
    }
}
pub fn fonts() -> &'static Fonts {
    FONTS.get_or_init(|| Fonts {
        mono: font("Consolas", 9, false), mono_b: font("Consolas", 9, true), small: font("Consolas", 8, false),
        small_b: font("Consolas", 8, true), med: font("Consolas", 12, true), title: font("Consolas", 11, true),
        dot: font("Segoe UI Symbol", 16, false), tile_lbl: font("Consolas", 7, true), tile_val: font("Consolas", 11, true),
        ui: font("Segoe UI", 9, false), ui_b: font("Segoe UI", 9, true), big: font("Segoe UI Symbol", 28, false),
    })
}

// ── Palette (same as the Python app) ───────────────────────────────────────────
pub const BG: COLORREF = rgb(0x0d, 0x15, 0x20);
pub const PANEL: COLORREF = rgb(0x11, 0x20, 0x30);
pub const PANEL2: COLORREF = rgb(0x0f, 0x1c, 0x2c);
pub const HDR: COLORREF = rgb(0x09, 0x18, 0x28);
pub const ACCENT: COLORREF = rgb(0x1a, 0x7f, 0xc4);
pub const GREEN: COLORREF = rgb(0x28, 0xc8, 0x50);
pub const RED: COLORREF = rgb(0xe0, 0x30, 0x30);
pub const AMBER: COLORREF = rgb(0xe0, 0x90, 0x20);
pub const FG: COLORREF = rgb(0xd8, 0xee, 0xff);
pub const DIM: COLORREF = rgb(0x5a, 0x8a, 0xaa);
pub const LBL: COLORREF = rgb(0x7a, 0xae, 0xce);
pub const DB_BG: COLORREF = rgb(0x08, 0x11, 0x1c);
pub const DB_BORDER: COLORREF = rgb(0x1a, 0x3a, 0x5a);
pub const BTN_BLUE: COLORREF = rgb(0x1a, 0x3a, 0x5a);
pub const BTN_RED: COLORREF = rgb(0x5a, 0x2a, 0x2a);

pub fn lat_color(ms: Option<f64>) -> COLORREF {
    match ms { None => DIM, Some(m) if m < 60.0 => GREEN, Some(m) if m < 150.0 => AMBER, _ => RED }
}

/// "<1" for sub-millisecond replies (the ping API only counts whole milliseconds).
pub fn fmt_ms(ms: f64) -> String { if ms < 1.0 { "<1".into() } else { format!("{:.0}", ms) } }

pub fn client_size(h: HWND) -> (i32, i32) {
    let mut r = RECT::default();
    unsafe { GetClientRect(h, &mut r); }
    (r.right - r.left, r.bottom - r.top)
}

pub fn loword(l: LPARAM) -> i32 { (l & 0xFFFF) as u16 as i16 as i32 }
pub fn hiword(l: LPARAM) -> i32 { ((l >> 16) & 0xFFFF) as u16 as i16 as i32 }

pub fn register_class(name: &str, proc_: WNDPROC, bg: isize, cursor: bool) {
    unsafe {
        let n = wide(name);
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32, style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS, lpfnWndProc: proc_,
            cbClsExtra: 0, cbWndExtra: 0, hInstance: hinstance(), hIcon: 0,
            hCursor: if cursor { LoadCursorW(0, IDC_ARROW as *const u16) } else { 0 },
            hbrBackground: bg, lpszMenuName: std::ptr::null(), lpszClassName: n.as_ptr(), hIconSm: 0,
        };
        RegisterClassExW(&wc);
    }
}

/// First thing main() does on Windows: false = another instance owns the mutex (it is asked to
/// show its window, and the user is told).
pub fn claim_single_instance() -> bool {
    if acquire_single_instance("Global\\NetWatchPro_SingleInstance") { return true; }
    // As a service, a message box would wait forever for a click nobody can make.  Just end; NSSM
    // starts the service again and it takes over once the other copy is closed.
    if is_service_session() { return false; }
    unsafe {
        let hwnd = FindWindowW(wide("NetWatchProMain").as_ptr(), std::ptr::null());
        if hwnd != 0 { PostMessageW(hwnd, WM_APP + 9, 0, 0); } // ask the running instance to show itself
    }
    message_box(0, APP_NAME, "NetWatch Pro is already running.\n\nCheck the system tray.", MB_OK | MB_ICONINFORMATION);
    false
}

/// Run the app.  Returns when the main window is closed (Exit).
pub fn run(app: Arc<App>) {
    let _ = APP.set(app);
    main_win::run();
}
