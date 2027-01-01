//! The Files app: browse, create, rename, copy, move, delete and view.
use crate::{fs, gfx::{mix, Canvas, Face, Fonts, CHEVRON, FILE}, perm, security, theme::Theme};
use alloc::{format, string::{String, ToString}, vec::Vec};

const ROW: i32 = 30;
const TOP: i32 = 72;
const BAR: i32 = 44;
const SIDE: i32 = 140;
const BUTTONS: [(&str, u8); 7] = [("New file", b'n'), ("Folder", b'f'), ("Rename", b'r'), ("Copy", b'c'), ("Cut", b'x'), ("Paste", b'v'), ("Delete", b'd')];

/// In the Trash there is nothing to paste into, so that button restores instead.
fn button(i: usize, in_trash: bool) -> Option<(&'static str, u8)> {
    if in_trash && i == 5 { Some(("Restore", b'o')) } else { BUTTONS.get(i).copied() }
}

#[derive(Clone, Copy)]
enum Ask { File, Folder, Rename }

pub enum Act { None, Edit(String) }

#[derive(Default)]
pub struct Files {
    pub dir: String,
    sel: usize,
    top: usize,
    prompt: Option<(Ask, String)>,
    /// A copied or cut path, and whether it was cut. Folders end without '/'.
    clip: Option<(String, bool)>,
    pub viewing: Option<String>,
    status: String,
    /// The prompt still shows the old name, which the first keystroke replaces.
    fresh: bool,
}

fn join(dir: &str, name: &str) -> String { if dir.is_empty() { name.to_string() } else { format!("{dir}/{name}") } }
fn leaf(path: &str) -> &str { path.rsplit('/').next().unwrap_or(path) }
fn parent(path: &str) -> &str { path.rfind('/').map_or("", |i| &path[..i]) }
fn exists(path: &str) -> bool { fs::read(path).is_some() || fs::is_dir(path) }
/// The file itself, or every file inside the folder.
fn contents(path: &str) -> Vec<String> { if fs::read(path).is_some() { alloc::vec![path.to_string()] } else { fs::under(path) } }
/// Account folders and the top-level ones stay where they are.
fn fixed(path: &str) -> bool { matches!(path, "" | "home" | "system") || parent(path) == "home" }

fn good_name(name: &str) -> Result<(), &'static str> {
    if name.is_empty() || name.len() > 32 || name.starts_with('.') || name.contains(['/', '~', '|', '>', ' ']) {
        return Err("Use 1-32 characters: no spaces or / ~ | >, no leading dot.");
    }
    Ok(())
}

/// Copies a file or folder tree; with `cut` the originals are removed afterwards.
fn transfer(user: &str, admin: bool, from: &str, to: &str, cut: bool) -> Result<(), &'static str> {
    if to == from || to.starts_with(&format!("{from}/")) { return Err("A folder cannot go inside itself."); }
    if cut && fixed(from) { return Err("That folder cannot be moved."); }
    let all = contents(from);
    if all.is_empty() { return Err("It no longer exists."); }
    let pairs: Vec<(String, String)> = all.into_iter().map(|p| { let dest = format!("{to}{}", &p[from.len()..]); (p, dest) }).collect();
    // Check everything before changing anything.
    for (src, dest) in &pairs {
        if !perm::may(user, admin, src, cut) || !perm::may(user, admin, dest, true) { return Err("Permission denied."); }
        // Folder markers end in '/', which `write` counts in the length limit.
        if dest.len() > 64 { return Err("The path would be too long."); }
    }
    let mut made = Vec::new();
    for (src, dest) in &pairs {
        if let Err(e) = fs::write(dest, &fs::read(src).unwrap_or_default()) {
            for d in made { fs::remove(d); }
            return Err(e);
        }
        made.push(dest);
    }
    if cut { for (src, _) in &pairs { fs::remove(src); } }
    Ok(())
}

impl Files {
    fn items(&self, user: &str, admin: bool) -> Vec<(String, usize)> {
        if perm::may(user, admin, &self.dir, false) { fs::list(&self.dir).into_iter().filter(|(n, _)| !n.starts_with('.')).collect() } else { Vec::new() }
    }
    fn selected(&self, user: &str, admin: bool) -> Option<String> {
        self.items(user, admin).get(self.sel).map(|(n, _)| join(&self.dir, n.trim_end_matches('/')))
    }
    pub fn go(&mut self, dir: String) {
        self.dir = dir;
        self.sel = 0;
        self.top = 0;
        self.viewing = None;
        self.prompt = None;
        self.status.clear();
    }
    /// Shows one file, with its folder selected behind it.
    pub fn reveal(&mut self, path: &str, user: &str, admin: bool) {
        self.go(parent(path).to_string());
        self.sel = self.items(user, admin).iter().position(|(n, _)| n == leaf(path)).unwrap_or(0);
        self.viewing = Some(path.to_string());
    }
    pub fn step(&mut self, by: i32, user: &str, admin: bool) {
        let n = self.items(user, admin).len() as i32;
        self.sel = (self.sel as i32 + by).clamp(0, (n - 1).max(0)) as usize;
    }

    fn open(&mut self, user: &str, admin: bool) {
        let Some(path) = self.selected(user, admin) else { return };
        if !perm::may(user, admin, &path, false) { self.status = "Permission denied.".to_string(); }
        else if fs::read(&path).is_some() { self.viewing = Some(path); }
        else { self.go(path); }
    }

    fn delete(&mut self, user: &str, admin: bool) -> Result<(), &'static str> {
        let path = self.selected(user, admin).ok_or("Select something first.")?;
        if fixed(&path) { return Err("That folder cannot be deleted."); }
        let all = contents(&path);
        let trash = format!("home/{user}/.trash");
        let forever = path.starts_with(&trash);
        for p in &all {
            if !perm::may(user, admin, p, true) { return Err("Permission denied."); }
            if !forever && trash.len() + 1 + p.len() > 64 { return Err("Path too long for Trash; use rm -f in Terminal."); }
        }
        if !forever {
            let mut made: Vec<String> = Vec::new();
            // Folder markers are not kept: restoring a file brings its folder back.
            for p in all.iter().filter(|p| !p.ends_with('/')) {
                let to = format!("{trash}/{}", p.replace('/', "~"));
                if let Err(e) = fs::write(&to, &fs::read(p).unwrap_or_default()) {
                    for m in &made { fs::remove(m); }
                    return Err(e);
                }
                made.push(to);
            }
        }
        for p in &all { fs::remove(p); }
        security::audit(user, &format!("{} {path}", if forever { "deleted" } else { "moved to Trash" }));
        self.status = if forever { "Deleted." } else { "Moved to Trash." }.to_string();
        self.sel = self.sel.saturating_sub(1);
        Ok(())
    }

    fn paste(&mut self, user: &str, admin: bool) -> Result<(), &'static str> {
        let (from, cut) = self.clip.clone().ok_or("Nothing to paste.")?;
        let name = leaf(&from);
        let (stem, ext) = match name.rfind('.') { Some(i) if i > 0 => name.split_at(i), _ => (name, "") };
        let mut to = join(&self.dir, name);
        if cut && to == from { return Err("It is already here."); }
        let mut n = 2;
        while exists(&to) { to = join(&self.dir, &format!("{stem}-{n}{ext}")); n += 1; }
        transfer(user, admin, &from, &to, cut)?;
        if cut { self.clip = None; }
        self.status = format!("Pasted {}.", leaf(&to));
        Ok(())
    }

    fn finish(&mut self, ask: Ask, name: &str, user: &str, admin: bool) -> Result<(), &'static str> {
        good_name(name)?;
        let to = join(&self.dir, name);
        if exists(&to) { return Err("That name is already used."); }
        if !perm::may(user, admin, &to, true) { return Err("Permission denied."); }
        match ask {
            Ask::File => fs::write(&to, b"")?,
            Ask::Folder => fs::mkdir(&to)?,
            Ask::Rename => {
                let from = self.selected(user, admin).ok_or("Select something first.")?;
                transfer(user, admin, &from, &to, true)?;
            }
        }
        self.sel = self.items(user, admin).iter().position(|(n, _)| n.trim_end_matches('/') == name).unwrap_or(0);
        Ok(())
    }

    /// Moves a Trash entry back to where it was deleted from.
    fn put_back(&mut self, user: &str, admin: bool) -> Result<(), &'static str> {
        if self.dir != format!("home/{user}/.trash") { return Err("Open the Trash first."); }
        let from = self.selected(user, admin).ok_or("Select something first.")?;
        // A deleted file or folder is stored under its old path with '~' for '/'.
        let to = leaf(&from).replace('~', "/");
        if exists(&to) { return Err("Something with that name is there again."); }
        if !perm::may(user, admin, &to, true) { return Err("Permission denied."); }
        transfer(user, admin, &from, &to, true)?;
        security::audit(user, &format!("restored {to}"));
        self.status = format!("Restored to {to}");
        Ok(())
    }

    fn command(&mut self, c: u8, user: &str, admin: bool) {
        self.status.clear();
        let picked = self.selected(user, admin);
        let done = match c {
            b'n' => { self.fresh = false; self.prompt = Some((Ask::File, String::new())); Ok(()) }
            b'f' => { self.fresh = false; self.prompt = Some((Ask::Folder, String::new())); Ok(()) }
            b'r' => match picked { Some(p) => { self.prompt = Some((Ask::Rename, leaf(&p).to_string())); self.fresh = true; Ok(()) } None => Err("Select something first.") },
            b'c' | b'x' => match picked {
                Some(p) => {
                    self.status = format!("{} {}. Open a folder and press Paste.", if c == b'x' { "Cut" } else { "Copied" }, leaf(&p));
                    self.clip = Some((p, c == b'x'));
                    Ok(())
                }
                None => Err("Select something first."),
            },
            b'v' => self.paste(user, admin),
            b'd' => self.delete(user, admin),
            b'o' => self.put_back(user, admin),
            _ => Ok(()),
        };
        if let Err(e) = done { self.status = e.to_string(); }
    }

    pub fn key(&mut self, c: u8, user: &str, admin: bool) -> Act {
        if let Some((ask, text)) = self.prompt.as_mut() {
            match c {
                0x1b => self.prompt = None,
                8 => { self.fresh = false; text.pop(); }
                32..=126 if self.fresh || text.len() < 32 => { if core::mem::take(&mut self.fresh) { text.clear(); } text.push(c as char) }
                b'\n' => {
                    let (ask, text) = (*ask, text.clone());
                    match self.finish(ask, &text, user, admin) { Ok(()) => { self.prompt = None; self.status.clear(); } Err(e) => self.status = e.to_string() }
                }
                _ => {}
            }
            return Act::None;
        }
        if let Some(path) = &self.viewing {
            if c == b'e' && !path.ends_with(".bmp") { return Act::Edit(path.clone()); }
            if c == 8 || c == 0x1b { self.viewing = None; }
            return Act::None;
        }
        match c {
            b'\n' => self.open(user, admin),
            8 => { let up = parent(&self.dir).to_string(); self.go(up) }
            _ => self.command(c.to_ascii_lowercase(), user, admin),
        }
        Act::None
    }

    pub fn click(&mut self, cx: i32, cy: i32, w: i32, h: i32, user: &str, admin: bool) -> Act {
        if cx < SIDE {
            let home = format!("home/{user}");
            match (cy - 68) / 32 {
                0 => self.go(String::new()),
                1 => self.go(home),
                2 => self.go(format!("{home}/shots")),
                3 => self.go(format!("{home}/.trash")),
                _ => {}
            }
        } else if let Some(path) = &self.viewing {
            if cy < TOP {
                if cx > w - 80 && !path.ends_with(".bmp") { return Act::Edit(path.clone()); }
                self.viewing = None;
            }
        } else if cy >= h - BAR {
            if self.prompt.is_none() {
                let bw = (w - SIDE - 16) / BUTTONS.len() as i32;
                if let Some((_, key)) = button(((cx - SIDE - 8) / bw.max(1)) as usize, self.dir.ends_with("/.trash")) { self.command(key, user, admin); }
            }
        } else if cy < TOP {
            let up = parent(&self.dir).to_string();
            self.go(up);
        } else {
            let row = self.top + ((cy - TOP) / ROW) as usize;
            if row < self.items(user, admin).len() {
                if row == self.sel { self.open(user, admin); } else { self.sel = row; self.status.clear(); }
            }
        }
        Act::None
    }

    pub fn draw(&mut self, c: &mut Canvas, f: &mut Fonts, t: &Theme, title: i32, user: &str, admin: bool) {
        let (w, h) = (c.w, c.h);
        c.rect(0, title, SIDE, h - title, t.side);
        c.text(f, Face::Semi, 11, 16, title + 12, "Places", t.muted);
        let home = format!("home/{user}");
        let places = [("Nova Disk", String::new()), ("Home", home.clone()), ("Screenshots", format!("{home}/shots")), ("Trash", format!("{home}/.trash"))];
        for (i, (label, dir)) in places.iter().enumerate() {
            let y = 68 + i as i32 * 32;
            if *dir == self.dir { c.round(8, y, 124, 28, 6, mix(t.side, t.accent, 45), 255); }
            c.icon(1, false, 16, y + 6, t.accent);
            c.text(f, Face::Regular, 13, 40, y + 5, label, t.text);
        }
        let used = format!("{} of {} KB used", fs::used() / 1024, fs::capacity() / 1024);
        c.text(f, Face::Regular, 11, 12, h - 24, &used, t.muted);

        if let Some(path) = &self.viewing {
            c.text(f, Face::Semi, 13, 156, title + 10, &format!("\u{2190}  {}", leaf(path)), t.accent);
            let data = if perm::may(user, admin, path, false) { fs::read(path).unwrap_or_default() } else { Vec::new() };
            if path.ends_with(".bmp") {
                if let Some(image) = bitmap(&data) {
                    let scale = ((w - SIDE - 24) * 1000 / image.w).min((h - TOP - 12) * 1000 / image.h).min(1000);
                    c.blit(&image, (SIDE + 12, TOP, image.w * scale / 1000, image.h * scale / 1000), 6, 255);
                } else { c.text(f, Face::Regular, 13, 156, 88, "This picture cannot be shown.", t.muted); }
                return;
            }
            c.text(f, Face::Semi, 13, w - 60, title + 10, "Edit", t.accent);
            let width = ((w - 180) / 8).max(8) as usize;
            let text = String::from_utf8_lossy(&data);
            let lines = text.lines().flat_map(|l| {
                let chars: Vec<char> = l.chars().collect();
                if chars.is_empty() { alloc::vec![String::new()] } else { chars.chunks(width).map(|p| p.iter().collect()).collect() }
            });
            for (n, l) in lines.take(((h - 80) / 19).max(1) as usize).enumerate() { c.text(f, Face::Mono, 13, 156, TOP + n as i32 * 19, &l, t.text); }
            return;
        }
        let here = if self.dir.is_empty() { "Nova Disk".to_string() } else { format!("\u{2190}  {}", self.dir) };
        c.text(f, Face::Semi, 13, 156, title + 10, &here, t.text);
        c.rect(SIDE, TOP - 1, w - SIDE, 1, t.line);
        let items = self.items(user, admin);
        let rows = ((h - TOP - BAR - 18) / ROW).max(1) as usize;
        self.sel = self.sel.min(items.len().saturating_sub(1));
        if self.sel < self.top { self.top = self.sel; }
        if self.sel >= self.top + rows { self.top = self.sel + 1 - rows; }
        if items.is_empty() { c.text(f, Face::Regular, 13, 156, 88, "This folder is empty.", t.muted); }
        for (n, (name, len)) in items.iter().skip(self.top).take(rows).enumerate() {
            let y = TOP + n as i32 * ROW;
            let picked = self.top + n == self.sel;
            if picked { c.round(SIDE + 4, y + 1, w - SIDE - 8, ROW - 2, 6, t.accent, 255); }
            let (ink, soft) = if picked { (t.on_accent, t.on_accent) } else { (t.text, t.muted) };
            let folder = name.ends_with('/');
            c.icon(if folder { 1 } else { FILE }, false, 156, y + 7, if folder && !picked { t.accent } else { soft });
            c.text(f, Face::Regular, 13, 182, y + 6, name.trim_end_matches('/'), ink);
            if folder { c.icon(CHEVRON, false, w - 30, y + 7, soft); }
            else {
                let size = format!("{len} B");
                let sw = f.width(Face::Regular, 13, &size);
                c.text(f, Face::Regular, 13, w - 16 - sw, y + 6, &size, soft);
            }
        }
        c.rect(SIDE, h - BAR, w - SIDE, 1, t.line);
        if !self.status.is_empty() { c.text(f, Face::Regular, 11, SIDE + 12, h - BAR - 18, &self.status, t.muted); }
        if let Some((ask, text)) = &self.prompt {
            let label = match ask { Ask::File => "New file name:", Ask::Folder => "New folder name:", Ask::Rename => "Rename to:" };
            let used = c.text(f, Face::Semi, 13, SIDE + 12, h - 31, label, t.muted);
            let x = SIDE + 20 + used;
            c.round(x, h - 37, (w - x - 12).max(40), 30, 6, t.raised, 255);
            let m = c.text(f, Face::Regular, 13, x + 8, h - 31, text, t.text);
            c.rect(x + 9 + m, h - 30, 2, 15, t.accent);
        } else {
            let bw = (w - SIDE - 16) / BUTTONS.len() as i32;
            for (i, (label, _)) in (0..BUTTONS.len()).filter_map(|i| button(i, self.dir.ends_with("/.trash"))).enumerate() {
                let x = SIDE + 8 + i as i32 * bw;
                c.round(x + 2, h - 36, bw - 4, 28, 6, t.raised, 255);
                let tw = f.width(Face::Regular, 11, label);
                c.text(f, Face::Regular, 11, x + (bw - tw) / 2, h - 30, label, t.text);
            }
        }
    }
}

/// Reads the 24-bit bitmaps that screenshots are saved as.
fn bitmap(d: &[u8]) -> Option<Canvas> {
    let int = |at: usize| Some(i32::from_le_bytes(d.get(at..at + 4)?.try_into().ok()?));
    let (w, h) = (int(18)?, int(22)?);
    if d.get(..2)? != b"BM" || d.get(28) != Some(&24) || !(1..=2048).contains(&w) || !(1..=2048).contains(&h) { return None; }
    let row = ((w * 3 + 3) & !3) as usize;
    let pixels = d.get(54..54 + row * h as usize)?;
    let mut c = Canvas::new(w, h);
    for y in 0..h as usize {
        for x in 0..w as usize {
            let o = (h as usize - 1 - y) * row + x * 3;
            c.px[y * w as usize + x] = u32::from_le_bytes([pixels[o], pixels[o + 1], pixels[o + 2], 0]);
        }
    }
    Some(c)
}

/// Encodes the screen at half size.
pub fn snapshot(screen: &Canvas) -> Vec<u8> {
    let (w, h) = (screen.w / 2, screen.h / 2);
    let row = ((w * 3 + 3) & !3) as usize;
    let mut out = alloc::vec![0u8; 54 + row * h as usize];
    out[..2].copy_from_slice(b"BM");
    let total = out.len() as u32;
    for (at, v) in [(2, total), (10, 54), (14, 40), (18, w as u32), (22, h as u32)] { out[at..at + 4].copy_from_slice(&v.to_le_bytes()); }
    out[26] = 1;
    out[28] = 24;
    for y in 0..h {
        for x in 0..w {
            let px = screen.px[((y * 2) * screen.w + x * 2) as usize];
            let o = 54 + (h - 1 - y) as usize * row + x as usize * 3;
            out[o..o + 3].copy_from_slice(&px.to_le_bytes()[..3]);
        }
    }
    out
}
