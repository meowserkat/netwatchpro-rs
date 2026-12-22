//! The main window: custom-drawn dashboard (header, WAN status, internal pills, GPS pill,
//! collapsible detail tabs), system-tray icon and its menus.

use super::canvas::*;
use super::*;
use crate::timeutil::fmt_dur;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicIsize, Ordering};

const WIDTH: i32 = 540;
const EXPANDED_H: i32 = 480;
const COLLAPSED_H: i32 = 190;
const HDR_H: i32 = 34;
const TABS: [&str; 5] = ["Public", "Internal", "WAN Log", "GPS", "Live Log"];
const TIMER_ID: usize = 1;
const TRAY_ID: u32 = 1;
const WM_SHOW_EXISTING: u32 = WM_APP + 9;

pub static MAIN_HWND: AtomicIsize = AtomicIsize::new(0);

#[derive(Clone, Copy, PartialEq, Debug)]
enum Act { Close, Minimize, DeskMenu, DotMenu, ToggleIp, ToggleDetails, Tab(usize), Reset, OpenLogs }

struct Ms {
    details: bool, ip_visible: bool, tab: usize,
    scroll: [i32; 5], max_scroll: [i32; 5],
    hits: Vec<(RECT, Act)>, hover: Option<Act>,
    tray_online: Option<bool>, tray_icon: HICON, tray_tip: String, tray_ok: bool, taskbar_msg: u32,
    log_cache: (u64, Rc<Vec<String>>),
    deskband: HWND, about: HWND,
}

thread_local! {
    static MS: RefCell<Ms> = RefCell::new(Ms {
        details: true, ip_visible: false, tab: 0, scroll: [0; 5], max_scroll: [0; 5], hits: vec![], hover: None,
        tray_online: None, tray_icon: 0, tray_tip: String::new(), tray_ok: false, taskbar_msg: 0, log_cache: (u64::MAX, Rc::new(vec![])),
        deskband: 0, about: 0,
    });
}
fn ms<R>(f: impl FnOnce(&mut Ms) -> R) -> R { MS.with(|m| f(&mut m.borrow_mut())) }
fn main_hwnd() -> HWND { MAIN_HWND.load(Ordering::SeqCst) }

pub fn notify_applied() { let h = main_hwnd(); if h != 0 { unsafe { PostMessageW(h, WM_APPLIED, 0, 0); } } }

// ── Snapshot of everything the painters need (taken under the locks, drawn without them) ──
#[derive(Clone)]
pub struct Row { pub label: String, pub host: String, pub lat: Option<f64>, pub up: Option<bool>, pub uptime: f64, pub down: u32 }
pub struct Snap {
    pub wan: Option<bool>, pub ip: String, pub wan_uptime: f64, pub best_lat: Option<f64>, pub disc: u32,
    pub pubs: Vec<Row>, pub ints: Vec<Row>, pub wan_log: Vec<String>, pub gps_log: Vec<String>, pub gps: crate::gps::GpsState, pub gps_enabled: bool,
    pub session: f64, pub interval: u32,
}

/// `tab` is the visible detail tab (None = collapsed): its log is the only one worth formatting.
pub fn snapshot(tab: Option<usize>) -> Snap {
    let a = app();
    let now = crate::timeutil::now();
    let row = |s: &crate::engine::TargetState| Row { label: s.label().into(), host: s.host().into(), lat: s.latency_ms, up: s.up,
                                                     uptime: s.uptime_since_last_down(now), down: s.down_count };
    let c = cfg();
    let gps = a.gps.snapshot();
    let gps_log = if tab == Some(3) { crate::gps::outage_lines(&gps.disc_events) } else { vec![] };
    let st = a.engine.state.lock().unwrap_or_else(|e| e.into_inner());
    Snap { wan: st.wan_online, ip: st.public_ip.clone(), wan_uptime: st.wan_uptime(now), best_lat: st.best_public_latency(),
           disc: st.wan_disc_count, pubs: st.pub_states.iter().map(row).collect(), ints: st.int_states.iter().map(row).collect(),
           wan_log: if tab == Some(2) { st.wan_disc_log() } else { vec![] }, gps, gps_log, gps_enabled: c.gps_enabled, session: now - st.session_start,
           interval: c.check_interval_sec }
}

// ── Entry ──────────────────────────────────────────────────────────────────────

pub fn run() {
    let a = app().clone();
    register_class("NetWatchProMain", Some(wndproc), 0, true);
    let c = cfg();
    let (w, h) = (s(WIDTH), s(EXPANDED_H));
    let (sw, sh) = unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) };
    let hwnd = unsafe {
        CreateWindowExW(WS_EX_APPWINDOW, wide("NetWatchProMain").as_ptr(), wide(super::APP_NAME).as_ptr(),
                        WS_POPUP | WS_CLIPCHILDREN, (sw - w) / 2, (sh - h) / 3, w, h, 0, 0, hinstance(), std::ptr::null())
    };
    if hwnd == 0 { message_box(0, super::APP_NAME, "Could not create the main window.", MB_OK | MB_ICONERROR); return; }
    MAIN_HWND.store(hwnd, Ordering::SeqCst);
    ms(|m| m.taskbar_msg = unsafe { RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()) });

    // Engine / GPS threads only post messages; all drawing happens here.
    *a.engine.on_tick.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(move || unsafe { PostMessageW(hwnd, WM_ENGINE, 0, 0); }));
    *a.engine.on_wan.lock().unwrap_or_else(|e| e.into_inner()) = Some(Arc::new(move |up| unsafe { PostMessageW(hwnd, WM_ENGINE, if up { 1 } else { 2 }, 0); }));
    a.gps.set_on_change(Arc::new(move |_| unsafe { PostMessageW(hwnd, WM_ENGINE, 3, 0); }));

    unsafe {
        // Window icons (taskbar / alt-tab)
        let (big, small) = (icons::make_icon(32, true), icons::make_icon(icons::small_icon_size(), true));
        SendMessageW(hwnd, WM_SETICON, ICON_BIG, big);
        SendMessageW(hwnd, WM_SETICON, ICON_SMALL, small);
        SetTimer(hwnd, TIMER_ID, 1000, std::ptr::null());
    }
    tray_add(hwnd, false);

    let start_hidden = matches!(c.last_layout.as_str(), "deskband-row" | "deskband-col");
    if !start_hidden { unsafe { ShowWindow(hwnd, SW_SHOW); UpdateWindow(hwnd); } }
    if start_hidden { launch_deskband(&c.last_layout.replace("deskband-", "")); }

    unsafe {
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, 0, 0, 0) > 0 {
            // Tab / Enter / Esc navigation inside the Settings window
            let sw = settings::current();
            if sw != 0 && IsDialogMessageW(sw, &mut msg) != 0 { continue; }
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

// ── Window procedure ───────────────────────────────────────────────────────────

unsafe extern "system" fn wndproc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_PAINT => { on_paint(h); 0 }
        WM_ERASEBKGND => 1,
        WM_NCHITTEST => hit_test(h, l),
        WM_LBUTTONDOWN => { on_click(h, loword(l), hiword(l)); 0 }
        WM_MOUSEMOVE => {
            let hov = hit_at(loword(l), hiword(l));
            if ms(|s| { let ch = s.hover != hov; s.hover = hov; ch }) { InvalidateRect(h, std::ptr::null(), 0); }
            0
        }
        WM_MOUSEWHEEL => {
            let lines = ((w >> 16) as u16 as i16 as i32) * 3 / 120;
            ms(|s| {
                let t = s.tab;
                let v = if t == 4 { s.scroll[t] + lines } else { s.scroll[t] - lines };
                s.scroll[t] = v.clamp(0, s.max_scroll[t].max(0));
            });
            InvalidateRect(h, std::ptr::null(), 0);
            0
        }
        WM_TIMER => { tray_update(h); InvalidateRect(h, std::ptr::null(), 0); 0 }
        WM_ENGINE => {
            // wParam: 0 tick, 1 WAN up, 2 WAN down, 3 GPS change.  Losing the internet pops the window up
            // (unless it is running as a deskband) so an operator notices.
            if w == 2 && ms(|s| s.deskband) == 0 { show_window(h); }
            tray_update(h);
            deskband::refresh();
            InvalidateRect(h, std::ptr::null(), 0);
            0
        }
        WM_APPLIED => { deskband::refresh(); InvalidateRect(h, std::ptr::null(), 0); 0 }
        WM_TRAY => { on_tray(h, loword(l) as u32); 0 }
        WM_SHOW_EXISTING => { if ms(|s| s.deskband) == 0 { show_window(h); } 0 }
        WM_CLOSE => { hide_to_tray(h); 0 }
        WM_DESTROY => { KillTimer(h, TIMER_ID); tray_remove(h); PostQuitMessage(0); 0 }
        _ => {
            if m != 0 && m == ms(|s| s.taskbar_msg) { // Explorer restarted: its tray was wiped, add ours again
                ms(|s| { s.tray_online = None; s.tray_ok = false; });
                tray_add(h, false);
            }
            DefWindowProcW(h, m, w, l)
        }
    }
}

fn hit_at(x: i32, y: i32) -> Option<Act> { ms(|s| s.hits.iter().rev().find(|(r, _)| inside(r, x, y)).map(|(_, a)| *a)) }

fn hit_test(h: HWND, l: LPARAM) -> LRESULT {
    let mut r = RECT::default();
    unsafe { GetWindowRect(h, &mut r); }
    let (x, y) = (loword(l) - r.left, hiword(l) - r.top);
    let btn_w = s(HDR_H);
    if y >= 0 && y < s(HDR_H) && x < (r.right - r.left) - 4 * btn_w { HTCAPTION } else { HTCLIENT }
}

fn on_click(h: HWND, x: i32, y: i32) {
    let Some(act) = hit_at(x, y) else { return };
    match act {
        Act::Close | Act::Minimize => hide_to_tray(h),
        Act::DotMenu => {
            let (px, py) = menu_anchor(h, 0, s(HDR_H));
            match popup(h, &[(1, "Settings"), (2, "About"), (0, ""), (3, "Export config…"), (4, "Import config…"), (0, ""), (5, "Exit")], px, py, false) {
                1 => settings::open(h), 2 => about(h), 3 => export_config(h), 4 => import_config(h), 5 => exit_app(h), _ => {}
            }
        }
        Act::DeskMenu => {
            let (px, py) = menu_anchor(h, 0, s(HDR_H));
            match popup(h, &[(1, "Deskband – Row layout"), (2, "Deskband – Column layout")], px, py, false) {
                1 => launch_deskband("row"), 2 => launch_deskband("col"), _ => {}
            }
        }
        Act::ToggleIp => ms(|m| m.ip_visible = !m.ip_visible),
        Act::ToggleDetails => {
            let open = ms(|m| { m.details = !m.details; m.details });
            unsafe { SetWindowPos(h, 0, 0, 0, s(WIDTH), s(if open { EXPANDED_H } else { COLLAPSED_H }), SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE); }
        }
        Act::Tab(i) => ms(|m| m.tab = i),
        Act::Reset => {
            if message_box(h, "Reset Session", "Clear WAN disconnect count and log?", MB_YESNO | MB_ICONQUESTION) == IDYES {
                app().engine.reset_session();
            }
        }
        Act::OpenLogs => shell_open(&crate::paths::paths().log_dir.to_string_lossy()),
    }
    unsafe { InvalidateRect(h, std::ptr::null(), 0); }
}

fn menu_anchor(h: HWND, cx: i32, cy: i32) -> (i32, i32) {
    let mut p = POINT { x: cx, y: cy };
    unsafe { ClientToScreen(h, &mut p); GetCursorPos(&mut p); }
    (p.x, p.y)
}

/// Show a popup menu at screen (x, y) and return the chosen id (0 = none).  id 0 entries are separators.
pub fn popup(h: HWND, items: &[(u32, &str)], x: i32, y: i32, bottom_align: bool) -> u32 {
    unsafe {
        let menu = CreatePopupMenu();
        for (id, t) in items {
            if *id == 0 { AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null()); } else { AppendMenuW(menu, MF_STRING, *id as usize, wide(t).as_ptr()); }
        }
        SetForegroundWindow(h); // required, or the menu won't dismiss when the user clicks elsewhere
        let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON | if bottom_align { TPM_BOTTOMALIGN } else { 0 },
                                 x, y, 0, h, std::ptr::null());
        DestroyMenu(menu);
        cmd.max(0) as u32
    }
}

// ── Window / layout management ─────────────────────────────────────────────────

pub fn show_window(h: HWND) { unsafe { ShowWindow(h, SW_SHOW); SetForegroundWindow(h); } }
pub fn hide_to_tray(h: HWND) { unsafe { ShowWindow(h, SW_HIDE); } }
fn toggle_window(h: HWND) { if unsafe { IsWindowVisible(h) } != 0 { hide_to_tray(h) } else { show_window(h) } }

pub fn launch_deskband(layout: &str) {
    let h = main_hwnd();
    let old = ms(|m| std::mem::replace(&mut m.deskband, 0));
    if old != 0 { unsafe { DestroyWindow(old); } }
    super::save_layout(&format!("deskband-{}", layout));
    hide_to_tray(h);
    let d = deskband::create(layout);
    ms(|m| m.deskband = d);
}

/// Called by the deskband's buttons.
pub fn deskband_closed(restore: bool) {
    let d = ms(|m| std::mem::replace(&mut m.deskband, 0));
    if d != 0 { unsafe { DestroyWindow(d); } }
    super::save_layout("main");
    if restore { show_window(main_hwnd()); }
}

pub fn exit_app(h: HWND) {
    super::save_layout("main");
    let a = app();
    a.engine.stop(false); // exiting: don't wait for in-flight pings
    a.gps.stop(false);
    let d = ms(|m| std::mem::replace(&mut m.deskband, 0));
    if d != 0 { unsafe { DestroyWindow(d); } }
    unsafe { DestroyWindow(h); }
}

fn export_config(h: HWND) {
    let Some(path) = pick_file(h, "Export Configuration", &[("JSON config", "*.json"), ("All files", "*.*")], true, "NetWatchPro_config.json", "json") else { return };
    let c = cfg();
    match std::fs::write(&path, c.to_export_value().to_pretty()) {
        Ok(()) => {
            let note = if c.log_submit.smtp_password.is_empty() { "" } else { "\n\nThe SMTP password was NOT included — add it to the file (or re-enter it on the target machine) if you need it." };
            message_box(h, "Export complete", &format!("Configuration saved to:\n{}{}", path, note), MB_OK | MB_ICONINFORMATION);
        }
        Err(e) => { message_box(h, "Export failed", &e.to_string(), MB_OK | MB_ICONERROR); }
    }
}

fn import_config(h: HWND) {
    let Some(path) = pick_file(h, "Import Configuration", &[("JSON config", "*.json"), ("All files", "*.*")], false, "", "json") else { return };
    let res = std::fs::read(&path).map_err(|e| e.to_string())
        .and_then(|b| crate::json::parse(&crate::config::decode_text(&b)))
        .and_then(|v| crate::config::import_preview(&v, &cfg()));
    match res {
        Err(e) => { message_box(h, "Import failed", &e, MB_OK | MB_ICONERROR); }
        Ok((merged, changed)) => {
            // log_submit decides where system info + logs get sent: make the user look at it first.
            if !changed.is_empty() {
                let list: Vec<String> = changed.iter().map(|(k, v)| format!("  {}: {}", k, v)).collect();
                let pw = &cfg().log_submit.smtp_password;
                let note = if !pw.is_empty() && *pw == merged.log_submit.smtp_password && changed.iter().any(|(k, _)| k == "smtp_host" || k == "smtp_port") {
                    "\n\nYour saved SMTP password will be used with the new mail server."
                } else { "" };
                let q = format!("This file changes where this PC sends data, or how it is protected:\n\n{}{}\n\nOnly continue if you trust this file.  Apply it?", list.join("\n"), note);
                if message_box(h, "Import — log destinations", &q, MB_YESNO | MB_ICONWARNING) != IDYES { return; }
            }
            match super::apply_config(merged) {
                Ok(()) => { message_box(h, "Import complete", "Configuration imported and applied.", MB_OK | MB_ICONINFORMATION); }
                Err(e) => { message_box(h, "Import failed", &e, MB_OK | MB_ICONERROR); }
            }
        }
    }
}

// ── Tray ───────────────────────────────────────────────────────────────────────

fn nid(h: HWND) -> NOTIFYICONDATAW {
    let mut n: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
    n.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
    n.hWnd = h;
    n.uID = TRAY_ID;
    n
}
fn set_tip(n: &mut NOTIFYICONDATAW, tip: &str) {
    let w: Vec<u16> = tip.encode_utf16().take(127).collect();
    n.szTip = [0; 128];
    n.szTip[..w.len()].copy_from_slice(&w);
}

fn tray_add(h: HWND, online: bool) {
    let icon = icons::make_icon(icons::small_icon_size(), online);
    let mut n = nid(h);
    n.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    n.uCallbackMessage = WM_TRAY;
    n.hIcon = icon;
    set_tip(&mut n, super::APP_NAME);
    // Right after logon the taskbar may not be ready and this fails; tray_update tries again.
    // NIM_MODIFY covers an add that timed out but did go through.
    let ok = unsafe { Shell_NotifyIconW(NIM_ADD, &mut n) != 0 || Shell_NotifyIconW(NIM_MODIFY, &mut n) != 0 };
    let old = ms(|m| { let o = m.tray_icon; m.tray_icon = icon; m.tray_online = Some(online); m.tray_tip = super::APP_NAME.into(); m.tray_ok = ok; o });
    if old != 0 { unsafe { DestroyIcon(old); } }
}

fn tray_remove(h: HWND) { let mut n = nid(h); unsafe { Shell_NotifyIconW(NIM_DELETE, &mut n); } }

/// Only touch the shell when what the icon shows (online/offline) or its tooltip changed.
fn tray_update(h: HWND) {
    let (online, lat) = { let st = app().engine.state.lock().unwrap_or_else(|e| e.into_inner()); (st.wan_online, st.best_public_latency()) };
    let on = online == Some(true);
    let tip = format!("{} – {}", super::APP_NAME, match (online, lat) { (Some(true), Some(l)) => format!("Online {} ms", fmt_ms(l)), (Some(true), None) => "Online".into(),
                                                                         (Some(false), _) => "OFFLINE".into(), _ => "Checking…".into() });
    if !ms(|m| m.tray_ok) { tray_add(h, on); }
    let (icon_changed, tip_changed) = ms(|m| (m.tray_online != Some(on), m.tray_tip != tip));
    if !icon_changed && !tip_changed { return; }
    let mut n = nid(h);
    n.uFlags = NIF_TIP;
    let mut old_icon = 0;
    if icon_changed {
        let icon = icons::make_icon(icons::small_icon_size(), on);
        n.uFlags |= NIF_ICON;
        n.hIcon = icon;
        old_icon = ms(|m| { let o = m.tray_icon; m.tray_icon = icon; m.tray_online = Some(on); o });
    }
    set_tip(&mut n, &tip);
    ms(|m| m.tray_tip = tip);
    let ok = unsafe { Shell_NotifyIconW(NIM_MODIFY, &mut n) } != 0;
    ms(|m| m.tray_ok = ok);
    if old_icon != 0 { unsafe { DestroyIcon(old_icon); } }
}

fn on_tray(h: HWND, mouse_msg: u32) {
    match mouse_msg {
        WM_LBUTTONUP => toggle_window(h),
        WM_RBUTTONUP => {
            let mut p = POINT::default();
            unsafe { GetCursorPos(&mut p); }
            let items: [(u32, &str); 11] = [(1, "Show / Hide"), (2, "Deskband Row"), (3, "Deskband Column"), (0, ""), (4, "Settings"), (5, "About"),
                                            (0, ""), (6, "Reset Session"), (7, "Open Log Folder"), (0, ""), (8, "Exit")];
            match popup(h, &items, p.x, p.y, true) {
                1 => toggle_window(h), 2 => launch_deskband("row"), 3 => launch_deskband("col"),
                4 => { show_window(h); settings::open(h) }, 5 => about(h),
                6 => on_click_act(h, Act::Reset), 7 => on_click_act(h, Act::OpenLogs), 8 => exit_app(h), _ => {}
            }
        }
        _ => {}
    }
}
fn on_click_act(h: HWND, a: Act) {
    match a {
        Act::Reset => if message_box(h, "Reset Session", "Clear WAN disconnect count and log?", MB_YESNO | MB_ICONQUESTION) == IDYES { app().engine.reset_session() },
        Act::OpenLogs => shell_open(&crate::paths::paths().log_dir.to_string_lossy()),
        _ => {}
    }
}

// ── Painting ───────────────────────────────────────────────────────────────────

fn on_paint(h: HWND) {
    unsafe {
        let mut ps: PAINTSTRUCT = std::mem::zeroed();
        let hdc = BeginPaint(h, &mut ps);
        let (w, ht) = client_size(h);
        if w > 0 && ht > 0 {
            // Double-buffer: draw everything off-screen, then blit once (no flicker).
            let mem = CreateCompatibleDC(hdc);
            let bmp = CreateCompatibleBitmap(hdc, w, ht);
            let old = SelectObject(mem, bmp);
            let cv = Canvas { dc: mem };
            let (details, ip_vis, tab, scroll, hover) = ms(|m| (m.details, m.ip_visible, m.tab, m.scroll, m.hover));
            let snap = snapshot(details.then_some(tab));
            let log = if details && tab == 4 {
                let v = crate::logging::mem_version();
                ms(|m| { if m.log_cache.0 != v { let (v, l) = crate::logging::mem_snapshot(); m.log_cache = (v, Rc::new(l)); } m.log_cache.1.clone() })
            } else { Rc::new(vec![]) };
            let (hits, max_scroll) = draw(&cv, w, ht, &snap, details, ip_vis, tab, scroll, hover, &log);
            ms(|m| { m.hits = hits; m.max_scroll = max_scroll; });
            BitBlt(hdc, 0, 0, w, ht, mem, 0, 0, SRCCOPY);
            SelectObject(mem, old);
            DeleteObject(bmp);
            DeleteDC(mem);
        }
        EndPaint(h, &ps);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw(cv: &Canvas, w: i32, h: i32, sn: &Snap, details: bool, ip_vis: bool, tab: usize, scroll: [i32; 5], hover: Option<Act>, log: &[String])
    -> (Vec<(RECT, Act)>, [i32; 5])
{
    let f = fonts();
    let mut hits: Vec<(RECT, Act)> = Vec::new();
    let mut max_scroll = [0i32; 5];
    let pad = s(8);
    cv.rect(0, 0, w, h, BG);

    // ── Header ──
    cv.rect(0, 0, w, s(HDR_H), HDR);
    let title_r = rc(s(12), 0, w, s(HDR_H));
    cv.text_in(title_r, "◉  NET WATCH PRO", ACCENT, f.title, DT_LEFT);
    let tw = cv.width("◉  NET WATCH PRO", f.title);
    cv.text_in(rc(s(12) + tw + s(8), 0, w, s(HDR_H)), &format!("v{}", crate::submit::VERSION), DIM, f.small, DT_LEFT);
    let bw = s(HDR_H);
    let btns = [(Act::Close, "×", rgb(0xc0, 0x39, 0x2b)), (Act::Minimize, "–", BTN_BLUE), (Act::DeskMenu, "⊟", BTN_BLUE), (Act::DotMenu, "⋯", BTN_BLUE)];
    for (i, (act, glyph, hov)) in btns.iter().enumerate() {
        let r = rc(w - (i as i32 + 1) * bw, 0, bw, s(HDR_H));
        let hot = hover == Some(*act);
        if hot { cv.fill(r, *hov); }
        cv.text_in(r, glyph, if hot { rgb(255, 255, 255) } else { DIM }, f.med, DT_CENTER);
        hits.push((r, *act));
    }
    cv.rect(0, s(HDR_H), w, 1, ACCENT);

    // ── Row 1: WAN ──
    let r1 = rc(pad, s(44), w - 2 * pad, s(56));
    cv.fill(r1, PANEL);
    let cy = r1.top + s(28);
    let (wcol, wtxt) = match sn.wan { Some(true) => (GREEN, "Online"), Some(false) => (RED, "OFFLINE"), None => (AMBER, "Checking…") };
    cv.text_in(rc(r1.left + s(8), r1.top, s(28), s(56)), "●", wcol, f.dot, DT_CENTER);
    cv.text_in(rc(r1.left + s(38), r1.top, s(96), s(56)), wtxt, wcol, f.med, DT_LEFT);
    let mut x = r1.left + s(136);
    cv.text_in(rc(x, r1.top, s(8), s(56)), "│", DIM, f.mono, DT_CENTER);
    x += s(12);
    cv.text_in(rc(x, r1.top, s(22), s(56)), "IP:", LBL, f.small_b, DT_LEFT);
    let ip_r = rc(x + s(22), r1.top + s(12), s(108), s(32));
    let (ip_txt, ip_col) = if ip_vis { (sn.ip.as_str(), FG) } else { ("●●●.●●●.●", DIM) };
    cv.text_in(ip_r, ip_txt, if hover == Some(Act::ToggleIp) { FG } else { ip_col }, f.mono, DT_LEFT);
    hits.push((ip_r, Act::ToggleIp));
    x += s(134);
    cv.text_in(rc(x - s(8), r1.top, s(8), s(56)), "│", DIM, f.mono, DT_CENTER);
    let tiles: [(&str, String, COLORREF); 3] = [
        ("ONLINE SINCE", if sn.wan_uptime > 0.0 { fmt_dur(sn.wan_uptime) } else { "—".into() }, FG),
        ("LATENCY", sn.best_lat.filter(|l| *l > 0.0).map(|l| format!("{}ms", fmt_ms(l))).unwrap_or_else(|| "—".into()), lat_color(sn.best_lat)),
        ("DISC#", sn.disc.to_string(), FG),
    ];
    let tile_w = ((r1.right - x - s(6)) / 3).max(s(60));
    for (i, (lbl, val, col)) in tiles.iter().enumerate() {
        let t = rc(x + i as i32 * (tile_w + s(3)), cy - s(20), tile_w, s(40));
        cv.fill(t, PANEL2);
        cv.text_in(rc(t.left + s(6), t.top + s(2), t.right - t.left - s(8), s(14)), lbl, LBL, f.tile_lbl, DT_LEFT);
        cv.text_in(rc(t.left + s(6), t.top + s(16), t.right - t.left - s(8), s(22)), val, *col, f.tile_val, DT_LEFT);
    }

    // ── Row 2: internal pills + GPS pill ──
    let py = s(106);
    let ph = s(26);
    let gps_txt;
    let (gps_col, gps_txt_col) = if !sn.gps_enabled { gps_txt = "GPS Disabled"; (DIM, DIM) }
        else { match sn.gps.online { Some(true) => { gps_txt = "GPS Online"; (GREEN, LBL) } Some(false) => { gps_txt = "GPS Offline"; (RED, RED) } None => { gps_txt = "GPS …"; (AMBER, DIM) } } };
    let gw = cv.width(gps_txt, f.small_b) + s(26);
    let gr = rc(w - pad - gw, py, gw, ph);
    cv.fill(gr, PANEL2);
    cv.dot(gr.left + s(10), gr.top + ph / 2, s(4), gps_col);
    cv.text_in(rc(gr.left + s(20), gr.top, gw - s(20), ph), gps_txt, gps_txt_col, f.small_b, DT_LEFT);
    let mut px = pad;
    let clip = cv.clip(rc(0, py, gr.left - s(4), ph));
    for st in &sn.ints {
        let (txt, col, dcol) = match st.up { Some(true) => (format!("{}  Up", st.label), LBL, GREEN), Some(false) => (format!("{}  Down", st.label), RED, RED), None => (st.label.clone(), DIM, DIM) };
        let pw = cv.width(&txt, f.small_b) + s(26);
        let pr = rc(px, py, pw, ph);
        cv.fill(pr, PANEL2);
        cv.dot(pr.left + s(10), pr.top + ph / 2, s(4), dcol);
        cv.text_in(rc(pr.left + s(20), pr.top, pw - s(20), ph), &txt, col, f.small_b, DT_LEFT);
        px += pw + s(4);
    }
    cv.unclip(clip);

    // ── Details toggle bar ──
    let tb = rc(pad, s(138), w - 2 * pad, s(22));
    cv.fill(tb, HDR);
    cv.text_in(rc(tb.left + s(8), tb.top, s(200), tb.bottom - tb.top), if details { "▼  DETAILS" } else { "▶  DETAILS" }, DIM, f.small_b, DT_LEFT);
    hits.push((tb, Act::ToggleDetails));

    // ── Status bar ──
    let sb = rc(0, h - s(24), w, s(24));
    cv.fill(sb, HDR);
    cv.text_in(rc(s(10), sb.top, w - s(20), s(24)),
               &format!("Session: {}  |  Pub: {}  Int: {}  |  Interval: {}s", fmt_dur(sn.session), sn.pubs.len(), sn.ints.len(), sn.interval),
               DIM, f.small, DT_LEFT);
    cv.text_in(rc(s(10), sb.top, w - s(20), s(24)), &app().hostname, DIM, f.small, DT_RIGHT);

    if !details { return (hits, max_scroll); }

    // ── Tabs ──
    let ty = s(164);
    let mut tx = pad;
    for (i, name) in TABS.iter().enumerate() {
        let tw = cv.width(name, f.small) + s(22);
        let r = rc(tx, ty, tw, s(24));
        let sel = tab == i;
        cv.fill(r, if sel { BTN_BLUE } else { PANEL });
        cv.text_in(r, name, if sel { FG } else { DIM }, f.small, DT_CENTER);
        hits.push((r, Act::Tab(i)));
        tx += tw + s(2);
    }
    let content = rc(pad, ty + s(24), w - 2 * pad, sb.top - (ty + s(24)) - s(4));
    cv.fill(content, if tab == 4 { rgb(5, 13, 20) } else { PANEL });
    let inner = RECT { left: content.left + s(6), top: content.top + s(6), right: content.right - s(6), bottom: content.bottom - s(6) };
    let clip = cv.clip(content);
    match tab {
        0 | 1 => max_scroll[tab] = draw_table(cv, inner, if tab == 0 { &sn.pubs } else { &sn.ints }, tab == 0, scroll[tab]),
        2 => {
            let btn_h = s(26);
            let text_area = RECT { bottom: inner.bottom - btn_h - s(6), ..inner };
            max_scroll[2] = draw_lines(cv, text_area, &sn.wan_log, scroll[2], false, FG);
            let b1 = rc(inner.left, inner.bottom - btn_h, s(110), btn_h);
            let b2 = rc(b1.right + s(8), inner.bottom - btn_h, s(100), btn_h);
            cv.button(b1, "Reset Session", if hover == Some(Act::Reset) { rgb(0x7a, 0x3a, 0x3a) } else { BTN_RED }, rgb(255, 255, 255), f.small);
            cv.button(b2, "Open Logs", if hover == Some(Act::OpenLogs) { rgb(0x2a, 0x5a, 0x8a) } else { BTN_BLUE }, rgb(255, 255, 255), f.small);
            hits.push((b1, Act::Reset));
            hits.push((b2, Act::OpenLogs));
        }
        3 => max_scroll[3] = draw_gps(cv, inner, sn, scroll[3]),
        _ => max_scroll[4] = draw_lines(cv, inner, log, scroll[4], true, rgb(0x60, 0xe0, 0x60)),
    }
    cv.unclip(clip);
    (hits, max_scroll)
}

/// Target table; scrolls when there are more targets than fit.  Returns max scroll.
fn draw_table(cv: &Canvas, r: RECT, rows: &[Row], public: bool, scroll: i32) -> i32 {
    let f = fonts();
    let cw = r.right - r.left;
    let cols = [0.26f32, 0.24, 0.14, 0.14, 0.22];
    let heads = ["Label", "Host", "Latency", "● Status", if public { "Uptime" } else { "Down#" }];
    let mut x = r.left;
    let xs: Vec<i32> = cols.iter().map(|c| { let v = x; x += (cw as f32 * c) as i32; v }).collect();
    for (i, hd) in heads.iter().enumerate() { cv.text_in(rc(xs[i], r.top, cw / 5, s(20)), hd, LBL, f.small_b, DT_LEFT); }
    cv.rect(r.left, r.top + s(21), cw, 1, DB_BORDER);
    let mut y = r.top + s(24);
    let vis = ((r.bottom - y) / s(20)).max(1) as usize;
    let max = rows.len().saturating_sub(vis) as i32;
    for row in rows.iter().skip(scroll.clamp(0, max) as usize).take(vis) {
        let lat = row.lat.filter(|l| *l > 0.0).map(|l| format!("{} ms", fmt_ms(l))).unwrap_or_else(|| "—".into());
        let (st, col) = match row.up { Some(true) => ("● Up", GREEN), Some(false) => ("● Down", RED), None => ("?", DIM) };
        let last = if public { if row.up == Some(true) { fmt_dur(row.uptime) } else { "offline".into() } } else { row.down.to_string() };
        let cells: [(&str, COLORREF); 5] = [(&row.label, FG), (&row.host, FG), (&lat, lat_color(row.lat)), (st, col), (&last, FG)];
        for (i, (t, c)) in cells.iter().enumerate() { cv.text_in(rc(xs[i], y, (cw as f32 * cols[i]) as i32 - s(4), s(20)), t, *c, f.mono, DT_LEFT); }
        y += s(20);
    }
    max
}

/// Scrollable text.  `from_bottom`: offset counts lines scrolled up from the newest line.  Returns max scroll.
fn draw_lines(cv: &Canvas, r: RECT, lines: &[String], scroll: i32, from_bottom: bool, col: COLORREF) -> i32 {
    let f = fonts();
    let lh = s(15);
    let vis = ((r.bottom - r.top) / lh).max(1) as usize;
    let max = lines.len().saturating_sub(vis) as i32;
    let sc = scroll.clamp(0, max) as usize;
    let first = if from_bottom { lines.len().saturating_sub(vis + sc) } else { sc };
    for (i, line) in lines.iter().skip(first).take(vis).enumerate() {
        cv.text_in(rc(r.left, r.top + i as i32 * lh, r.right - r.left, lh), line, col, f.mono, DT_LEFT);
    }
    max
}

fn draw_gps(cv: &Canvas, r: RECT, sn: &Snap, scroll: i32) -> i32 {
    let f = fonts();
    let g = &sn.gps;
    let (stat, scol) = match (sn.gps_enabled, g.online) { (false, _) => ("GPS disabled".to_string(), DIM), (_, Some(true)) => ("● GPS Online".into(), GREEN),
                                                           (_, Some(false)) => ("● GPS Offline".into(), RED), _ => ("Waiting for signal…".into(), AMBER) };
    let qual = match g.fix_quality.unwrap_or(0) { 0 => "No fix", 1 => "GPS", 2 => "DGPS", 3 => "PPS", 4 => "RTK", 5 => "Float RTK", 6 => "Estimated", _ => "—" };
    let dash = || "—".to_string();
    let fields: [(&str, String, COLORREF); 11] = [
        ("Status:", stat, scol), ("Fix type:", g.fix_type.clone().unwrap_or_else(dash), FG),
        ("Latitude:", g.lat_str(), FG), ("Longitude:", g.lon_str(), FG),
        ("Speed:", g.speed_mph().map(|v| format!("{} mph", v)).unwrap_or_else(dash), FG),
        ("Heading:", g.heading.map(|v| format!("{:.1}°", v)).unwrap_or_else(dash), FG),
        ("Altitude:", g.altitude_m.map(|v| format!("{:.1} m", v)).unwrap_or_else(dash), FG),
        ("Satellites:", g.satellites.map(|v| v.to_string()).unwrap_or_else(dash), FG),
        ("UTC time:", g.utc_time.clone().unwrap_or_else(dash), FG),
        ("Fix quality:", if g.fix_quality.is_some() { qual.to_string() } else { dash() }, FG),
        ("Device ID:", g.device_id.clone().unwrap_or_else(dash), FG),
    ];
    let half = (r.right - r.left) / 2;
    let lw = s(84);
    for (i, (l, v, c)) in fields.iter().enumerate() {
        let (col, row) = ((i % 2) as i32, (i / 2) as i32);
        let (x, y) = (r.left + col * half, r.top + row * s(22));
        cv.text_in(rc(x, y, lw, s(22)), l, LBL, f.small_b, DT_LEFT);
        cv.text_in(rc(x + lw, y, half - lw - s(4), s(22)), v, *c, f.mono, DT_LEFT);
    }
    let y = r.top + 6 * s(22) + s(4);
    cv.rect(r.left, y, r.right - r.left, 1, DIM);
    cv.text_in(rc(r.left, y + s(4), r.right - r.left, s(18)), "GPS Disconnect Log", ACCENT, f.mono_b, DT_LEFT);
    draw_lines(cv, RECT { top: y + s(24), ..r }, &sn.gps_log, scroll, false, FG)
}

// ── About ──────────────────────────────────────────────────────────────────────

fn about(parent: HWND) {
    let existing = ms(|m| m.about);
    if existing != 0 { unsafe { SetForegroundWindow(existing); } return; }
    register_class("NetWatchProAbout", Some(about_proc), 0, true);
    let (w, h) = (s(400), s(440));
    let mut pr = RECT::default();
    unsafe { GetWindowRect(parent, &mut pr); }
    let hwnd = unsafe {
        CreateWindowExW(0, wide("NetWatchProAbout").as_ptr(), wide(&format!("About {}", super::APP_NAME)).as_ptr(),
                        WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_VISIBLE, pr.left + 20, pr.top + 40, w, h, 0, 0, hinstance(), std::ptr::null())
    };
    ms(|m| m.about = hwnd);
}

thread_local! { static ABOUT_HITS: RefCell<Vec<(RECT, String)>> = RefCell::new(vec![]); }

unsafe extern "system" fn about_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(h, &mut ps);
            let (cw, ch) = client_size(h);
            let cv = Canvas { dc };
            let f = fonts();
            cv.rect(0, 0, cw, ch, BG);
            cv.rect(0, 0, cw, s(4), ACCENT);
            cv.text_in(rc(0, s(14), cw, s(56)), "◉", ACCENT, f.big, DT_CENTER);
            cv.text_in(rc(0, s(74), cw, s(26)), super::APP_NAME, FG, f.title, DT_CENTER);
            cv.text_in(rc(0, s(100), cw, s(20)), &format!("Version {}", crate::submit::VERSION), DIM, f.mono, DT_CENTER);
            cv.rect(s(28), s(130), cw - s(56), 1, DIM);
            let lines = [("Monitors your WAN connectivity and internal", DIM), ("network hosts with per-target latency,", DIM),
                         ("disconnect tracking, GPS status and", DIM), ("configurable alerts.", DIM), ("", BG),
                         ("Public IP via ipify.org  ·  Native Win32, written in Rust", DIM), ("", BG), ("All data stays local. No telemetry.", LBL)];
            for (i, (t, c)) in lines.iter().enumerate() { cv.text_in(rc(0, s(140) + i as i32 * s(19), cw, s(19)), t, *c, f.small, DT_CENTER); }
            cv.rect(s(28), s(300), cw - s(56), 1, DIM);
            let p = crate::paths::paths();
            let mut hits = vec![];
            for (i, (pre, path)) in [("Config:  ", p.config_file.parent().map(|x| x.to_path_buf()).unwrap_or_default()), ("Logs:    ", p.log_dir.clone())].into_iter().enumerate() {
                let y = s(312) + i as i32 * s(20);
                cv.text(s(28), y, pre, DIM, f.small);
                let pw = cv.width(pre, f.small);
                let txt = path.to_string_lossy().to_string();
                cv.text(s(28) + pw, y, &txt, ACCENT, f.small);
                hits.push((rc(s(28) + pw, y, cv.width(&txt, f.small), s(16)), txt));
            }
            let b = rc((cw - s(100)) / 2, ch - s(56), s(100), s(30));
            cv.button(b, "Close", ACCENT, rgb(255, 255, 255), f.ui);
            hits.push((b, String::new()));
            ABOUT_HITS.with(|a| *a.borrow_mut() = hits);
            EndPaint(h, &ps);
            0
        }
        WM_ERASEBKGND => 1,
        WM_LBUTTONDOWN => {
            let (x, y) = (loword(l), hiword(l));
            let hit = ABOUT_HITS.with(|a| a.borrow().iter().find(|(r, _)| inside(r, x, y)).map(|(_, p)| p.clone()));
            match hit { Some(p) if p.is_empty() => { DestroyWindow(h); } Some(p) => shell_open(&p), None => {} }
            0
        }
        WM_DESTROY => { ms(|s| s.about = 0); 0 }
        _ => DefWindowProcW(h, m, w, l),
    }
}
