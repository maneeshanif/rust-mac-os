//! Desktop: menu bar, dock, animated windows and the built-in apps.
use crate::{agent::{self, Agent}, apps::{Calc, Settings, Snake, THEMES}, clock, fs, gfx::Screen, interrupts::AI_RX, io::*, mem, net::Net, sched};
use alloc::{format, string::{String, ToString}, vec::Vec};

const TITLES: [&str; APPS] = ["Terminal", "Files", "Activity", "AI", "Editor", "Calculator", "Snake", "Settings"];
const APPS: usize = 8;
const COLORS: [u32; APPS] = [0x202228, 0x3696f0, 0x23a082, 0x8452eb, 0xf08a28, 0x3a3d46, 0x1f9d4c, 0x7d8290];
const GLYPHS: [&str; APPS] = [">_", "[]", "%", "*", "Aa", "+=", "S~", "()"];
const STEPS: i32 = 14;
const BOOT: u64 = 220;
const ICON: i32 = 56;

#[derive(Clone, Copy)]
struct Win { x: i32, y: i32, w: i32, h: i32, open: bool, shown: i32, zoomed: bool, minimized: bool, vis: (i32, i32, i32, i32) }

/// Ease-out cubic: 0..=STEPS in, 0..=256 out.
fn ease(t: i32) -> i32 {
    let r = (STEPS - t) * 256 / STEPS;
    256 - r * r / 256 * r / 256
}
fn lerp(a: i32, b: i32, t: i32) -> i32 { a + (b - a) * t / 256 }
fn approach(cur: i32, to: i32) -> i32 {
    let d = to - cur;
    if d.abs() < 3 { to } else { cur + d * 2 / 5 + d.signum() }
}

pub struct Desktop {
    wins: [Win; APPS],
    order: [usize; APPS], // back to front
    pub mx: i32,
    pub my: i32,
    down: bool,
    drag: Option<(usize, i32, i32)>,
    resize: Option<usize>,
    cwd: String,
    files_dir: String,
    edit_name: String,
    edit_text: String,
    edit_status: &'static str,
    proposal: Option<String>,
    agent: Agent,
    pub net: Option<Net>,
    term: Vec<String>,
    input: String,
    ai_log: Vec<String>,
    ai_input: String,
    ai_partial: Vec<u8>,
    waiting: bool,
    viewing: Option<String>,
    wall: Vec<u32>,
    pub dirty: bool,
    shift: bool,
    extended: bool,
    calc: Calc,
    snake: Snake,
    settings: Settings,
    mag: [i32; APPS],
    bounce: [u64; APPS],
    spotlight: Option<String>,
    spot_t: i32,
    toast: (String, u64, i32),
    born: u64,
}

fn wallpaper(w: i32, h: i32, theme: usize) -> Vec<u32> {
    const SKY: [[u32; 6]; 4] = [[22, 232, 24, 116, 64, 97], [8, 40, 30, 190, 80, 200], [10, 90, 40, 190, 50, 110], [30, 120, 32, 124, 40, 136]];
    const HILLS: [[u32; 3]; 4] = [[0x5c3a78, 0x3e2c64, 0x241e48], [0x1f5f99, 0x17477a, 0x0f2f57], [0x2f7a52, 0x205c40, 0x123c2c], [0x585c68, 0x42454f, 0x2c2e36]];
    let sky = SKY[theme];
    let mut v = Vec::with_capacity((w * h) as usize);
    // Two parabolas back to back make a smooth sine-like curve.
    let wave = |x: i32, off: i32| { let p = (x + off).rem_euclid(1024); let q = p % 512; let v = q * (512 - q) * 36 / 65536; if p < 512 { v } else { -v } };
    for y in 0..h {
        for x in 0..w {
            let t = y * 255 / h;
            let ch = |i: usize| sky[i] + (sky[i + 1] - sky[i]) * t as u32 / 255;
            let mut c = ch(0) << 16 | ch(2) << 8 | ch(4);
            for (i, col) in HILLS[theme].iter().enumerate() {
                let i = i as i32;
                if y > h * (62 + 10 * i) / 100 + wave(x, i * 170) { c = *col; }
            }
            v.push(c);
        }
    }
    v
}

fn ticks() -> u64 { sched::TICKS.load(core::sync::atomic::Ordering::Relaxed).max(1) }

fn matches(query: &str) -> Vec<usize> {
    let q = query.to_ascii_lowercase();
    (0..APPS).filter(|&i| TITLES[i].to_ascii_lowercase().contains(&q)).collect()
}

fn push_wrapped(log: &mut Vec<String>, text: &str, width: usize) {
    for line in text.split('\n') {
        let chars: Vec<char> = line.chars().collect();
        if chars.is_empty() { log.push(String::new()); }
        for c in chars.chunks(width) { log.push(c.iter().collect()); }
    }
    let extra = log.len().saturating_sub(200);
    log.drain(..extra);
}

impl Desktop {
    pub fn new(screen: &Screen) -> Self {
        let settings = Settings::load();
        let win = |i: i32| {
            let (x, y, w, h) = (60 + (i % 5) * 90, 60 + (i % 5) * 50, if i == 5 { 320 } else { 600 }, if i == 5 { 420 } else { 380 });
            Win { x, y, w, h, open: false, shown: 0, zoomed: false, minimized: false, vis: (x, y, w, h) }
        };
        let mut d = Desktop { wins: core::array::from_fn(|i| win(i as i32)), order: [7, 6, 5, 4, 3, 2, 1, 0], resize: None, cwd: String::new(),
            files_dir: String::new(), edit_name: String::new(), edit_text: String::new(), edit_status: "", proposal: None,
            agent: Agent::default(), net: Net::new(), mx: screen.w / 2, my: screen.h / 2,
            down: false, drag: None, term: Vec::new(), input: String::new(), ai_log: Vec::new(), ai_input: String::new(),
            ai_partial: Vec::new(), waiting: false, viewing: None, wall: wallpaper(screen.w, screen.h, settings.theme), dirty: true, calc: Calc::default(), snake: Snake::default(), settings,
            mag: [0; APPS], bounce: [0; APPS], spotlight: None, spot_t: 0, toast: (String::new(), 0, 0), born: ticks(),
            shift: false, extended: false };
        d.print("NovaOS 0.4 kernel shell. Type 'help'.");
        d
    }

    fn print(&mut self, s: &str) {
        log(s);
        push_wrapped(&mut self.term, s, 70);
    }

    fn notify(&mut self, text: &str) {
        self.toast = (text.to_string(), ticks() + 300, self.toast.2);
        self.dirty = true;
    }

    fn open(&mut self, i: usize) {
        if !self.wins[i].open {
            self.bounce[i] = ticks();
            // Start where the dock icon is, or slightly small after a close.
            self.wins[i].open = true;
        }
        self.wins[i].minimized = false;
        self.raise(i);
    }
    fn raise(&mut self, i: usize) {
        let p = self.order.iter().position(|&o| o == i).unwrap_or(0);
        self.order[p..].rotate_left(1);
    }
    fn focused(&self) -> Option<usize> { self.order.iter().rev().copied().find(|&i| self.wins[i].open) }

    fn ask(&mut self, prompt: &str) {
        if self.waiting { self.print("AI is still answering."); return; }
        push_wrapped(&mut self.ai_log, &format!("You: {prompt}"), 70);
        self.proposal = None;
        match self.agent.ask(self.net.as_mut(), prompt) {
            Ok(networked) => {
                if !networked { serial_write(COM2, &format!("ASK {prompt}\n")); }
                self.waiting = true;
            }
            Err(e) => push_wrapped(&mut self.ai_log, e, 70),
        }
        self.open(3);
    }

    fn answer(&mut self, text: &str) {
        self.waiting = false;
        self.notify("AI replied");
        log(&format!("AI reply: {text}"));
        push_wrapped(&mut self.ai_log, &format!("AI: {text}"), 70);
        let wanted = text.lines().rev().find_map(|l| l.trim().strip_prefix("RUN: "));
        if let Some(cmd) = wanted.filter(|c| agent::allowed(c)) {
            push_wrapped(&mut self.ai_log, &format!("Run '{cmd}'? Type y and Enter to allow."), 70);
            self.proposal = Some(cmd.to_string());
        }
        self.dirty = true;
    }

    /// Network progress and output from user processes.
    pub fn background(&mut self) {
        if let Some(done) = self.net.as_mut().and_then(Net::poll) {
            let text = self.agent.reply(done);
            self.answer(&text);
        }
        for line in sched::take_console() {
            self.print(line.trim_end());
            self.notify(line.trim_end());
            self.dirty = true;
        }
    }

    /// Turns a shell argument into a full path.
    fn path(&self, name: &str) -> String {
        let mut parts: Vec<&str> = if name.starts_with('/') { Vec::new() } else { self.cwd.split('/').filter(|p| !p.is_empty()).collect() };
        for p in name.split('/') {
            match p { "" | "." => {} ".." => { parts.pop(); } _ => parts.push(p) }
        }
        parts.join("/")
    }

    fn edit(&mut self, path: String) {
        self.edit_text = String::from_utf8_lossy(&fs::read(&path).unwrap_or_default()).to_string();
        self.edit_name = path;
        self.edit_status = "Esc saves";
        self.open(4);
    }

    fn run(&mut self, line: &str) {
        self.print(&format!("$ {line}"));
        let (cmd, rest) = line.split_once(' ').unwrap_or((line, ""));
        match cmd {
            "" => {}
            "open" => match TITLES.iter().position(|t| t.eq_ignore_ascii_case(rest)) {
                Some(i) => self.open(i),
                None => self.print("apps: terminal files activity ai editor calculator snake settings"),
            },
            "help" => self.print("desktop: F1 search  open <app>\nfiles: ls cd pwd mkdir cat write rm edit sync format\nsystem: mem ps uptime vmtest lspci net tz date reboot shutdown\nprocesses: run <hello|count|spin|crash>  kill <pid>\nAI: ask <text>  ai url <http://..>  ai model <name>  ai off"),
            "ls" => for (n, len) in fs::list(&self.path(rest)) { self.print(&format!("{len:>7}  {n}")) },
            "pwd" => self.print(&format!("/{}", self.cwd)),
            "cd" => {
                let to = self.path(rest);
                if fs::is_dir(&to) { self.cwd = to } else { self.print("no such folder") }
            }
            "mkdir" => {
                let r = fs::mkdir(&self.path(rest));
                self.print(r.map(|_| "folder created").unwrap_or_else(|e| e));
            }
            "cat" => match fs::read(&self.path(rest)) {
                Some(d) => self.print(&String::from_utf8_lossy(&d)),
                None => self.print("no such file"),
            },
            "write" => {
                let (name, text) = rest.split_once(' ').unwrap_or((rest, ""));
                let r = fs::write(&self.path(name), text.as_bytes());
                self.print(r.map(|_| "written").unwrap_or_else(|e| e));
            }
            "edit" if !rest.is_empty() => { let p = self.path(rest); self.edit(p) }
            "rm" => { let p = self.path(rest); self.print(if fs::remove(&p) { "removed" } else { "no such file" }) }
            "run" => {
                let r = crate::programs().into_iter().find(|p| p.0 == rest).ok_or("no such program")
                    .and_then(|(name, code)| sched::spawn_user(name, code));
                match r { Ok(id) => self.print(&format!("started pid {id}")), Err(e) => self.print(e) }
            }
            "kill" => self.print(if rest.parse().is_ok_and(sched::kill) { "killed" } else { "no such user process" }),
            "net" => match &self.net {
                Some(n) => { let t = n.ip.map_or("waiting for an address".into(), |ip| format!("e1000 up, address {ip}")); self.print(&t) }
                None => self.print("no supported network card (needs Intel e1000)"),
            },
            "ai" => {
                let (key, value) = rest.split_once(' ').unwrap_or((rest, ""));
                let r = match key {
                    "url" if value.starts_with("http://") => fs::write("system/ai_url", value.as_bytes()),
                    "model" if !value.is_empty() => fs::write("system/ai_model", value.as_bytes()),
                    "off" => { fs::remove("system/ai_url"); Ok(()) }
                    _ => Err("usage: ai url http://10.0.2.2:11434/v1 | ai model <name> | ai off"),
                };
                self.print(r.map(|_| "saved").unwrap_or_else(|e| e));
            }
            "tz" => { let r = fs::write("system/tz", rest.as_bytes()); self.print(r.map(|_| "saved").unwrap_or_else(|e| e)) }
            "date" => { let (h, m) = clock::now(); self.print(&format!("{h:02}:{m:02}")) }
            "sync" => self.print(fs::sync().map(|_| "saved to disk").unwrap_or_else(|e| e)),
            "format" if rest == "yes" => self.print(fs::format().map(|_| "disk formatted and saved").unwrap_or_else(|e| e)),
            "format" => self.print("This ERASES the start of the first disk. Type: format yes"),
            "ask" if !rest.is_empty() => self.ask(rest),
            "mem" => {
                let (hu, ht, fu, ft) = mem::stats();
                self.print(&format!("heap {} / {} KiB, frames {fu} / {ft}", hu / 1024, ht / 1024));
            }
            "ps" => for (id, n, user, t) in sched::list() {
                self.print(&format!("{id:>3} {n:<10} {} {t} ticks", if user { "user  " } else { "kernel" }))
            },
            "uptime" => self.print(&format!("{} s", sched::uptime())),
            "vmtest" => self.print(mem::vm_test().map(|_| "virtual memory map/unmap OK").unwrap_or_else(|e| e)),
            "lspci" => crate::pci_list().iter().for_each(|l| self.print(l)),
            "clear" => self.term.clear(),
            "reboot" => { let _ = fs::sync(); unsafe { outb(0x64, 0xFE) } }
            "shutdown" => {
                let _ = fs::sync();
                unsafe { outw(0x604, 0x2000); outw(0x4004, 0x3400) }
                self.print("It is now safe to power off.");
            }
            _ => self.print("unknown command (try help)"),
        }
    }

    pub fn key(&mut self, code: u8) {
        if code == 0xE0 { self.extended = true; return; }
        // Arrow keys arrive as extended codes; they steer Snake.
        if core::mem::take(&mut self.extended) {
            let dir = match code { 0x48 => b'w', 0x50 => b's', 0x4B => b'a', 0x4D => b'd', _ => return };
            if self.focused() == Some(6) { self.snake.key(dir); }
            return;
        }
        if code == 0x3B { // F1
            self.spotlight = if self.spotlight.is_some() { None } else { Some(String::new()) };
            self.dirty = true;
            return;
        }
        if code == 0x2A || code == 0x36 { self.shift = true; return; }
        if code == 0xAA || code == 0xB6 { self.shift = false; return; }
        if code & 0x80 != 0 { return; }
        const LOW: &[u8] = b"\0\x1b1234567890-=\x08\tqwertyuiop[]\n\0asdfghjkl;'`\0\\zxcvbnm,./\0*\0 ";
        const UP: &[u8] = b"\0\x1b!@#$%^&*()_+\x08\tQWERTYUIOP{}\n\0ASDFGHJKL:\"~\0|ZXCVBNM<>?\0*\0 ";
        let table = if self.shift { UP } else { LOW };
        let Some(&c) = table.get(code as usize) else { return };
        self.dirty = true;
        if let Some(query) = self.spotlight.as_mut() {
            match c {
                0x1b => self.spotlight = None,
                8 => { query.pop(); }
                32..=126 if query.len() < 20 => query.push(c as char),
                b'\n' => {
                    let hit = matches(query).first().copied();
                    self.spotlight = None;
                    if let Some(i) = hit { self.open(i); }
                }
                _ => {}
            }
            return;
        }
        let Some(f) = self.focused() else { return };
        if f == 5 { return self.calc.press(c); }
        if f == 6 { return self.snake.key(c); }
        if f == 4 {
            match c {
                8 => { self.edit_text.pop(); self.edit_status = "Esc saves"; }
                0x1b => {
                    self.edit_status = match fs::write(&self.edit_name, self.edit_text.as_bytes()) { Ok(()) => "saved", Err(e) => e };
                    self.notify(&format!("{}: {}", self.edit_name, self.edit_status));
                }
                b'\n' | 32..=126 if self.edit_text.len() < 16_000 => { self.edit_text.push(c as char); self.edit_status = "Esc saves"; }
                _ => {}
            }
            return;
        }
        let field = match f { 0 => &mut self.input, 3 => &mut self.ai_input, _ => return };
        match c {
            8 => { field.pop(); }
            b'\n' => {
                let line = core::mem::take(field);
                let text = line.trim();
                if f == 0 { self.run(text) }
                else if let (Some(cmd), "y") = (self.proposal.clone(), text) {
                    self.proposal = None;
                    self.open(0);
                    self.run(&cmd);
                } else if !text.is_empty() { self.ask(text) }
            }
            32..=126 if field.len() < 200 => field.push(c as char),
            _ => {}
        }
    }

    pub fn ai_bytes(&mut self) {
        while let Some(b) = AI_RX.pop() {
            if b == 4 {
                let text = String::from_utf8_lossy(&self.ai_partial).to_string();
                self.ai_partial.clear();
                self.answer(&text);
            } else if self.ai_partial.len() < 4000 {
                self.ai_partial.push(b);
            }
        }
    }

    fn dock_x(&self, s: &Screen, i: usize) -> i32 { s.w / 2 - APPS as i32 * (ICON + 16) / 2 + i as i32 * (ICON + 16) + 8 }

    fn icon_rect(&self, s: &Screen, i: usize) -> (i32, i32, i32, i32) { (self.dock_x(s, i), s.h - 72, ICON, ICON) }

    fn bounds(&self, s: &Screen, i: usize) -> (i32, i32, i32, i32) {
        let w = self.wins[i];
        if w.zoomed { (0, 28, s.w, s.h - 28 - 90) } else { (w.x, w.y, w.w, w.h) }
    }

    pub fn mouse(&mut self, s: &Screen, dx: i32, dy: i32, down: bool) {
        self.mx = (self.mx + dx).clamp(0, s.w - 1);
        self.my = (self.my + dy).clamp(0, s.h - 1);
        self.dirty = true;
        let pressed = down && !self.down;
        self.down = down;
        if !down { self.drag = None; self.resize = None; }
        if self.born != 0 { return; }
        if pressed && self.spotlight.is_some() { self.spotlight = None; return; }
        if let Some(i) = self.resize {
            self.wins[i].w = (self.mx - self.wins[i].x).clamp(320, s.w);
            self.wins[i].h = (self.my - self.wins[i].y).clamp(200, s.h - 120);
        }
        if let Some((i, ox, oy)) = self.drag {
            self.wins[i].x = (self.mx - ox).clamp(40 - self.wins[i].w, s.w - 40);
            self.wins[i].y = (self.my - oy).clamp(28, s.h - 120);
        }
        if !pressed { return; }
        for i in 0..APPS {
            let x = self.dock_x(s, i);
            if self.mx >= x && self.mx < x + ICON && self.my >= s.h - 72 {
                self.wins[i].minimized = false;
                self.open(i);
                return;
            }
        }
        if self.my < 28 && self.mx >= s.w - 130 && self.mx < s.w - 60 { self.spotlight = Some(String::new()); return; }
        for k in (0..APPS).rev() {
            let i = self.order[k];
            let (x, y, w, h) = self.bounds(s, i);
            if !self.wins[i].open || self.mx < x || self.mx >= x + w || self.my < y || self.my >= y + h { continue; }
            self.raise(i);
            if self.my < y + 30 {
                match (self.mx - x - 8) / 20 {
                    0 if self.mx >= x + 8 => { self.wins[i].open = false; self.wins[i].minimized = false; }
                    1 => { self.wins[i].open = false; self.wins[i].minimized = true; }
                    2 => self.wins[i].zoomed = !self.wins[i].zoomed,
                    _ if !self.wins[i].zoomed => self.drag = Some((i, self.mx - x, self.my - y)),
                    _ => {}
                }
            } else if self.mx >= x + w - 16 && self.my >= y + h - 16 && !self.wins[i].zoomed {
                self.resize = Some(i);
            } else if i == 5 {
                self.calc.click(self.mx - x, self.my - y, w, h);
            } else if i == 7 {
                if self.settings.click(self.mx - x, self.my - y) { self.wall = wallpaper(s.w, s.h, self.settings.theme); }
            } else if i == 1 {
                let row = (self.my - y - 40) / 22;
                if self.viewing.is_some() { self.viewing = None; }
                else if row == 0 {
                    let up = self.files_dir.rfind('/').unwrap_or(0);
                    self.files_dir.truncate(up);
                } else if row > 0 {
                    if let Some((name, _)) = fs::list(&self.files_dir).get(row as usize - 1) {
                        let full = if self.files_dir.is_empty() { name.clone() } else { format!("{}/{name}", self.files_dir) };
                        match full.strip_suffix('/') {
                            Some(dir) => self.files_dir = dir.to_string(),
                            None => self.viewing = Some(full),
                        }
                    }
                }
            }
            return;
        }
    }

    /// Advances animations; true while something is still moving.
    pub fn step(&mut self, s: &Screen) -> bool {
        let (mut moving, now, motion) = (false, ticks(), self.settings.motion);
        if self.born != 0 {
            if now >= self.born + BOOT { self.born = 0; self.open(0); }
            return true;
        }
        for i in 0..APPS {
            let to = self.bounds(s, i);
            let direct = !motion || self.drag.is_some_and(|d| d.0 == i) || self.resize == Some(i);
            let icon = self.dock_x(s, i) + ICON / 2;
            let dist = (self.mx - icon).abs();
            let grow = if self.my > s.h - 90 { (30 - dist * 30 / 110).max(0) } else { 0 };
            let m = if motion { approach(self.mag[i], grow) } else { grow };
            moving |= m != self.mag[i];
            self.mag[i] = m;
            moving |= now < self.bounce[i] + 45;
            let w = &mut self.wins[i];
            let v = w.vis;
            let next = if direct { to } else { (approach(v.0, to.0), approach(v.1, to.1), approach(v.2, to.2), approach(v.3, to.3)) };
            moving |= next != v;
            w.vis = next;
            let target = if w.open { STEPS } else { 0 };
            if w.shown != target {
                w.shown = if motion { w.shown + (target - w.shown).signum() } else { target };
                moving = true;
            }
        }
        if self.focused() == Some(6) && self.spotlight.is_none() && self.wins[6].shown == STEPS { moving |= self.snake.step(now); }
        let spot = if self.spotlight.is_some() { STEPS } else { 0 };
        if self.spot_t != spot { self.spot_t = if motion { self.spot_t + (spot - self.spot_t).signum() * 2 } else { spot }; moving = true; }
        let slide = if now < self.toast.1 { 300 } else { 0 };
        if self.toast.2 != slide { self.toast.2 = if motion { approach(self.toast.2, slide) } else { slide }; moving = true; }
        moving
    }

    fn splash(&self, s: &mut Screen) {
        let t = (ticks() - self.born) as i32;
        s.rect(0, 0, s.w, s.h, 0x000000);
        let (cx, cy) = (s.w / 2, s.h / 2 - 40);
        let size = lerp(40, 96, ease((t / 4).min(STEPS)));
        s.round(cx - size / 2, cy - size / 2, size, size, size / 4, THEMES[self.settings.theme].1, 255);
        s.text(cx - 16, cy - 16, "N", 0xffffff, 4);
        s.round(cx - 100, cy + 100, 200, 8, 4, 0x333333, 255);
        s.round(cx - 100, cy + 100, (t * 200 / BOOT as i32).clamp(8, 200), 8, 4, 0xffffff, 255);
    }

    fn content(&self, s: &mut Screen, i: usize, x: i32, y: i32, w: i32, h: i32) {
        let cols = ((w - 24) / 8).max(1) as usize;
        let rows = ((h - 70) / 18).max(1) as usize;
        let clip = |t: &str| t.chars().take(cols).collect::<String>();
        let log_view = |s: &mut Screen, log: &[String], prompt: String, fg: u32| {
            for (n, line) in log[log.len().saturating_sub(rows)..].iter().enumerate() {
                s.text(x + 12, y + 38 + n as i32 * 18, &clip(line), fg, 1);
            }
            let skip = prompt.chars().count().saturating_sub(cols);
            s.text(x + 12, y + h - 24, &prompt.chars().skip(skip).collect::<String>(), fg, 1);
        };
        match i {
            0 => log_view(s, &self.term, format!("$ {}_", self.input), 0x1e6e3c),
            1 => {
                if let Some(name) = &self.viewing {
                    let mut lines = Vec::new();
                    push_wrapped(&mut lines, &String::from_utf8_lossy(&fs::read(name).unwrap_or_default()), cols);
                    s.text(x + 12, y + 38, &format!("< {name} (click to go back)"), 0x0a6ef0, 1);
                    for (n, l) in lines.iter().take(rows).enumerate() { s.text(x + 12, y + 62 + n as i32 * 18, l, 0x222222, 1); }
                } else {
                    s.text(x + 12, y + 42, &clip(&format!("/{}   (click here to go up)", self.files_dir)), 0x0a6ef0, 1);
                    for (n, (name, len)) in fs::list(&self.files_dir).iter().take(rows.saturating_sub(1)).enumerate() {
                        s.text(x + 12, y + 64 + n as i32 * 22, &clip(&format!("{name}  ({len} bytes)")), 0x222222, 1);
                    }
                }
            }
            2 => {
                let (hu, ht, fu, ft) = mem::stats();
                let mut row = y + 40;
                for (label, used, total) in [("Heap", hu, ht), ("Frames", fu, ft)] {
                    s.text(x + 12, row, &format!("{label}: {used} / {total}"), 0x222222, 1);
                    s.round(x + 12, row + 20, w - 24, 10, 5, 0xdddde2, 255);
                    s.round(x + 12, row + 20, ((w - 24) as usize * used / total.max(1)).max(6) as i32, 10, 5, 0x23a082, 255);
                    row += 44;
                }
                s.text(x + 12, row, &format!("Uptime: {} s", sched::uptime()), 0x222222, 1);
                for (n, (id, name, _, t)) in sched::list().iter().take(rows.saturating_sub(6)).enumerate() {
                    s.text(x + 12, row + 26 + n as i32 * 20, &format!("{id:>3} {name:<10} {t} CPU ticks"), 0x222222, 1);
                }
            }
            5 => self.calc.draw(s, x, y, w, h, THEMES[self.settings.theme].1),
            6 => self.snake.draw(s, x, y, w, h),
            7 => self.settings.draw(s, x, y),
            4 => {
                let mut lines = Vec::new();
                push_wrapped(&mut lines, &format!("{}_", self.edit_text), cols);
                s.text(x + 12, y + 38, &clip(&format!("/{}  [{}]", self.edit_name, self.edit_status)), 0x0a6ef0, 1);
                for (n, l) in lines[lines.len().saturating_sub(rows)..].iter().enumerate() { s.text(x + 12, y + 62 + n as i32 * 18, l, 0x222222, 1); }
            }
            _ => {
                let state = if self.waiting { "waiting for bridge..." } else { "> " };
                let prompt = if self.waiting { state.into() } else { format!("{state}{}_", self.ai_input) };
                log_view(s, &self.ai_log, prompt, 0x222222)
            }
        }
    }

    fn window(&self, s: &mut Screen, i: usize, focused: bool) {
        let (x, y, w, h) = self.wins[i].vis;
        s.round(x - 2, y + 4, w + 4, h + 4, 14, 0, if focused { 80 } else { 40 });
        s.round(x, y, w, h, 12, 0xf6f6f8, 255);
        for (n, c) in [0xff5f57u32, 0xfebc2e, 0x28c840].iter().enumerate() {
            s.round(x + 10 + n as i32 * 20, y + 9, 13, 13, 6, if focused { *c } else { 0xc8c8ce }, 255);
        }
        s.text(x + w / 2 - TITLES[i].len() as i32 * 4, y + 8, TITLES[i], 0x333333, 1);
        s.rect(x, y + 30, w, 1, 0xd0d0d6);
        self.content(s, i, x, y, w, h);
        for d in [4, 8, 12] { s.rect(x + w - d, y + h - 4, 2, 2, 0x999999); s.rect(x + w - 4, y + h - d, 2, 2, 0x999999); }
    }

    pub fn draw(&mut self, s: &mut Screen) {
        if self.born != 0 { return self.splash(s); }
        s.back.copy_from_slice(&self.wall);
        let focused = self.focused();
        for k in 0..APPS {
            let i = self.order[k];
            let shown = self.wins[i].shown;
            if shown == 0 { continue; }
            if shown == STEPS { self.window(s, i, focused == Some(i)); continue; }
            let t = ease(shown);
            let (x, y, w, h) = self.wins[i].vis;
            let from = (x - 2, y, w + 4, h + 8);
            // Minimized windows and first opens fly to or from the dock; closed ones shrink in place.
            let to = if self.wins[i].minimized || self.wins[i].open {
                let d = self.icon_rect(s, i);
                (lerp(d.0, from.0, t), lerp(d.1, from.1, t), lerp(d.2, from.2, t), lerp(d.3, from.3, t))
            } else {
                let (nw, nh) = (lerp(from.2 * 7 / 10, from.2, t), lerp(from.3 * 7 / 10, from.3, t));
                (from.0 + (from.2 - nw) / 2, from.1 + (from.3 - nh) / 2, nw, nh)
            };
            s.begin_layer();
            self.window(s, i, true);
            s.end_layer(from, to, (t.clamp(0, 256) * 255 / 256) as u32);
        }
        // Menu bar
        s.round(0, 0, s.w, 28, 0, 0xf4f4fa, 220);
        s.text(12, 6, "Nova", 0x000000, 1);
        s.text(68, 6, self.focused().map_or("Desktop", |i| TITLES[i]), 0x333333, 1);
        s.text(s.w - 124, 6, "Search", 0x333333, 1);
        let (hour, minute) = clock::now();
        s.text(s.w - 52, 6, &format!("{hour:02}:{minute:02}"), 0x333333, 1);
        // Dock with magnification
        let tray = APPS as i32 * (ICON + 16) + 16;
        s.round(s.w / 2 - tray / 2, s.h - 80, tray, 72, 20, 0xffffff, 90);
        for i in 0..APPS {
            let x = self.dock_x(s, i);
            let grow = self.mag[i];
            // A newly opened app hops twice in the dock.
            let age = ticks().saturating_sub(self.bounce[i]) as i32;
            let hop = if self.bounce[i] != 0 && age < 44 && self.settings.motion { let p = age % 22; p * (22 - p) / 6 } else { 0 };
            let size = ICON + grow;
            let (ix, iy) = (x - grow / 2, s.h - 16 - size - hop);
            s.round(ix, iy, size, size, size / 4, COLORS[i], 255);
            let scale = 2;
            s.text(ix + size / 2 - GLYPHS[i].len() as i32 * 4 * scale, iy + size / 2 - 8 * scale, GLYPHS[i], 0xffffff, scale);
            if self.wins[i].open || self.wins[i].minimized { s.round(x + ICON / 2 - 2, s.h - 14, 5, 5, 2, 0xffffff, 255); }
        }
        if self.toast.2 > 0 {
            let x = s.w - self.toast.2;
            s.round(x, 40, 288, 52, 12, 0xffffff, 230);
            s.text(x + 12, 48, "Nova", 0x0a6ef0, 1);
            s.text(x + 12, 68, &self.toast.0.chars().take(33).collect::<String>(), 0x222222, 1);
        }
        if self.spot_t > 0 {
            let t = ease(self.spot_t.min(STEPS));
            let query = self.spotlight.as_deref().unwrap_or("");
            let hits = matches(query);
            let (x, y) = (s.w / 2 - 210, lerp(100, 140, t));
            let a = (t * 240 / 256) as u32;
            s.round(x, y, 420, 52 + hits.len() as i32 * 28, 14, 0xf4f4fa, a);
            s.text(x + 16, y + 10, &format!("{query}_"), 0x202228, 2);
            for (n, i) in hits.iter().enumerate() {
                let row = y + 48 + n as i32 * 28;
                if n == 0 { s.round(x + 8, row, 404, 26, 8, 0x0a6ef0, a); }
                s.text(x + 18, row + 5, TITLES[*i], if n == 0 { 0xffffff } else { 0x222222 }, 1);
            }
        }
        // Pointer
        for row in 0..16 {
            let width = if row < 11 { row + 1 } else { 16 - row };
            s.rect(self.mx, self.my + row, width + 1, 1, 0x000000);
            if width > 1 { s.rect(self.mx + 1, self.my + row, width - 1, 1, 0xffffff); }
        }
    }
}
