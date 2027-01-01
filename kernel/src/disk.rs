//! ATA PIO driver for the two disks on the primary channel.
use crate::io::*;
use core::sync::atomic::{AtomicBool, AtomicU8, Ordering};

/// Set only once the system disk is known to be blank or NovaOS's own, so a
/// disk holding Windows or anything else is never written to.
static SYSTEM_WRITABLE: AtomicBool = AtomicBool::new(false);
pub fn allow_writes() { SYSTEM_WRITABLE.store(true, Ordering::SeqCst) }
pub fn writable() -> bool { SYSTEM_WRITABLE.load(Ordering::SeqCst) }

/// 0 = system disk, 1 = backup disk.
static DRIVE: AtomicU8 = AtomicU8::new(0);

/// Runs `f` against the backup disk. Call only with interrupts off (inside a
/// `Lock`), so that no other task can read or write while the drive is switched.
pub fn on_backup<R>(f: impl FnOnce() -> R) -> R {
    DRIVE.store(1, Ordering::SeqCst);
    let r = f();
    DRIVE.store(0, Ordering::SeqCst);
    r
}

fn wait(drq: bool) -> Result<(), &'static str> {
    for _ in 0..1_000_000 {
        let s = unsafe { inb(0x1F7) };
        if s == 0xFF { return Err("no disk"); }
        if s & 0x80 != 0 { continue; }
        if s & 0x21 != 0 { return Err("disk error"); }
        if !drq || s & 8 != 0 { return Ok(()); }
    }
    Err("disk timeout")
}

fn command(lba: u32, cmd: u8) -> Result<(), &'static str> {
    // Select the drive before waiting, so the status read belongs to it.
    unsafe { outb(0x1F6, 0xE0 | DRIVE.load(Ordering::SeqCst) << 4) };
    for _ in 0..4 { unsafe { inb(0x3F6) }; }
    wait(false)?;
    unsafe {
        outb(0x1F6, 0xE0 | DRIVE.load(Ordering::SeqCst) << 4 | ((lba >> 24) & 0x0F) as u8);
        outb(0x1F2, 1);
        outb(0x1F3, lba as u8);
        outb(0x1F4, (lba >> 8) as u8);
        outb(0x1F5, (lba >> 16) as u8);
        outb(0x1F7, cmd);
    }
    wait(true)
}

pub fn read(lba: u32, buf: &mut [u8; 512]) -> Result<(), &'static str> {
    command(lba, 0x20)?;
    for c in buf.chunks_exact_mut(2) { c.copy_from_slice(&unsafe { inw(0x1F0) }.to_le_bytes()); }
    Ok(())
}

/// Queues one sector. Call `flush` before relying on it being on the platter.
pub fn write(lba: u32, buf: &[u8; 512]) -> Result<(), &'static str> {
    if DRIVE.load(Ordering::SeqCst) == 0 && !writable() { return Err("this disk holds other data, so NovaOS will not write to it"); }
    command(lba, 0x30)?;
    for c in buf.chunks_exact(2) { unsafe { outw(0x1F0, u16::from_le_bytes([c[0], c[1]])) } }
    wait(false)
}

pub fn flush() -> Result<(), &'static str> {
    unsafe { outb(0x1F7, 0xE7) };
    wait(false)
}

/// Number of sectors on the disk (ATA IDENTIFY), or 0 if there is none.
pub fn sectors() -> u32 {
    if command(0, 0xEC).is_err() { return 0; }
    let mut id = [0u16; 256];
    for w in id.iter_mut() { *w = unsafe { inw(0x1F0) }; }
    id[60] as u32 | (id[61] as u32) << 16
}
