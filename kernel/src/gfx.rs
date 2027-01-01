//! Software renderer: anti-aliased shapes, shadows, TrueType text and icon masks.
use alloc::{collections::BTreeMap, vec, vec::Vec};
use fontdue::{Font, FontSettings, Metrics};

#[derive(Clone, Copy, PartialEq)]
pub enum Face { Regular, Semi, Mono }

pub struct Fonts { faces: [Font; 3], cache: BTreeMap<(u8, u8, char), (Metrics, Vec<u8>)> }

impl Fonts {
    pub fn new() -> Self {
        let load = |b: &[u8]| Font::from_bytes(b, FontSettings::default()).expect("bundled font");
        Fonts { faces: [load(include_bytes!("../assets/inter.ttf")), load(include_bytes!("../assets/inter-semi.ttf")),
            load(include_bytes!("../assets/mono.ttf"))], cache: BTreeMap::new() }
    }
    fn glyph(&mut self, f: Face, size: u8, ch: char) -> &(Metrics, Vec<u8>) {
        let faces = &self.faces;
        self.cache.entry((f as u8, size, ch)).or_insert_with(|| faces[f as usize].rasterize(ch, size as f32))
    }
    pub fn width(&mut self, f: Face, size: u8, s: &str) -> i32 {
        s.chars().map(|c| (self.glyph(f, size, c).0.advance_width + 0.5) as i32).sum()
    }
}

macro_rules! icon { ($n:literal) => { (include_bytes!(concat!("../assets/icons/", $n, "-16.a8")).as_slice(), include_bytes!(concat!("../assets/icons/", $n, "-28.a8")).as_slice()) } }
/// Lucide icons (ISC licence), pre-rendered to coverage masks at 16 and 28 px.
pub const ICONS: [(&[u8], &[u8]); 11] = [icon!("square-terminal"), icon!("folder"), icon!("activity"), icon!("nova"),
    icon!("file-text"), icon!("calculator"), icon!("gamepad-2"), icon!("settings"), icon!("search"), icon!("file"), icon!("chevron-right")];
pub const SEARCH: usize = 8;
pub const FILE: usize = 9;
pub const CHEVRON: usize = 10;

pub fn mix(a: u32, b: u32, t: u32) -> u32 {
    let t = t.min(255);
    let rb = ((a & 0xFF00FF) * (255 - t) + (b & 0xFF00FF) * t + 0x800080) >> 8;
    let g = ((a & 0x00FF00) * (255 - t) + (b & 0x00FF00) * t + 0x008000) >> 8;
    (rb & 0xFF00FF) | (g & 0x00FF00)
}

/// Coverage (0..=255) of the pixel (dx, dy) in a corner of radius r.
fn corner(dx: i32, dy: i32, r: i32) -> u32 {
    let mut n = 0;
    for sy in 0..4 {
        for sx in 0..4 {
            let (x, y) = (dx * 8 + sx * 2 + 1, dy * 8 + sy * 2 + 1);
            if (r * 8 - x) * (r * 8 - x) + (r * 8 - y) * (r * 8 - y) <= 64 * r * r { n += 1; }
        }
    }
    n * 255 / 16
}
fn coverage(px: i32, py: i32, w: i32, h: i32, r: i32) -> u32 {
    let (dx, dy) = (px.min(w - 1 - px), py.min(h - 1 - py));
    if dx < r && dy < r { corner(dx, dy, r) } else { 255 }
}

pub struct Canvas { pub w: i32, pub h: i32, pub px: Vec<u32> }

impl Canvas {
    pub fn new(w: i32, h: i32) -> Self { Canvas { w, h, px: vec![0; (w.max(1) * h.max(1)) as usize] } }

    fn put(&mut self, x: i32, y: i32, c: u32, a: u32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h || a == 0 { return; }
        let p = &mut self.px[(y * self.w + x) as usize];
        *p = if a >= 255 { c } else { mix(*p, c, a) };
    }
    pub fn round(&mut self, x: i32, y: i32, w: i32, h: i32, r: i32, c: u32, a: u32) {
        let r = r.min(w / 2).min(h / 2).max(0);
        for py in y.max(0)..(y + h).min(self.h) {
            let edge_row = py - y < r || y + h - 1 - py < r;
            let (x0, x1) = (x.max(0), (x + w).min(self.w));
            if !edge_row && a >= 255 && x1 > x0 {
                let o = (py * self.w) as usize;
                self.px[o + x0 as usize..o + x1 as usize].fill(c);
                continue;
            }
            for px in x0..x1 {
                let cov = if edge_row { coverage(px - x, py - y, w, h, r) } else { 255 };
                self.put(px, py, c, cov * a.min(255) / 255);
            }
        }
    }
    pub fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) { self.round(x, y, w, h, 0, c, 255) }

    /// Soft drop shadow around (not under) a rounded box.
    pub fn shadow(&mut self, x: i32, y: i32, w: i32, h: i32, blur: i32, strength: u32) {
        let (oy, r) = (blur / 3, 12);
        for py in (y + oy - blur).max(0)..(y + h + oy + blur).min(self.h) {
            let inner = py >= y + r && py < y + h - r;
            let mut px = (x - blur).max(0);
            let end = (x + w + blur).min(self.w);
            while px < end {
                if inner && px == x { px = x + w; continue; }
                let dx = (x + r - px).max(px - (x + w - 1 - r)).max(0);
                let dy = (y + oy + r - py).max(py - (y + oy + h - 1 - r)).max(0);
                let d = ((dx * dx + dy * dy) as u32).isqrt() as i32 - r;
                let t = (blur - d).clamp(0, blur * 2) as u32;
                let t = t * 255 / (blur as u32 * 2);
                self.put(px, py, 0, strength * t * t / (255 * 255) * 2);
                px += 1;
            }
        }
    }

    /// Draws a square RGBA picture shrunk to `size`, averaging the source pixels.
    pub fn image(&mut self, rgba: &[u8], x: i32, y: i32, size: i32) {
        let side = (rgba.len() / 4).isqrt() as i32;
        if size <= 0 { return; }
        for dy in 0..size {
            let (y0, y1) = (dy * side / size, ((dy + 1) * side / size).max(dy * side / size + 1));
            for dx in 0..size {
                let (x0, x1) = (dx * side / size, ((dx + 1) * side / size).max(dx * side / size + 1));
                let (mut r, mut g, mut b, mut a, mut n) = (0u32, 0u32, 0u32, 0u32, 0u32);
                for sy in y0..y1 {
                    for sx in x0..x1 {
                        let o = ((sy * side + sx) * 4) as usize;
                        let al = rgba[o + 3] as u32;
                        r += rgba[o] as u32 * al;
                        g += rgba[o + 1] as u32 * al;
                        b += rgba[o + 2] as u32 * al;
                        a += al;
                        n += 1;
                    }
                }
                if a > 0 { self.put(x + dx, y + dy, (r / a) << 16 | (g / a) << 8 | (b / a), a / n); }
            }
        }
    }

    pub fn text(&mut self, f: &mut Fonts, face: Face, size: u8, x: i32, y: i32, s: &str, c: u32) -> i32 {
        // `y` is the top of a line box 1.4 times the font size.
        let base = y + size as i32 * 105 / 100;
        let mut pen = x;
        for ch in s.chars() {
            let (m, bits) = f.glyph(face, size, ch);
            let (gx, gy) = (pen + m.xmin, base - m.ymin - m.height as i32);
            for row in 0..m.height {
                for col in 0..m.width {
                    let a = bits[row * m.width + col] as u32;
                    if a != 0 { self.put(gx + col as i32, gy + row as i32, c, a); }
                }
            }
            pen += (m.advance_width + 0.5) as i32;
        }
        pen - x
    }

    pub fn icon(&mut self, id: usize, large: bool, x: i32, y: i32, c: u32) {
        let (bits, s) = if large { (ICONS[id].1, 28) } else { (ICONS[id].0, 16) };
        for (i, a) in bits.iter().enumerate() { self.put(x + (i % s) as i32, y + (i / s) as i32, c, *a as u32); }
    }

    /// Draws `src` as a rounded panel at `to`, scaling if the size differs.
    pub fn blit(&mut self, src: &Canvas, to: (i32, i32, i32, i32), radius: i32, alpha: u32) {
        let (tx, ty, tw, th) = to;
        if tw <= 0 || th <= 0 { return; }
        let r = radius.min(tw / 2).min(th / 2);
        let same = tw == src.w && th == src.h && alpha >= 255;
        for y in ty.max(0)..(ty + th).min(self.h) {
            let sy = ((y - ty) * src.h / th).min(src.h - 1);
            let edge_row = y - ty < r || ty + th - 1 - y < r;
            let (x0, x1) = (tx.max(0), (tx + tw).min(self.w));
            if same && !edge_row && x1 > x0 {
                let (d, s, n) = ((y * self.w + x0) as usize, (sy * src.w + x0 - tx) as usize, (x1 - x0) as usize);
                self.px[d..d + n].copy_from_slice(&src.px[s..s + n]);
                continue;
            }
            for x in x0..x1 {
                let c = src.px[(sy * src.w + ((x - tx) * src.w / tw).min(src.w - 1)) as usize];
                let cov = if edge_row { coverage(x - tx, y - ty, tw, th, r) } else { 255 };
                self.put(x, y, c, cov * alpha.min(255) / 255);
            }
        }
    }

    /// The Mac "genie": pours `src`, drawn at `from`, into the dock slot `to`.
    /// `m` runs from 0 (whole window) to 256 (gone into the dock).
    pub fn genie(&mut self, src: &Canvas, from: (i32, i32, i32, i32), to: (i32, i32, i32, i32), m: i32) {
        let ((x, y, w, h), (dx, dy, dw, dh)) = (from, to);
        let lerp = |a: i32, b: i32, t: i32| a + (b - a) * t / 256;
        // First the sides bend towards the icon, then the whole sheet slides in.
        let bend = (m * 256 / 110).clamp(0, 256);
        let slide = ((m - 60) * 256 / 196).clamp(0, 256);
        let top = lerp(y, dy + dh / 2, slide * slide / 256);
        let bottom = lerp(y + h, dy + dh, (m * 256 / 140).clamp(0, 256));
        if bottom <= top { return; }
        for row in top.max(0)..bottom.min(self.h) {
            let sy = ((row - top) * src.h / (bottom - top)).min(src.h - 1);
            let down = ((row - y) * 256 / (dy - y).max(1)).clamp(0, 256);
            let curve = down * down / 256 * (768 - 2 * down) / 256 * bend / 256;
            let (left, right) = (lerp(x, dx, curve), lerp(x + w, dx + dw, curve));
            if right <= left { continue; }
            for px in left.max(0)..right.min(self.w) {
                let c = src.px[(sy * src.w + ((px - left) * src.w / (right - left)).min(src.w - 1)) as usize];
                self.px[(row * self.w + px) as usize] = c;
            }
        }
    }

    /// Two-pass box blur, used once to frost the wallpaper behind the bar and dock.
    pub fn blurred(&self, r: i32) -> Canvas {
        let pass = |src: &[u32], w: i32, h: i32| {
            // Blurs rows and writes them transposed, so calling it twice does both directions.
            let mut out = vec![0; src.len()];
            for y in 0..h {
                let at = |x: i32| src[(y * w + x.clamp(0, w - 1)) as usize];
                let mut sum = [0u32; 3];
                let add = |s: &mut [u32; 3], c: u32, sign: bool| for (i, v) in s.iter_mut().enumerate() {
                    let part = (c >> (16 - 8 * i)) & 255;
                    *v = if sign { *v + part } else { *v - part };
                };
                for x in -r..=r { add(&mut sum, at(x), true); }
                let n = (2 * r + 1) as u32;
                for x in 0..w {
                    out[(x * h + y) as usize] = (sum[0] / n) << 16 | (sum[1] / n) << 8 | (sum[2] / n);
                    add(&mut sum, at(x + r + 1), true);
                    add(&mut sum, at(x - r), false);
                }
            }
            out
        };
        let t = pass(&self.px, self.w, self.h);
        Canvas { w: self.w, h: self.h, px: pass(&t, self.h, self.w) }
    }
}

pub struct Screen { pub w: i32, pub h: i32, front: *mut u8, pitch: usize, bytes: usize, pub back: Canvas }

impl Screen {
    pub fn new(addr: u64, pitch: u32, w: u32, h: u32, bpp: u8) -> Self {
        Screen { w: w as i32, h: h as i32, front: addr as *mut u8, pitch: pitch as usize,
            bytes: bpp as usize / 8, back: Canvas::new(w as i32, h as i32) }
    }
    pub fn present(&self) {
        let w = self.w as usize;
        for y in 0..self.h as usize {
            let row = &self.back.px[y * w..(y + 1) * w];
            unsafe {
                let line = self.front.add(y * self.pitch);
                if self.bytes == 4 {
                    core::ptr::copy_nonoverlapping(row.as_ptr(), line as *mut u32, w);
                } else {
                    for (x, c) in row.iter().enumerate() {
                        core::ptr::copy_nonoverlapping(c.to_le_bytes().as_ptr(), line.add(x * 3), 3);
                    }
                }
            }
        }
    }
}
