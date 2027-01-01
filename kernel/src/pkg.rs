//! Apps as signed packages. A package is checked when it is installed and again
//! every time it starts, so a changed file on disk does not run.
//!
//! Layout: "NPKG1\n" name "\n" version "\n" description "\n", code length (u32 LE),
//! code, then a 64-byte Ed25519 signature of everything before it.
use crate::{fs, sched};
use alloc::{format, string::{String, ToString}, vec::Vec};
use ed25519_dalek::{Signature, VerifyingKey};

const PUBLIC: &[u8; 32] = include_bytes!("../store/public.key");
/// Packages shipped on the install disc.
pub const STORE: [&[u8]; 3] = [include_bytes!("../store/banner.npkg"), include_bytes!("../store/fortune.npkg"), include_bytes!("../store/pomodoro.npkg")];

pub struct Package<'a> { pub name: &'a str, pub version: u32, pub about: &'a str, pub code: &'a [u8] }

pub fn open(data: &[u8]) -> Result<Package<'_>, &'static str> {
    const BAD: &str = "not a NovaOS package";
    if data.len() < 64 || !data.starts_with(b"NPKG1\n") { return Err(BAD); }
    let (body, sig) = data.split_at(data.len() - 64);
    let key = VerifyingKey::from_bytes(PUBLIC).map_err(|_| "bad system key")?;
    let sig = Signature::from_slice(sig).map_err(|_| BAD)?;
    key.verify_strict(body, &sig).map_err(|_| "signature check failed: the package was changed or is not from NovaOS")?;
    let mut parts = body[6..].splitn(4, |&b| b == b'\n');
    let mut text = || parts.next().and_then(|p| core::str::from_utf8(p).ok()).ok_or(BAD);
    let (name, version, about) = (text()?, text()?.parse().map_err(|_| BAD)?, text()?);
    let rest = parts.next().ok_or(BAD)?;
    if name.is_empty() || name.len() > 20 || !name.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-') { return Err(BAD); }
    if rest.len() < 4 || u32::from_le_bytes([rest[0], rest[1], rest[2], rest[3]]) as usize != rest.len() - 4 { return Err(BAD); }
    Ok(Package { name, version, about, code: &rest[4..] })
}

fn path(name: &str) -> String { format!("apps/{name}") }

fn installed_version(name: &str) -> Option<u32> { fs::read(&path(name)).and_then(|d| open(&d).ok().map(|p| p.version)) }

/// Installs or upgrades. An older version is refused, so an old flaw cannot be put back.
pub fn install(data: &[u8]) -> Result<String, &'static str> {
    let p = open(data)?;
    if installed_version(p.name).is_some_and(|v| v > p.version) { return Err("a newer version is already installed"); }
    fs::write(&path(p.name), data)?;
    Ok(format!("installed {} {}", p.name, p.version))
}

pub fn from_store(name: &str) -> Option<&'static [u8]> { STORE.into_iter().find(|d| open(d).is_ok_and(|p| p.name == name)) }

pub fn remove(name: &str) -> bool { !name.contains('/') && fs::remove(&path(name)) }

pub fn store_list() -> Vec<String> {
    STORE.into_iter().filter_map(|d| open(d).ok()).map(|p| {
        let state = match installed_version(p.name) { Some(v) if v >= p.version => "installed", Some(_) => "update available", None => "" };
        format!("{:<10} v{}  {}  {state}", p.name, p.version, p.about)
    }).collect()
}

pub fn installed() -> Vec<String> {
    fs::list("apps").into_iter().map(|(name, _)| match fs::read(&path(&name)).as_deref().map(open) {
        Some(Ok(p)) => format!("{:<10} v{}  {}", p.name, p.version, p.about),
        _ => format!("{name:<10} DAMAGED OR UNSIGNED (will not run)"),
    }).collect()
}

/// Upgrades every installed app that the install disc has a newer version of.
pub fn update() -> usize {
    STORE.into_iter().filter(|d| open(d).is_ok_and(|p| installed_version(p.name).is_some_and(|v| v < p.version) && install(d).is_ok())).count()
}

pub fn run(name: &str) -> Option<Result<u64, &'static str>> {
    if name.contains('/') { return None; }
    let data = fs::read(&path(name))?;
    Some(open(&data).and_then(|p| sched::spawn_user(leak(p.name.to_string()), p.code)))
}

/// Process names are `&'static str`; each distinct app name is stored once.
fn leak(name: String) -> &'static str {
    static NAMES: crate::io::Lock<Vec<&'static str>> = crate::io::Lock::new(Vec::new());
    NAMES.with(|n| n.iter().find(|s| **s == name).copied().unwrap_or_else(|| { let s: &'static str = alloc::boxed::Box::leak(name.into_boxed_str()); n.push(s); s }))
}
