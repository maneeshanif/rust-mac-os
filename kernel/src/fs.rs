//! A small flat file system: lives in RAM, saved to disk as one image.
//! It never writes to a disk that does not already carry its magic, unless formatted.
use crate::{disk, io::Lock};
use alloc::{collections::BTreeMap, string::{String, ToString}, vec::Vec};

const MAGIC: &[u8; 8] = b"NOVAFS01";
const LIMIT: usize = 1024 * 1024;

struct Fs { files: BTreeMap<String, Vec<u8>>, dirty: bool, mounted: bool }
static FS: Lock<Fs> = Lock::new(Fs { files: BTreeMap::new(), dirty: false, mounted: false });

fn take<'a>(d: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    if d.len() < n { return None; }
    let (a, b) = d.split_at(n);
    *d = b;
    Some(a)
}

fn load() -> Option<BTreeMap<String, Vec<u8>>> {
    let mut s = [0; 512];
    disk::read(0, &mut s).ok()?;
    if &s[..8] != MAGIC { return None; }
    let len = u32::from_le_bytes(s[8..12].try_into().ok()?) as usize;
    if len > LIMIT { return None; }
    let mut data = Vec::with_capacity(len + 512);
    for i in 0..len.div_ceil(512) {
        disk::read(1 + i as u32, &mut s).ok()?;
        data.extend_from_slice(&s);
    }
    let mut d = data.get(..len)?;
    let mut files = BTreeMap::new();
    while !d.is_empty() {
        let n = u16::from_le_bytes(take(&mut d, 2)?.try_into().ok()?) as usize;
        let name = core::str::from_utf8(take(&mut d, n)?).ok()?.to_string();
        let n = u32::from_le_bytes(take(&mut d, 4)?.try_into().ok()?) as usize;
        files.insert(name, take(&mut d, n)?.to_vec());
    }
    Some(files)
}

fn store(files: &BTreeMap<String, Vec<u8>>) -> Result<(), &'static str> {
    let mut data = Vec::new();
    for (name, body) in files {
        data.extend_from_slice(&(name.len() as u16).to_le_bytes());
        data.extend_from_slice(name.as_bytes());
        data.extend_from_slice(&(body.len() as u32).to_le_bytes());
        data.extend_from_slice(body);
    }
    if data.len() > LIMIT { return Err("file system full"); }
    for (i, chunk) in data.chunks(512).enumerate() {
        let mut s = [0; 512];
        s[..chunk.len()].copy_from_slice(chunk);
        disk::write(1 + i as u32, &s)?;
    }
    let mut head = [0; 512];
    head[..8].copy_from_slice(MAGIC);
    head[8..12].copy_from_slice(&(data.len() as u32).to_le_bytes());
    disk::write(0, &head)
}

pub fn mount() -> bool {
    let found = load();
    FS.with(|f| match found {
        Some(files) => { f.files = files; f.mounted = true; true }
        None => {
            f.files.insert("welcome.txt".into(), b"Welcome to NovaOS. Type 'help' in Terminal.".to_vec());
            false
        }
    })
}
pub fn format() -> Result<(), &'static str> {
    FS.with(|f| { store(&f.files)?; f.mounted = true; f.dirty = false; Ok(()) })
}
pub fn sync() -> Result<(), &'static str> {
    FS.with(|f| {
        if !f.mounted { return Err("disk not formatted for NovaOS (run: format yes)"); }
        store(&f.files)?;
        f.dirty = false;
        Ok(())
    })
}
pub fn autosave() {
    if FS.with(|f| f.mounted && f.dirty) { let _ = sync(); }
}
/// Entries directly inside `dir` ("" is the root). Folder names end in '/'.
pub fn list(dir: &str) -> Vec<(String, usize)> {
    let prefix = if dir.is_empty() { String::new() } else { alloc::format!("{dir}/") };
    FS.with(|f| {
        let mut out: BTreeMap<String, usize> = BTreeMap::new();
        for (name, data) in &f.files {
            let Some(rest) = name.strip_prefix(&prefix) else { continue };
            match rest.split_once('/') {
                Some((folder, _)) => { out.entry(alloc::format!("{folder}/")).or_insert(0); }
                None if !rest.is_empty() => { out.insert(rest.to_string(), data.len()); }
                None => {}
            }
        }
        out.into_iter().collect()
    })
}
pub fn is_dir(dir: &str) -> bool {
    dir.is_empty() || FS.with(|f| f.files.keys().any(|k| k.strip_prefix(dir).is_some_and(|r| r.starts_with('/'))))
}
pub fn mkdir(dir: &str) -> Result<(), &'static str> {
    if read(dir).is_some() { return Err("a file has that name"); }
    write(&alloc::format!("{dir}/"), b"")
}
pub fn read(name: &str) -> Option<Vec<u8>> { FS.with(|f| f.files.get(name).cloned()) }
pub fn write(name: &str, data: &[u8]) -> Result<(), &'static str> {
    if name.is_empty() || name.len() > 64 { return Err("name must be 1-64 characters"); }
    FS.with(|f| {
        let total: usize = f.files.iter().filter(|(n, _)| n.as_str() != name).map(|(n, d)| n.len() + d.len() + 6).sum();
        if total + name.len() + data.len() + 6 > LIMIT { return Err("file system full"); }
        f.files.insert(name.into(), data.to_vec());
        f.dirty = true;
        Ok(())
    })
}
pub fn remove(name: &str) -> bool {
    FS.with(|f| { let gone = f.files.remove(name).is_some(); f.dirty |= gone; gone })
}
