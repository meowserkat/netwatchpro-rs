//! Tray / window icon: the "Monitor Eye" from the Python app, rendered with a tiny
//! supersampling rasteriser into a 32-bit ARGB bitmap -> HICON.

use crate::win32::*;

type Rgba = [u8; 4];

enum Prim {
    Ellipse { cx: f32, cy: f32, rx: f32, ry: f32, fill: Option<Rgba>, stroke: Option<(Rgba, f32)> },
    Seg { x0: f32, y0: f32, x1: f32, y1: f32, w: f32, c: Rgba },
}

fn sample(prims: &[Prim], px: f32, py: f32) -> Rgba {
    let mut out: Rgba = [0, 0, 0, 0];
    let over = |out: &mut Rgba, c: Rgba| {
        let a = c[3] as f32 / 255.0;
        let oa = out[3] as f32 / 255.0;
        let ra = a + oa * (1.0 - a);
        if ra <= 0.0 { return; }
        for i in 0..3 { out[i] = ((c[i] as f32 * a + out[i] as f32 * oa * (1.0 - a)) / ra) as u8; }
        out[3] = (ra * 255.0) as u8;
    };
    for p in prims {
        match p {
            Prim::Ellipse { cx, cy, rx, ry, fill, stroke } => {
                let d = (((px - cx) / rx).powi(2) + ((py - cy) / ry).powi(2)).sqrt();
                if d <= 1.0 {
                    if let Some(f) = fill { over(&mut out, *f); }
                    if let Some((c, w)) = stroke { if d >= 1.0 - w / ((rx + ry) / 2.0) { over(&mut out, *c); } }
                }
            }
            Prim::Seg { x0, y0, x1, y1, w, c } => {
                let (dx, dy) = (x1 - x0, y1 - y0);
                let l2 = dx * dx + dy * dy;
                let t = if l2 == 0.0 { 0.0 } else { (((px - x0) * dx + (py - y0) * dy) / l2).clamp(0.0, 1.0) };
                let (qx, qy) = (x0 + t * dx, y0 + t * dy);
                if ((px - qx).powi(2) + (py - qy).powi(2)).sqrt() <= w / 2.0 { over(&mut out, *c); }
            }
        }
    }
    out
}

/// Straight-alpha RGBA, `size` x `size`.
pub fn eye_pixels(size: usize, online: bool) -> Vec<Rgba> {
    let sz = size as f32;
    let (cx, cy) = (sz / 2.0, sz / 2.0);
    let bg: Rgba = [10, 16, 26, 255];
    let iris_fill: Rgba = [18, 38, 62, 255];
    let iris_ring: Rgba = if online { [26, 127, 196, 255] } else { [80, 24, 24, 255] };
    let eye_ring: Rgba = if online { [26, 127, 196, 255] } else { [100, 30, 30, 255] };
    let dot: Rgba = if online { [40, 200, 80, 255] } else { [220, 50, 50, 255] };
    let cross: Rgba = if online { [40, 160, 220, 220] } else { [160, 50, 50, 220] };

    let pad = (sz / 32.0).max(1.0);
    let ew = sz - 2.0 * pad;
    let eh = ew * 0.65;
    let lw_eye = (sz / 18.0).max(1.0);
    let mut v = vec![Prim::Ellipse { cx, cy, rx: ew / 2.0, ry: eh / 2.0, fill: Some(bg), stroke: Some((eye_ring, lw_eye)) }];
    let ir = sz * 0.42;
    v.push(Prim::Ellipse { cx, cy, rx: ir, ry: ir, fill: Some(iris_fill), stroke: Some((iris_ring, (sz / 14.0).max(2.0))) });
    let pr = sz * 0.16;
    v.push(Prim::Ellipse { cx, cy, rx: pr, ry: pr, fill: Some(bg), stroke: None });
    let (stub, lw_cross) = (sz * 0.12, (sz / 16.0).max(1.0));
    for (dx, dy) in [(0.0f32, -1.0f32), (0.0, 1.0), (-1.0, 0.0), (1.0, 0.0)] {
        v.push(Prim::Seg { x0: cx + dx * (pr + 1.0), y0: cy + dy * (pr + 1.0), x1: cx + dx * (pr + stub), y1: cy + dy * (pr + stub), w: lw_cross, c: cross });
    }
    let dr = (sz / 12.0).max(3.0);
    v.push(Prim::Ellipse { cx, cy, rx: dr, ry: dr, fill: Some(dot), stroke: None });
    // corner brackets on the eye's bounding box
    let (ex, ey) = (pad, cy - eh / 2.0);
    let (bx1, by1, bx2, by2) = (ex + lw_eye, ey + lw_eye, ex + ew - lw_eye, ey + eh - lw_eye);
    let (bl, blw) = ((sz / 8.0).max(3.0), (sz / 16.0).max(1.0));
    for (x, y, sx, sy) in [(bx1, by1, 1.0f32, 1.0f32), (bx2, by1, -1.0, 1.0), (bx1, by2, 1.0, -1.0), (bx2, by2, -1.0, -1.0)] {
        v.push(Prim::Seg { x0: x, y0: y + sy * bl, x1: x, y1: y, w: blw, c: iris_ring });
        v.push(Prim::Seg { x0: x, y0: y, x1: x + sx * bl, y1: y, w: blw, c: iris_ring });
    }

    const N: usize = 4; // 4x4 samples per pixel
    let mut px = Vec::with_capacity(size * size);
    for y in 0..size {
        for x in 0..size {
            let (mut r, mut g, mut b, mut a) = (0u32, 0u32, 0u32, 0u32);
            for sy in 0..N { for sx in 0..N {
                let c = sample(&v, x as f32 + (sx as f32 + 0.5) / N as f32, y as f32 + (sy as f32 + 0.5) / N as f32);
                let ca = c[3] as u32;
                r += c[0] as u32 * ca; g += c[1] as u32 * ca; b += c[2] as u32 * ca; a += ca;
            } }
            if a == 0 { px.push([0, 0, 0, 0]); } else {
                px.push([(r / a) as u8, (g / a) as u8, (b / a) as u8, (a / (N * N) as u32) as u8]);
            }
        }
    }
    px
}

/// Build an HICON.  The caller owns it (DestroyIcon).
pub fn make_icon(size: usize, online: bool) -> HICON {
    let px = eye_pixels(size, online);
    let mut bgra: Vec<u8> = Vec::with_capacity(size * size * 4);
    for p in &px { bgra.extend_from_slice(&[p[2], p[1], p[0], p[3]]); }
    let mask_row = ((size + 15) / 16) * 2; // 1-bpp rows are WORD aligned
    let mask = vec![0u8; mask_row * size];
    unsafe {
        let color = CreateBitmap(size as i32, size as i32, 1, 32, bgra.as_ptr() as *const _);
        let m = CreateBitmap(size as i32, size as i32, 1, 1, mask.as_ptr() as *const _);
        let ii = ICONINFO { fIcon: 1, xHotspot: 0, yHotspot: 0, hbmMask: m, hbmColor: color };
        let icon = CreateIconIndirect(&ii);
        DeleteObject(color);
        DeleteObject(m);
        icon
    }
}

pub fn small_icon_size() -> usize {
    let n = unsafe { GetSystemMetrics(49) }; // SM_CXSMICON
    if n >= 16 { n as usize } else { 16 }
}
