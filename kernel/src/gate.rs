//! Setup, sign-in, lock and password screens.
use crate::{fs, gfx::{Canvas, Face, Fonts}, security::{self, User}, sched::TICKS, theme::Theme};
use alloc::{format, string::{String, ToString}};
use core::sync::atomic::Ordering;

#[derive(Clone, Copy, PartialEq)]
pub enum Mode { Open, Setup, Login, Locked, NewUser, ChangePassword, Unlock, SetDisk, Recovery, Backup }

pub enum Event { None, SignedIn(User), Unlocked, DiskOpened, Done(String), Restored(String) }

pub struct Gate { pub mode: Mode, pub recovering: bool, fields: [String; 3], at: usize, error: String, fails: u32, until: u64, target: String, admin: bool }

impl Gate {
    pub fn new() -> Self {
        let mode = if fs::locked() { Mode::Unlock } else { Self::start() };
        Gate { mode, recovering: false, fields: Default::default(), at: 0, error: String::new(), fails: 0, until: 0, target: String::new(), admin: false }
    }
    fn start() -> Mode { if security::users().is_empty() { Mode::Setup } else { Mode::Login } }
    pub fn show(&mut self, mode: Mode, target: &str, admin: bool) {
        self.mode = mode;
        self.fields = Default::default();
        self.at = 0;
        self.error.clear();
        self.target = target.to_string();
        self.admin = admin;
    }
    /// (label, hidden) for every field of this screen.
    fn layout(&self) -> &'static [(&'static str, bool)] {
        match self.mode {
            Mode::Setup => &[("User name", false), ("Password", true), ("Confirm password", true)],
            Mode::Login => &[("User name", false), ("Password", true)],
            Mode::Locked => &[("Password", true)],
            Mode::NewUser => &[("Password", true), ("Confirm password", true)],
            Mode::ChangePassword => &[("Current password", true), ("New password", true), ("Confirm new password", true)],
            Mode::Unlock => &[("Disk password", true)],
            Mode::SetDisk => &[("New disk password", true), ("Confirm disk password", true)],
            Mode::Recovery => &[("Administrator name", false), ("Administrator password", true), ("Type restore, rollback, erase or start", false)],
            Mode::Backup => &[("Backup password", true)],
            Mode::Open => &[],
        }
    }
    pub fn key(&mut self, c: u8) -> Event {
        let n = self.layout().len();
        if n == 0 { return Event::None; }
        match c {
            b'\t' => self.at = (self.at + 1) % n,
            8 => { self.fields[self.at].pop(); }
            0x1b if matches!(self.mode, Mode::NewUser | Mode::ChangePassword | Mode::SetDisk | Mode::Backup) && !self.recovering => self.show(Mode::Open, "", false),
            b'\n' if self.at + 1 < n => self.at += 1,
            b'\n' => return self.submit(),
            32..=126 if self.fields[self.at].len() < 64 => self.fields[self.at].push(c as char),
            _ => {}
        }
        Event::None
    }
    fn fail(&mut self, why: &str) -> Event {
        self.error = why.to_string();
        for (i, (_, hidden)) in self.layout().iter().enumerate() { if *hidden { self.fields[i].clear(); } }
        self.at = self.layout().iter().position(|f| f.1).unwrap_or(0);
        Event::None
    }
    fn submit(&mut self) -> Event {
        let now = TICKS.load(Ordering::Relaxed);
        if now < self.until { return self.fail("Too many attempts. Wait a few seconds."); }
        let [a, b, c] = self.fields.clone();
        match self.mode {
            Mode::Setup => {
                if let Err(e) = security::check_new(&a, &b, &c).and_then(|_| security::set(&a, &b, true)) { return self.fail(e); }
                security::audit(&a, "created the administrator account");
                match security::verify(&a, &b) { Some(u) => { self.show(Mode::Open, "", false); Event::SignedIn(u) } None => self.fail("Could not sign in.") }
            }
            Mode::Login | Mode::Locked => {
                let (name, password) = if self.mode == Mode::Login { (a, b) } else { (self.target.clone(), a) };
                match security::verify(&name, &password) {
                    Some(u) => {
                        let locked = self.mode == Mode::Locked;
                        self.fails = 0;
                        security::audit(&name, if locked { "unlocked the screen" } else { "signed in" });
                        self.show(Mode::Open, "", false);
                        if locked { Event::Unlocked } else { Event::SignedIn(u) }
                    }
                    None => {
                        self.fails += 1;
                        // After three misses, each further try waits longer (up to a minute).
                        if self.fails >= 3 { self.until = now + 100 * ((self.fails - 2) as u64 * 5).min(60); }
                        // Never log what was typed as a name: it may be a password in the wrong box.
                        let who = if security::users().iter().any(|u| u.name == name) { name.as_str() } else { "unknown user" };
                        security::audit(who, "failed to sign in");
                        self.fail("Wrong name or password.")
                    }
                }
            }
            Mode::NewUser => {
                let name = self.target.clone();
                if let Err(e) = security::check_new(&name, &a, &b).and_then(|_| security::set(&name, &a, self.admin)) { return self.fail(e); }
                self.show(Mode::Open, "", false);
                Event::Done(format!("account '{name}' saved"))
            }
            Mode::ChangePassword => {
                let name = self.target.clone();
                let Some(user) = security::verify(&name, &a) else { return self.fail("The current password is wrong.") };
                if let Err(e) = security::check_new(&name, &b, &c).and_then(|_| security::set(&name, &b, user.admin)) { return self.fail(e); }
                self.show(Mode::Open, "", false);
                Event::Done("password changed".to_string())
            }
            Mode::Unlock => {
                if !fs::unlock(&a) {
                    self.fails += 1;
                    if self.fails >= 3 { self.until = now + 100 * ((self.fails - 2) as u64 * 5).min(60); }
                    return self.fail("Wrong disk password.");
                }
                self.fails = 0;
                self.show(if self.recovering { Mode::Recovery } else { Self::start() }, "", false);
                Event::DiskOpened
            }
            Mode::SetDisk => {
                if a.len() < 8 { return self.fail("Use at least 8 characters."); }
                if a != b { return self.fail("The two passwords do not match."); }
                if let Err(e) = fs::encrypt(&a) { return self.fail(e); }
                self.show(Mode::Open, "", false);
                Event::Done("the disk is now encrypted".to_string())
            }
            Mode::Recovery => {
                // Changing the disk needs an administrator, unless no account can be read.
                if c != "start" && !security::users().is_empty() && !security::verify(&a, &b).is_some_and(|u| u.admin) {
                    self.fails += 1;
                    if self.fails >= 3 { self.until = now + 100 * ((self.fails - 2) as u64 * 5).min(60); }
                    return self.fail("An administrator name and password are needed.");
                }
                self.fails = 0;
                match c.as_str() {
                    "start" => { self.recovering = false; self.show(Self::start(), "", false); Event::DiskOpened }
                    "restore" => self.restore(None),
                    "rollback" => match fs::rollback() { Ok(()) => self.finish("went back to the previous save"), Err(e) => self.fail(e) },
                    "erase" => match fs::erase() { Ok(()) => self.finish("erased the disk"), Err(e) => self.fail(e) },
                    _ => self.fail("Type restore, rollback, erase or start."),
                }
            }
            Mode::Backup => self.restore(Some(&a)),
            Mode::Open => Event::None,
        }
    }
    /// Leaves recovery or the session and goes to sign-in on the new files.
    fn finish(&mut self, what: &str) -> Event {
        security::audit("recovery", what);
        let _ = fs::sync();
        self.recovering = false;
        self.show(Self::start(), "", false);
        Event::Restored(what.to_string())
    }
    pub fn restore(&mut self, password: Option<&str>) -> Event {
        match fs::restore(password) {
            fs::Restore::Done(n) => self.finish(&format!("restored {n} files from the backup disk")),
            fs::Restore::NeedsPassword => { self.show(Mode::Backup, "", false); Event::None }
            fs::Restore::Failed(e) => { if self.mode == Mode::Open { Event::Done(e.to_string()) } else { self.fail(e) } }
        }
    }
    pub fn draw(&self, s: &mut Canvas, f: &mut Fonts, t: &Theme) {
        let (title, sub) = match self.mode {
            Mode::Setup => ("Create the administrator account", String::from("This account manages NovaOS and its users.")),
            Mode::Login => ("Sign in to NovaOS", String::from("Enter your user name and password.")),
            Mode::Locked => ("Screen locked", format!("Signed in as {}", self.target)),
            Mode::NewUser => ("New account", format!("Choose a password for {}", self.target)),
            Mode::ChangePassword => ("Change password", format!("For {}. Press Esc to cancel.", self.target)),
            Mode::Unlock => ("Unlock NovaOS", String::from("This disk is encrypted.")),
            Mode::SetDisk => ("Encrypt the disk", String::from("If you forget this password, the files are lost.")),
            Mode::Recovery => ("NovaOS Recovery", String::from("restore: from backup disk. rollback: previous save.")),
            Mode::Backup => ("Restore from backup", String::from("This backup is encrypted.")),
            Mode::Open => return,
        };
        let n = self.layout().len() as i32;
        let (w, h) = (400, 190 + n * 62);
        let (x, y) = ((s.w - w) / 2, (s.h - h) / 2);
        s.shadow(x, y, w, h, 32, 130);
        s.round(x, y, w, h, 16, t.surface, 255);
        let center = |s: &mut Canvas, f: &mut Fonts, face, size, dy: i32, text: &str, color| {
            let tw = f.width(face, size, text);
            s.text(f, face, size, x + (w - tw) / 2, y + dy, text, color);
        };
        center(s, f, Face::Semi, 20, 24, title, t.text);
        center(s, f, Face::Regular, 13, 56, &sub, t.muted);
        for (i, (label, hidden)) in self.layout().iter().enumerate() {
            let fy = y + 88 + i as i32 * 62;
            s.text(f, Face::Regular, 11, x + 32, fy, label, t.muted);
            if i == self.at { s.round(x + 30, fy + 18, w - 60, 36, 10, t.accent, 255); }
            else { s.round(x + 30, fy + 18, w - 60, 36, 10, t.line, 255); }
            s.round(x + 32, fy + 20, w - 64, 32, 8, t.raised, 255);
            let shown = if *hidden { "\u{2022}".repeat(self.fields[i].len().min(30)) } else { self.fields[i].clone() };
            let used = s.text(f, Face::Regular, 15, x + 42, fy + 25, &shown, t.text);
            if i == self.at { s.rect(x + 43 + used, fy + 28, 2, 16, t.accent); }
        }
        let foot = y + 96 + n * 62;
        if !self.error.is_empty() { center(s, f, Face::Regular, 13, 96 + n * 62, &self.error, t.danger); }
        s.round(x + 32, foot + 30, w - 64, 36, 8, t.accent, 255);
        center(s, f, Face::Semi, 13, foot + 39 - y, if self.mode == Mode::Locked { "Unlock  (Enter)" } else { "Continue  (Enter)" }, t.on_accent);
    }
}
