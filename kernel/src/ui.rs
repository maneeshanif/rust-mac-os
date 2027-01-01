//! Desktop: menu bar, dock, animated windows and the built-in apps.
use crate::{files::{self, Act, Files}, agent::{self, Agent}, apps::{Calc, Settings, Snake}, clock, fs, gfx::{mix, Canvas, Face, Fonts, Screen, FILE, SEARCH}, theme::{Theme, CONTRAST, DARK, LIGHT, WALLS}, gate::{Event, Gate, Mode}, perm, security, unix, pkg, firewall, interrupts::AI_RX, io::*, mem, net::Net, sched};
use alloc::{format, string::{String, ToString}, vec::Vec};

const TITLES: [&str; APPS] = ["Terminal", "Files", "Activity", "AI", "Editor", "Calculator", "Snake", "Settings"];
const APPS: usize = 8;
const ART: [&[u8]; APPS] = [
    include_bytes!("../assets/apps/terminal.rgba"), include_bytes!("../assets/apps/files.rgba"), include_bytes!("../assets/apps/activity.rgba"),
    include_bytes!("../assets/apps/ai.rgba"), include_bytes!("../assets/apps/editor.rgba"), include_bytes!("../assets/apps/calculator.rgba"),
    include_bytes!("../assets/apps/snake.rgba"), include_bytes!("../assets/apps/settings.rgba"),
];
const TITLE: i32 = 36;
/// Length of a window animation. Opening covers two steps per timer tick (10 ms),
/// the genie one and closing three.
const STEPS: i32 = 40;
const BOOT: u64 = 220;
const ICON: i32 = 52;
const TRASH: &[u8] = include_bytes!("../assets/apps/trash.rgba");
const DISK: &[u8] = include_bytes!("../assets/apps/disk.rgba");

#[derive(Clone, Copy)]
struct Win { x: i32, y: i32, w: i32, h: i32, open: bool, shown: i32, zoomed: bool, snap: u8, minimized: bool, genie: bool, vis: (i32, i32, i32, i32) }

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
    files: Files,
    clip: String,
    ctrl: bool,
    shoot: bool,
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
    /// A package download is in progress.
    fetching: bool,
    magnify: bool,
    contrast: bool,
    last_step: u64,
    locked_view: Option<Canvas>,
    fade: Option<Canvas>,
    faded_at: u64,
    unfaded: bool,
    /// Editor caret and selection anchor, as character positions.
    caret: usize,
    anchor: Option<usize>,
    edit_top: usize,
    /// Width of one editor column in pixels, and columns per line, from the last draw.
    column: (i32, usize),
    /// Selected terminal lines (first clicked, last dragged to).
    term_sel: Option<(usize, usize)>,
    /// The window whose text is being dragged over, and where the drag began.
    selecting: Option<(usize, usize, i32)>,
    /// The open menu, if any.
    menu: Option<usize>,
    about: bool,
    /// The pointer is over the focused window's close, minimise and zoom lights.
    lights: bool,
    wall: Canvas,
    frost: Canvas,
    fonts: Fonts,
    cache: [Option<Canvas>; APPS],
    stale: [bool; APPS],
    last_focus: Option<usize>,
    pub dirty: bool,
    shift: bool,
    extended: bool,
    calc: Calc,
    history: Vec<String>,
    gate: Gate,
    user: String,
    admin: bool,
    idle_since: u64,
    snake: Snake,
    settings: Settings,
    mag: [i32; APPS],
    trash_mag: i32,
    bounce: [u64; APPS],
    spotlight: Option<String>,
    spot_t: i32,
    toast: (String, u64, i32),
    born: u64,
}

/// Flowing ribbons of colour over a gradient, drawn once.
fn wallpaper(w: i32, h: i32, style: usize) -> Canvas {
    let colors = WALLS[style].1;
    let mut c = Canvas::new(w, h);
    // Two parabolas back to back make a smooth sine-like curve, -256..=256.
    let wave = |x: i32, period: i32| { let p = x.rem_euclid(period); let half = period / 2; let q = p % half; let v = q * (half - q) * 1024 / (half * half); if p < half { v } else { -v } };
    // Top edge of each ribbon for every column.
    let edges: Vec<[i32; 4]> = (0..w).map(|x| core::array::from_fn(|i| {
        let i = i as i32;
        h * (38 + 15 * i) / 100 - x * h / (w * 5) + wave(x + 420 + i * 260, w * (13 - i) / 9) * h / (2600 + i * 300)
            + wave(x + i * 530, w * 7 / 11) * h / 9000
    })).collect();
    for y in 0..h {
        let sky = mix(colors[0], colors[1], (y * 255 / h) as u32);
        for x in 0..w {
            let mut px = sky;
            for (i, &edge) in edges[x as usize].iter().enumerate() {
                let depth = y - edge;
                if depth < -1 { continue; }
                // Bright at the crest, fading into the ribbon below it.
                let shade = mix(colors[2 + i], colors[1 + i], (depth * 255 / (h * 2 / 5)).clamp(0, 190) as u32);
                px = mix(px, shade, if depth >= 1 { 255 } else { (depth + 2) as u32 * 85 });
            }
            // A little noise hides banding.
            let n = ((x.wrapping_mul(73856093) ^ y.wrapping_mul(19349663)) >> 7) & 3;
            c.px[(y * w + x) as usize] = px.saturating_add((n as u32 / 2) * 0x010101);
        }
    }
    c
}

const BAR_H: i32 = 28;
const FADE: u64 = 35;
const MENUS: [&str; 5] = ["File", "Edit", "View", "Window", "Help"];
/// (label, command) for each menu; 0 is the system menu under the logo.
const ITEMS: [&[(&str, &str)]; 6] = [
    &[("About This Nova", "about"), ("System Settings", "settings"), ("Lock Screen", "lock"), ("Log Out", "logout"), ("Restart", "reboot"), ("Shut Down", "shutdown")],
    &[("New File", "newfile"), ("New Folder", "newfolder"), ("Open Files", "files"), ("Take Screenshot", "shot"), ("Close Window", "close")],
    &[("Copy", "copy"), ("Cut", "cut"), ("Paste", "paste"), ("Select All", "all")],
    &[("Magnifier", "magnify"), ("High Contrast", "contrast"), ("Dark Appearance", "dark")],
    &[("Minimize", "min"), ("Zoom", "zoom"), ("Move to Left Half", "left"), ("Move to Right Half", "right")],
    &[("Search", "search"), ("Terminal Commands", "help")],
];
const MENU_W: i32 = 210;
const ROW_H: i32 = 26;

fn ticks() -> u64 { sched::TICKS.load(core::sync::atomic::Ordering::Relaxed).max(1) }

fn matches(query: &str) -> Vec<usize> {
    let q = query.to_ascii_lowercase();
    (0..APPS).filter(|&i| TITLES[i].to_ascii_lowercase().contains(&q)).collect()
}

/// Splits text into editor lines of at most `width` characters: (start, length).
fn layout(text: &str, width: usize) -> Vec<(usize, usize)> {
    let (mut lines, mut start, mut len, mut at) = (Vec::new(), 0, 0, 0);
    for ch in text.chars() {
        if ch == '\n' {
            lines.push((start, len));
            (start, len) = (at + 1, 0);
        } else {
            if len == width { lines.push((start, len)); (start, len) = (at, 0); }
            len += 1;
        }
        at += 1;
    }
    lines.push((start, len));
    lines
}
fn byte_at(text: &str, index: usize) -> usize { text.char_indices().nth(index).map_or(text.len(), |(b, _)| b) }
fn line_of(lines: &[(usize, usize)], caret: usize) -> usize { lines.iter().rposition(|&(start, _)| start <= caret).unwrap_or(0) }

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
            Win { x, y, w, h, open: false, shown: 0, zoomed: false, snap: 0, minimized: false, genie: false, vis: (x, y, w, h) }
        };
        let wall = wallpaper(screen.w, screen.h, settings.wall);
        let frost = wall.blurred(14);
        let d = Desktop { wins: core::array::from_fn(|i| win(i as i32)), order: [7, 6, 5, 4, 3, 2, 1, 0], resize: None, cwd: String::new(),
            files: Files::default(), clip: String::new(), ctrl: false, shoot: false, edit_name: String::new(), edit_text: String::new(), edit_status: "", proposal: None,
            agent: Agent::default(), net: Net::new(), mx: screen.w / 2, my: screen.h / 2,
            down: false, drag: None, term: Vec::new(), input: String::new(), ai_log: Vec::new(), ai_input: String::new(),
            ai_partial: Vec::new(), waiting: false, fetching: false, magnify: false, contrast: false, menu: None, about: false, lights: false, last_step: 0, locked_view: None, fade: None, faded_at: 0, unfaded: false, caret: 0, anchor: None, edit_top: 0, column: (8, 60), term_sel: None, selecting: None, wall, frost, fonts: Fonts::new(), cache: Default::default(), stale: [true; APPS], last_focus: None, dirty: true, calc: Calc::default(), history: Vec::new(), gate: Gate::new(), user: String::new(), admin: false, idle_since: ticks(), snake: Snake::default(), settings,
            mag: [0; APPS], trash_mag: 0, bounce: [0; APPS], spotlight: None, spot_t: 0, toast: (String::new(), 0, 0), born: ticks(),
            shift: false, extended: false };
        d
    }

    fn print(&mut self, s: &str) {
        log(s);
        push_wrapped(&mut self.term, s, 70);
        self.term_sel = None;
        self.stale[0] = true;
    }

    fn notify(&mut self, text: &str) {
        self.toast = (text.to_string(), ticks() + 300, self.toast.2);
        self.dirty = true;
    }

    fn open(&mut self, i: usize) {
        if !self.wins[i].open {
            // A minimised app is already running, so its icon does not bounce.
            if !self.wins[i].minimized { self.bounce[i] = ticks(); self.wins[i].genie = false; }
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
        if self.fetching { self.print("A download is still running."); return; }
        push_wrapped(&mut self.ai_log, &format!("You: {prompt}"), 62);
        self.stale[3] = true;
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
        // A reply nobody is waiting for (for example, after sign-out) is dropped.
        if !self.waiting { return; }
        self.waiting = false;
        self.stale[3] = true;
        self.notify("The assistant replied");
        log(&format!("AI reply: {text}"));
        push_wrapped(&mut self.ai_log, &format!("AI: {text}"), 62);
        let wanted = text.lines().rev().find_map(|l| l.trim().strip_prefix("RUN: "));
        if let Some(cmd) = wanted.filter(|c| agent::allowed(c)) {
            self.proposal = Some(cmd.to_string());
        }
        self.dirty = true;
    }

    /// Network progress and output from user processes.
    pub fn background(&mut self) {
        if let Some(done) = self.net.as_mut().and_then(Net::poll) {
            if core::mem::take(&mut self.fetching) {
                let r = done.and_then(|data| pkg::install(&data).map_err(String::from));
                let line = r.unwrap_or_else(|e| format!("not installed: {e}"));
                security::audit(&self.user, &line);
                self.print(&line);
            } else {
                let text = self.agent.reply(done);
                self.answer(&text);
            }
        }
        for line in sched::take_console() {
            self.print(line.trim_end());
            self.notify(line.trim_end());
            self.dirty = true;
        }
    }

    fn may(&self, path: &str, write: bool) -> bool { perm::may(&self.user, self.admin, path, write) }
    fn read_file(&self, path: &str) -> Option<Vec<u8>> { if self.may(path, false) { fs::read(path) } else { None } }
    fn write_file(&self, path: &str, data: &[u8]) -> Result<(), &'static str> {
        if !self.may(path, true) { return Err("permission denied"); }
        fs::write(path, data)
    }
    fn list_dir(&self, dir: &str) -> Vec<(String, usize)> { if self.may(dir, false) { fs::list(dir) } else { Vec::new() } }
    fn trash_dir(&self) -> String { format!("home/{}/.trash", self.user) }

    /// Deleting moves a file into your own Trash; `-f` or a file already there is removed for good.
    fn delete(&mut self, rest: &str) -> String {
        let (force, name) = match rest.strip_prefix("-f ") { Some(n) => (true, n), None => (false, rest) };
        let path = self.path(name);
        if !self.may(&path, true) { return "permission denied".to_string(); }
        let Some(data) = fs::read(&path) else { return "no such file".to_string() };
        if force || path.starts_with(&self.trash_dir()) {
            fs::remove(&path);
            security::audit(&self.user, &format!("deleted {path}"));
            return "deleted".to_string();
        }
        match fs::write(&format!("{}/{}", self.trash_dir(), path.replace('/', "~")), &data) {
            Ok(()) => { fs::remove(&path); "moved to Trash (restore with: trash, restore <name>)".to_string() }
            Err(_) => "cannot move to Trash (path too long or disk full); use rm -f".to_string(),
        }
    }

    fn restore(&mut self, name: &str) -> &'static str {
        let from = format!("{}/{name}", self.trash_dir());
        let to = name.replace('~', "/");
        let Some(data) = fs::read(&from).filter(|_| !name.contains('/')) else { return "not in Trash" };
        if fs::read(&to).is_some() { return "a file with that name exists again; rename it first"; }
        match self.write_file(&to, &data) { Ok(()) => { fs::remove(&from); "restored" } Err(e) => e }
    }

    fn lock(&mut self) {
        if self.gate.mode != Mode::Open { return; }
        security::audit(&self.user, "locked the screen");
        self.spotlight = None;
        self.gate.show(Mode::Locked, &self.user.clone(), false);
        self.dirty = true;
    }

    /// Forgets everything belonging to the session, so the next user sees none of it.
    fn logout(&mut self) {
        security::audit(&self.user, "signed out");
        let _ = fs::sync();
        self.end_session();
        self.gate.show(Mode::Login, "", false);
    }

    pub fn recovery(&mut self) {
        self.gate.recovering = true;
        if self.gate.mode != Mode::Unlock { self.gate.show(Mode::Recovery, "", false); }
        self.dirty = true;
    }

    fn end_session(&mut self) {
        // The session's programs and any pending AI request end with it.
        for (id, _, user, _) in sched::list() { if user { sched::kill(id); } }
        sched::take_console();
        if let Some(net) = self.net.as_mut() { net.cancel(); }
        self.ai_partial.clear();
        for w in &mut self.wins { w.open = false; w.minimized = false; w.shown = 0; }
        self.cache = Default::default();
        self.term.clear(); self.history.clear(); self.input.clear(); self.ai_input.clear(); self.ai_log.clear(); self.ai_partial.clear();
        self.proposal = None; self.waiting = false; self.agent = Agent::default(); self.cwd.clear(); self.files = Files::default(); self.clip.clear();
        self.edit_name.clear(); self.edit_text.clear(); self.calc = Calc::default(); self.spotlight = None; self.toast = (String::new(), 0, 0);
        self.user.clear(); self.admin = false; self.fetching = false; self.menu = None; self.about = false; self.caret = 0; self.anchor = None; self.term_sel = None; self.selecting = None; self.magnify = false; self.contrast = false;
        self.dirty = true;
    }

    fn event(&mut self, e: Event) {
        match e {
            Event::SignedIn(u) => {
                self.user = u.name;
                self.admin = u.admin;
                fs::format_if_blank();
                let _ = fs::sync();
                self.contrast = fs::read(&format!("home/{}/.contrast", self.user)).as_deref() == Some(b"on");
                self.print(&format!("NovaOS 0.11. Signed in as {}. Type 'help' for commands.", self.user));
                if !crate::disk::writable() {
                    self.print("No blank or NovaOS disk found, so nothing will be saved.");
                    self.print("Disks holding Windows or other data are never written to.");
                }
                self.open(0);
            }
            Event::Done(msg) => { security::audit(&self.user, &msg); self.print(&msg); }
            Event::DiskOpened => {
                // Settings and wallpaper live on the disk that has just been opened.
                self.settings = Settings::load();
                self.wall = wallpaper(self.wall.w, self.wall.h, self.settings.wall);
                self.frost = self.wall.blurred(14);
                self.stale = [true; APPS];
            }
            Event::Restored(what) => {
                // The accounts and settings may all be different now, so start again from sign-in.
                log(&what);
                self.end_session();
                self.event(Event::DiskOpened);
                self.notify(&what);
            }
            Event::Unlocked | Event::None => {}
        }
        self.idle_since = ticks();
    }

    /// Turns a shell argument into a full path.
    fn path(&self, name: &str) -> String { agent::resolve(&self.cwd, name) }

    /// Runs a command the model proposed and the user approved, from the root folder.
    fn approve(&mut self) {
        let Some(cmd) = self.proposal.take() else { return };
        if !agent::allowed(&cmd) { return; }
        security::audit(&self.user, &format!("allowed the assistant to run '{cmd}'"));
        let keep = core::mem::take(&mut self.cwd);
        self.open(0);
        self.run(&cmd);
        self.cwd = keep;
    }

    fn selection(&self) -> Option<(usize, usize)> {
        self.anchor.filter(|&a| a != self.caret).map(|a| (a.min(self.caret), a.max(self.caret)))
    }

    /// Replaces the selection (or nothing) at the caret with `new`.
    fn type_over(&mut self, new: &str) {
        let (from, to) = self.selection().unwrap_or((self.caret, self.caret));
        let (a, b) = (byte_at(&self.edit_text, from), byte_at(&self.edit_text, to));
        let room = 16_000usize.saturating_sub(self.edit_text.len() - (b - a));
        let new = &new[..byte_at(new, new.chars().count().min(room))];
        if new.len() > room { return; }
        self.edit_text.replace_range(a..b, new);
        self.caret = from + new.chars().count();
        self.anchor = None;
        self.edit_status = "Esc saves";
    }

    fn move_caret(&mut self, to: usize, extend: bool) {
        if extend { self.anchor.get_or_insert(self.caret); } else { self.anchor = None; }
        self.caret = to.min(self.edit_text.chars().count());
    }

    /// Arrow, Home, End and Delete keys in the editor.
    fn editor_key(&mut self, code: u8) {
        let lines = layout(&self.edit_text, self.column.1);
        let row = line_of(&lines, self.caret);
        let (start, len) = lines[row];
        let col = self.caret - start;
        let on = |r: usize| lines[r].0 + col.min(lines[r].1);
        let to = match code {
            0x4B => self.caret.saturating_sub(1),
            0x4D => self.caret + 1,
            0x48 => if row > 0 { on(row - 1) } else { 0 },
            0x50 => if row + 1 < lines.len() { on(row + 1) } else { start + len },
            0x47 => start,
            0x4F => start + len,
            0x53 => {
                if self.selection().is_none() {
                    if self.caret >= self.edit_text.chars().count() { return; }
                    self.anchor = Some(self.caret + 1);
                }
                return self.type_over("");
            }
            _ => return,
        };
        self.move_caret(to, self.shift);
    }

    /// The editor position or terminal line under a point of window `i`.
    fn text_at(&self, i: usize, cx: i32, cy: i32, h: i32) -> usize {
        if i == 4 {
            let lines = layout(&self.edit_text, self.column.1);
            let row = (self.edit_top + ((cy - 66).max(0) / 19) as usize).min(lines.len() - 1);
            let col = ((cx - 56 + self.column.0 / 2).max(0) / self.column.0.max(1)) as usize;
            lines[row].0 + col.min(lines[row].1)
        } else {
            let rows = ((h - TITLE - 40) / 19).max(1) as usize;
            let first = self.term.len().saturating_sub(rows);
            (first + ((cy - TITLE - 8).max(0) / 19) as usize).min(self.term.len().saturating_sub(1))
        }
    }

    fn edit(&mut self, path: String) {
        if !self.may(&path, false) { self.print("permission denied"); return; }
        self.edit_text = String::from_utf8_lossy(&fs::read(&path).unwrap_or_default()).to_string();
        self.edit_name = path;
        self.caret = self.edit_text.chars().count();
        self.anchor = None;
        self.edit_top = 0;
        self.edit_status = "Esc saves";
        self.open(4);
    }

    fn run(&mut self, line: &str) {
        self.print(&format!("$ {line}"));
        if !line.is_empty() && self.history.last().map(String::as_str) != Some(line) { self.history.push(line.to_string()); }
        if self.history.len() > 50 { self.history.remove(0); }
        if self.unix(line) { return; }
        let (cmd, rest) = line.split_once(' ').unwrap_or((line, ""));
        match cmd {
            "" => {}
            "open" => match TITLES.iter().position(|t| t.eq_ignore_ascii_case(rest)) {
                Some(i) => self.open(i),
                None => self.print("apps: terminal files activity ai editor calculator snake settings"),
            },
            "help" => self.print("desktop: F1 search  F12 screenshot  ctrl+arrows snap  ctrl+c/x/v  open <app>\nease of use: ctrl+m magnifier  contrast on|off\nsafety: backup  restore-backup  firewall\napps: app store | list | install | remove | update | fetch, then run <name>\ndisk: df encrypt encrypt off\nfiles: ls cd pwd mkdir cat write rm cp mv touch edit sync format\nunix: echo grep wc head tail sort uniq history man whoami uname\npipes: ls | grep txt | wc -l    save: echo hi > a.txt  (>> adds)\nsystem: mem ps uptime vmtest lspci net tz date reboot shutdown\naccounts: users useradd passwd lock logout log\ntrash: trash restore emptytrash (rm -f deletes for good)\nprocesses: run <hello|count|spin|crash>  kill <pid>\nAI: ask <text>  ai url <http://..>  ai model <name>  ai off"),
            "ls" if !self.may(&self.path(rest), false) => self.print("permission denied"),
            "ls" => for (n, len) in self.list_dir(&self.path(rest)) { self.print(&format!("{len:>7}  {n}")) },
            "pwd" => self.print(&format!("/{}", self.cwd)),
            "cd" => {
                let to = self.path(rest);
                if !self.may(&to, false) { self.print("permission denied") } else if fs::is_dir(&to) { self.cwd = to } else { self.print("no such folder") }
            }
            "mkdir" => {
                let to = self.path(rest);
                let r = if self.may(&to, true) { fs::mkdir(&to) } else { Err("permission denied") };
                self.print(r.map(|_| "folder created").unwrap_or_else(|e| e));
            }
            "cat" if !self.may(&self.path(rest), false) => self.print("permission denied"),
            "cat" => match self.read_file(&self.path(rest)) {
                Some(d) => self.print(&String::from_utf8_lossy(&d)),
                None => self.print("no such file"),
            },
            "write" => {
                let (name, text) = rest.split_once(' ').unwrap_or((rest, ""));
                let r = self.write_file(&self.path(name), text.as_bytes());
                self.print(r.map(|_| "written").unwrap_or_else(|e| e));
            }
            "edit" if !rest.is_empty() => { let p = self.path(rest); self.edit(p) }
            "rm" => { let r = self.delete(rest); self.print(&r) }
            "trash" => for (n, len) in fs::list(&self.trash_dir()) { self.print(&format!("{len:>7}  {n}")) },
            "restore" => { let r = self.restore(rest); self.print(r) }
            "emptytrash" => {
                for (n, _) in fs::list(&self.trash_dir()) { fs::remove(&format!("{}/{n}", self.trash_dir())); }
                security::audit(&self.user, "emptied the Trash");
                self.print("Trash emptied");
            }
            "lock" => self.lock(),
            "df" => self.print(&format!("{} of {} KiB used, {}", fs::used() / 1024, fs::capacity() / 1024, if fs::encrypted() { "encrypted" } else { "not encrypted" })),
            "encrypt" if !self.admin => self.print("permission denied: administrators only"),
            "encrypt" if rest == "off" => {
                let r = fs::decrypt();
                if r.is_ok() { security::audit(&self.user, "turned disk encryption off"); }
                self.print(r.map(|_| "the disk is no longer encrypted").unwrap_or_else(|e| e));
            }
            "encrypt" => { let me = self.user.clone(); self.gate.show(Mode::SetDisk, &me, false) }
            "logout" => self.logout(),
            "passwd" => { let me = self.user.clone(); self.gate.show(Mode::ChangePassword, &me, false) }
            "useradd" => {
                let (name, role) = rest.split_once(' ').unwrap_or((rest, ""));
                if !self.admin { self.print("permission denied: administrators only") }
                else if security::users().iter().any(|u| u.name == name) { self.print("that account already exists") }
                else if let Err(e) = security::check_new(name, "placeholder", "placeholder") { self.print(e) }
                else { self.gate.show(Mode::NewUser, name, role == "admin") }
            }
            "users" => for x in security::users() { self.print(&format!("{}{}", x.name, if x.admin { "  (administrator)" } else { "" })) },
            "log" => if self.admin { for l in security::log().lines() { self.print(l) } } else { self.print("permission denied: administrators only") },
            "run" => {
                let r = crate::programs().into_iter().find(|p| p.0 == rest).map(|(name, code)| sched::spawn_user(name, code))
                    .or_else(|| pkg::run(rest)).unwrap_or(Err("no such program (see: app list, app store)"));
                match r { Ok(id) => self.print(&format!("started pid {id}")), Err(e) => self.print(e) }
            }
            "app" => self.app(rest),
            "firewall" if !self.admin => self.print("permission denied: administrators only"),
            "firewall" => {
                if !rest.is_empty() { security::audit(&self.user, &format!("firewall {rest}")); }
                for l in firewall::command(rest) { self.print(&l) }
            }
            "backup" if !self.admin => self.print("permission denied: administrators only"),
            "backup" => {
                self.print("backing up...");
                match fs::backup() {
                    Ok(n) => { security::audit(&self.user, "made a backup"); self.print(&format!("backed up {n} files to the second disk")) }
                    Err(e) => self.print(e),
                }
            }
            "restore-backup" if !self.admin => self.print("permission denied: administrators only"),
            "restore-backup" if rest == "yes" => { let e = self.gate.restore(None); self.event(e) }
            "restore-backup" => self.print("This REPLACES every file and account with the backup. Type: restore-backup yes"),
            "contrast" if rest == "on" || rest == "off" => {
                let _ = fs::write(&format!("home/{}/.contrast", self.user), rest.as_bytes());
                self.contrast = rest == "on";
                self.stale = [true; APPS];
            }
            "contrast" => self.print("usage: contrast on | off     (magnifier: ctrl+m)"),
            "kill" if !self.admin => self.print("permission denied: administrators only"),
            "kill" => self.print(if rest.parse().is_ok_and(sched::kill) { "killed" } else { "no such user process" }),
            "net" => match &self.net {
                Some(n) => { let t = n.ip.map_or("waiting for an address".into(), |ip| format!("e1000 up, address {ip}")); self.print(&t) }
                None => self.print("no supported network card (needs Intel e1000)"),
            },
            "ai" => {
                let (key, value) = rest.split_once(' ').unwrap_or((rest, ""));
                if !self.admin { self.print("permission denied: administrators only"); return; }
                security::audit(&self.user, "changed the AI settings");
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
            "format" if !self.admin => self.print("permission denied: administrators only"),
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

    fn app(&mut self, rest: &str) {
        let (verb, name) = rest.split_once(' ').unwrap_or((rest, ""));
        let changes = matches!(verb, "install" | "remove" | "update" | "fetch");
        if changes && !self.admin { self.print("permission denied: administrators only"); return; }
        let line = match verb {
            "store" => { for l in pkg::store_list() { self.print(&l) } return; }
            "list" => { for l in pkg::installed() { self.print(&l) } return; }
            "install" => pkg::from_store(name).ok_or("not in the store (see: app store)").and_then(pkg::install).unwrap_or_else(String::from),
            "remove" => if pkg::remove(name) { format!("removed {name}") } else { "that app is not installed".to_string() },
            "update" => format!("updated {} app(s)", pkg::update()),
            "fetch" => {
                if self.waiting || self.fetching { self.print("the network is busy"); return; }
                match self.net.as_mut().ok_or("no supported network card").and_then(|n| n.get(name)) {
                    Ok(()) => { self.fetching = true; "downloading...".to_string() }
                    Err(e) => e.to_string(),
                }
            }
            _ => { self.print("usage: app store | list | install <name> | remove <name> | update | fetch <http://...>\nthen: run <name>"); return; }
        };
        if changes { security::audit(&self.user, &format!("app {rest}: {line}")); }
        self.print(&line);
    }

    /// Text produced by a command that can start a pipeline.
    fn source(&mut self, stage: &str) -> Result<String, String> {
        let (cmd, rest) = stage.split_once(' ').unwrap_or((stage, ""));
        let args: Vec<&str> = rest.split_whitespace().collect();
        let lines = |v: Vec<String>| v.iter().map(|l| format!("{l}\n")).collect::<String>();
        let file = |d: &Self, name: &str| d.read_file(&d.path(name)).map(|v| String::from_utf8_lossy(&v).into_owned()).ok_or(format!("no such file: {name}"));
        Ok(match cmd {
            "echo" => format!("{rest}\n"),
            "cat" => file(self, rest)?,
            "ls" => lines(self.list_dir(&self.path(rest)).into_iter().map(|(n, _)| n).collect()),
            "ps" => lines(sched::list().into_iter().map(|(id, n, _, t)| format!("{id:>3} {n:<10} {t} ticks")).collect()),
            "history" => lines(self.history.clone()),
            "whoami" => format!("{}\n", self.user),
            "log" if self.admin => security::log(),
            "uname" => if rest == "-a" { "NovaOS 0.11 x86_64 (own Rust kernel, not Linux)\n".to_string() } else { "NovaOS\n".to_string() },
            "man" => format!("{}\n", unix::man(rest).ok_or("no manual entry (try: man grep, man pipe)")?),
            _ if unix::is_filter(cmd) => {
                // "grep text file" or "wc file": the last word is the file if it exists.
                let needed = if cmd == "grep" { 2 } else { 1 };
                let named = args.iter().filter(|a| !a.starts_with('-')).count() >= needed;
                let name = args.last().filter(|_| named).ok_or("give a file, or pipe something in")?;
                let text = file(self, name)?;
                unix::filter(cmd, &args[..args.len() - 1], &text)?
            }
            _ => return Err(format!("{cmd}: cannot be used in a pipe")),
        })
    }

    /// Handles pipes, redirection and the file commands. False if the line is something else.
    fn unix(&mut self, line: &str) -> bool {
        let (cmd, rest) = line.split_once(' ').unwrap_or((line, ""));
        if matches!(cmd, "write" | "ask" | "ai") { return false; }
        let piped = line.contains(['|', '>']);
        if matches!(cmd, "cp" | "mv") {
            let r = match rest.split_once(' ') {
                Some((from, _)) if cmd == "mv" && !self.may(&self.path(from), true) => Err("permission denied"),
                Some((from, to)) => match self.read_file(&self.path(from)) {
                    Some(data) => self.write_file(&self.path(to), &data).map(|_| {
                        if cmd == "mv" && self.path(from) != self.path(to) { fs::remove(&self.path(from)); }
                        "done"
                    }),
                    None => Err("no such file"),
                },
                None => Err("usage: cp <from> <to>"),
            };
            self.print(r.unwrap_or_else(|e| e));
            return true;
        }
        if cmd == "touch" {
            let p = self.path(rest);
            let r = if self.read_file(&p).is_some() { Ok(()) } else { self.write_file(&p, b"") };
            if let Err(e) = r { self.print(e) }
            return true;
        }
        if !piped && !matches!(cmd, "echo" | "history" | "man" | "whoami" | "uname") && !unix::is_filter(cmd) { return false; }
        let (body, target, append) = match line.split_once(">>") {
            Some((b, t)) => (b, Some(t.trim()), true),
            None => match line.split_once('>') { Some((b, t)) => (b, Some(t.trim()), false), None => (line, None, false) },
        };
        let mut stages = body.split('|').map(str::trim);
        let result = self.source(stages.next().unwrap_or("")).and_then(|mut text| {
            for stage in stages {
                let mut words = stage.split_whitespace();
                let name = words.next().unwrap_or("");
                if !unix::is_filter(name) { return Err(format!("{name}: cannot read from a pipe")); }
                text = unix::filter(name, &words.collect::<Vec<_>>(), &text)?;
            }
            Ok(text)
        });
        match (result, target) {
            (Err(e), _) => self.print(&e),
            (Ok(text), None) => self.print(text.trim_end_matches('\n')),
            (Ok(_), Some("")) => self.print("name a file after >"),
            (Ok(text), Some(name)) => {
                let path = self.path(name);
                let mut data = if append { self.read_file(&path).unwrap_or_default() } else { Vec::new() };
                data.extend_from_slice(text.as_bytes());
                if let Err(e) = self.write_file(&path, &data) { self.print(e) }
            }
        }
        true
    }

    pub fn key(&mut self, code: u8) {
        self.idle_since = ticks();
        if self.born != 0 { return; }
        if code == 0xE0 { self.extended = true; return; }
        if code == 0x1D { self.extended = false; self.ctrl = true; return; }
        if code == 0x9D { self.extended = false; self.ctrl = false; return; }
        // Arrows, Delete and PrintScreen arrive as extended codes.
        if core::mem::take(&mut self.extended) {
            if self.gate.mode != Mode::Open { return; }
            self.dirty = true;
            if code == 0x37 { self.shoot = true; return; }
            let Some(f) = self.focused() else { return };
            self.stale[f] = true;
            if self.ctrl { return self.snap(f, code); }
            match (f, code) {
                (4, _) => self.editor_key(code),
                (1, 0x48) => self.files.step(-1, &self.user, self.admin),
                (1, 0x50) => self.files.step(1, &self.user, self.admin),
                (1, 0x53) => { self.files.key(b'd', &self.user, self.admin); }
                (6, _) => { let dir = match code { 0x48 => b'w', 0x50 => b's', 0x4B => b'a', 0x4D => b'd', _ => return }; self.snake.key(dir) }
                _ => {}
            }
            return;
        }
        if code == 0x58 && self.gate.mode == Mode::Open { self.shoot = true; self.dirty = true; return; } // F12
        if code == 0x3B && self.gate.mode == Mode::Open { // F1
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
        if self.gate.mode != Mode::Open {
            let e = self.gate.key(c);
            self.event(e);
            return;
        }
        if let Some(query) = self.spotlight.as_mut() {
            match c {
                0x1b => self.spotlight = None,
                8 => { query.pop(); }
                32..=126 if query.len() < 20 => query.push(c as char),
                b'\n' => {
                    let q = query.clone();
                    self.spotlight = None;
                    if let Some(&i) = matches(&q).first() { self.open(i); }
                    else if let Some(path) = self.find(&q).into_iter().next() {
                        self.files.reveal(&path, &self.user, self.admin);
                        self.stale[1] = true;
                        self.open(1);
                    }
                }
                _ => {}
            }
            return;
        }
        if self.ctrl && c.to_ascii_lowercase() == b'm' { self.magnify = !self.magnify; return; }
        let Some(f) = self.focused() else { return };
        self.stale[f] = true;
        if self.ctrl && f == 4 && c.to_ascii_lowercase() == b'a' {
            self.anchor = Some(0);
            self.caret = self.edit_text.chars().count();
            return;
        }
        if self.ctrl { return self.clipboard(f, c.to_ascii_lowercase()); }
        if f == 1 {
            if let Act::Edit(p) = self.files.key(c, &self.user, self.admin) { self.edit(p) }
            return;
        }
        if f == 5 { return self.calc.press(c); }
        if f == 6 { return self.snake.key(c); }
        if f == 4 {
            match c {
                8 => {
                    if self.selection().is_none() {
                        if self.caret == 0 { return; }
                        self.anchor = Some(self.caret - 1);
                    }
                    self.type_over("");
                }
                0x1b => {
                    self.edit_status = match self.write_file(&self.edit_name.clone(), self.edit_text.as_bytes()) { Ok(()) => "saved", Err(e) => e };
                    self.notify(&format!("{}: {}", self.edit_name, self.edit_status));
                }
                b'\n' | 32..=126 => self.type_over((c as char).encode_utf8(&mut [0; 4])),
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
                else if self.proposal.is_some() && text == "y" { self.approve() }
                else if !text.is_empty() { self.ask(text) }
            }
            32..=126 if field.len() < 200 => field.push(c as char),
            _ => {}
        }
    }

    /// Files whose path contains the query, leaving out Trash and system files.
    fn find(&self, query: &str) -> Vec<String> {
        let q = query.to_ascii_lowercase();
        if q.len() < 2 { return Vec::new(); }
        fs::names().into_iter()
            .filter(|n| !n.ends_with('/') && !n.contains(".trash/") && !n.starts_with("system/"))
            .filter(|n| n.to_ascii_lowercase().contains(&q) && self.may(n, false))
            .take(5).collect()
    }

    /// Copy, cut and paste of whole text: the document, the input line, or the last output.
    fn clipboard(&mut self, f: usize, c: u8) {
        if f == 1 { self.files.key(c, &self.user, self.admin); return; }
        match (f, c) {
            (0, b'c') => self.clip = match self.term_sel {
                Some((a, b)) if !self.term.is_empty() => self.term[a.min(b)..=a.max(b).min(self.term.len() - 1)].join("\n"),
                _ if self.input.is_empty() => self.term.iter().rev().find(|l| !l.starts_with('$')).cloned().unwrap_or_default(),
                _ => self.input.clone(),
            },
            (0, b'x') => self.clip = core::mem::take(&mut self.input),
            (3, b'c') => self.clip = self.ai_log.last().map(|l| l.trim_start_matches("AI: ").to_string()).unwrap_or_default(),
            (4, b'c') | (4, b'x') => {
                let (from, to) = self.selection().unwrap_or((0, self.edit_text.chars().count()));
                self.clip = self.edit_text[byte_at(&self.edit_text, from)..byte_at(&self.edit_text, to)].to_string();
                if c == b'x' { self.anchor = Some(from); self.caret = to; self.type_over(""); }
            }
            (4, b'v') => {
                let text = self.clip.clone();
                self.type_over(&text);
                return;
            }
            (0, b'v') | (3, b'v') => {
                // A pasted command is never run by itself: only its first line goes in.
                let line: String = self.clip.lines().next().unwrap_or("").chars().filter(char::is_ascii).collect();
                let field = if f == 0 { &mut self.input } else { &mut self.ai_input };
                let room = 200usize.saturating_sub(field.len());
                field.extend(line.chars().take(room));
                return;
            }
            _ => return,
        }
        self.notify(if c == b'x' { "Cut to clipboard" } else { "Copied to clipboard" });
    }

    fn snap(&mut self, i: usize, code: u8) {
        let w = &mut self.wins[i];
        match code {
            0x4B => { w.snap = 1; w.zoomed = false; }
            0x4D => { w.snap = 2; w.zoomed = false; }
            0x48 => { w.snap = 0; w.zoomed = true; }
            0x50 => { w.snap = 0; w.zoomed = false; }
            _ => {}
        }
    }

    fn save_shot(&mut self, screen: &Canvas) {
        let dir = format!("home/{}/shots", self.user);
        let Some(path) = (1..100).map(|n| format!("{dir}/shot-{n}.bmp")).find(|p| fs::read(p).is_none()) else { return self.notify("Too many screenshots") };
        match self.write_file(&path, &files::snapshot(screen)) {
            Ok(()) => { self.stale[1] = true; self.notify(&format!("Saved {}", path.rsplit('/').next().unwrap_or(""))) }
            Err(e) => self.notify(e),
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

    /// Where the dock starts; magnified icons push their neighbours apart.
    fn dock_left(&self, s: &Screen) -> i32 { s.w / 2 - self.dock_width() / 2 }
    /// Apps, a divider, then the Trash.
    fn dock_width(&self) -> i32 { APPS as i32 * (ICON + 8) + self.mag.iter().sum::<i32>() + 17 + ICON + self.trash_mag + 12 }
    fn dock_x(&self, s: &Screen, i: usize) -> i32 { self.dock_left(s) + 10 + i as i32 * (ICON + 8) + self.mag[..i.min(APPS)].iter().sum::<i32>() }
    fn trash_x(&self, s: &Screen) -> i32 { self.dock_x(s, APPS) + 17 }
    /// Centre of slot `i` when nothing is magnified, so magnification cannot chase itself.
    fn rest_centre(&self, s: &Screen, i: usize) -> i32 {
        let width = (APPS as i32 + 1) * (ICON + 8) + 29;
        s.w / 2 - width / 2 + 10 + i as i32 * (ICON + 8) + ICON / 2 + if i == APPS { 17 } else { 0 }
    }

    fn icon_rect(&self, s: &Screen, i: usize) -> (i32, i32, i32, i32) { (self.dock_x(s, i), s.h - 72, ICON, ICON) }

    fn bounds(&self, s: &Screen, i: usize) -> (i32, i32, i32, i32) {
        let w = self.wins[i];
        let (half, tall) = (s.w / 2 - 12, s.h - 36 - 90);
        match (w.zoomed, w.snap) {
            (true, _) => (8, 36, s.w - 16, tall),
            (_, 1) => (8, 36, half, tall),
            (_, 2) => (s.w / 2 + 4, 36, half, tall),
            _ => (w.x, w.y, w.w, w.h),
        }
    }

    pub fn mouse(&mut self, s: &Screen, dx: i32, dy: i32, down: bool) {
        self.mx = (self.mx + dx).clamp(0, s.w - 1);
        self.my = (self.my + dy).clamp(0, s.h - 1);
        self.dirty = true;
        let pressed = down && !self.down;
        self.down = down;
        if !down {
            // Letting go against a screen edge snaps the window there.
            if let Some((i, ..)) = self.drag {
                if self.mx <= 2 { self.wins[i].snap = 1; } else if self.mx >= s.w - 3 { self.wins[i].snap = 2; }
            }
            self.drag = None;
            self.resize = None;
        }
        self.idle_since = ticks();
        if self.born != 0 || self.gate.mode != Mode::Open { return; }
        if pressed && self.about { self.about = false; return; }
        if pressed && self.click_menu() { return; }
        // Moving along the bar with a menu open switches menus.
        if self.menu.is_some() && self.my < BAR_H {
            if let Some(m) = self.menu_slots(self.focused()).iter().position(|&(x, w)| (x..x + w).contains(&self.mx)) { self.menu = Some(m); }
        }
        if pressed && self.spotlight.is_some() { self.spotlight = None; return; }
        if let Some((i, from, press_y)) = self.selecting {
            if self.down {
                let (x, y, _, h) = self.bounds(s, i);
                let at = self.text_at(i, self.mx - x, self.my - y, h);
                if i == 4 { self.caret = at; } else if self.term_sel.is_some() || (self.my - press_y).abs() > 6 { self.term_sel = Some((from, at)); }
                self.stale[i] = true;
            } else { self.selecting = None; }
        }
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
            if self.mx >= x && self.mx < x + ICON + self.mag[i] && self.my >= s.h - 76 {
                self.wins[i].minimized = false;
                self.open(i);
                return;
            }
        }
        if self.mx >= self.trash_x(s) && self.mx < self.trash_x(s) + ICON + self.trash_mag && self.my >= s.h - 76 {
            let trash = self.trash_dir();
            self.show_folder(trash);
            return;
        }
        if self.my < BAR_H {
            
            let (hour, minute) = clock::now();
            let when = format!("{}  {hour:02}:{minute:02}", clock::date());
            let f_width = self.fonts.width(Face::Regular, 13, &when);
            if (s.w - f_width - 50..s.w - f_width - 22).contains(&self.mx) { self.spotlight = Some(String::new()); }
            if (s.w - f_width - 82..s.w - f_width - 56).contains(&self.mx) { self.lock(); }
            return;
        }
        for k in (0..APPS).rev() {
            let i = self.order[k];
            let (x, y, w, h) = self.bounds(s, i);
            if !self.wins[i].open || self.mx < x || self.mx >= x + w || self.my < y || self.my >= y + h { continue; }
            self.raise(i);
            self.stale[i] = true;
            let (cx, cy) = (self.mx - x, self.my - y);
            if cy < TITLE {
                // Close, minimise and zoom sit on the left, as on a Mac.
                match (cx - 9).div_euclid(20) {
                    0 => { self.wins[i].open = false; self.wins[i].minimized = false; self.wins[i].genie = false; }
                    1 => { self.wins[i].open = false; self.wins[i].minimized = true; self.wins[i].genie = true; }
                    2 => { self.wins[i].zoomed = !self.wins[i].zoomed; self.wins[i].snap = 0; }
                    _ if !self.wins[i].zoomed => {
                        // Dragging a snapped window takes it out of its half.
                        if self.wins[i].snap != 0 {
                            self.wins[i].snap = 0;
                            let keep = cx.min(self.wins[i].w - 100);
                            self.wins[i].x = self.mx - keep;
                            self.wins[i].y = y;
                            self.drag = Some((i, keep, cy));
                        } else { self.drag = Some((i, cx, cy)); }
                    }
                    _ => {}
                }
            } else if cx >= w - 16 && cy >= h - 16 && !self.wins[i].zoomed && self.wins[i].snap == 0 {
                self.resize = Some(i);
            } else if i == 3 {
                if self.proposal.is_some() && (h - 96..h - 60).contains(&cy) {
                    if (24..114).contains(&cx) { self.approve(); }
                    else if (122..212).contains(&cx) { self.proposal = None; push_wrapped(&mut self.ai_log, "Not run.", 62); }
                }
            } else if i == 0 || (i == 4 && cy >= 66) {
                let at = self.text_at(i, cx, cy, h);
                if i == 4 { self.move_caret(at, self.shift); if !self.shift { self.anchor = Some(at); } }
                else { self.term_sel = None; }
                self.selecting = Some((i, at, self.my));
            } else if i == 5 {
                self.calc.click(cx, cy, w, h);
            } else if i == 7 {
                if self.settings.click(cx, cy, w) {
                    self.wall = wallpaper(s.w, s.h, self.settings.wall);
                    self.frost = self.wall.blurred(14);
                    self.stale = [true; APPS];
                }
            } else if i == 1 {
                if let Act::Edit(p) = self.files.click(cx, cy, w, h, &self.user, self.admin) { self.edit(p) }
            }
            return;
        }
        // Nothing covered the click, so it reached the desktop.
        if (s.w - 94..s.w - 18).contains(&self.mx) && (BAR_H + 10..BAR_H + 100).contains(&self.my) { self.show_folder(String::new()); }
    }

    fn show_folder(&mut self, dir: String) {
        self.files.viewing = None;
        self.files.go(dir);
        self.stale[1] = true;
        self.open(1);
    }

    /// (x, width) of the logo and each menu title in the bar.
    fn menu_slots(&mut self, focused: Option<usize>) -> [(i32, i32); 6] {
        let mut out = [(8, 32); 6];
        let name = focused.map_or("Finder", |i| TITLES[i]);
        let mut x = 8 + 32 + 10 + self.fonts.width(Face::Semi, 13, name) + 10;
        for (n, label) in MENUS.iter().enumerate() {
            let w = self.fonts.width(Face::Regular, 13, label) + 20;
            out[n + 1] = (x, w);
            x += w;
        }
        out
    }

    /// Opens, closes and runs menus. True if the click was used.
    fn click_menu(&mut self) -> bool {
        let slots = self.menu_slots(self.focused());
        if self.my < BAR_H {
            if let Some(m) = slots.iter().position(|&(x, w)| (x..x + w).contains(&self.mx)) {
                self.menu = if self.menu == Some(m) { None } else { Some(m) };
                return true;
            }
        }
        let Some(m) = self.menu.take() else { return false };
        let (x, _) = slots[m];
        let row = (self.my - BAR_H - 8).div_euclid(ROW_H);
        if (x..x + MENU_W).contains(&self.mx) && row >= 0 {
            if let Some((_, what)) = ITEMS[m].get(row as usize) { self.menu_action(what); }
        }
        true
    }

    fn menu_action(&mut self, what: &str) {
        let top = self.focused();
        if let Some(i) = top { self.stale[i] = true; }
        match what {
            "about" => self.about = true,
            "settings" => self.open(7),
            "files" => self.open(1),
            "lock" => self.lock(),
            "logout" => self.logout(),
            "reboot" | "shutdown" | "help" => { self.open(0); self.run(what); }
            "newfile" | "newfolder" => {
                self.open(1);
                self.stale[1] = true;
                self.files.viewing = None;
                self.files.key(if what == "newfile" { b'n' } else { b'f' }, &self.user, self.admin);
            }
            "shot" => self.shoot = true,
            "close" => if let Some(i) = top { self.wins[i].open = false; self.wins[i].minimized = false; self.wins[i].genie = false; },
            "min" => if let Some(i) = top { self.wins[i].open = false; self.wins[i].minimized = true; self.wins[i].genie = true; },
            "zoom" => if let Some(i) = top { self.wins[i].zoomed = !self.wins[i].zoomed; self.wins[i].snap = 0; },
            "left" => if let Some(i) = top { self.snap(i, 0x4B) },
            "right" => if let Some(i) = top { self.snap(i, 0x4D) },
            "copy" | "cut" | "paste" => if let Some(i) = top { self.clipboard(i, match what { "copy" => b'c', "cut" => b'x', _ => b'v' }) },
            "all" => if top == Some(4) { self.anchor = Some(0); self.caret = self.edit_text.chars().count(); },
            "magnify" => self.magnify = !self.magnify,
            "contrast" => {
                self.contrast = !self.contrast;
                let _ = fs::write(&format!("home/{}/.contrast", self.user), if self.contrast { b"on" } else { b"off" });
                self.stale = [true; APPS];
            }
            "dark" => {
                self.settings.dark = !self.settings.dark;
                let _ = fs::write("system/dark", if self.settings.dark { b"1" } else { b"0" });
                self.stale = [true; APPS];
            }
            "search" => self.spotlight = Some(String::new()),
            _ => {}
        }
    }

    /// Advances animations; true while something is still moving.
    pub fn step(&mut self, s: &Screen) -> bool {
        let (mut moving, now, motion) = (false, ticks(), self.settings.motion);
        if self.born != 0 {
            if now >= self.born + BOOT { self.born = 0; }
            return true;
        }
        let dt = now.saturating_sub(self.last_step).clamp(1, 5) as i32;
        self.last_step = now;
        if self.fade.is_some() {
            if now >= self.faded_at + FADE { self.fade = None; self.dirty = true; } else { moving = true; }
        }
        // Lock after five minutes without input.
        if self.gate.mode == Mode::Open && now > self.idle_since + 5 * 60 * 100 { self.lock(); }
        for i in 0..APPS {
            let to = self.bounds(s, i);
            let direct = !motion || self.drag.is_some_and(|d| d.0 == i) || self.resize == Some(i);
            let dist = (self.mx - self.rest_centre(s, i)).abs();
            let grow = if self.my > s.h - 84 { (28 - dist * 28 / 150).max(0) } else { 0 };
            let m = if motion { approach(self.mag[i], grow) } else { grow };
            moving |= m != self.mag[i];
            self.mag[i] = m;
            moving |= now < self.bounce[i] + 70;
            let w = &mut self.wins[i];
            let v = w.vis;
            let next = if direct { to } else { (approach(v.0, to.0), approach(v.1, to.1), approach(v.2, to.2), approach(v.3, to.3)) };
            moving |= next != v;
            w.vis = next;
            let target = if w.open { STEPS } else { 0 };
            if w.shown != target {
                let rate = if w.genie { 1 } else if w.open { 2 } else { 3 };
                w.shown = if motion { w.shown + (target - w.shown).clamp(-dt * rate, dt * rate) } else { target };
                moving = true;
            }
        }
        let dist = (self.mx - self.rest_centre(s, APPS)).abs();
        let grow = if self.my > s.h - 84 { (28 - dist * 28 / 150).max(0) } else { 0 };
        let m = if motion { approach(self.trash_mag, grow) } else { grow };
        moving |= m != self.trash_mag;
        self.trash_mag = m;
        if self.focused() == Some(6) && self.spotlight.is_none() && self.wins[6].shown == STEPS && self.snake.step(now) { self.stale[6] = true; moving = true; }
        if now % 100 < 2 { self.stale[2] = true; self.stale[7] = true; }
        let spot = if self.spotlight.is_some() { STEPS } else { 0 };
        if self.spot_t != spot { self.spot_t = if motion { self.spot_t + (spot - self.spot_t).clamp(-dt * 4, dt * 4) } else { spot }; moving = true; }
        let slide = if now < self.toast.1 { 300 } else { 0 };
        if self.toast.2 != slide { self.toast.2 = if motion { approach(self.toast.2, slide) } else { slide }; moving = true; }
        moving
    }

    fn splash(&mut self, s: &mut Screen) {
        let t = (ticks() - self.born) as i32;
        let c = &mut s.back;
        c.rect(0, 0, c.w, c.h, 0x000000);
        let (cx, cy) = (c.w / 2, c.h / 2 - 40);
        c.image(ART[3], cx - 48, cy - 48, 96);
        let w = self.fonts.width(Face::Semi, 20, "NovaOS");
        c.text(&mut self.fonts, Face::Semi, 20, cx - w / 2, cy + 56, "NovaOS", 0xecebe6);
        c.round(cx - 90, cy + 108, 180, 4, 2, 0x2c302f, 255);
        c.round(cx - 90, cy + 108, (t * 180 / BOOT as i32).clamp(4, 180), 4, 2, 0xf2f2f4, 255);
    }

    fn theme(&self) -> &'static Theme { if self.contrast { &CONTRAST } else if self.settings.dark { &DARK } else { &LIGHT } }

    /// Renders one window into its own surface.
    fn render(&mut self, i: usize, w: i32, h: i32, focused: bool) -> Canvas {
        let t = self.theme();
        let mut c = Canvas::new(w, h);
        c.rect(0, 0, w, h, t.surface);
        self.content(&mut c, i, t);
        c.rect(0, 0, w, TITLE, t.surface);
        c.rect(0, TITLE - 1, w, 1, t.line);
        let tw = self.fonts.width(Face::Semi, 13, TITLES[i]);
        c.text(&mut self.fonts, Face::Semi, 13, (w - tw) / 2, 9, TITLES[i], if focused { t.text } else { t.muted });
        let hover = focused && self.lights;
        for (n, (color, glyph)) in [(0xff5f57u32, "\u{d7}"), (0xfebc2e, "\u{2212}"), (0x28c840, "+")].iter().enumerate() {
            let x = 13 + n as i32 * 20;
            c.round(x, 12, 12, 12, 6, if focused { *color } else { t.line }, 255);
            if hover {
                let gw = self.fonts.width(Face::Semi, 13, glyph);
                c.text(&mut self.fonts, Face::Semi, 13, x + 6 - gw / 2, 9, glyph, 0x4a1d10);
            }
        }
        c
    }

    fn content(&mut self, c: &mut Canvas, i: usize, t: &'static Theme) {
        let (w, h) = (c.w, c.h);
        let f = &mut self.fonts;
        match i {
            0 => {
                c.rect(0, TITLE, w, h - TITLE, 0x131615);
                let rows = ((h - TITLE - 40) / 19).max(1) as usize;
                for (n, line) in self.term[self.term.len().saturating_sub(rows)..].iter().enumerate() {
                    let color = if line.starts_with('$') { 0x8ee6d8 } else { 0xd6d8d2 };
                    let at = self.term.len().saturating_sub(rows) + n;
                    if self.term_sel.is_some_and(|(a, b)| (a.min(b)..=a.max(b)).contains(&at)) { c.rect(8, TITLE + 7 + n as i32 * 19, w - 16, 19, 0x274a73); }
                    c.text(f, Face::Mono, 13, 14, TITLE + 8 + n as i32 * 19, line, color);
                }
                let n = c.text(f, Face::Mono, 13, 14, h - 26, "$ ", 0x5cc7b6);
                let m = c.text(f, Face::Mono, 13, 14 + n, h - 26, &self.input, 0xffffff);
                c.rect(14 + n + m + 1, h - 24, 7, 15, 0x5cc7b6);
            }
            1 => self.files.draw(c, f, t, TITLE, &self.user, self.admin),
            2 => {
                let (hu, ht, fu, ft) = mem::stats();
                let half = (w - 44) / 2;
                for (n, (label, used, total, unit)) in [("Kernel heap", hu / 1024, ht / 1024, "KiB"), ("Page frames", fu, ft, "frames")].iter().enumerate() {
                    let x = 16 + n as i32 * (half + 12);
                    c.round(x, 48, half, 84, 10, t.raised, 255);
                    c.text(f, Face::Regular, 11, x + 14, 58, label, t.muted);
                    c.text(f, Face::Semi, 20, x + 14, 74, &format!("{used}"), t.text);
                    c.text(f, Face::Regular, 11, x + 14, 102, &format!("of {total} {unit}"), t.muted);
                    c.round(x + 14, 120, half - 28, 4, 2, t.line, 255);
                    c.round(x + 14, 120, ((half - 28) as usize * used / (*total).max(1)).max(4) as i32, 4, 2, t.accent, 255);
                }
                c.text(f, Face::Semi, 11, 16, 148, "Process", t.muted);
                c.text(f, Face::Semi, 11, w - 180, 148, "PID", t.muted);
                c.text(f, Face::Semi, 11, w - 100, 148, "CPU ticks", t.muted);
                c.rect(16, 168, w - 32, 1, t.line);
                for (n, (id, name, _, ticks)) in sched::list().iter().take(((h - 180) / 26).max(0) as usize).enumerate() {
                    let y = 174 + n as i32 * 26;
                    c.text(f, Face::Regular, 13, 16, y, name, t.text);
                    c.text(f, Face::Regular, 13, w - 180, y, &format!("{id}"), t.muted);
                    c.text(f, Face::Regular, 13, w - 100, y, &format!("{ticks}"), t.text);
                }
            }
            3 => {
                let mut y = h - if self.proposal.is_some() { 172 } else { 80 };
                for line in self.ai_log.iter().rev() {
                    if y < TITLE + 4 { break; }
                    let (mine, body) = match line.strip_prefix("You: ") { Some(b) => (true, b), None => (false, line.strip_prefix("AI: ").unwrap_or(line)) };
                    let lw = f.width(Face::Regular, 13, body);
                    if mine { c.round(w - lw - 40, y, lw + 24, 26, 12, t.accent, 255); c.text(f, Face::Regular, 13, w - lw - 28, y + 4, body, t.on_accent); }
                    else { c.text(f, Face::Regular, 13, 18, y + 4, body, t.text); }
                    y -= 28;
                }
                if self.ai_log.is_empty() {
                    c.image(ART[3], w / 2 - 28, h / 2 - 82, 56);
                    for (n, (face, size, text)) in [(Face::Semi, 15, "Ask Nova"), (Face::Regular, 13, "Commands it suggests run only after you allow them.")].iter().enumerate() {
                        let tw = f.width(*face, *size, text);
                        c.text(f, *face, *size, (w - tw) / 2, h / 2 - 18 + n as i32 * 26, text, if n == 0 { t.text } else { t.muted });
                    }
                }
                if let Some(cmd) = &self.proposal {
                    c.round(12, h - 136, w - 24, 84, 10, t.raised, 255);
                    c.text(f, Face::Regular, 11, 24, h - 130, "The assistant wants to run", t.muted);
                    c.text(f, Face::Mono, 13, 24, h - 113, cmd, t.text);
                    c.round(24, h - 92, 90, 28, 6, t.accent, 255);
                    c.text(f, Face::Semi, 13, 54, h - 87, "Allow", t.on_accent);
                    c.round(122, h - 92, 90, 28, 6, t.side, 255);
                    c.text(f, Face::Semi, 13, 152, h - 87, "Deny", t.text);
                }
                c.round(12, h - 44, w - 24, 32, 10, t.raised, 255);
                let (text, color) = if self.waiting { ("Thinking\u{2026}", t.muted) } else if self.ai_input.is_empty() { ("Message the assistant", t.muted) } else { (self.ai_input.as_str(), t.text) };
                c.text(f, Face::Regular, 13, 24, h - 37, text, color);
            }
            4 => {
                c.rect(0, TITLE, 44, h - TITLE, t.side);
                let title = if self.edit_name.is_empty() { "No file open".to_string() } else { format!("{}  \u{b7}  {}", self.edit_name, self.edit_status) };
                c.text(f, Face::Regular, 11, 56, TITLE + 8, &title, t.muted);
                let advance = f.width(Face::Mono, 13, "mmmmmmmmmm") / 10;
                let width = ((w - 72) / advance.max(1)).max(8) as usize;
                self.column = (advance, width);
                let lines = layout(&self.edit_text, width);
                let rows = ((h - 72) / 19).max(1) as usize;
                let row = line_of(&lines, self.caret);
                // Scroll just far enough to keep the caret in view.
                self.edit_top = self.edit_top.min(row).max((row + 1).saturating_sub(rows));
                let picked = self.anchor.filter(|&a| a != self.caret).map(|a| (a.min(self.caret), a.max(self.caret)));
                for (n, &(start, len)) in lines.iter().enumerate().skip(self.edit_top).take(rows) {
                    let y = 66 + (n - self.edit_top) as i32 * 19;
                    let l = &self.edit_text[byte_at(&self.edit_text, start)..byte_at(&self.edit_text, start + len)];
                    let upto = |f: &mut Fonts, at: usize| f.width(Face::Mono, 13, &l[..byte_at(l, at - start)]);
                    if let Some((from, to)) = picked {
                        if from <= start + len && to > start {
                            let (x0, x1) = (upto(f, from.max(start)), upto(f, to.min(start + len)));
                            let tail = if to > start + len { 6 } else { 0 };
                            c.rect(56 + x0, y, x1 - x0 + tail, 19, mix(t.surface, t.accent, 80));
                        }
                    }
                    c.text(f, Face::Mono, 11, 14, y + 2, &format!("{:>2}", n + 1), t.muted);
                    c.text(f, Face::Mono, 13, 56, y, l, t.text);
                    if n == row { let x = upto(f, self.caret.min(start + len)); c.rect(56 + x, y + 2, 2, 15, t.accent); }
                }
            }
            5 => self.calc.draw(c, f, t),
            6 => self.snake.draw(c, f, t),
            _ => self.settings.draw(c, f, t),
        }
    }

    pub fn draw(&mut self, s: &mut Screen) {
        if self.born != 0 { return self.splash(s); }
        let t = self.theme();
        s.back.px.copy_from_slice(&self.wall.px);
        if self.gate.mode != Mode::Open {
            self.gate.draw(&mut s.back, &mut self.fonts, t);
            let (hour, minute) = clock::now();
            let time = format!("{hour:02}:{minute:02}");
            let tw = self.fonts.width(Face::Semi, 34, &time);
            s.back.text(&mut self.fonts, Face::Semi, 34, (s.w - tw) / 2, 40, &time, 0xffffff);
            // Kept so that signing in can cross-fade from it.
            self.locked_view = Some(Canvas { w: s.back.w, h: s.back.h, px: s.back.px.clone() });
            self.unfaded = true;
            self.cursor(s, self.mx, self.my);
            return;
        }
        if self.unfaded && self.settings.motion {
            self.fade = self.locked_view.take();
            self.faded_at = ticks();
            self.unfaded = false;
        }
        let focused = self.focused();
        let over = self.menu.is_none() && focused.is_some_and(|i| {
            let (x, y, ..) = self.bounds(s, i);
            (x + 8..x + 68).contains(&self.mx) && (y + 6..y + 30).contains(&self.my)
        });
        if over != self.lights {
            self.lights = over;
            if let Some(i) = focused { self.stale[i] = true; }
        }
        if focused != self.last_focus {
            for i in [focused, self.last_focus].into_iter().flatten() { self.stale[i] = true; }
            self.last_focus = focused;
        }
        s.back.image(DISK, s.w - 86, BAR_H + 14, 60);
        let lw = self.fonts.width(Face::Semi, 13, "Nova Disk");
        s.back.round(s.w - 56 - lw / 2 - 6, BAR_H + 76, lw + 12, 20, 5, 0x000000, 90);
        s.back.text(&mut self.fonts, Face::Semi, 13, s.w - 56 - lw / 2, BAR_H + 77, "Nova Disk", 0xffffff);
        for k in 0..APPS {
            let i = self.order[k];
            let shown = self.wins[i].shown;
            if shown == 0 { self.cache[i] = None; continue; }
            let (x, y, w, h) = self.wins[i].vis;
            // While a zoom is still moving, keep scaling the old surface.
            let size_changed = self.cache[i].as_ref().is_none_or(|c| (c.w, c.h) != (w, h));
            if self.stale[i] || size_changed {
                let surface = self.render(i, w, h, focused == Some(i));
                self.cache[i] = Some(surface);
                self.stale[i] = false;
            }
            let Some(surface) = &self.cache[i] else { continue };
            if shown == STEPS {
                s.back.shadow(x, y, w, h, if focused == Some(i) { 28 } else { 14 }, if focused == Some(i) { 120 } else { 80 });
                s.back.blit(surface, (x, y, w, h), 12, 255);
                continue;
            }
            if self.wins[i].genie {
                // Smoothstep, so the pour starts and lands gently.
                let m = (STEPS - shown) * 256 / STEPS;
                let m = m * m / 256 * (768 - 2 * m) / 256;
                let slot = self.icon_rect(s, i);
                s.back.genie(surface, (x, y, w, h), slot, m);
                continue;
            }
            let p = ease(shown);
            // Windows grow out of their dock icon and fade away where they are.
            let to = if self.wins[i].open {
                let d = self.icon_rect(s, i);
                (lerp(d.0, x, p), lerp(d.1, y, p), lerp(d.2, w, p), lerp(d.3, h, p))
            } else {
                let (nw, nh) = (lerp(w * 92 / 100, w, p), lerp(h * 92 / 100, h, p));
                (x + (w - nw) / 2, y + (h - nh) / 2, nw, nh)
            };
            s.back.blit(surface, to, 12, (p.clamp(0, 256) * 255 / 256) as u32);
        }
        // Frosted panel: blurred wallpaper under a tint.
        let (dark, contrast) = (self.settings.dark || self.contrast, self.contrast);
        let frosted = |c: &mut Canvas, frost: &Canvas, x: i32, y: i32, w: i32, h: i32, r: i32| {
            let mut patch = Canvas::new(w, h);
            for row in 0..h {
                for col in 0..w {
                    let src = frost.px[(((y + row).clamp(0, frost.h - 1)) * frost.w + (x + col).clamp(0, frost.w - 1)) as usize];
                    patch.px[(row * w + col) as usize] = mix(src, if dark { 0x1c1e1d } else { 0xfbfaf7 }, 185) & if contrast { 0 } else { 0xffffff };
                }
            }
            c.blit(&patch, (x, y, w, h), r, 255);
        };
        let (sw, sh) = (s.w, s.h);
        frosted(&mut s.back, &self.frost, 0, 0, sw, BAR_H, 0);
        let slots = self.menu_slots(focused);
        if let Some(m) = self.menu { let (x, w) = slots[m]; s.back.round(x, 3, w, BAR_H - 6, 6, t.accent, 255); }
        let f = &mut self.fonts;
        // The Nova mark: a ring with a bright core.
        let ink = if self.menu == Some(0) { t.on_accent } else { t.text };
        s.back.round(slots[0].0 + 9, 7, 14, 14, 7, ink, 255);
        s.back.round(slots[0].0 + 12, 10, 8, 8, 4, if self.menu == Some(0) { t.accent } else { t.raised }, 255);
        s.back.round(slots[0].0 + 14, 12, 4, 4, 2, ink, 255);
        let name = focused.map_or("Finder", |i| TITLES[i]);
        s.back.text(f, Face::Semi, 13, slots[0].0 + slots[0].1 + 10, 5, name, t.text);
        for (n, label) in MENUS.iter().enumerate() {
            let (x, _) = slots[n + 1];
            s.back.text(f, Face::Regular, 13, x + 10, 5, label, if self.menu == Some(n + 1) { t.on_accent } else { t.text });
        }
        let (hour, minute) = clock::now();
        let when = format!("{}  {hour:02}:{minute:02}", clock::date());
        let ww = f.width(Face::Regular, 13, &when);
        s.back.text(f, Face::Regular, 13, sw - 14 - ww, 5, &when, t.text);
        s.back.icon(SEARCH, false, sw - ww - 44, 6, t.text);
        // Padlock.
        let px = sw - ww - 74;
        s.back.round(px + 2, 7, 8, 9, 4, t.text, 255);
        s.back.round(px + 4, 9, 4, 7, 2, t.line, 255);
        s.back.round(px, 13, 12, 9, 2, t.text, 255);
        // Dock
        let (left, tray) = (self.dock_left(s), self.dock_width());
        s.back.shadow(left, sh - 78, tray, 70, 18, 80);
        frosted(&mut s.back, &self.frost, left, sh - 78, tray, 70, 20);
        let mut label = None;
        for i in 0..APPS {
            let x = self.dock_x(s, i);
            // A newly opened app hops twice in the dock.
            let age = ticks().saturating_sub(self.bounce[i]) as i32;
            let hop = if self.bounce[i] != 0 && age < 66 && self.settings.motion { let p = age % 33; p * (33 - p) * (if age < 33 { 24 } else { 13 }) / 272 } else { 0 };
            let size = ICON + self.mag[i];
            let iy = sh - 17 - size - hop;
            s.back.image(ART[i], x, iy, size);
            if self.wins[i].open || self.wins[i].minimized { s.back.round(x + size / 2 - 2, sh - 14, 4, 4, 2, t.text, 255); }
            if self.my > sh - 78 && self.mx >= x - 4 && self.mx < x + size + 4 { label = Some((TITLES[i], x + size / 2, iy)); }
        }
        let (tx, size) = (self.trash_x(s), ICON + self.trash_mag);
        s.back.rect(tx - 13, sh - 66, 1, 46, t.muted);
        s.back.image(TRASH, tx, sh - 17 - size, size);
        if self.my > sh - 78 && self.mx >= tx - 4 && self.mx < tx + size + 4 { label = Some(("Trash", tx + size / 2, sh - 17 - size)); }
        if let Some((name, cx, top)) = label {
            let f = &mut self.fonts;
            let lw = f.width(Face::Regular, 13, name) + 20;
            s.back.round(cx - lw / 2, top - 38, lw, 26, 7, t.raised, 255);
            s.back.text(f, Face::Regular, 13, cx - lw / 2 + 10, top - 34, name, t.text);
        }
        let found = if self.spot_t > 0 { self.find(self.spotlight.as_deref().unwrap_or("")) } else { Vec::new() };
        let f = &mut self.fonts;
        if self.toast.2 > 0 {
            let x = sw - self.toast.2;
            s.back.shadow(x, 40, 288, 56, 16, 80);
            s.back.round(x, 40, 288, 56, 12, t.raised, 255);
            s.back.text(f, Face::Semi, 13, x + 14, 46, "NovaOS", t.accent);
            s.back.text(f, Face::Regular, 13, x + 14, 68, &self.toast.0.chars().take(38).collect::<String>(), t.text);
        }
        if self.spot_t > 0 {
            let p = ease(self.spot_t.min(STEPS));
            let query = self.spotlight.as_deref().unwrap_or("");
            let hits = matches(query);
                        let (x, y, h) = (sw / 2 - 220, lerp(110, 132, p), 58 + (hits.len() + found.len()) as i32 * 34);
            s.back.shadow(x, y, 440, h, 32, (p * 130 / 256) as u32);
            s.back.round(x, y, 440, h, 14, t.raised, (p * 255 / 256) as u32);
            s.back.icon(SEARCH, false, x + 18, y + 18, t.muted);
            let (text, color) = if query.is_empty() { ("Search apps and files", t.muted) } else { (query, t.text) };
            s.back.text(f, Face::Regular, 18, x + 44, y + 12, text, color);
            for (n, i) in hits.iter().enumerate() {
                let row = y + 50 + n as i32 * 34;
                if n == 0 { s.back.round(x + 8, row, 424, 32, 8, t.accent, 255); }
                let ink = if n == 0 { t.on_accent } else { t.text };
                s.back.image(ART[*i], x + 17, row + 5, 22);
                s.back.text(f, Face::Regular, 13, x + 46, row + 7, TITLES[*i], ink);
            }
            for (n, path) in found.iter().enumerate() {
                let row = y + 50 + (hits.len() + n) as i32 * 34;
                let first = hits.is_empty() && n == 0;
                if first { s.back.round(x + 8, row, 424, 32, 8, t.accent, 255); }
                let ink = if first { t.on_accent } else { t.text };
                s.back.icon(FILE, false, x + 20, row + 8, ink);
                s.back.text(f, Face::Regular, 13, x + 46, row + 7, path, ink);
            }
        }
        if let Some(m) = self.menu {
            let (x, _) = slots[m];
            let h = ITEMS[m].len() as i32 * ROW_H + 12;
            s.back.shadow(x, BAR_H + 2, MENU_W, h, 24, 110);
            s.back.round(x, BAR_H + 2, MENU_W, h, 10, t.raised, 250);
            for (n, (label, _)) in ITEMS[m].iter().enumerate() {
                let y = BAR_H + 8 + n as i32 * ROW_H;
                let on = (x..x + MENU_W).contains(&self.mx) && (y..y + ROW_H).contains(&self.my);
                if on { s.back.round(x + 6, y, MENU_W - 12, ROW_H, 6, t.accent, 255); }
                s.back.text(&mut self.fonts, Face::Regular, 13, x + 16, y + 4, label, if on { t.on_accent } else { t.text });
            }
        }
        if self.about {
            let (w, h) = (300, 250);
            let (x, y) = ((sw - w) / 2, (sh - h) / 2);
            s.back.shadow(x, y, w, h, 32, 130);
            s.back.round(x, y, w, h, 14, t.raised, 255);
            s.back.image(ART[3], x + w / 2 - 36, y + 22, 72);
            let (_, total, ..) = mem::stats();
            let lines = [(Face::Semi, 20, "NovaOS 0.11".to_string()), (Face::Regular, 13, "x86_64, own Rust kernel".to_string()),
                (Face::Regular, 13, format!("Memory for programs: {} MB", total / 1024 / 1024)),
                (Face::Regular, 13, format!("Storage: {} MB{}", fs::capacity() / 1024 / 1024, if fs::encrypted() { ", encrypted" } else { "" }))];
            for (n, (face, size, text)) in lines.iter().enumerate() {
                let tw = self.fonts.width(*face, *size, text);
                s.back.text(&mut self.fonts, *face, *size, x + (w - tw) / 2, y + 108 + n as i32 * 28 + if n > 0 { 4 } else { 0 }, text, if n == 0 { t.text } else { t.muted });
            }
        }
        if let Some(old) = &self.fade {
            let left = (self.faded_at + FADE).saturating_sub(ticks()) as u32;
            s.back.blit(old, (0, 0, s.w, s.h), 0, (left * 255 / FADE as u32).min(254));
        }
        if self.gate.mode == Mode::Open { self.unfaded = false; }
        if core::mem::take(&mut self.shoot) { self.save_shot(&s.back); }
        if self.magnify { self.zoom(s); } else { self.cursor(s, self.mx, self.my); }
    }

    /// Magnifier: the quarter of the screen around the pointer, at twice the size.
    fn zoom(&self, s: &mut Screen) {
        let (w, h) = (s.w, s.h);
        let ox = (self.mx - w / 4).clamp(0, w - w / 2);
        let oy = (self.my - h / 4).clamp(0, h - h / 2);
        let from = s.back.px.clone();
        for y in 0..h {
            for x in 0..w { s.back.px[(y * w + x) as usize] = from[((oy + y / 2) * w + ox + x / 2) as usize]; }
        }
        self.cursor(s, (self.mx - ox) * 2, (self.my - oy) * 2);
    }

    /// Pointer: a black arrow with a white rim.
    fn cursor(&self, s: &mut Screen, x: i32, y: i32) {
        for row in 0..17 {
            let width = if row < 12 { row + 1 } else { (17 - row) * 2 };
            s.back.rect(x, y + row, width + 1, 1, 0xffffff);
            if row > 1 && width > 2 && row < 16 { s.back.rect(x + 1, y + row, width - 1, 1, 0x111111); }
        }
    }
}
