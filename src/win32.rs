#![allow(clippy::upper_case_acronyms)]
//! Hand-written Win32 bindings — only what NetWatch Pro uses, so the app has no dependency
//! on a bindings crate.  64-bit Windows only (SetWindowLongPtrW etc.).
#![allow(non_snake_case, non_camel_case_types, non_upper_case_globals, dead_code, clippy::too_many_arguments)]

use std::ffi::c_void;

pub type HWND = isize;
pub type HINSTANCE = isize;
pub type HDC = isize;
pub type HICON = isize;
pub type HMENU = isize;
pub type HBITMAP = isize;
pub type HANDLE = isize;
pub type HKEY = isize;
pub type WPARAM = usize;
pub type LPARAM = isize;
pub type LRESULT = isize;
pub type COLORREF = u32;
pub type WNDPROC = Option<unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT>;

pub const INVALID_HANDLE_VALUE: isize = -1;

#[repr(C)] #[derive(Default, Clone, Copy)] pub struct POINT { pub x: i32, pub y: i32 }
#[repr(C)] #[derive(Default, Clone, Copy)] pub struct SIZE { pub cx: i32, pub cy: i32 }
#[repr(C)] #[derive(Default, Clone, Copy)] pub struct RECT { pub left: i32, pub top: i32, pub right: i32, pub bottom: i32 }
#[repr(C)] #[derive(Default, Clone, Copy)]
pub struct MSG { pub hwnd: HWND, pub message: u32, pub wParam: WPARAM, pub lParam: LPARAM, pub time: u32, pub pt: POINT, pub lPrivate: u32 }
#[repr(C)]
pub struct WNDCLASSEXW {
    pub cbSize: u32, pub style: u32, pub lpfnWndProc: WNDPROC, pub cbClsExtra: i32, pub cbWndExtra: i32,
    pub hInstance: HINSTANCE, pub hIcon: HICON, pub hCursor: isize, pub hbrBackground: isize,
    pub lpszMenuName: *const u16, pub lpszClassName: *const u16, pub hIconSm: HICON,
}
#[repr(C)]
pub struct PAINTSTRUCT { pub hdc: HDC, pub fErase: i32, pub rcPaint: RECT, pub fRestore: i32, pub fIncUpdate: i32, pub rgbReserved: [u8; 32] }
#[repr(C)] #[derive(Default, Clone, Copy)]
pub struct FILETIME { pub dwLowDateTime: u32, pub dwHighDateTime: u32 }
#[repr(C)] #[derive(Default, Clone, Copy)]
pub struct SYSTEMTIME { pub wYear: u16, pub wMonth: u16, pub wDayOfWeek: u16, pub wDay: u16, pub wHour: u16, pub wMinute: u16, pub wSecond: u16, pub wMilliseconds: u16 }
#[repr(C)]
pub struct MEMORYSTATUSEX {
    pub dwLength: u32, pub dwMemoryLoad: u32, pub ullTotalPhys: u64, pub ullAvailPhys: u64,
    pub ullTotalPageFile: u64, pub ullAvailPageFile: u64, pub ullTotalVirtual: u64, pub ullAvailVirtual: u64, pub ullAvailExtendedVirtual: u64,
}
#[repr(C)] #[derive(Clone, Copy)]
pub struct GUID { pub d1: u32, pub d2: u16, pub d3: u16, pub d4: [u8; 8] }
#[repr(C)]
pub struct NOTIFYICONDATAW {
    pub cbSize: u32, pub hWnd: HWND, pub uID: u32, pub uFlags: u32, pub uCallbackMessage: u32, pub hIcon: HICON,
    pub szTip: [u16; 128], pub dwState: u32, pub dwStateMask: u32, pub szInfo: [u16; 256], pub uVersion: u32,
    pub szInfoTitle: [u16; 64], pub dwInfoFlags: u32, pub guidItem: GUID, pub hBalloonIcon: HICON,
}
#[repr(C)]
pub struct ICONINFO { pub fIcon: i32, pub xHotspot: u32, pub yHotspot: u32, pub hbmMask: HBITMAP, pub hbmColor: HBITMAP }
#[repr(C)]
pub struct OPENFILENAMEW {
    pub lStructSize: u32, pub hwndOwner: HWND, pub hInstance: HINSTANCE, pub lpstrFilter: *const u16,
    pub lpstrCustomFilter: *mut u16, pub nMaxCustFilter: u32, pub nFilterIndex: u32, pub lpstrFile: *mut u16,
    pub nMaxFile: u32, pub lpstrFileTitle: *mut u16, pub nMaxFileTitle: u32, pub lpstrInitialDir: *const u16,
    pub lpstrTitle: *const u16, pub Flags: u32, pub nFileOffset: u16, pub nFileExtension: u16, pub lpstrDefExt: *const u16,
    pub lCustData: LPARAM, pub lpfnHook: *const c_void, pub lpTemplateName: *const u16, pub pvReserved: *mut c_void,
    pub dwReserved: u32, pub FlagsEx: u32,
}

// ── Window styles / messages / misc constants ─────────────────────────────────
pub const WS_POPUP: u32 = 0x8000_0000; pub const WS_CHILD: u32 = 0x4000_0000; pub const WS_VISIBLE: u32 = 0x1000_0000;
pub const WS_CAPTION: u32 = 0x00C0_0000; pub const WS_SYSMENU: u32 = 0x0008_0000; pub const WS_MINIMIZEBOX: u32 = 0x0002_0000;
pub const WS_TABSTOP: u32 = 0x0001_0000; pub const WS_GROUP: u32 = 0x0002_0000; pub const WS_VSCROLL: u32 = 0x0020_0000;
pub const WS_BORDER: u32 = 0x0080_0000; pub const WS_CLIPCHILDREN: u32 = 0x0200_0000; pub const WS_CLIPSIBLINGS: u32 = 0x0400_0000;
pub const WS_EX_TOPMOST: u32 = 8; pub const WS_EX_TOOLWINDOW: u32 = 0x80; pub const WS_EX_APPWINDOW: u32 = 0x4_0000;
pub const WS_EX_CLIENTEDGE: u32 = 0x200;
pub const ES_AUTOHSCROLL: u32 = 0x80; pub const ES_READONLY: u32 = 0x800; pub const ES_NUMBER: u32 = 0x2000;
pub const BS_PUSHBUTTON: u32 = 0; pub const BS_DEFPUSHBUTTON: u32 = 1; pub const BS_AUTOCHECKBOX: u32 = 3;
pub const CBS_DROPDOWNLIST: u32 = 3; pub const CBS_HASSTRINGS: u32 = 0x200;
pub const LBS_NOTIFY: u32 = 1; pub const LBS_NOINTEGRALHEIGHT: u32 = 0x100;
pub const SS_LEFT: u32 = 0;

pub const WM_CREATE: u32 = 1; pub const WM_DESTROY: u32 = 2; pub const WM_SIZE: u32 = 5; pub const WM_PAINT: u32 = 0xF;
pub const WM_CLOSE: u32 = 0x10; pub const WM_ERASEBKGND: u32 = 0x14; pub const WM_SETFONT: u32 = 0x30; pub const WM_SETICON: u32 = 0x80;
pub const WM_NCHITTEST: u32 = 0x84; pub const WM_COMMAND: u32 = 0x111; pub const WM_TIMER: u32 = 0x113;
pub const WM_CTLCOLOREDIT: u32 = 0x133; pub const WM_CTLCOLORLISTBOX: u32 = 0x134; pub const WM_CTLCOLORBTN: u32 = 0x135; pub const WM_CTLCOLORSTATIC: u32 = 0x138;
pub const WM_MOUSEMOVE: u32 = 0x200; pub const WM_LBUTTONDOWN: u32 = 0x201; pub const WM_LBUTTONUP: u32 = 0x202;
pub const WM_RBUTTONUP: u32 = 0x205; pub const WM_MOUSEWHEEL: u32 = 0x20A; pub const WM_KILLFOCUS: u32 = 8; pub const WM_ACTIVATE: u32 = 6;
pub const WM_APP: u32 = 0x8000;
pub const BM_GETCHECK: u32 = 0xF0; pub const BM_SETCHECK: u32 = 0xF1;
pub const CB_ADDSTRING: u32 = 0x143; pub const CB_GETCURSEL: u32 = 0x147; pub const CB_SETCURSEL: u32 = 0x14E;
pub const LB_ADDSTRING: u32 = 0x180; pub const LB_RESETCONTENT: u32 = 0x184; pub const LB_SETCURSEL: u32 = 0x186;
pub const LB_GETCURSEL: u32 = 0x188; pub const LB_GETCOUNT: u32 = 0x18B;
pub const EM_SETLIMITTEXT: u32 = 0xC5;
pub const BN_CLICKED: u32 = 0; pub const CBN_SELCHANGE: u32 = 1; pub const LBN_SELCHANGE: u32 = 1;
pub const HTCLIENT: LRESULT = 1; pub const HTCAPTION: LRESULT = 2;
pub const SW_HIDE: i32 = 0; pub const SW_SHOWNORMAL: i32 = 1; pub const SW_SHOW: i32 = 5; pub const SW_RESTORE: i32 = 9; pub const SW_SHOWNOACTIVATE: i32 = 4;
pub const SWP_NOSIZE: u32 = 1; pub const SWP_NOMOVE: u32 = 2; pub const SWP_NOZORDER: u32 = 4; pub const SWP_NOACTIVATE: u32 = 0x10; pub const SWP_SHOWWINDOW: u32 = 0x40;
pub const HWND_TOPMOST: isize = -1;
pub const GWLP_USERDATA: i32 = -21;
pub const SM_CXSCREEN: i32 = 0; pub const SM_CYSCREEN: i32 = 1; pub const SPI_GETWORKAREA: u32 = 0x30;
pub const IDC_ARROW: usize = 32512; pub const IDC_HAND: usize = 32649;
pub const CS_HREDRAW: u32 = 2; pub const CS_VREDRAW: u32 = 1; pub const CS_DBLCLKS: u32 = 8;
pub const MB_OK: u32 = 0; pub const MB_YESNO: u32 = 4; pub const MB_ICONERROR: u32 = 0x10; pub const MB_ICONQUESTION: u32 = 0x20;
pub const MB_ICONWARNING: u32 = 0x30; pub const MB_ICONINFORMATION: u32 = 0x40; pub const IDYES: i32 = 6;
pub const MF_STRING: u32 = 0; pub const MF_SEPARATOR: u32 = 0x800; pub const MF_CHECKED: u32 = 8;
pub const TPM_RIGHTBUTTON: u32 = 2; pub const TPM_RETURNCMD: u32 = 0x100; pub const TPM_BOTTOMALIGN: u32 = 0x20; pub const TPM_NONOTIFY: u32 = 0x80;
pub const ICON_SMALL: usize = 0; pub const ICON_BIG: usize = 1;
pub const NIM_ADD: u32 = 0; pub const NIM_MODIFY: u32 = 1; pub const NIM_DELETE: u32 = 2;
pub const NIF_MESSAGE: u32 = 1; pub const NIF_ICON: u32 = 2; pub const NIF_TIP: u32 = 4;
pub const TRANSPARENT: i32 = 1;
pub const DT_LEFT: u32 = 0; pub const DT_CENTER: u32 = 1; pub const DT_RIGHT: u32 = 2; pub const DT_VCENTER: u32 = 4;
pub const DT_SINGLELINE: u32 = 0x20; pub const DT_NOPREFIX: u32 = 0x800; pub const DT_END_ELLIPSIS: u32 = 0x8000;
pub const SRCCOPY: u32 = 0x00CC_0020;
pub const FW_NORMAL: i32 = 400; pub const FW_BOLD: i32 = 700; pub const DEFAULT_CHARSET: u32 = 1; pub const CLEARTYPE_QUALITY: u32 = 5;
pub const NULL_BRUSH: i32 = 5; pub const NULL_PEN: i32 = 8; pub const PS_SOLID: i32 = 0; pub const LOGPIXELSX: i32 = 88;
pub const SND_ASYNC: u32 = 1; pub const SND_FILENAME: u32 = 0x2_0000;
pub const OFN_PATHMUSTEXIST: u32 = 0x800; pub const OFN_FILEMUSTEXIST: u32 = 0x1000; pub const OFN_OVERWRITEPROMPT: u32 = 2; pub const OFN_NOCHANGEDIR: u32 = 8;
pub const HKEY_LOCAL_MACHINE: HKEY = 0x8000_0002u32 as i32 as isize;
pub const HKEY_CURRENT_USER: HKEY = 0x8000_0001u32 as i32 as isize;
pub const KEY_READ: u32 = 0x2_0019; pub const KEY_SET_VALUE: u32 = 2; pub const REG_SZ: u32 = 1;
pub const ERROR_ALREADY_EXISTS: u32 = 183;

#[link(name = "user32")]
extern "system" {
    pub fn RegisterClassExW(c: *const WNDCLASSEXW) -> u16;
    pub fn CreateWindowExW(ex: u32, class: *const u16, title: *const u16, style: u32, x: i32, y: i32, w: i32, h: i32,
                           parent: HWND, menu: HMENU, inst: HINSTANCE, param: *const c_void) -> HWND;
    pub fn DefWindowProcW(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT;
    pub fn DestroyWindow(h: HWND) -> i32;
    pub fn ShowWindow(h: HWND, cmd: i32) -> i32;
    pub fn UpdateWindow(h: HWND) -> i32;
    pub fn GetMessageW(m: *mut MSG, h: HWND, min: u32, max: u32) -> i32;
    pub fn TranslateMessage(m: *const MSG) -> i32;
    pub fn DispatchMessageW(m: *const MSG) -> LRESULT;
    pub fn IsDialogMessageW(h: HWND, m: *mut MSG) -> i32;
    pub fn PostQuitMessage(code: i32);
    pub fn PostMessageW(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> i32;
    pub fn SendMessageW(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT;
    pub fn SetTimer(h: HWND, id: usize, ms: u32, f: *const c_void) -> usize;
    pub fn KillTimer(h: HWND, id: usize) -> i32;
    pub fn InvalidateRect(h: HWND, r: *const RECT, erase: i32) -> i32;
    pub fn BeginPaint(h: HWND, ps: *mut PAINTSTRUCT) -> HDC;
    pub fn EndPaint(h: HWND, ps: *const PAINTSTRUCT) -> i32;
    pub fn GetClientRect(h: HWND, r: *mut RECT) -> i32;
    pub fn GetWindowRect(h: HWND, r: *mut RECT) -> i32;
    pub fn SetWindowPos(h: HWND, after: HWND, x: i32, y: i32, cx: i32, cy: i32, flags: u32) -> i32;
    pub fn MoveWindow(h: HWND, x: i32, y: i32, w: i32, hh: i32, repaint: i32) -> i32;
    pub fn GetCursorPos(p: *mut POINT) -> i32;
    pub fn ClientToScreen(h: HWND, p: *mut POINT) -> i32;
    pub fn SetCapture(h: HWND) -> HWND;
    pub fn ReleaseCapture() -> i32;
    pub fn SetFocus(h: HWND) -> HWND;
    pub fn SetForegroundWindow(h: HWND) -> i32;
    pub fn FindWindowW(class: *const u16, title: *const u16) -> HWND;
    pub fn IsWindowVisible(h: HWND) -> i32;
    pub fn EnableWindow(h: HWND, enable: i32) -> i32;
    pub fn GetDC(h: HWND) -> HDC;
    pub fn ReleaseDC(h: HWND, dc: HDC) -> i32;
    pub fn FillRect(dc: HDC, r: *const RECT, brush: isize) -> i32;
    pub fn DrawTextW(dc: HDC, s: *const u16, n: i32, r: *mut RECT, fmt: u32) -> i32;
    pub fn SetWindowTextW(h: HWND, s: *const u16) -> i32;
    pub fn GetWindowTextW(h: HWND, buf: *mut u16, max: i32) -> i32;
    pub fn GetWindowTextLengthW(h: HWND) -> i32;
    pub fn SetWindowLongPtrW(h: HWND, idx: i32, v: isize) -> isize;
    pub fn GetWindowLongPtrW(h: HWND, idx: i32) -> isize;
    pub fn GetSystemMetrics(i: i32) -> i32;
    pub fn SystemParametersInfoW(action: u32, param: u32, pv: *mut c_void, ini: u32) -> i32;
    pub fn LoadCursorW(inst: HINSTANCE, name: *const u16) -> isize;
    pub fn CreateIconIndirect(ii: *const ICONINFO) -> HICON;
    pub fn DestroyIcon(i: HICON) -> i32;
    pub fn CreatePopupMenu() -> HMENU;
    pub fn AppendMenuW(m: HMENU, flags: u32, id: usize, text: *const u16) -> i32;
    pub fn TrackPopupMenu(m: HMENU, flags: u32, x: i32, y: i32, reserved: i32, h: HWND, r: *const RECT) -> i32;
    pub fn DestroyMenu(m: HMENU) -> i32;
    pub fn MessageBoxW(h: HWND, text: *const u16, caption: *const u16, ty: u32) -> i32;
    pub fn MessageBeep(ty: u32) -> i32;
    pub fn RegisterWindowMessageW(s: *const u16) -> u32;
    pub fn AdjustWindowRectEx(r: *mut RECT, style: u32, menu: i32, ex: u32) -> i32;
    pub fn GetSystemMetricsForDpi(i: i32, dpi: u32) -> i32;
}

#[link(name = "gdi32")]
extern "system" {
    pub fn CreateSolidBrush(c: COLORREF) -> isize;
    pub fn CreatePen(style: i32, w: i32, c: COLORREF) -> isize;
    pub fn GetStockObject(i: i32) -> isize;
    pub fn DeleteObject(o: isize) -> i32;
    pub fn SelectObject(dc: HDC, o: isize) -> isize;
    pub fn SetBkMode(dc: HDC, mode: i32) -> i32;
    pub fn SetBkColor(dc: HDC, c: COLORREF) -> COLORREF;
    pub fn SetTextColor(dc: HDC, c: COLORREF) -> COLORREF;
    pub fn CreateFontW(h: i32, w: i32, esc: i32, orient: i32, weight: i32, italic: u32, underline: u32, strike: u32,
                       charset: u32, outprec: u32, clipprec: u32, quality: u32, pitch: u32, face: *const u16) -> isize;
    pub fn Ellipse(dc: HDC, l: i32, t: i32, r: i32, b: i32) -> i32;
    pub fn RoundRect(dc: HDC, l: i32, t: i32, r: i32, b: i32, w: i32, h: i32) -> i32;
    pub fn MoveToEx(dc: HDC, x: i32, y: i32, p: *mut POINT) -> i32;
    pub fn LineTo(dc: HDC, x: i32, y: i32) -> i32;
    pub fn CreateCompatibleDC(dc: HDC) -> HDC;
    pub fn CreateCompatibleBitmap(dc: HDC, w: i32, h: i32) -> HBITMAP;
    pub fn CreateBitmap(w: i32, h: i32, planes: u32, bpp: u32, bits: *const c_void) -> HBITMAP;
    pub fn BitBlt(dst: HDC, x: i32, y: i32, w: i32, h: i32, src: HDC, sx: i32, sy: i32, rop: u32) -> i32;
    pub fn DeleteDC(dc: HDC) -> i32;
    pub fn GetDeviceCaps(dc: HDC, i: i32) -> i32;
    pub fn SaveDC(dc: HDC) -> i32;
    pub fn RestoreDC(dc: HDC, id: i32) -> i32;
    pub fn IntersectClipRect(dc: HDC, l: i32, t: i32, r: i32, b: i32) -> i32;
    pub fn GetTextExtentPoint32W(dc: HDC, s: *const u16, n: i32, sz: *mut SIZE) -> i32;
}

#[link(name = "kernel32")]
extern "system" {
    pub fn GetModuleHandleW(name: *const u16) -> HINSTANCE;
    pub fn GetLastError() -> u32;
    pub fn GetCurrentProcessId() -> u32;
    pub fn ProcessIdToSessionId(pid: u32, session: *mut u32) -> i32;
    pub fn CloseHandle(h: HANDLE) -> i32;
    pub fn CreateMutexW(attrs: *const c_void, initial_owner: i32, name: *const u16) -> HANDLE;
    pub fn Beep(freq: u32, ms: u32) -> i32;
    pub fn GlobalMemoryStatusEx(m: *mut MEMORYSTATUSEX) -> i32;
    pub fn GetDriveTypeW(root: *const u16) -> u32;
    pub fn GetDiskFreeSpaceExW(root: *const u16, avail: *mut u64, total: *mut u64, free: *mut u64) -> i32;
    pub fn FileTimeToSystemTime(ft: *const FILETIME, st: *mut SYSTEMTIME) -> i32;
    pub fn SystemTimeToTzSpecificLocalTime(tz: *const c_void, utc: *const SYSTEMTIME, local: *mut SYSTEMTIME) -> i32;
}

#[link(name = "shell32")]
extern "system" {
    pub fn Shell_NotifyIconW(msg: u32, data: *mut NOTIFYICONDATAW) -> i32;
    pub fn ShellExecuteW(h: HWND, op: *const u16, file: *const u16, params: *const u16, dir: *const u16, show: i32) -> isize;
}

#[link(name = "comdlg32")]
extern "system" {
    pub fn GetOpenFileNameW(o: *mut OPENFILENAMEW) -> i32;
    pub fn GetSaveFileNameW(o: *mut OPENFILENAMEW) -> i32;
}

#[link(name = "comctl32")]
extern "system" {
    pub fn InitCommonControlsEx(i: *const INITCOMMONCONTROLSEX) -> i32;
}

#[repr(C)] pub struct INITCOMMONCONTROLSEX { pub dwSize: u32, pub dwICC: u32 }
#[repr(C)] pub struct TCITEMW { pub mask: u32, pub dwState: u32, pub dwStateMask: u32, pub pszText: *mut u16, pub cchTextMax: i32, pub iImage: i32, pub lParam: LPARAM }
#[repr(C)] pub struct NMHDR { pub hwndFrom: HWND, pub idFrom: usize, pub code: u32 }
pub const ICC_TAB_CLASSES: u32 = 8;
pub const TCM_INSERTITEMW: u32 = 0x133E; pub const TCM_GETCURSEL: u32 = 0x130B; pub const TCIF_TEXT: u32 = 1;
pub const TCN_SELCHANGE: u32 = (-551i32) as u32;
pub const WM_NOTIFY: u32 = 0x4E;
pub const COLOR_BTNFACE: isize = 15;

#[link(name = "winmm")]
extern "system" {
    pub fn PlaySoundW(name: *const u16, module: isize, flags: u32) -> i32;
    pub fn mciSendStringW(cmd: *const u16, ret: *mut u16, len: u32, cb: isize) -> u32;
}

#[link(name = "iphlpapi")]
extern "system" {
    pub fn IcmpCreateFile() -> HANDLE;
    pub fn IcmpSendEcho(h: HANDLE, dest: u32, req: *const c_void, req_size: u16, opts: *const c_void,
                        reply: *mut c_void, reply_size: u32, timeout_ms: u32) -> u32;
    pub fn IcmpCloseHandle(h: HANDLE) -> i32;
}

#[link(name = "advapi32")]
extern "system" {
    pub fn RegOpenKeyExW(k: HKEY, sub: *const u16, opts: u32, sam: u32, out: *mut HKEY) -> i32;
    pub fn RegQueryValueExW(k: HKEY, name: *const u16, reserved: *mut u32, ty: *mut u32, data: *mut u8, len: *mut u32) -> i32;
    pub fn RegSetValueExW(k: HKEY, name: *const u16, reserved: u32, ty: u32, data: *const u8, len: u32) -> i32;
    pub fn RegDeleteValueW(k: HKEY, name: *const u16) -> i32;
    pub fn RegCloseKey(k: HKEY) -> i32;
}

#[cfg(windows)]
#[link(name = "ws2_32")]
extern "system" {
    fn WSAStartup(ver: u16, data: *mut u8) -> i32;
    fn socket(af: i32, ty: i32, proto: i32) -> usize;
    fn setsockopt(s: usize, level: i32, name: i32, val: *const u8, len: i32) -> i32;
    fn bind(s: usize, addr: *const u8, len: i32) -> i32;
    fn closesocket(s: usize) -> i32;
    fn WSAGetLastError() -> i32;
}

// ── Safe helpers ───────────────────────────────────────────────────────────────

pub fn wide(s: &str) -> Vec<u16> { s.encode_utf16().chain(std::iter::once(0)).collect() }

pub fn from_wide(buf: &[u16]) -> String {
    let n = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
    String::from_utf16_lossy(&buf[..n])
}

pub const fn rgb(r: u8, g: u8, b: u8) -> COLORREF { r as u32 | (g as u32) << 8 | (b as u32) << 16 }

pub fn hinstance() -> HINSTANCE { unsafe { GetModuleHandleW(std::ptr::null()) } }

pub fn message_box(parent: HWND, title: &str, text: &str, flags: u32) -> i32 {
    let (t, c) = (wide(text), wide(title));
    unsafe { MessageBoxW(parent, t.as_ptr(), c.as_ptr(), flags) }
}

/// Open a file/folder/URL with its default handler.
pub fn shell_open(path: &str) {
    let (op, p) = (wide("open"), wide(path));
    unsafe { ShellExecuteW(0, op.as_ptr(), p.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOWNORMAL); }
}

pub fn get_text(h: HWND) -> String {
    unsafe {
        let n = GetWindowTextLengthW(h).max(0) as usize;
        let mut buf = vec![0u16; n + 2];
        let got = GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
        String::from_utf16_lossy(&buf[..got])
    }
}
pub fn set_text(h: HWND, s: &str) { let w = wide(s); unsafe { SetWindowTextW(h, w.as_ptr()); } }

pub fn reg_get_string(root: HKEY, key: &str, name: &str) -> Option<String> {
    unsafe {
        let mut k: HKEY = 0;
        if RegOpenKeyExW(root, wide(key).as_ptr(), 0, KEY_READ, &mut k) != 0 { return None; }
        let (mut ty, mut len) = (0u32, 0u32);
        let n = wide(name);
        let mut out = None;
        if RegQueryValueExW(k, n.as_ptr(), std::ptr::null_mut(), &mut ty, std::ptr::null_mut(), &mut len) == 0 && ty == REG_SZ && len >= 2 {
            let mut buf = vec![0u16; (len as usize) / 2 + 1];
            let mut len2 = len;
            if RegQueryValueExW(k, n.as_ptr(), std::ptr::null_mut(), &mut ty, buf.as_mut_ptr() as *mut u8, &mut len2) == 0 {
                out = Some(from_wide(&buf));
            }
        }
        RegCloseKey(k);
        out
    }
}

pub fn reg_set_string(root: HKEY, key: &str, name: &str, value: &str) -> bool {
    unsafe {
        let mut k: HKEY = 0;
        if RegOpenKeyExW(root, wide(key).as_ptr(), 0, KEY_SET_VALUE, &mut k) != 0 { return false; }
        let v = wide(value);
        let ok = RegSetValueExW(k, wide(name).as_ptr(), 0, REG_SZ, v.as_ptr() as *const u8, (v.len() * 2) as u32) == 0;
        RegCloseKey(k);
        ok
    }
}

/// True when the value is gone afterwards, including when it never existed.
pub fn reg_delete_value(root: HKEY, key: &str, name: &str) -> bool {
    unsafe {
        let mut k: HKEY = 0;
        let open = RegOpenKeyExW(root, wide(key).as_ptr(), 0, KEY_SET_VALUE, &mut k);
        if open != 0 { return open == 2; }
        let r = RegDeleteValueW(k, wide(name).as_ptr());
        RegCloseKey(k);
        r == 0 || r == 2 // 2 = ERROR_FILE_NOT_FOUND: already absent
    }
}

pub fn reg_has_value(root: HKEY, key: &str, name: &str) -> bool { reg_get_string(root, key, name).is_some() }

/// True when running as a Windows service: nobody can see a window or answer a message box there.
pub fn is_service_session() -> bool {
    let mut sid = u32::MAX;
    unsafe { ProcessIdToSessionId(GetCurrentProcessId(), &mut sid) != 0 && sid == 0 }
}

/// Single-instance guard: returns false when another instance already owns the mutex.
pub fn acquire_single_instance(name: &str) -> bool {
    unsafe {
        let h = CreateMutexW(std::ptr::null(), 1, wide(name).as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS { if h != 0 { CloseHandle(h); } return false; }
        true // handle intentionally leaked: it must live as long as the process
    }
}

pub fn pick_file(owner: HWND, title: &str, filter: &[(&str, &str)], save: bool, default_name: &str, default_ext: &str) -> Option<String> {
    let mut filt: Vec<u16> = Vec::new();
    for (d, p) in filter { filt.extend(d.encode_utf16()); filt.push(0); filt.extend(p.encode_utf16()); filt.push(0); }
    filt.push(0);
    let mut file = vec![0u16; 1024];
    for (i, c) in default_name.encode_utf16().take(1000).enumerate() { file[i] = c; }
    let (t, ext) = (wide(title), wide(default_ext));
    unsafe {
        let mut o: OPENFILENAMEW = std::mem::zeroed();
        o.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
        o.hwndOwner = owner;
        o.lpstrFilter = filt.as_ptr();
        o.nFilterIndex = 1;
        o.lpstrFile = file.as_mut_ptr();
        o.nMaxFile = file.len() as u32;
        o.lpstrTitle = t.as_ptr();
        if !default_ext.is_empty() { o.lpstrDefExt = ext.as_ptr(); }
        o.Flags = OFN_NOCHANGEDIR | OFN_PATHMUSTEXIST | if save { OFN_OVERWRITEPROMPT } else { OFN_FILEMUSTEXIST };
        let ok = if save { GetSaveFileNameW(&mut o) } else { GetOpenFileNameW(&mut o) };
        if ok != 0 { Some(from_wide(&file)) } else { None }
    }
}

/// UDP socket bound to 0.0.0.0:port with SO_REUSEADDR + SO_BROADCAST, so a CAD application
/// that also reads the router's GPS feed can share the port.  std can't set SO_REUSEADDR
/// before bind(), hence the raw Winsock calls.
#[cfg(windows)]
pub fn bind_udp_reuse(port: u16) -> std::io::Result<std::net::UdpSocket> {
    use std::os::windows::io::FromRawSocket;
    unsafe {
        let mut wsa = [0u8; 512];
        WSAStartup(0x0202, wsa.as_mut_ptr());
        let s = socket(2, 2, 17); // AF_INET, SOCK_DGRAM, IPPROTO_UDP
        if s == usize::MAX { return Err(std::io::Error::from_raw_os_error(WSAGetLastError())); }
        let one: i32 = 1;
        let optp = &one as *const i32 as *const u8;
        // SOL_SOCKET: SO_REUSEADDR, SO_BROADCAST.  Without them the bind would lock the CAD software
        // out of the port, so treat a failure as an error (the caller retries).
        if setsockopt(s, 0xFFFF, 4, optp, 4) != 0 || setsockopt(s, 0xFFFF, 0x20, optp, 4) != 0 {
            let e = std::io::Error::from_raw_os_error(WSAGetLastError());
            closesocket(s);
            return Err(e);
        }
        let mut sa = [0u8; 16];
        sa[0] = 2;                              // AF_INET
        sa[2..4].copy_from_slice(&port.to_be_bytes());
        if bind(s, sa.as_ptr(), 16) != 0 {
            let e = std::io::Error::from_raw_os_error(WSAGetLastError());
            closesocket(s);
            return Err(e);
        }
        Ok(std::net::UdpSocket::from_raw_socket(s as u64))
    }
}

#[cfg(not(windows))]
pub fn bind_udp_reuse(port: u16) -> std::io::Result<std::net::UdpSocket> {
    std::net::UdpSocket::bind(("0.0.0.0", port)) // type-check build only
}
