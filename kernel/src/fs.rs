//! A small flat file system: lives in RAM, saved to disk as one image.
//! It never writes to a disk that does not already carry its magic, unless formatted.
use crate::{disk, io::Lock};
use alloc::{collections::BTreeMap, string::{String, ToString}, vec::Vec};

const MAGIC: &[u8; 8] = b"NOVAFS02";
const LIMIT: usize = 1024 * 1024;

struct Fs { files: BTreeMap<String, Vec<u8>>, dirty: bool, mounted: bool }
static FS: Lock<Fs> = Lock::new(Fs { files: BTreeMap::new(), dirty: false, mounted: false });

fn take<'a>(d: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    if d.len() < n { return None; }
    let (a, b) = d.split_at(n);
    *d = b;
    Some(a)
}

/// The disk holds two copies. A save overwrites only the older one and writes its
/// header last, so losing power during a save leaves the previous copy usable.
const SLOT: u32 = 1 + (LIMIT / 512) as u32;
static SEQ: Lock<u64> = Lock::new(0);

fn checksum(data: &[u8]) -> u64 { data.iter().fold(0xcbf2_9ce4_8422_2325, |h, &b| (h ^ b as u64).wrapping_mul(0x100_0000_01b3)) }

fn parse(mut d: &[u8]) -> Option<BTreeMap<String, Vec<u8>>> {
    let mut files = BTreeMap::new();
    while !d.is_empty() {
        let n = u16::from_le_bytes(take(&mut d, 2)?.try_into().ok()?) as usize;
        let name = core::str::from_utf8(take(&mut d, n)?).ok()?.to_string();
        let n = u32::from_le_bytes(take(&mut d, 4)?.try_into().ok()?) as usize;
        files.insert(name, take(&mut d, n)?.to_vec());
    }
    Some(files)
}

/// Reads one slot: its sequence number and files, or None if missing or damaged.
fn slot(at: u32) -> Option<(u64, BTreeMap<String, Vec<u8>>)> {
    let mut s = [0; 512];
    disk::read(at, &mut s).ok()?;
    // NOVAFS01 is the old single-copy layout (first slot only, no checksum).
    let old = &s[..8] == b"NOVAFS01" && at == 0;
    if &s[..8] != MAGIC && !old { return None; }
    let len = u32::from_le_bytes(s[8..12].try_into().ok()?) as usize;
    if len > LIMIT { return None; }
    let seq = if old { 0 } else { u64::from_le_bytes(s[12..20].try_into().ok()?) };
    let sum = u64::from_le_bytes(s[20..28].try_into().ok()?);
    let mut data = Vec::with_capacity(len + 512);
    for i in 0..len.div_ceil(512) {
        disk::read(at + 1 + i as u32, &mut s).ok()?;
        data.extend_from_slice(&s);
    }
    data.truncate(len);
    if !old && checksum(&data) != sum { return None; }
    Some((seq, parse(&data)?))
}

fn load() -> Option<BTreeMap<String, Vec<u8>>> {
    let best = [slot(0), slot(SLOT)].into_iter().flatten().max_by_key(|s| s.0)?;
    SEQ.with(|q| *q = best.0);
    Some(best.1)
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
    let seq = SEQ.with(|q| *q) + 1;
    // Odd saves go to the second slot, so an old-layout copy survives the first save.
    let at = if seq % 2 == 1 { SLOT } else { 0 };
    for (i, chunk) in data.chunks(512).enumerate() {
        let mut s = [0; 512];
        s[..chunk.len()].copy_from_slice(chunk);
        disk::write(at + 1 + i as u32, &s)?;
    }
    let mut head = [0; 512];
    head[..8].copy_from_slice(MAGIC);
    head[8..12].copy_from_slice(&(data.len() as u32).to_le_bytes());
    head[12..20].copy_from_slice(&seq.to_le_bytes());
    head[20..28].copy_from_slice(&checksum(&data).to_le_bytes());
    disk::write(at, &head)?;
    SEQ.with(|q| *q = seq);
    Ok(())
}

/// Formats only a disk whose first sector is all zeros, so nothing of anyone's is erased.
pub fn format_if_blank() {
    let mut s = [0; 512];
    let blank = |at: u32, s: &mut [u8; 512]| disk::read(at, s).is_ok() && s.iter().all(|&b| b == 0);
    // Some formats leave the first sectors empty, so look well past them and at the second slot.
    if !FS.with(|f| f.mounted) && (0..128).chain([SLOT]).all(|at| blank(at, &mut s)) { let _ = format(); }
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
