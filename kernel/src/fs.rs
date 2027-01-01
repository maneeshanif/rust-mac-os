//! A small flat file system: lives in RAM, saved to disk as one image.
//! It never writes to a disk that does not already carry its magic, unless formatted.
use crate::{disk, io::Lock};
use alloc::{collections::BTreeMap, string::{String, ToString}, vec::Vec};
use chacha20poly1305::{aead::{AeadInPlace, KeyInit}, Tag, XChaCha20Poly1305, XNonce};
use sha2::{Digest, Sha256};

const MAGIC: &[u8; 8] = b"NOVAFS03";
const BIG: usize = 8 * 1024 * 1024;
const SMALL: usize = 1024 * 1024;
/// Where 0.4 to 0.7 kept the second copy.
const LEGACY: u32 = 1 + (SMALL / 512) as u32;
const ROUNDS: u32 = 60_000;

struct Fs { files: BTreeMap<String, Vec<u8>>, dirty: bool, mounted: bool }
static FS: Lock<Fs> = Lock::new(Fs { files: BTreeMap::new(), dirty: false, mounted: false });
/// Sequence number and start sector of the newest copy.
static CURRENT: Lock<(u64, u32)> = Lock::new((0, u32::MAX));
/// Disk encryption key and its salt; None while the disk is not encrypted (or still locked).
static KEY: Lock<Option<([u8; 32], [u8; 16])>> = Lock::new(None);
static LOCKED: Lock<bool> = Lock::new(false);
static CAPACITY: Lock<usize> = Lock::new(SMALL);

pub fn capacity() -> usize { CAPACITY.with(|c| *c) }
pub fn encrypted() -> bool { KEY.with(|k| k.is_some()) }
/// True while an encrypted disk is waiting for its password.
pub fn locked() -> bool { LOCKED.with(|l| *l) }

/// The disk holds two copies. A save overwrites only the older one and writes its
/// header last, so losing power during a save leaves the previous copy usable.
fn second() -> u32 { 1 + (capacity() / 512) as u32 }

fn take<'a>(d: &mut &'a [u8], n: usize) -> Option<&'a [u8]> {
    if d.len() < n { return None; }
    let (a, b) = d.split_at(n);
    *d = b;
    Some(a)
}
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

/// Header: magic 0..8, length 8..12, sequence 12..20, checksum 20..28,
/// encrypted flag 28, salt 29..45, nonce 45..69. Bytes 0..45 are authenticated.
fn header(at: u32) -> Option<[u8; 512]> {
    let mut s = [0; 512];
    disk::read(at, &mut s).ok()?;
    let known = &s[..8] == MAGIC || &s[..8] == b"NOVAFS02" || (&s[..8] == b"NOVAFS01" && at == 0);
    known.then_some(s)
}
fn sequence(h: &[u8; 512]) -> u64 {
    if &h[..8] == b"NOVAFS01" { 0 } else { u64::from_le_bytes(h[12..20].try_into().unwrap()) }
}

/// Start sectors of every copy on the disk, newest first.
fn copies() -> Vec<(u32, [u8; 512])> {
    let mut found: Vec<(u32, [u8; 512])> = [0, second()].iter().filter_map(|&at| header(at).map(|h| (at, h))).collect();
    // Once a current-format copy exists, never look inside the old location: it is
    // then ordinary file data, which could be made to look like a header.
    if second() != LEGACY && !found.iter().any(|(_, h)| &h[..8] == MAGIC) {
        if let Some(h) = header(LEGACY) { found.push((LEGACY, h)); }
    }
    found.sort_by_key(|(_, h)| core::cmp::Reverse(sequence(h)));
    found
}

/// Reads and checks one copy's bytes, still encrypted if it is.
fn body(at: u32, h: &[u8; 512]) -> Option<Vec<u8>> {
    let len = u32::from_le_bytes(h[8..12].try_into().ok()?) as usize;
    if len > capacity() + 16 { return None; }
    let mut data = Vec::with_capacity(len + 512);
    let mut s = [0; 512];
    for i in 0..len.div_ceil(512) {
        disk::read(at + 1 + i as u32, &mut s).ok()?;
        data.extend_from_slice(&s);
    }
    data.truncate(len);
    if &h[..8] != b"NOVAFS01" && checksum(&data) != u64::from_le_bytes(h[20..28].try_into().ok()?) { return None; }
    Some(data)
}

fn derive(password: &str, salt: &[u8]) -> [u8; 32] {
    let mut key = [0; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(password.as_bytes(), salt, ROUNDS, &mut key);
    key
}
/// Unique bytes without a hardware random source: the cycle counter plus the data itself,
/// so a repeated value can only ever go with identical data.
fn unique(parts: &[&[u8]]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(unsafe { core::arch::x86_64::_rdtsc() }.to_le_bytes());
    for p in parts { h.update(p); }
    h.finalize().into()
}

fn serialize(files: &BTreeMap<String, Vec<u8>>) -> Result<Vec<u8>, &'static str> {
    let size: usize = files.iter().map(|(n, b)| n.len() + b.len() + 6).sum();
    if size > capacity() { return Err("file system full"); }
    let mut data = Vec::with_capacity(size + 16);
    for (name, body) in files {
        data.extend_from_slice(&(name.len() as u16).to_le_bytes());
        data.extend_from_slice(name.as_bytes());
        data.extend_from_slice(&(body.len() as u32).to_le_bytes());
        data.extend_from_slice(body);
    }
    Ok(data)
}

/// Encrypts `data` if the disk is encrypted and builds its header.
fn seal(magic: &[u8; 8], seq: u64, data: &mut Vec<u8>) -> Result<[u8; 512], &'static str> {
    let mut head = [0; 512];
    head[..8].copy_from_slice(magic);
    head[12..20].copy_from_slice(&seq.to_le_bytes());
    if let Some((key, salt)) = KEY.with(|k| *k) {
        let nonce = unique(&[magic, &seq.to_le_bytes(), data]);
        head[8..12].copy_from_slice(&((data.len() + 16) as u32).to_le_bytes());
        head[28] = 1;
        head[29..45].copy_from_slice(&salt);
        head[45..69].copy_from_slice(&nonce[..24]);
        let cipher = XChaCha20Poly1305::new(&key.into());
        let aad: Vec<u8> = head[..20].iter().chain(&head[28..45]).copied().collect();
        let tag = cipher.encrypt_in_place_detached(XNonce::from_slice(&nonce[..24]), &aad, data).map_err(|_| "encryption failed")?;
        data.extend_from_slice(&tag);
    } else {
        head[8..12].copy_from_slice(&(data.len() as u32).to_le_bytes());
    }
    head[20..28].copy_from_slice(&checksum(data).to_le_bytes());
    Ok(head)
}

/// Writes the body, then the header, so a half-written copy is never taken as whole.
fn put(at: u32, head: &[u8; 512], data: &[u8]) -> Result<(), &'static str> {
    for (i, chunk) in data.chunks(512).enumerate() {
        let mut s = [0; 512];
        s[..chunk.len()].copy_from_slice(chunk);
        disk::write(at + 1 + i as u32, &s)?;
    }
    disk::flush()?;
    disk::write(at, head)?;
    disk::flush()
}

/// Decrypts a copy with `key` and reads the files in it.
fn open_with(key: &[u8; 32], h: &[u8; 512], mut data: Vec<u8>) -> Option<BTreeMap<String, Vec<u8>>> {
    if data.len() < 16 { return None; }
    let tag = Tag::clone_from_slice(&data.split_off(data.len() - 16));
    let aad: Vec<u8> = h[..20].iter().chain(&h[28..45]).copied().collect();
    let cipher = XChaCha20Poly1305::new(&(*key).into());
    cipher.decrypt_in_place_detached(XNonce::from_slice(&h[45..69]), &aad, &mut data, &tag).ok()?;
    parse(&data)
}

fn store(files: &BTreeMap<String, Vec<u8>>) -> Result<(), &'static str> {
    let mut data = serialize(files)?;
    let (old_seq, old_at) = CURRENT.with(|c| *c);
    let seq = old_seq + 1;
    let at = if old_at == second() { 0 } else { second() };
    let head = seal(MAGIC, seq, &mut data)?;
    put(at, &head, &data)?;
    CURRENT.with(|c| *c = (seq, at));
    Ok(())
}

const BACKUP: &[u8; 8] = b"NOVABK01";

fn backup_header() -> Result<[u8; 512], &'static str> {
    if disk::sectors() < (1 + capacity() / 512) as u32 { return Err("no backup disk (attach a second disk at least as large as the storage)"); }
    let mut h = [0; 512];
    disk::read(0, &mut h)?;
    Ok(h)
}

/// Copies every file to the second disk, encrypted if the system disk is.
pub fn backup() -> Result<usize, &'static str> {
    FS.with(|f| {
        if !f.mounted { return Err("disk not formatted for NovaOS (run: format yes)"); }
        let mut data = serialize(&f.files)?;
        disk::on_backup(|| {
            let old = backup_header()?;
            // Never write over a disk that holds something else.
            if &old[..8] != BACKUP && old.iter().any(|&b| b != 0) { return Err("the second disk is not blank and not a NovaOS backup"); }
            let seq = if &old[..8] == BACKUP { sequence(&old) + 1 } else { 1 };
            let head = seal(BACKUP, seq, &mut data)?;
            put(0, &head, &data)?;
            Ok(f.files.len())
        })
    })
}

pub enum Restore { Done(usize), NeedsPassword, Failed(&'static str) }

/// Replaces every file with the backup. `password` is needed only when the backup
/// was encrypted with a password other than the one now in use.
pub fn restore(password: Option<&str>) -> Restore {
    let read = FS.with(|_| disk::on_backup(|| {
        let h = backup_header()?;
        if &h[..8] != BACKUP { return Err("the second disk holds no backup"); }
        body(0, &h).map(|d| (h, d)).ok_or("the backup is damaged")
    }));
    let (h, data) = match read { Ok(v) => v, Err(e) => return Restore::Failed(e) };
    let (files, key) = if h[28] == 1 {
        let mut salt = [0; 16];
        salt.copy_from_slice(&h[29..45]);
        let key = match password {
            Some(p) => derive(p, &salt),
            None => match KEY.with(|k| *k) { Some((k, s)) if s == salt => k, _ => return Restore::NeedsPassword },
        };
        match open_with(&key, &h, data) { Some(f) => (f, Some((key, salt))), None => return Restore::Failed("wrong backup password") }
    } else {
        match parse(&data) { Some(f) => (f, None), None => return Restore::Failed("the backup is damaged") }
    };
    let count = files.len();
    // An encrypted system disk stays encrypted; an encrypted backup brings its password with it.
    let before = KEY.with(|k| *k);
    if key.is_some() { KEY.with(|k| *k = key); }
    let old = FS.with(|f| core::mem::replace(&mut f.files, files));
    FS.with(|f| f.mounted = true);
    match rewrite_all() {
        Ok(()) => Restore::Done(count),
        Err(e) => { KEY.with(|k| *k = before); FS.with(|f| f.files = old); Restore::Failed(e) }
    }
}

/// Goes back to the save before the newest one.
pub fn rollback() -> Result<(), &'static str> {
    let key = KEY.with(|k| *k);
    let current = CURRENT.with(|c| *c);
    let (at, h) = copies().into_iter().find(|(at, h)| *at != current.1 && sequence(h) < current.0).ok_or("there is no earlier save")?;
    let data = body(at, &h).ok_or("the earlier save is damaged")?;
    let files = if h[28] == 1 { key.and_then(|(k, _)| open_with(&k, &h, data)) } else { parse(&data) }.ok_or("the earlier save cannot be opened")?;
    FS.with(|f| { f.files = files; store(&f.files)?; f.dirty = false; Ok(()) })
}

/// Deletes every file and account, and wipes both copies.
pub fn erase() -> Result<(), &'static str> {
    let old = FS.with(|f| core::mem::take(&mut f.files));
    FS.with(|f| f.mounted = true);
    rewrite_all().inspect_err(|_| FS.with(|f| f.files = old))
}

/// Zeroes every non-empty sector in a range, so no earlier copy stays readable.
fn scrub(from: u32, to: u32) {
    let (mut s, zero) = ([0; 512], [0; 512]);
    for at in from..to {
        if disk::read(at, &mut s).is_err() { break; }
        if s != zero && disk::write(at, &zero).is_err() { break; }
    }
    let _ = disk::flush();
}

/// Rewrites both copies and wipes everything else the two slots ever held.
fn rewrite_all() -> Result<(), &'static str> {
    FS.with(|f| {
        if !f.mounted { return Err("disk not formatted for NovaOS (run: format yes)"); }
        store(&f.files)?;
        let (_, at) = CURRENT.with(|c| *c);
        let other = if at == 0 { second() } else { 0 };
        scrub(other, other + second());
        store(&f.files)?;
        let h = header(other).ok_or("disk error")?;
        let used = u32::from_le_bytes(h[8..12].try_into().unwrap()).div_ceil(512);
        scrub(other + 1 + used, other + second());
        let h = header(at).ok_or("disk error")?;
        let used = u32::from_le_bytes(h[8..12].try_into().unwrap()).div_ceil(512);
        scrub(at + 1 + used, at + second());
        f.dirty = false;
        Ok(())
    })
}

/// Turns encryption on, or changes the disk password.
pub fn encrypt(password: &str) -> Result<(), &'static str> {
    let before = KEY.with(|k| *k);
    let mut salt = [0; 16];
    salt.copy_from_slice(&unique(&[password.as_bytes()])[..16]);
    KEY.with(|k| *k = Some((derive(password, &salt), salt)));
    rewrite_all().inspect_err(|_| KEY.with(|k| *k = before))
}
pub fn decrypt() -> Result<(), &'static str> {
    let before = KEY.with(|k| *k);
    KEY.with(|k| *k = None);
    rewrite_all().inspect_err(|_| KEY.with(|k| *k = before))
}

/// Opens an encrypted disk. False means the password is wrong (or both copies are damaged).
pub fn unlock(password: &str) -> bool {
    for (at, h) in copies() {
        if h[28] != 1 { continue; }
        let Some(mut data) = body(at, &h) else { continue };
        if data.len() < 16 { continue; }
        let mut salt = [0; 16];
        salt.copy_from_slice(&h[29..45]);
        let key = derive(password, &salt);
        let Some(files) = open_with(&key, &h, core::mem::take(&mut data)) else { continue };
        KEY.with(|k| *k = Some((key, salt)));
        CURRENT.with(|c| *c = (sequence(&h), at));
        LOCKED.with(|l| *l = false);
        FS.with(|f| { f.files = files; f.mounted = true; f.dirty = false; });
        return true;
    }
    false
}

/// Formats only a disk whose first sector is all zeros, so nothing of anyone's is erased.
pub fn format_if_blank() {
    let mut s = [0; 512];
    let blank = |at: u32, s: &mut [u8; 512]| disk::read(at, s).is_ok() && s.iter().all(|&b| b == 0);
    // Some formats leave the first sectors empty, so look well past them and at the second slot.
    if !FS.with(|f| f.mounted) && (0..128).chain([second()]).all(|at| blank(at, &mut s)) { let _ = format(); }
}

/// True if the system disk is NovaOS's own or completely blank.
fn ours_or_blank() -> bool {
    let mut first = [0; 512];
    if disk::read(0, &mut first).is_err() { return false; }
    if [&MAGIC[..], b"NOVAFS02", b"NOVAFS01"].iter().any(|&m| &first[..8] == m) { return true; }
    // A partition table or boot sector here means the disk belongs to someone else.
    if first.iter().any(|&b| b != 0) { return false; }
    if !copies().is_empty() { return true; }
    let mut s = [0; 512];
    (1..128).chain([second()]).all(|at| disk::read(at, &mut s).is_ok() && s.iter().all(|&b| b == 0))
}

pub fn mount() -> bool {
    // A disk with room for two large copies gets the large layout.
    let room = disk::sectors() as usize >= 2 * (1 + BIG / 512);
    CAPACITY.with(|c| *c = if room { BIG } else { SMALL });
    if ours_or_blank() { disk::allow_writes(); }
    for (at, h) in copies() {
        if h[28] == 1 && &h[..8] == MAGIC {
            LOCKED.with(|l| *l = true);
            return true;
        }
        let Some(files) = body(at, &h).and_then(|d| parse(&d)) else { continue };
        CURRENT.with(|c| *c = (sequence(&h), at));
        FS.with(|f| { f.files = files; f.mounted = true; });
        return true;
    }
    FS.with(|f| { f.files.insert("welcome.txt".into(), b"Welcome to NovaOS. Type 'help' in Terminal.".to_vec()); });
    false
}
pub fn format() -> Result<(), &'static str> {
    if locked() { return Err("unlock the disk first"); }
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
/// Every stored name below `dir`, including folder markers.
pub fn under(dir: &str) -> Vec<String> {
    FS.with(|f| f.files.keys().filter(|k| k.strip_prefix(dir).is_some_and(|r| r.starts_with('/'))).cloned().collect())
}
pub fn names() -> Vec<String> { FS.with(|f| f.files.keys().cloned().collect()) }
pub fn used() -> usize { FS.with(|f| f.files.iter().map(|(n, d)| n.len() + d.len() + 6).sum()) }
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
        if total + name.len() + data.len() + 6 > capacity() { return Err("file system full"); }
        f.files.insert(name.into(), data.to_vec());
        f.dirty = true;
        Ok(())
    })
}
pub fn remove(name: &str) -> bool {
    FS.with(|f| { let gone = f.files.remove(name).is_some(); f.dirty |= gone; gone })
}
