//! Deskband: a small always-on-top, draggable status strip (row or column layout) showing
//! WAN state and the internal-target pills.

use super::canvas::*;
use super::*;
use std::cell::RefCell;

enum Kind { Dot(COLORREF, i32), Text(String, COLORREF, isize, u32), VSep, HSep, Restore, Close }
struct Item { r: RECT, k: Kind }

struct Db { hwnd: HWND, layout: String, items: Vec<Item>, size: (i32, i32) }
thread_local! { static DB: RefCell<Db> = RefCell::new(Db { hwnd: 0, layout: "row".into(), items: vec![], size: (0, 0) }); }
fn db<R>(f: impl FnOnce(&mut Db) -> R) -> R { DB.with(|d| f(&mut d.borrow_mut())) }

fn state() -> (Option<bool>, Vec<(String, Option<bool>)>) {
    let st = app().engine.state.lock().unwrap_or_else(|e| e.into_inner());
    (st.wan_online, st.int_states.iter().map(|t| (t.label().to_string(), t.up)).collect())
}

fn compute(cv: &Canvas, layout: &str) -> (Vec<Item>, i32, i32) {
    let f = fonts();
    let (wan, pills) = state();
    let (wcol, wtxt) = match wan { Some(true) => (GREEN, "Online"), Some(false) => (RED, "Offline"), None => (AMBER, "…") };
    let px = s(10);
    let pill_col = |up: Option<bool>| match up { Some(true) => (GREEN, LBL), Some(false) => (RED, RED), None => (DIM, DIM) };
    let mut v: Vec<Item> = Vec::new();
    let tw = cv.width(wtxt, f.mono_b);
    if layout == "row" {
        let h = s(32);
        let mut x = 1 + px;
        v.push(Item { r: rc(x, 0, s(14), h), k: Kind::Dot(wcol, s(5)) });
        x += s(16);
        v.push(Item { r: rc(x, 0, tw + 4, h), k: Kind::Text(wtxt.into(), wcol, f.mono_b, DT_LEFT) });
        x += tw + px;
        v.push(Item { r: rc(x, s(5), 1, h - s(10)), k: Kind::VSep });
        x += 1;
        for (label, up) in &pills {
            let (dc, tc) = pill_col(*up);
            let lw = cv.width(label, f.small);
            x += s(8);
            v.push(Item { r: rc(x, s(5), 1, h - s(10)), k: Kind::VSep });
            x += s(6);
            v.push(Item { r: rc(x, 0, s(12), h), k: Kind::Dot(dc, s(4)) });
            x += s(12);
            v.push(Item { r: rc(x, 0, lw + 4, h), k: Kind::Text(label.clone(), tc, f.small, DT_LEFT) });
            x += lw + s(8);
        }
        x += s(6);
        v.push(Item { r: rc(x, 0, s(18), h), k: Kind::Restore });
        x += s(18);
        v.push(Item { r: rc(x, 0, s(18), h), k: Kind::Close });
        x += s(18) + s(6);
        (v, x + 1, h + 2)
    } else {
        let mut w = 2 * px + s(16) + tw + s(44);
        for (label, _) in &pills { w = w.max(px + s(16) + cv.width(label, f.small) + px); }
        w = w.max(s(150));
        let mut y = 1;
        let rh = s(28);
        v.push(Item { r: rc(1 + px, y, s(14), rh), k: Kind::Dot(wcol, s(5)) });
        v.push(Item { r: rc(1 + px + s(16), y, tw + 4, rh), k: Kind::Text(wtxt.into(), wcol, f.mono_b, DT_LEFT) });
        v.push(Item { r: rc(w - px - s(36) + 1, y, s(18), rh), k: Kind::Restore });
        v.push(Item { r: rc(w - px - s(18) + 1, y, s(18), rh), k: Kind::Close });
        y += rh;
        v.push(Item { r: rc(1 + s(4), y, w - s(8), 1), k: Kind::HSep });
        y += 1;
        for (label, up) in &pills {
            let (dc, tc) = pill_col(*up);
            v.push(Item { r: rc(1 + px, y, s(12), s(22)), k: Kind::Dot(dc, s(4)) });
            v.push(Item { r: rc(1 + px + s(16), y, w - px - s(16), s(22)), k: Kind::Text(label.clone(), tc, f.small, DT_LEFT) });
            y += s(22);
        }
        (v, w + 2, y + 1 + s(2))
    }
}

pub fn create(layout: &str) -> HWND {
    register_class("NetWatchProDeskband", Some(proc_), 0, true);
    let sdc = unsafe { GetDC(0) };
    let (items, w, h) = compute(&Canvas { dc: sdc }, layout);
    unsafe { ReleaseDC(0, sdc); }
    let sw = unsafe { GetSystemMetrics(SM_CXSCREEN) };
    let hwnd = unsafe {
        CreateWindowExW(WS_EX_TOPMOST | WS_EX_TOOLWINDOW, wide("NetWatchProDeskband").as_ptr(), wide("NetWatch Pro Deskband").as_ptr(),
                        WS_POPUP, sw - w - s(20), s(30), w, h, 0, 0, hinstance(), std::ptr::null())
    };
    db(|d| { d.hwnd = hwnd; d.layout = layout.into(); d.items = items; d.size = (w, h); });
    unsafe { ShowWindow(hwnd, SW_SHOWNOACTIVATE); SetTimer(hwnd, 1, 1000, std::ptr::null()); }
    hwnd
}

/// Settings changed: the number of pills may differ, so re-measure and resize.
pub fn refresh() {
    let (hwnd, layout) = db(|d| (d.hwnd, d.layout.clone()));
    if hwnd == 0 { return; }
    let sdc = unsafe { GetDC(0) };
    let (items, w, h) = compute(&Canvas { dc: sdc }, &layout);
    unsafe { ReleaseDC(0, sdc); }
    let changed = db(|d| { let c = d.size != (w, h); d.items = items; d.size = (w, h); c });
    unsafe {
        if changed { SetWindowPos(hwnd, 0, 0, 0, w, h, SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE); }
        InvalidateRect(hwnd, std::ptr::null(), 0);
    }
}

/// Engine tick: just repaint (colours changed); sizes only change with the config.
pub fn invalidate() {
    let hwnd = db(|d| d.hwnd);
    if hwnd != 0 { unsafe { InvalidateRect(hwnd, std::ptr::null(), 0); } }
}

unsafe extern "system" fn proc_(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_PAINT => {
            let mut ps: PAINTSTRUCT = std::mem::zeroed();
            let dc = BeginPaint(h, &mut ps);
            let (cw, ch) = client_size(h);
            let layout = db(|d| d.layout.clone());
            let cv0 = Canvas { dc };
            let (items, _, _) = compute(&cv0, &layout); // fresh colours/labels on every paint
            let mem = CreateCompatibleDC(dc);
            let bmp = CreateCompatibleBitmap(dc, cw.max(1), ch.max(1));
            let old = SelectObject(mem, bmp);
            let cv = Canvas { dc: mem };
            cv.rect(0, 0, cw, ch, DB_BORDER);
            cv.rect(1, 1, cw - 2, ch - 2, DB_BG);
            let f = fonts();
            for it in &items {
                match &it.k {
                    Kind::Dot(c, rad) => cv.dot(it.r.left + (it.r.right - it.r.left) / 2, it.r.top + (it.r.bottom - it.r.top) / 2, *rad, *c),
                    Kind::Text(t, c, font, al) => cv.text_in(it.r, t, *c, *font, *al),
                    Kind::VSep | Kind::HSep => cv.fill(it.r, DB_BORDER),
                    Kind::Restore => cv.text_in(it.r, "⊡", DIM, f.mono, DT_CENTER),
                    Kind::Close => cv.text_in(it.r, "✕", DIM, f.small, DT_CENTER),
                }
            }
            db(|d| d.items = items);
            BitBlt(dc, 0, 0, cw, ch, mem, 0, 0, SRCCOPY);
            SelectObject(mem, old); DeleteObject(bmp); DeleteDC(mem);
            EndPaint(h, &ps);
            0
        }
        WM_ERASEBKGND => 1,
        WM_TIMER => { InvalidateRect(h, std::ptr::null(), 0); 0 }
        WM_NCHITTEST => {
            let mut r = RECT::default();
            GetWindowRect(h, &mut r);
            let (x, y) = (loword(l) - r.left, hiword(l) - r.top);
            let on_btn = db(|d| d.items.iter().any(|i| matches!(i.k, Kind::Restore | Kind::Close) && inside(&i.r, x, y)));
            if on_btn { HTCLIENT } else { HTCAPTION } // everything else drags the strip
        }
        WM_LBUTTONDOWN => {
            let (x, y) = (loword(l), hiword(l));
            let act = db(|d| d.items.iter().find_map(|i| match i.k { Kind::Restore if inside(&i.r, x, y) => Some(true), Kind::Close if inside(&i.r, x, y) => Some(false), _ => None }));
            if let Some(restore) = act { main_win::deskband_closed(restore); }
            0
        }
        0x007B => { // WM_CONTEXTMENU
            let layout = db(|d| d.layout.clone());
            let other = if layout == "row" { "Switch to column layout" } else { "Switch to row layout" };
            let mut p = POINT::default();
            GetCursorPos(&mut p);
            match main_win::popup(h, &[(1, "Restore main window"), (2, other), (0, ""), (3, "Close deskband")], p.x, p.y, false) {
                1 => main_win::deskband_closed(true),
                2 => main_win::launch_deskband(if layout == "row" { "col" } else { "row" }),
                3 => main_win::deskband_closed(false),
                _ => {}
            }
            0
        }
        WM_DESTROY => { KillTimer(h, 1); db(|d| { if d.hwnd == h { d.hwnd = 0; } }); 0 }
        _ => DefWindowProcW(h, m, w, l),
    }
}
