//! Settings window: native Win32 controls (tab control + edits/combos/checkboxes/listboxes).

use super::*;
use crate::config::{Config, SoundDef, Target, SOUND_PRESETS};
use std::cell::RefCell;

const WM_SUBMIT_DONE: u32 = WM_APP + 20;
const REG_RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const SVC: &str = "NetWatchProSvc";
const PAGES: [&str; 6] = ["General", "Public", "Internal", "GPS", "Logging", "Startup"];

#[derive(Clone, Copy, PartialEq, Debug)]
enum PanelOp { Select, Add, Update, Delete, Up, Down }
#[derive(Clone, Copy, PartialEq, Debug)]
enum Action {
    Save, Cancel, Test(usize), Browse(usize), Preset(usize), Panel(bool, PanelOp),
    PurgeNow, SubmitLogs, OpenLogs, InstallService, UninstallService,
}

#[derive(Clone, Copy)]
struct Snd { combo: HWND, path: HWND, browse: HWND, mute: HWND }
struct Panel { list: HWND, label: HWND, host: HWND, targets: Vec<Target>, sel: Option<usize>, down: Option<usize>, up: Option<usize> }

struct St {
    hwnd: HWND, tab: HWND, pages: Vec<Vec<HWND>>, actions: Vec<(u32, Action)>, next_id: u32,
    snds: Vec<Snd>,
    interval: HWND, timeout: HWND, ip_ref: HWND, mute_int: HWND,
    gps_enabled: HWND, gps_port: HWND, gps_timeout: HWND, gps_src: HWND,
    log_file: HWND, log_syslog: HWND, sl_host: HWND, sl_port: HWND, log_max: HWND, usage: HWND, submit_btn: HWND,
    autostart: HWND,
    pubp: Panel, intp: Panel,
}
/// Result of the last Submit Logs run, handed from the worker thread to the UI thread.
static REPORT: Mutex<Option<crate::submit::Report>> = Mutex::new(None);
thread_local! { static ST: RefCell<Option<St>> = RefCell::new(None); }
fn st<R>(f: impl FnOnce(&mut St) -> R) -> Option<R> { ST.with(|s| s.borrow_mut().as_mut().map(f)) }

pub fn current() -> HWND { ST.with(|s| s.borrow().as_ref().map(|x| x.hwnd).unwrap_or(0)) }

// ── Control factory ────────────────────────────────────────────────────────────

fn mk(parent: HWND, class: &str, text: &str, style: u32, ex: u32, x: i32, y: i32, w: i32, h: i32, id: u32) -> HWND {
    unsafe {
        let c = CreateWindowExW(ex, wide(class).as_ptr(), wide(text).as_ptr(), WS_CHILD | WS_VISIBLE | style, s(x), s(y), s(w), s(h),
                                parent, id as isize, hinstance(), std::ptr::null());
        SendMessageW(c, WM_SETFONT, fonts().ui as usize, 1);
        c
    }
}

struct Form { parent: HWND, page: usize, x: i32, y: i32 }

impl Form {
    fn reg(&self, c: HWND) -> HWND { st(|t| t.pages[self.page].push(c)); c }
    fn id(&self, a: Action) -> u32 { st(|t| { let id = t.next_id; t.next_id += 1; t.actions.push((id, a)); id }).unwrap_or(0) }
    fn heading(&mut self, t: &str) {
        let c = mk(self.parent, "STATIC", t, SS_LEFT, 0, self.x, self.y, 480, 18, 0);
        unsafe { SendMessageW(c, WM_SETFONT, fonts().ui_b as usize, 1); }
        self.reg(c); self.y += 22;
    }
    fn note(&mut self, t: &str, lines: i32) { let c = mk(self.parent, "STATIC", t, SS_LEFT, 0, self.x + 4, self.y, 490, 15 * lines, 0); self.reg(c); self.y += 15 * lines + 4; }
    fn edit(&mut self, label: &str, text: &str, w: i32) -> HWND {
        self.reg(mk(self.parent, "STATIC", label, SS_LEFT, 0, self.x + 4, self.y + 3, 200, 18, 0));
        let e = mk(self.parent, "EDIT", text, WS_TABSTOP | ES_AUTOHSCROLL, WS_EX_CLIENTEDGE, self.x + 208, self.y, w, 22, 0);
        self.y += 28; self.reg(e)
    }
    fn check(&mut self, text: &str, on: bool) -> HWND {
        let c = mk(self.parent, "BUTTON", text, WS_TABSTOP | BS_AUTOCHECKBOX, 0, self.x + 4, self.y, 480, 20, 0);
        unsafe { SendMessageW(c, BM_SETCHECK, on as usize, 0); }
        self.y += 24; self.reg(c)
    }
    fn button(&mut self, text: &str, a: Action, x: i32, w: i32) -> HWND {
        let id = self.id(a);
        self.reg(mk(self.parent, "BUTTON", text, WS_TABSTOP | BS_PUSHBUTTON, 0, self.x + x, self.y, w, 24, id))
    }
    fn gap(&mut self, n: i32) { self.y += n; }

    /// Sound picker (preset + test + custom file).  Returns its index in St::snds.
    fn sound(&mut self, label: &str, sd: &SoundDef) -> usize {
        let key = st(|t| t.snds.len()).unwrap_or(0);
        self.reg(mk(self.parent, "STATIC", label, SS_LEFT, 0, self.x + 4, self.y, 300, 16, 0));
        self.y += 18;
        let mute = mk(self.parent, "BUTTON", "Mute", WS_TABSTOP | BS_AUTOCHECKBOX, 0, self.x + 4, self.y, 56, 22, 0);
        unsafe { SendMessageW(mute, BM_SETCHECK, sd.mute as usize, 0); }
        let cid = self.id(Action::Preset(key));
        let combo = mk(self.parent, "COMBOBOX", "", WS_TABSTOP | WS_VSCROLL | CBS_DROPDOWNLIST | CBS_HASSTRINGS, 0, self.x + 64, self.y, 210, 220, cid);
        for (i, p) in SOUND_PRESETS.iter().enumerate() {
            unsafe { SendMessageW(combo, CB_ADDSTRING, 0, wide(p).as_ptr() as isize); if *p == sd.preset { SendMessageW(combo, CB_SETCURSEL, i, 0); } }
        }
        let tid = self.id(Action::Test(key));
        let test = mk(self.parent, "BUTTON", "▶ Test", WS_TABSTOP | BS_PUSHBUTTON, 0, self.x + 282, self.y, 60, 22, tid);
        self.y += 26;
        let path = mk(self.parent, "EDIT", &sd.wav, WS_TABSTOP | ES_AUTOHSCROLL, WS_EX_CLIENTEDGE, self.x + 64, self.y, 278, 22, 0);
        let bid = self.id(Action::Browse(key));
        let browse = mk(self.parent, "BUTTON", "Browse…", WS_TABSTOP | BS_PUSHBUTTON, 0, self.x + 350, self.y, 70, 22, bid);
        self.y += 30;
        for c in [mute, combo, test, path, browse] { self.reg(c); }
        let snd = Snd { combo, path, browse, mute };
        st(|t| t.snds.push(snd));
        sync_snd_enabled(snd);
        key
    }
}

fn sync_snd_enabled(s: Snd) {
    let custom = unsafe { SendMessageW(s.combo, CB_GETCURSEL, 0, 0) } as usize == SOUND_PRESETS.len() - 1;
    unsafe { EnableWindow(s.path, custom as i32); EnableWindow(s.browse, custom as i32); }
}

fn read_snd(key: usize) -> SoundDef {
    let Some(sn) = st(|t| t.snds[key]) else { return SoundDef::new("None (silent)") };
    let i = unsafe { SendMessageW(sn.combo, CB_GETCURSEL, 0, 0) }.max(0) as usize;
    let preset = SOUND_PRESETS.get(i).copied().unwrap_or("None (silent)");
    let custom = i == SOUND_PRESETS.len() - 1;
    SoundDef { preset: preset.into(), wav: if custom { get_text(sn.path).trim().to_string() } else { String::new() },
               mute: unsafe { SendMessageW(sn.mute, BM_GETCHECK, 0, 0) } == 1 }
}
fn write_snd(key: usize, sd: &SoundDef) {
    let Some(sn) = st(|t| t.snds[key]) else { return };
    let idx = SOUND_PRESETS.iter().position(|p| *p == sd.preset).unwrap_or(0);
    unsafe { SendMessageW(sn.combo, CB_SETCURSEL, idx, 0); SendMessageW(sn.mute, BM_SETCHECK, sd.mute as usize, 0); }
    set_text(sn.path, &sd.wav);
    sync_snd_enabled(sn);
}

fn checked(h: HWND) -> bool { unsafe { SendMessageW(h, BM_GETCHECK, 0, 0) == 1 } }

// ── Open / build ───────────────────────────────────────────────────────────────

pub fn open(parent: HWND) {
    let cur = current();
    if cur != 0 { unsafe { ShowWindow(cur, SW_SHOW); SetForegroundWindow(cur); } return; }
    unsafe { InitCommonControlsEx(&INITCOMMONCONTROLSEX { dwSize: 8, dwICC: ICC_TAB_CLASSES }); }
    register_class("NetWatchProSettings", Some(proc_), COLOR_BTNFACE + 1, true);
    let style = WS_POPUP | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN;
    let mut r = RECT { left: 0, top: 0, right: s(552), bottom: s(612) };
    let mut pr = RECT::default();
    unsafe { AdjustWindowRectEx(&mut r, style, 0, 0); GetWindowRect(parent, &mut pr); }
    let hwnd = unsafe {
        CreateWindowExW(0, wide("NetWatchProSettings").as_ptr(), wide(&format!("{} – Settings", APP_NAME)).as_ptr(), style,
                        (pr.left + 30).max(0), (pr.top + 30).max(0), r.right - r.left, r.bottom - r.top, 0, 0, hinstance(), std::ptr::null())
    };
    if hwnd == 0 { return; }
    let c = cfg();
    let tab = mk(hwnd, "SysTabControl32", "", WS_TABSTOP | WS_CLIPSIBLINGS, 0, 8, 8, 536, 548, 0);
    for (i, name) in PAGES.iter().enumerate() {
        let mut w = wide(name);
        let item = TCITEMW { mask: TCIF_TEXT, dwState: 0, dwStateMask: 0, pszText: w.as_mut_ptr(), cchTextMax: 0, iImage: 0, lParam: 0 };
        unsafe { SendMessageW(tab, TCM_INSERTITEMW, i, &item as *const _ as isize); }
    }
    let panel = |targets: Vec<Target>| Panel { list: 0, label: 0, host: 0, targets, sel: None, down: None, up: None };
    ST.with(|s| *s.borrow_mut() = Some(St {
        hwnd, tab, pages: vec![vec![]; PAGES.len()], actions: vec![], next_id: 100, snds: vec![],
        interval: 0, timeout: 0, ip_ref: 0, mute_int: 0, gps_enabled: 0, gps_port: 0, gps_timeout: 0, gps_src: 0,
        log_file: 0, log_syslog: 0, sl_host: 0, sl_port: 0, log_max: 0, usage: 0, submit_btn: 0, autostart: 0,
        pubp: panel(c.public_targets.clone()), intp: panel(c.internal_targets.clone()),
    }));
    build_general(hwnd, &c); build_panel(hwnd, 1, false, &c); build_panel(hwnd, 2, true, &c);
    build_gps(hwnd, &c); build_logging(hwnd, &c); build_startup(hwnd);

    // Save / Cancel (IDOK / IDCANCEL so Enter and Esc work)
    mk(hwnd, "BUTTON", "Save && Apply", WS_TABSTOP | BS_DEFPUSHBUTTON, 0, 360, 566, 100, 28, 1);
    mk(hwnd, "BUTTON", "Cancel", WS_TABSTOP | BS_PUSHBUTTON, 0, 468, 566, 76, 28, 2);
    show_page(0);
    unsafe { ShowWindow(hwnd, SW_SHOW); UpdateWindow(hwnd); }
}

fn show_page(i: usize) {
    let pages = st(|t| t.pages.clone()).unwrap_or_default();
    for (n, p) in pages.iter().enumerate() { for c in p { unsafe { ShowWindow(*c, if n == i { SW_SHOW } else { SW_HIDE }); } } }
}

fn build_general(h: HWND, c: &Config) {
    let mut f = Form { parent: h, page: 0, x: 24, y: 48 };
    f.heading("Global Settings");
    let a = f.edit("Check interval (sec):", &c.check_interval_sec.to_string(), 90);
    let b = f.edit("Ping timeout (sec):", &c.ping_timeout_sec.to_string(), 90);
    let d = f.edit("IP refresh interval (sec):", &c.ip_refresh_interval_sec.to_string(), 90);
    f.gap(8);
    f.heading("WAN (Internet) Status Sounds");
    f.note("Plays when the WAN goes offline or comes back online.", 1);
    f.sound("WAN Offline (disconnect)", &c.wan_sound_offline);
    f.sound("WAN Online (reconnect)", &c.wan_sound_online);
    f.gap(4);
    f.heading("Global Mutes");
    let m = f.check("Mute ALL Internal group sounds", c.mute_all_internal);
    st(|t| { t.interval = a; t.timeout = b; t.ip_ref = d; t.mute_int = m; });
}

fn build_panel(h: HWND, page: usize, internal: bool, c: &Config) {
    let mut f = Form { parent: h, page, x: 24, y: 48 };
    if internal {
        f.heading("INTERNAL GROUP – independent host monitoring");
        f.note("Any public or private IP/hostname.  Each target has its own alert sounds.", 1);
    } else {
        f.heading("PUBLIC GROUP – determines WAN online/offline state");
        f.note("If ANY target responds → WAN is Online.  Tracks uptime & disconnect events.", 1);
    }
    let sel_id = f.id(Action::Panel(internal, PanelOp::Select));
    let list = mk(h, "LISTBOX", "", WS_TABSTOP | WS_VSCROLL | WS_BORDER | LBS_NOTIFY | LBS_NOINTEGRALHEIGHT, 0, f.x + 4, f.y, 480, if internal { 110 } else { 190 }, sel_id);
    f.reg(list);
    f.y += if internal { 118 } else { 198 };
    let label = f.edit("Label:", "", 250);
    let host = f.edit("Host / IP:", "", 250);
    let mut x = 4;
    for (t, op, w) in [("Add", PanelOp::Add, 70), ("Update", PanelOp::Update, 70), ("Delete", PanelOp::Delete, 70), ("▲ Up", PanelOp::Up, 60), ("▼ Down", PanelOp::Down, 70)] {
        f.button(t, Action::Panel(internal, op), x, w);
        x += w + 8;
    }
    f.y += 34;
    let (mut down, mut up) = (None, None);
    if internal {
        down = Some(f.sound("Sound when target goes DOWN", &SoundDef::new("Low beep (disconnect)")));
        up = Some(f.sound("Sound when target comes UP", &SoundDef::new("None (silent)")));
    }
    st(|t| { let p = if internal { &mut t.intp } else { &mut t.pubp }; p.list = list; p.label = label; p.host = host; p.down = down; p.up = up; });
    refresh_list(internal, if (internal && !c.internal_targets.is_empty()) || (!internal && !c.public_targets.is_empty()) { Some(0) } else { None });
}

fn build_gps(h: HWND, c: &Config) {
    let mut f = Form { parent: h, page: 3, x: 24, y: 48 };
    f.heading("GPS Reception");
    let en = f.check("Enable GPS monitoring (NMEA over UDP)", c.gps_enabled);
    let port = f.edit("UDP listen port:", &c.gps_udp_port.to_string(), 70);
    let to = f.edit("Offline timeout (sec):", &c.gps_timeout_sec.to_string(), 70);
    let src = f.edit("Only accept from IP:", &c.gps_source_ip, 200);
    f.note("GPS Offline fires when the router stops delivering a valid position fix for the\ntimeout period.  Enter the Cradlepoint's IP (comma-separate several) to ignore GPS\ndata from any other device; blank accepts all.", 3);
    f.gap(6);
    f.heading("GPS Status Sounds");
    f.note("Plays when GPS signal is acquired or lost.", 1);
    f.sound("GPS Offline (signal lost)", &c.gps_sound_offline);
    f.sound("GPS Online (signal acquired)", &c.gps_sound_online);
    st(|t| { t.gps_enabled = en; t.gps_port = port; t.gps_timeout = to; t.gps_src = src; });
}

fn usage_text(max_mb: u32) -> String {
    let used = crate::logging::dir_bytes(&crate::paths::paths().log_dir);
    let mut t = format!("Used: {}", crate::logging::fmt_bytes(used));
    if max_mb > 0 { t += &format!("  /  Limit: {} MB  ({}%)", max_mb, used * 100 / (max_mb as u64 * 1_048_576)); } else { t += "  /  No limit"; }
    t
}

fn build_logging(h: HWND, c: &Config) {
    let mut f = Form { parent: h, page: 4, x: 24, y: 48 };
    f.heading("Local File Logging");
    let file = f.check("Enable local log files", c.log_to_file);
    f.note(&crate::paths::paths().log_dir.to_string_lossy(), 1);
    let usage = mk(h, "STATIC", &usage_text(c.log_max_mb), SS_LEFT, 0, f.x + 4, f.y, 480, 16, 0);
    f.reg(usage); f.y += 22;
    let max = f.edit("Max log storage (MB, 0=unlimited):", &c.log_max_mb.to_string(), 70);
    f.button("Purge oldest logs now", Action::PurgeNow, 4, 150);
    f.button("Open log folder", Action::OpenLogs, 164, 120);
    f.y += 38;
    f.heading("Submit Logs");
    let sb = f.button("Submit Logs Now", Action::SubmitLogs, 4, 140);
    f.y += 38;
    f.heading("Syslog (UDP)");
    let sl = f.check("Forward logs to syslog server", c.log_to_syslog);
    let sh = f.edit("Syslog host:", &c.syslog_host, 200);
    let sp = f.edit("Syslog port:", &c.syslog_port.to_string(), 70);
    st(|t| { t.log_file = file; t.log_syslog = sl; t.sl_host = sh; t.sl_port = sp; t.log_max = max; t.usage = usage; t.submit_btn = sb; });
}

fn build_startup(h: HWND) {
    let mut f = Form { parent: h, page: 5, x: 24, y: 48 };
    f.heading("Windows Autostart");
    let a = f.check("Launch on Windows login (HKCU Run registry key)", get_autostart());
    f.gap(8);
    f.heading("Windows Service (survives logout)");
    f.note("Requires NSSM (nssm.cc) on PATH", 1);
    f.button("Install as Windows Service", Action::InstallService, 4, 180);
    f.button("Uninstall Service", Action::UninstallService, 192, 140);
    st(|t| t.autostart = a);
}

// ── Target panels ──────────────────────────────────────────────────────────────

fn refresh_list(internal: bool, select: Option<usize>) {
    st(|t| {
        let p = if internal { &mut t.intp } else { &mut t.pubp };
        unsafe {
            SendMessageW(p.list, LB_RESETCONTENT, 0, 0);
            for tg in &p.targets { SendMessageW(p.list, LB_ADDSTRING, 0, wide(&format!("{}  —  {}", tg.label, tg.host)).as_ptr() as isize); }
        }
        p.sel = select.filter(|i| *i < p.targets.len());
        if let Some(i) = p.sel { unsafe { SendMessageW(p.list, LB_SETCURSEL, i, 0); } }
    });
    load_selected(internal);
}

fn load_selected(internal: bool) {
    let Some((label, host, sel, down, up, tg)) = st(|t| { let p = if internal { &t.intp } else { &t.pubp };
        (p.label, p.host, p.sel, p.down, p.up, p.sel.and_then(|i| p.targets.get(i).cloned())) }) else { return };
    let _ = sel;
    set_text(label, tg.as_ref().map(|t| t.label.as_str()).unwrap_or(""));
    set_text(host, tg.as_ref().map(|t| t.host.as_str()).unwrap_or(""));
    if let Some(t) = &tg {
        if let (Some(k), Some(sd)) = (down, &t.sound_down) { write_snd(k, sd); }
        if let (Some(k), Some(sd)) = (up, &t.sound_up) { write_snd(k, sd); }
    }
}

fn panel_op(h: HWND, internal: bool, op: PanelOp) {
    let Some((list, label, host, down, up, n)) = st(|t| { let p = if internal { &t.intp } else { &t.pubp }; (p.list, p.label, p.host, p.down, p.up, p.targets.len()) }) else { return };
    let (lab, hst) = (get_text(label).trim().to_string(), get_text(host).trim().to_string());
    let mut cur = st(|t| if internal { t.intp.sel } else { t.pubp.sel }).flatten();
    if op == PanelOp::Select {
        let i = unsafe { SendMessageW(list, LB_GETCURSEL, 0, 0) };
        st(|t| { let p = if internal { &mut t.intp } else { &mut t.pubp }; p.sel = if i >= 0 { Some(i as usize) } else { None }; });
        load_selected(internal);
        return;
    }
    let mk_target = || -> Target {
        let l = if lab.is_empty() { hst.clone() } else { lab.clone() };
        if internal {
            let mut t = Target::internal(&l, &hst);
            t.sound_down = down.map(read_snd); t.sound_up = up.map(read_snd);
            t
        } else { Target::public(&l, &hst) }
    };
    match op {
        PanelOp::Add | PanelOp::Update => {
            if hst.is_empty() { message_box(h, APP_NAME, "Enter a host name or IP address.", MB_OK | MB_ICONWARNING); return; }
            if op == PanelOp::Update && cur.is_none() { message_box(h, APP_NAME, "Select a target in the list first.", MB_OK | MB_ICONINFORMATION); return; }
            let t = mk_target();
            let at = st(|s| { let p = if internal { &mut s.intp } else { &mut s.pubp };
                if op == PanelOp::Add { p.targets.push(t); p.targets.len() - 1 } else { let i = cur.unwrap(); p.targets[i] = t; i } }).unwrap_or(0);
            refresh_list(internal, Some(at));
        }
        PanelOp::Delete => {
            let Some(i) = cur else { return };
            if !internal && n <= 1 { message_box(h, APP_NAME, "At least one public target is needed (WAN status depends on them).", MB_OK | MB_ICONWARNING); return; }
            st(|s| { let p = if internal { &mut s.intp } else { &mut s.pubp }; p.targets.remove(i); });
            refresh_list(internal, if n > 1 { Some(i.min(n - 2)) } else { None });
        }
        PanelOp::Up | PanelOp::Down => {
            let Some(i) = cur.take() else { return };
            let j = if op == PanelOp::Up { i.checked_sub(1) } else { Some(i + 1).filter(|j| *j < n) };
            if let Some(j) = j { st(|s| { let p = if internal { &mut s.intp } else { &mut s.pubp }; p.targets.swap(i, j); }); refresh_list(internal, Some(j)); }
        }
        PanelOp::Select => {}
    }
}

// ── Save ───────────────────────────────────────────────────────────────────────

fn parse_num<T: std::str::FromStr>(h: HWND, what: &str, owner: HWND) -> Option<T> {
    match get_text(h).trim().parse::<T>() {
        Ok(v) => Some(v),
        Err(_) => { message_box(owner, "Invalid value", &format!("\"{}\" is not a valid value for {}.", get_text(h).trim(), what), MB_OK | MB_ICONWARNING); None }
    }
}

fn save(h: HWND) {
    let Some((w, gps, log, snd_n)) = st(|t| ((t.interval, t.timeout, t.ip_ref, t.mute_int), (t.gps_enabled, t.gps_port, t.gps_timeout, t.gps_src),
                                              (t.log_file, t.log_syslog, t.sl_host, t.sl_port, t.log_max, t.autostart), t.snds.len())) else { return };
    let _ = snd_n;
    let mut c = cfg();
    let Some(interval) = parse_num::<u32>(w.0, "Check interval", h) else { return };
    let Some(timeout) = parse_num::<f64>(w.1, "Ping timeout", h) else { return };
    let Some(ip_ref) = parse_num::<u32>(w.2, "IP refresh interval", h) else { return };
    let Some(gport) = parse_num::<u16>(gps.1, "GPS UDP port (1–65535)", h) else { return };
    let Some(gto) = parse_num::<u32>(gps.2, "GPS offline timeout", h) else { return };
    let Some(slport) = parse_num::<u16>(log.3, "Syslog port (1–65535)", h) else { return };
    let Some(maxmb) = parse_num::<u32>(log.4, "Max log storage", h) else { return };
    c.check_interval_sec = interval; c.ping_timeout_sec = timeout; c.ip_refresh_interval_sec = ip_ref;
    c.mute_all_internal = checked(w.3);
    c.wan_sound_offline = read_snd(0); c.wan_sound_online = read_snd(1);
    c.gps_enabled = checked(gps.0); c.gps_udp_port = gport; c.gps_timeout_sec = gto; c.gps_source_ip = get_text(gps.3).trim().to_string();
    c.gps_sound_offline = read_snd(2); c.gps_sound_online = read_snd(3);
    c.log_to_file = checked(log.0); c.log_to_syslog = checked(log.1); c.syslog_host = get_text(log.2).trim().to_string();
    c.syslog_port = slport; c.log_max_mb = maxmb;
    let (pubs, ints) = st(|t| (t.pubp.targets.clone(), t.intp.targets.clone())).unwrap_or_default();
    c.public_targets = pubs; c.internal_targets = ints;
    c.sanitize(); // clamp out-of-range values (interval 0, port 99999 …)
    if let Err(e) = super::apply_config(c.clone()) { message_box(h, "Save failed", &e, MB_OK | MB_ICONERROR); return; }
    set_autostart(checked(log.5));
    crate::logging::purge(&crate::paths::paths().log_dir, c.log_max_mb);
    unsafe { DestroyWindow(h); }
}

// ── Autostart / service ────────────────────────────────────────────────────────

fn get_autostart() -> bool { reg_has_value(HKEY_CURRENT_USER, REG_RUN, "NetWatchPro") }
fn set_autostart(on: bool) {
    let ok = if on {
        let exe = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
        reg_set_string(HKEY_CURRENT_USER, REG_RUN, "NetWatchPro", &format!("\"{}\"", exe))
    } else { reg_delete_value(HKEY_CURRENT_USER, REG_RUN, "NetWatchPro") };
    if !ok { message_box(0, "Registry Error", "Could not update the Windows autostart entry.", MB_OK | MB_ICONERROR); }
}

/// Absolute path of a working nssm.exe on PATH (so every later command runs exactly the verified binary).
fn find_nssm() -> Option<std::path::PathBuf> {
    let path = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path) {
        let p = dir.join("nssm.exe");
        if dir.is_absolute() && p.is_file() {
            let mut c = std::process::Command::new(&p); c.arg("version");
            if crate::netutil::run_status(c).0 { return Some(p); }
        }
    }
    None
}

fn install_service(h: HWND) {
    let Some(nssm) = find_nssm() else { message_box(h, "NSSM not found", "Download nssm.exe from https://nssm.cc and add to PATH, then retry.", MB_OK | MB_ICONWARNING); return };
    let exe = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
    let under = |v: &str| std::env::var_os(v).is_some_and(|d| std::path::Path::new(&exe).starts_with(d));
    if !under("ProgramFiles") && !under("ProgramW6432") {
        let q = format!("The service runs with full system rights, and NetWatch Pro is not installed in Program Files:\n\n{}\n\n\
                         Anyone who can change files in that folder would gain full control of this PC.  Install the service anyway?", exe);
        if message_box(h, "Service security", &q, MB_YESNO | MB_ICONWARNING) != IDYES { return; }
    }
    let steps: [Vec<&str>; 4] = [vec!["install", SVC, &exe], vec!["set", SVC, "DisplayName", APP_NAME], vec!["set", SVC, "Start", "SERVICE_AUTO_START"], vec!["start", SVC]];
    let mut failed = vec![];
    for a in steps {
        let mut c = std::process::Command::new(&nssm); c.args(&a);
        let (ok, out) = crate::netutil::run_status(c);
        if !ok { failed.push(if out.is_empty() { "command failed".into() } else { out.chars().take(200).collect::<String>() }); }
    }
    if failed.is_empty() { message_box(h, "Service installed", &format!("'{}' installed via NSSM.", SVC), MB_OK | MB_ICONINFORMATION); }
    else { message_box(h, "Service install problem", &format!("NSSM reported a problem (administrator rights are required):\n\n{}", failed.join("\n")), MB_OK | MB_ICONERROR); }
}

fn uninstall_service(h: HWND) {
    let run = |exe: std::path::PathBuf, args: &[&str]| { let mut c = std::process::Command::new(exe); c.args(args); crate::netutil::run_status(c).0 };
    let ok = if let Some(n) = find_nssm() { run(n.clone(), &["stop", SVC]); run(n, &["remove", SVC, "confirm"]) }
             else { run(crate::netutil::sys32("sc.exe"), &["stop", SVC]); run(crate::netutil::sys32("sc.exe"), &["delete", SVC]) };
    if ok { message_box(h, "Service removed", &format!("'{}' removed.", SVC), MB_OK | MB_ICONINFORMATION); }
    else { message_box(h, "Service not removed", &format!("Could not remove '{}'. It may not exist, or administrator rights are required.", SVC), MB_OK | MB_ICONWARNING); }
}

// ── Submit logs (worker thread) ────────────────────────────────────────────────

fn start_submit(h: HWND) {
    let Some(btn) = st(|t| t.submit_btn) else { return };
    unsafe { EnableWindow(btn, 0); }
    set_text(btn, "Working…");
    let ls = cfg().log_submit;
    let dir = crate::paths::paths().log_dir.clone();
    let host = app().hostname.clone();
    let _ = std::thread::Builder::new().name("submit-logs".into()).spawn(move || {
        let report = crate::submit::submit_logs(&ls, &dir, &host, &|m| set_text(btn, m));
        *REPORT.lock().unwrap_or_else(|e| e.into_inner()) = Some(report);
        unsafe { PostMessageW(h, WM_SUBMIT_DONE, 0, 0); }
    });
}

fn submit_done(h: HWND) {
    // Taken from our own memory, not from a pointer in the message: any program can post messages.
    let Some(rep) = REPORT.lock().unwrap_or_else(|e| e.into_inner()).take() else { return };
    if let Some(btn) = st(|t| t.submit_btn) { unsafe { EnableWindow(btn, 1); } set_text(btn, "Submit Logs Now"); }
    let mut text = rep.results.join("\n");
    if rep.errors.is_empty() { message_box(h, "Submit Logs — Done", &text, MB_OK | MB_ICONINFORMATION); }
    else { text += &format!("\n\nErrors:\n{}", rep.errors.join("\n")); message_box(h, "Submit Logs — Partial", &text, MB_OK | MB_ICONWARNING); }
}

// ── Window procedure ───────────────────────────────────────────────────────────

fn on_action(h: HWND, a: Action) {
    match a {
        Action::Save => save(h),
        Action::Cancel => unsafe { DestroyWindow(h); },
        Action::Test(k) => crate::sound::play(Some(&read_snd(k))),
        Action::Preset(k) => { if let Some(sn) = st(|t| t.snds[k]) { sync_snd_enabled(sn); } }
        Action::Browse(k) => {
            if let Some(f) = pick_file(h, "Choose a sound", &[("Audio files", "*.wav;*.mp3;*.aac"), ("WAV", "*.wav"), ("MP3", "*.mp3"), ("AAC", "*.aac"), ("All", "*.*")], false, "", "") {
                if let Some(sn) = st(|t| t.snds[k]) { set_text(sn.path, &f); }
            }
        }
        Action::Panel(internal, op) => panel_op(h, internal, op),
        Action::PurgeNow => {
            let mb = st(|t| get_text(t.log_max)).and_then(|t| t.trim().parse::<u32>().ok()).unwrap_or(50).max(1);
            crate::logging::purge(&crate::paths::paths().log_dir, mb);
            if let Some(u) = st(|t| t.usage) { set_text(u, &format!("Used: {}  (after purge)", crate::logging::fmt_bytes(crate::logging::dir_bytes(&crate::paths::paths().log_dir)))); }
        }
        Action::SubmitLogs => start_submit(h),
        Action::OpenLogs => shell_open(&crate::paths::paths().log_dir.to_string_lossy()),
        Action::InstallService => install_service(h),
        Action::UninstallService => uninstall_service(h),
    }
}

unsafe extern "system" fn proc_(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_COMMAND => {
            let (id, code) = (loword(w as isize) as u32, hiword(w as isize) as u32);
            let act = match id { 1 => Some(Action::Save), 2 => Some(Action::Cancel), _ => st(|t| t.actions.iter().find(|(i, _)| *i == id).map(|(_, a)| *a)).flatten() };
            if let Some(a) = act {
                // Combos / list boxes notify on selection change; push buttons on click.
                let ok = match a { Action::Preset(_) | Action::Panel(_, PanelOp::Select) => code == CBN_SELCHANGE, _ => code == BN_CLICKED };
                if ok { on_action(h, a); }
            }
            0
        }
        WM_NOTIFY => {
            let nm = &*(l as *const NMHDR);
            if let Some(tab) = st(|t| t.tab) {
                if nm.hwndFrom == tab && nm.code == TCN_SELCHANGE { show_page(SendMessageW(tab, TCM_GETCURSEL, 0, 0).max(0) as usize); }
            }
            0
        }
        WM_SUBMIT_DONE => { submit_done(h); 0 }
        WM_CLOSE => { DestroyWindow(h); 0 }
        WM_DESTROY => { ST.with(|s| *s.borrow_mut() = None); 0 }
        _ => DefWindowProcW(h, m, w, l),
    }
}
