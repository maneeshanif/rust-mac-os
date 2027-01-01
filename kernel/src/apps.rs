//! Calculator, Snake and Settings.
use crate::{clock, fs, gfx::{Canvas, Face, Fonts}, sched, theme::Theme};
use alloc::{format, string::{String, ToString}, vec::Vec};

const SCALE: i64 = 10_000;
const PAD: [u8; 16] = *b"C/*-789+456=1230";

#[derive(Default)]
pub struct Calc { entry: String, acc: i64, op: u8, shown: String }

fn show(v: i64) -> String {
    let (sign, a) = (if v < 0 { "-" } else { "" }, v.unsigned_abs());
    let frac = format!("{:04}", a % SCALE as u64);
    let frac = frac.trim_end_matches('0');
    if frac.is_empty() { format!("{sign}{}", a / SCALE as u64) } else { format!("{sign}{}.{frac}", a / SCALE as u64) }
}

/// Key rectangles: four columns; "=" and "0" are the only irregular cells.
fn key_rect(i: usize, w: i32, h: i32) -> (i32, i32, i32, i32) {
    let (bw, bh) = ((w - 24) / 4, (h - 96) / 4);
    (12 + (i as i32 % 4) * bw + 3, 84 + (i as i32 / 4) * bh + 3, bw - 6, bh - 6)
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
        for (i, k) in PAD.iter().enumerate() {
            let r = key_rect(i, w, h);
            if x >= r.0 && x < r.0 + r.2 && y >= r.1 && y < r.1 + r.3 { self.press(*k); }
        }
    }
    pub fn draw(&self, s: &mut Canvas, f: &mut Fonts, t: &Theme) {
        let text = if self.shown.is_empty() { "0" } else { &self.shown };
        let tw = f.width(Face::Regular, 34, text);
        s.text(f, Face::Regular, 34, (s.w - 20 - tw).max(12), 30, text, t.text);
        for (i, k) in PAD.iter().enumerate() {
            let (x, y, w, h) = key_rect(i, s.w, s.h);
            let (bg, fg) = match *k { b'=' => (t.accent, t.on_accent), b'0'..=b'9' => (t.raised, t.text), _ => (t.side, t.accent) };
            s.round(x, y, w, h, 8, bg, 255);
            let label = match *k { b'*' => "\u{d7}", b'/' => "\u{f7}", b'-' => "\u{2212}", b'+' => "+", b'=' => "=", b'C' => "C",
                b'0' => "0", b'1' => "1", b'2' => "2", b'3' => "3", b'4' => "4", b'5' => "5", b'6' => "6", b'7' => "7", b'8' => "8", _ => "9" };
            let lw = f.width(Face::Regular, 20, label);
            s.text(f, Face::Regular, 20, x + (w - lw) / 2, y + (h - 28) / 2, label, fg);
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
                let food = ((r % COLS as u64) as i32, ((r >> 20) % ROWS as u64) as i32);
                if !self.body.contains(&food) { self.food = food; break; }
            }
        } else {
            self.body.pop();
        }
        true
    }
    pub fn draw(&self, s: &mut Canvas, f: &mut Fonts, t: &Theme) {
        let cell = ((s.w - 32) / COLS).min((s.h - 88) / ROWS).max(2);
        let (ox, oy) = ((s.w - cell * COLS) / 2, 76);
        s.text(f, Face::Semi, 20, ox, 42, &format!("{}", self.body.len() - 3), t.text);
        let hint = format!("Best {}   \u{b7}   arrows or WASD", self.best);
        let hw = f.width(Face::Regular, 13, &hint);
        s.text(f, Face::Regular, 13, ox + cell * COLS - hw, 48, &hint, t.muted);
        s.round(ox, oy, cell * COLS, cell * ROWS, 10, 0x121514, 255);
        s.round(ox + self.food.0 * cell + 2, oy + self.food.1 * cell + 2, cell - 4, cell - 4, cell / 2, 0xf08a7c, 255);
        for (i, p) in self.body.iter().enumerate() {
            s.round(ox + p.0 * cell + 1, oy + p.1 * cell + 1, cell - 2, cell - 2, 6, if i == 0 { 0x8ee6d8 } else { 0x3fae9d }, 255);
        }
        let msg = if self.dead { "Space to play again" } else if !self.started { "Press an arrow key to start" } else { return };
        let mw = f.width(Face::Semi, 15, msg);
        s.text(f, Face::Semi, 15, ox + (cell * COLS - mw) / 2, oy + cell * ROWS / 4, msg, 0xecebe6);
    }
}

#[derive(Clone, Copy)]
pub struct Settings { pub wall: usize, pub dark: bool, pub motion: bool }

impl Settings {
    pub fn load() -> Self {
        let read = |p: &str| fs::read(p).and_then(|v| v.first().copied());
        Settings { wall: read("system/theme").map_or(0, |b| b.wrapping_sub(b'0') as usize % 4),
            dark: read("system/dark") == Some(b'1'), motion: read("system/motion") != Some(b'0') }
    }
    /// True if the wallpaper or theme changed.
    pub fn click(&mut self, x: i32, y: i32, w: i32) -> bool {
        let flag = |p: &str, v: bool| { let _ = fs::write(p, if v { b"1" } else { b"0" }); };
        if (74..130).contains(&y) {
            let i = (x - 16).div_euclid(92);
            if (0..4).contains(&i) { self.wall = i as usize; let _ = fs::write("system/theme", &[b'0' + i as u8]); return true; }
        } else if (178..222).contains(&y) {
            self.dark = !self.dark;
            flag("system/dark", self.dark);
            return true;
        } else if (222..266).contains(&y) {
            self.motion = !self.motion;
            flag("system/motion", self.motion);
        } else if (266..310).contains(&y) && x > w - 150 {
            let tz: i32 = fs::read("system/tz").and_then(|v| core::str::from_utf8(&v).ok()?.trim().parse().ok()).unwrap_or(0);
            let tz = (tz + if x < w - 80 { -1 } else { 1 }).clamp(-12, 14);
            let _ = fs::write("system/tz", tz.to_string().as_bytes());
        }
        false
    }
    pub fn draw(&self, s: &mut Canvas, f: &mut Fonts, t: &Theme) {
        s.text(f, Face::Semi, 13, 16, 46, "Wallpaper", t.text);
        for (i, (name, colors)) in crate::theme::WALLS.iter().enumerate() {
            let x = 16 + i as i32 * 92;
            if i == self.wall { s.round(x - 3, 71, 86, 54, 11, t.accent, 255); s.round(x - 1, 73, 82, 50, 9, t.surface, 255); }
            s.round(x, 74, 80, 48, 8, colors[0], 255);
            s.round(x, 90, 80, 32, 8, colors[1], 255);
            s.text(f, Face::Regular, 11, x + 2, 128, name, t.muted);
        }
        s.text(f, Face::Semi, 13, 16, 156, "General", t.text);
        s.round(16, 178, s.w - 32, 132, 10, t.raised, 255);
        for (row, label) in ["Dark appearance", "Animations", "Clock"].iter().enumerate() {
            let y = 178 + row as i32 * 44;
            if row > 0 { s.rect(28, y, s.w - 56, 1, t.line); }
            s.text(f, Face::Regular, 13, 28, y + 13, label, t.text);
        }
        for (row, on) in [self.dark, self.motion].iter().enumerate() {
            let y = 178 + row as i32 * 44 + 11;
            s.round(s.w - 70, y, 40, 22, 11, if *on { t.accent } else { t.line }, 255);
            s.round(s.w - if *on { 50 } else { 68 }, y + 2, 18, 18, 9, 0xffffff, 255);
        }
        let (h, m) = clock::now();
        s.round(s.w - 150, 274, 30, 28, 6, t.side, 255);
        s.text(f, Face::Regular, 15, s.w - 140, 277, "\u{2212}", t.text);
        s.text(f, Face::Regular, 13, s.w - 104, 279, &format!("{h:02}:{m:02}"), t.text);
        s.round(s.w - 58, 274, 30, 28, 6, t.side, 255);
        s.text(f, Face::Regular, 15, s.w - 48, 277, "+", t.text);
        s.text(f, Face::Regular, 11, 16, s.h - 24, &format!("NovaOS 0.11  \u{b7}  running {} s  \u{b7}  Inter, JetBrains Mono, Lucide", sched::uptime()), t.muted);
    }
}
