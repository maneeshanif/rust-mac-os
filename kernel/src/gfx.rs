//! Double-buffered framebuffer drawing.
use alloc::{vec, vec::Vec};
use font8x8::UnicodeFonts;

pub struct Screen { pub w: i32, pub h: i32, front: *mut u8, pitch: usize, bytes: usize, pub back: Vec<u32> }

impl Screen {
    pub fn new(addr: u64, pitch: u32, w: u32, h: u32, bpp: u8) -> Self {
        Screen { w: w as i32, h: h as i32, front: addr as *mut u8, pitch: pitch as usize,
            bytes: bpp as usize / 8, back: vec![0; (w * h) as usize] }
    }
    pub fn present(&self) {
        let w = self.w as usize;
        for y in 0..self.h as usize {
            let row = &self.back[y * w..(y + 1) * w];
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
    /// Blend colour over a pixel; alpha 0..=255.
    fn put(&mut self, x: i32, y: i32, c: u32, a: u32) {
        if x < 0 || y < 0 || x >= self.w || y >= self.h { return; }
        let p = &mut self.back[(y * self.w + x) as usize];
        if a >= 255 { *p = c; return; }
        let mix = |s: u32| (((c >> s) & 255) * a + ((*p >> s) & 255) * (255 - a)) / 255;
        *p = mix(16) << 16 | mix(8) << 8 | mix(0);
    }
    pub fn round(&mut self, x: i32, y: i32, w: i32, h: i32, r: i32, c: u32, a: u32) {
        let r = r.min(w / 2).min(h / 2);
        for py in y.max(0)..(y + h).min(self.h) {
            for px in x.max(0)..(x + w).min(self.w) {
                let dx = (x + r - px).max(px - (x + w - 1 - r)).max(0);
                let dy = (y + r - py).max(py - (y + h - 1 - r)).max(0);
                if dx * dx + dy * dy <= r * r + r { self.put(px, py, c, a); }
            }
        }
    }
    pub fn rect(&mut self, x: i32, y: i32, w: i32, h: i32, c: u32) { self.round(x, y, w, h, 0, c, 255) }
    pub fn text(&mut self, x: i32, y: i32, s: &str, c: u32, scale: i32) {
        for (i, ch) in s.chars().enumerate() {
            let glyph = font8x8::BASIC_FONTS.get(ch).unwrap_or([0x7E; 8]);
            for (row, bits) in glyph.iter().enumerate() {
                for col in 0..8 {
                    if bits & (1 << col) != 0 {
                        for sy in 0..2 * scale { for sx in 0..scale {
                            self.put(x + i as i32 * 8 * scale + col * scale + sx, y + row as i32 * 2 * scale + sy, c, 255);
                        }}
                    }
                }
            }
        }
    }
}
