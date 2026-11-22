//! Thin GDI drawing helpers.

use crate::win32::*;

pub fn rc(x: i32, y: i32, w: i32, h: i32) -> RECT { RECT { left: x, top: y, right: x + w, bottom: y + h } }
pub fn inside(r: &RECT, x: i32, y: i32) -> bool { x >= r.left && x < r.right && y >= r.top && y < r.bottom }

pub struct Canvas { pub dc: HDC }

impl Canvas {
    pub fn fill(&self, r: RECT, c: COLORREF) {
        unsafe { let b = CreateSolidBrush(c); FillRect(self.dc, &r, b); DeleteObject(b); }
    }
    pub fn rect(&self, x: i32, y: i32, w: i32, h: i32, c: COLORREF) { self.fill(rc(x, y, w, h), c); }

    pub fn text_box(&self, r: RECT, s: &str, c: COLORREF, font: isize, flags: u32) {
        let w = wide(s);
        let mut r = r;
        unsafe {
            let old = SelectObject(self.dc, font);
            SetBkMode(self.dc, TRANSPARENT);
            SetTextColor(self.dc, c);
            DrawTextW(self.dc, w.as_ptr(), (w.len() - 1) as i32, &mut r, flags | DT_NOPREFIX);
            SelectObject(self.dc, old);
        }
    }
    /// Draw single-line text with its top-left at (x, y).
    pub fn text(&self, x: i32, y: i32, s: &str, c: COLORREF, font: isize) {
        self.text_box(RECT { left: x, top: y, right: x + 4000, bottom: y + 200 }, s, c, font, DT_LEFT | DT_SINGLELINE);
    }
    /// Text vertically centred in a box, left / centre / right aligned.
    pub fn text_in(&self, r: RECT, s: &str, c: COLORREF, font: isize, align: u32) {
        self.text_box(r, s, c, font, align | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS);
    }
    pub fn width(&self, s: &str, font: isize) -> i32 {
        let w = wide(s);
        let mut sz = SIZE::default();
        unsafe {
            let old = SelectObject(self.dc, font);
            GetTextExtentPoint32W(self.dc, w.as_ptr(), (w.len() - 1) as i32, &mut sz);
            SelectObject(self.dc, old);
        }
        sz.cx
    }
    pub fn dot(&self, cx: i32, cy: i32, rad: i32, c: COLORREF) {
        unsafe {
            let (b, p) = (CreateSolidBrush(c), CreatePen(PS_SOLID, 1, c));
            let (ob, op) = (SelectObject(self.dc, b), SelectObject(self.dc, p));
            Ellipse(self.dc, cx - rad, cy - rad, cx + rad + 1, cy + rad + 1);
            SelectObject(self.dc, ob); SelectObject(self.dc, op);
            DeleteObject(b); DeleteObject(p);
        }
    }
    pub fn round(&self, r: RECT, c: COLORREF, radius: i32) {
        unsafe {
            let (b, p) = (CreateSolidBrush(c), CreatePen(PS_SOLID, 1, c));
            let (ob, op) = (SelectObject(self.dc, b), SelectObject(self.dc, p));
            RoundRect(self.dc, r.left, r.top, r.right, r.bottom, radius, radius);
            SelectObject(self.dc, ob); SelectObject(self.dc, op);
            DeleteObject(b); DeleteObject(p);
        }
    }
    /// Clip subsequent drawing to `r`; pass the returned token to `unclip`.
    pub fn clip(&self, r: RECT) -> i32 { unsafe { let t = SaveDC(self.dc); IntersectClipRect(self.dc, r.left, r.top, r.right, r.bottom); t } }
    pub fn unclip(&self, token: i32) { unsafe { RestoreDC(self.dc, token); } }

    /// A flat "button": filled box with centred text.
    pub fn button(&self, r: RECT, label: &str, bg: COLORREF, fg: COLORREF, font: isize) {
        self.fill(r, bg);
        self.text_in(r, label, fg, font, DT_CENTER);
    }
}
