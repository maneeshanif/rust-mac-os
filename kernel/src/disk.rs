//! ATA PIO driver for the primary master disk.
use crate::io::*;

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
    wait(false)?;
    unsafe {
        outb(0x1F6, 0xE0 | ((lba >> 24) & 0x0F) as u8);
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

pub fn write(lba: u32, buf: &[u8; 512]) -> Result<(), &'static str> {
    command(lba, 0x30)?;
    for c in buf.chunks_exact(2) { unsafe { outw(0x1F0, u16::from_le_bytes([c[0], c[1]])) } }
    unsafe { outb(0x1F7, 0xE7) }; // flush cache
    wait(false)
}
