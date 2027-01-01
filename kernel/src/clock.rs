//! Wall clock from the CMOS real-time clock.
use crate::{fs, io::*};

fn reg(r: u8) -> u8 { unsafe { outb(0x70, r); inb(0x71) } }

/// "Fri 1 Jan", in the same time zone as `now`.
pub fn date() -> alloc::string::String {
    let mut n = 0;
    while reg(0x0A) & 0x80 != 0 && n < 10_000 { n += 1; }
    let binary = reg(0x0B) & 4 != 0;
    let value = |r: u8| { let v = reg(r); (if binary { v } else { (v >> 4) * 10 + (v & 15) }) as i64 };
    let (day, month, year) = (value(7), value(8).clamp(1, 12), 2000 + value(9));
    // The clock chip keeps UTC; the offset can move the date by one day.
    let shifted = utc_hour() as i64 + offset() as i64;
    let y = if month <= 2 { year - 1 } else { year };
    let m = (month + 9) % 12;
    let days = y * 365 + y / 4 - y / 100 + y / 400 + (m * 153 + 2) / 5 + day - 1 + shifted.div_euclid(24);
    // Back from a day number (years counted from March).
    let mut y = (days * 400 / 146097) + 1;
    let start = |y: i64| y * 365 + y / 4 - y / 100 + y / 400;
    while start(y) > days { y -= 1; }
    let of_year = days - start(y);
    let m = (5 * of_year + 2) / 153;
    let d = of_year - (m * 153 + 2) / 5 + 1;
    const WEEK: [&str; 7] = ["Wed", "Thu", "Fri", "Sat", "Sun", "Mon", "Tue"];
    const MONTH: [&str; 12] = ["Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec", "Jan", "Feb"];
    alloc::format!("{} {d} {}", WEEK[days.rem_euclid(7) as usize], MONTH[(m.clamp(0, 11)) as usize])
}

fn offset() -> i32 {
    fs::read("system/tz").and_then(|v| core::str::from_utf8(&v).ok()?.trim().parse::<i32>().ok()).unwrap_or(0).clamp(-12, 14)
}
fn utc_hour() -> u8 {
    let (b, mut h) = (reg(0x0B), reg(4));
    let pm = h & 0x80 != 0;
    h &= 0x7F;
    if b & 4 == 0 { h = (h >> 4) * 10 + (h & 15); }
    if b & 2 == 0 { h = h % 12 + if pm { 12 } else { 0 }; }
    h
}

/// (hour, minute), shifted by the whole-hour offset stored in system/tz.
pub fn now() -> (u8, u8) {
    let mut n = 0;
    while reg(0x0A) & 0x80 != 0 && n < 10_000 { n += 1; }
    let (b, mut m) = (reg(0x0B), reg(2));
    if b & 4 == 0 { m = (m >> 4) * 10 + (m & 15); }
    ((utc_hour() as i32 + offset()).rem_euclid(24) as u8, m)
}
