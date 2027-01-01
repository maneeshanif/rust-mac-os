//! Accounts, password hashing and the audit log.
use crate::{clock, fs, sched};
use alloc::{format, string::{String, ToString}, vec::Vec};
use sha2::Sha256;

const USERS: &str = "system/users";
const AUDIT: &str = "system/audit";
const ROUNDS: u32 = 20_000;

#[derive(Clone)]
pub struct User { pub name: String, pub admin: bool, salt: [u8; 16], hash: [u8; 32] }

fn derive(password: &str, salt: &[u8]) -> [u8; 32] {
    let mut out = [0; 32];
    pbkdf2::pbkdf2_hmac::<Sha256>(password.as_bytes(), salt, ROUNDS, &mut out);
    out
}
/// No hardware random source is assumed: the salt only has to be unique, which the cycle counter gives.
fn salt() -> [u8; 16] {
    let mut out = [0; 16];
    let a = unsafe { core::arch::x86_64::_rdtsc() };
    let (h, m) = clock::now();
    let b = a.rotate_left(29) ^ (sched::uptime() << 32) ^ ((h as u64) << 8 | m as u64);
    out[..8].copy_from_slice(&a.to_le_bytes());
    out[8..].copy_from_slice(&b.to_le_bytes());
    out
}
fn hex(b: &[u8]) -> String { b.iter().map(|x| format!("{x:02x}")).collect() }
fn unhex<const N: usize>(s: &str) -> Option<[u8; N]> {
    let mut out = [0; N];
    if s.len() != N * 2 || !s.is_ascii() { return None; }
    for (i, v) in out.iter_mut().enumerate() { *v = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).ok()?; }
    Some(out)
}

pub fn users() -> Vec<User> {
    let text = fs::read(USERS).unwrap_or_default();
    String::from_utf8_lossy(&text).lines().filter_map(|l| {
        let mut p = l.split(':');
        Some(User { name: p.next()?.to_string(), admin: p.next()? == "1", salt: unhex(p.next()?)?, hash: unhex(p.next()?)? })
    }).collect()
}
fn save(users: &[User]) -> Result<(), &'static str> {
    let text: String = users.iter().map(|u| format!("{}:{}:{}:{}\n", u.name, u.admin as u8, hex(&u.salt), hex(&u.hash))).collect();
    fs::write(USERS, text.as_bytes())
}

pub fn check_new(name: &str, password: &str, confirm: &str) -> Result<(), &'static str> {
    if name.is_empty() || name.len() > 16 || !name.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_' || c == b'-') {
        return Err("Names use 1 to 16 lowercase letters, digits, - or _.");
    }
    if password.len() < 8 { return Err("Use at least 8 characters for the password."); }
    if password != confirm { return Err("The two passwords do not match."); }
    Ok(())
}
/// Creates the account, or replaces its password if it exists.
pub fn set(name: &str, password: &str, admin: bool) -> Result<(), &'static str> {
    let mut all = users();
    let salt = salt();
    let user = User { name: name.to_string(), admin, salt, hash: derive(password, &salt) };
    match all.iter_mut().find(|u| u.name == name) { Some(u) => *u = user, None => all.push(user) }
    save(&all)?;
    let _ = fs::mkdir(&format!("home/{name}"));
    Ok(())
}
pub fn verify(name: &str, password: &str) -> Option<User> {
    let user = users().into_iter().find(|u| u.name == name);
    // Hash even for unknown names so both failures take about as long.
    let (salt, hash) = user.as_ref().map_or(([0; 16], [0; 32]), |u| (u.salt, u.hash));
    let got = derive(password, &salt);
    let differs = got.iter().zip(hash).fold(0, |d, (a, b)| d | (a ^ b));
    user.filter(|_| differs == 0)
}

/// Appends one line to the audit log, keeping the newest 200.
pub fn audit(who: &str, what: &str) {
    let (h, m) = clock::now();
    let old = fs::read(AUDIT).unwrap_or_default();
    let old = String::from_utf8_lossy(&old);
    let mut lines: Vec<&str> = old.lines().collect();
    let new = format!("{h:02}:{m:02} {who}: {what}");
    lines.push(&new);
    let from = lines.len().saturating_sub(200);
    let _ = fs::write(AUDIT, (lines[from..].join("\n") + "\n").as_bytes());
}
pub fn log() -> String { String::from_utf8_lossy(&fs::read(AUDIT).unwrap_or_default()).into_owned() }
