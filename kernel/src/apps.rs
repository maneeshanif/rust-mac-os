//! Calculator, Snake and Settings.
use crate::{clock, fs, gfx::Screen, sched};
use alloc::{format, string::{String, ToString}, vec::Vec};

const SCALE: i64 = 10_000;
pub const KEYS: [u8; 16] = *b"789/456*123-C0=+";

#[derive(Default)]
pub struct Calc { entry: String, acc: i64, op: u8, shown: String }

fn show(v: i64) -> String {
    let (sign, a) = (if v < 0 { "-" } else { "" }, v.unsigned_abs());
    let frac = format!("{:04}", a % SCALE as u64);
    let frac = frac.trim_end_matches('0');
    if frac.is_empty() { format!("{sign}{}", a / SCALE as u64) } else { format!("{sign}{}.{frac}", a / SCALE as u64) }
}

impl Calc {
    pub fn press(&mut self, k: u8) {
        match k {
            b'0'..=b'9' if self.entry.len() < 9 => { self.entry.push(k as char); self.shown = self.entry.clone(); }
            b'C' | b'c' => *self = Calc::default(),
            b'+' | b'-' | b'*' | b'/' | b'=' | b'\n' => {
                if let Ok(n) = self.entry.parse::<i64>() {
                    let b = n * SCALE;
                    let a = self.acc as i128;
                    let r = match self.op {
                        b'+' => self.acc.checked_add(b),
                        b'-' => self.acc.checked_sub(b),
                        b'*' => i64::try_from(a * b as i128 / SCALE as i128).ok(),
                        b'/' if b != 0 => i64::try_from(a * SCALE as i128 / b as i128).ok(),
                        b'/' => None,
                        _ => Some(b),
                    };
                    match r {
                        Some(v) => { self.acc = v; self.shown = show(v); }
                        None => { *self = Calc::default(); self.shown = "Error".to_string(); }
                    }
                    self.entry.clear();
                }
                self.op = if k == b'=' || k == b'\n' { 0 } else { k };
            }
            _ => {}
        }
    }
    pub fn click(&mut self, x: i32, y: i32, w: i32, h: i32) {
        let (bw, bh) = ((w - 24) / 4, (h - 100) / 4);
        let (col, row) = ((x - 12).div_euclid(bw.max(1)), (y - 88).div_euclid(bh.max(1)));
        if (0..4).contains(&col) && (0..4).contains(&row) { self.press(KEYS[(row * 4 + col) as usize]); }
    }
    pub fn draw(&self, s: &mut Screen, x: i32, y: i32, w: i32, h: i32, accent: u32) {
        let text = if self.shown.is_empty() { "0" } else { &self.shown };
        s.round(x + 12, y + 40, w - 24, 40, 8, 0x202228, 255);
        s.text((x + w - 20 - text.len() as i32 * 16).max(x + 16), y + 44, text, 0xffffff, 2);
        let (bw, bh) = ((w - 24) / 4, (h - 100) / 4);
        for (i, k) in KEYS.iter().enumerate() {
            let (cx, cy) = (x + 12 + (i as i32 % 4) * bw, y + 88 + (i as i32 / 4) * bh);
            let op = !k.is_ascii_digit();
            s.round(cx + 3, cy + 3, bw - 6, bh - 6, 8, if op { accent } else { 0xe2e2e8 }, 255);
            let mut buf = [0u8; 4];
            s.text(cx + bw / 2 - 8, cy + bh / 2 - 16, (*k as char).encode_utf8(&mut buf), if op { 0xffffff } else { 0x202228 }, 2);
        }
    }
}

const COLS: i32 = 24;
const ROWS: i32 = 16;

pub struct Snake { body: Vec<(i32, i32)>, dir: (i32, i32), next: (i32, i32), food: (i32, i32), seed: u64, last: u64, pub dead: bool, best: usize, started: bool }

impl Default for Snake {
    fn default() -> Self {
        Snake { body: Vec::from([(6, 8), (5, 8), (4, 8)]), dir: (1, 0), next: (1, 0), food: (16, 8), seed: 0x2545_F491, last: 0, dead: false, best: 0, started: false }
    }
}

impl Snake {
    pub fn key(&mut self, c: u8) {
        let d = match c { b'w' => (0, -1), b's' => (0, 1), b'a' => (-1, 0), b'd' => (1, 0),
            b' ' | b'\n' if self.dead => { let best = self.best; *self = Snake { best, ..Snake::default() }; return; }
            _ => return };
        if d.0 != -self.dir.0 || d.1 != -self.dir.1 { self.next = d; self.started = true; }
    }
    fn random(&mut self) -> u64 {
        self.seed ^= self.seed << 13;
        self.seed ^= self.seed >> 7;
        self.seed ^= self.seed << 17;
        self.seed
    }
    /// Moves one cell every 14 timer ticks; true if something changed.
    pub fn step(&mut self, tick: u64) -> bool {
        if !self.started || self.dead || tick < self.last + 14 { return false; }
        self.last = tick;
        self.dir = self.next;
        let head = (self.body[0].0 + self.dir.0, self.body[0].1 + self.dir.1);
        let grows = head == self.food;
        let solid = self.body.len() - (!grows) as usize;
        if head.0 < 0 || head.1 < 0 || head.0 >= COLS || head.1 >= ROWS || self.body[..solid].contains(&head) {
            self.dead = true;
            return true;
        }
        self.body.insert(0, head);
        if grows {
            self.best = self.best.max(self.body.len() - 3);
            for _ in 0..200 {
                let r = self.random();
                let f = ((r % COLS as u64) as i32, ((r >> 20) % ROWS as u64) as i32);
                if !self.body.contains(&f) { self.food = f; break; }
            }
        } else {
            self.body.pop();
        }
        true
    }
    pub fn draw(&self, s: &mut Screen, x: i32, y: i32, w: i32, h: i32) {
        let cell = ((w - 24) / COLS).min((h - 70) / ROWS).max(2);
        let (ox, oy) = (x + (w - cell * COLS) / 2, y + 58);
        s.text(x + 12, y + 36, &format!("Score {}  Best {}   arrows or W A S D to start", self.body.len() - 3, self.best), 0x333333, 1);
        s.round(ox - 2, oy - 2, cell * COLS + 4, cell * ROWS + 4, 6, 0x1b1d24, 255);
        s.round(ox + self.food.0 * cell + 1, oy + self.food.1 * cell + 1, cell - 2, cell - 2, cell / 2, 0xff5f57, 255);
        for (i, p) in self.body.iter().enumerate() {
            s.round(ox + p.0 * cell + 1, oy + p.1 * cell + 1, cell - 2, cell - 2, cell / 4, if i == 0 { 0x7dffa8 } else { 0x28c840 }, 255);
        }
        if self.dead { s.text(x + w / 2 - 88, oy + cell * ROWS / 2 - 8, "Space to restart", 0xffffff, 1); }
    }
}

#[derive(Clone, Copy)]
pub struct Settings { pub theme: usize, pub motion: bool }

pub const THEMES: [(&str, u32); 4] = [("Sunset", 0x8452eb), ("Ocean", 0x1479d6), ("Forest", 0x1f8a5f), ("Graphite", 0x5a5e6b)];

impl Settings {
    pub fn load() -> Self {
        let read = |p: &str| fs::read(p).and_then(|v| v.first().copied());
        Settings { theme: read("system/theme").map_or(0, |b| b.wrapping_sub(b'0') as usize % THEMES.len()), motion: read("system/motion") != Some(b'0') }
    }
    /// True if the wallpaper needs repainting.
    pub fn click(&mut self, x: i32, y: i32) -> bool {
        if (40..84).contains(&y) {
            let i = (x - 12).div_euclid(100);
            if (0..THEMES.len() as i32).contains(&i) {
                self.theme = i as usize;
                let _ = fs::write("system/theme", &[b'0' + i as u8]);
                return true;
            }
        } else if (104..136).contains(&y) {
            self.motion = !self.motion;
            let _ = fs::write("system/motion", if self.motion { b"1" } else { b"0" });
        } else if (156..188).contains(&y) {
            let tz: i32 = fs::read("system/tz").and_then(|v| core::str::from_utf8(&v).ok()?.trim().parse().ok()).unwrap_or(0);
            let tz = (tz + if x < 200 { -1 } else { 1 }).clamp(-12, 14);
            let _ = fs::write("system/tz", tz.to_string().as_bytes());
        }
        false
    }
    pub fn draw(&self, s: &mut Screen, x: i32, y: i32) {
        for (i, (name, color)) in THEMES.iter().enumerate() {
            let cx = x + 12 + i as i32 * 100;
            if i == self.theme { s.round(cx - 3, y + 37, 96, 50, 10, 0x202228, 255); }
            s.round(cx, y + 40, 90, 44, 8, *color, 255);
            s.text(cx + 45 - name.len() as i32 * 4, y + 54, name, 0xffffff, 1);
        }
        s.round(x + 12, y + 108, 46, 24, 12, if self.motion { 0x28c840 } else { 0xb0b0b8 }, 255);
        s.round(x + if self.motion { 36 } else { 14 }, y + 110, 20, 20, 10, 0xffffff, 255);
        s.text(x + 70, y + 112, "Animations", 0x222222, 1);
        let (h, m) = clock::now();
        s.text(x + 12, y + 164, "[ - hour ]", 0x0a6ef0, 1);
        s.text(x + 130, y + 164, &format!("{h:02}:{m:02}"), 0x222222, 1);
        s.text(x + 210, y + 164, "[ + hour ]", 0x0a6ef0, 1);
        s.text(x + 12, y + 210, &format!("Memory used: {} KiB", crate::mem::stats().0 / 1024), 0x555555, 1);
        s.text(x + 12, y + 232, &format!("Running for {} s", sched::uptime()), 0x555555, 1);
    }
}
