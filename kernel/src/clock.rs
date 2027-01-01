//! Wall clock from the CMOS real-time clock.
use crate::{fs, io::*};

fn reg(r: u8) -> u8 { unsafe { outb(0x70, r); inb(0x71) } }

/// (hour, minute), shifted by the whole-hour offset stored in system/tz.
pub fn now() -> (u8, u8) {
    let mut n = 0;
    while reg(0x0A) & 0x80 != 0 && n < 10_000 { n += 1; }
    let (b, mut h, mut m) = (reg(0x0B), reg(4), reg(2));
    let pm = h & 0x80 != 0;
    h &= 0x7F;
    if b & 4 == 0 { h = (h >> 4) * 10 + (h & 15); m = (m >> 4) * 10 + (m & 15); }
    if b & 2 == 0 { h = h % 12 + if pm { 12 } else { 0 }; }
    let tz: i32 = fs::read("system/tz").and_then(|v| core::str::from_utf8(&v).ok()?.trim().parse().ok()).unwrap_or(0);
    ((h as i32 + tz.clamp(-12, 14)).rem_euclid(24) as u8, m)
}
