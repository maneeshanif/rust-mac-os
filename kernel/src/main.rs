//! NovaOS kernel.
#![no_std]
#![no_main]
#![feature(abi_x86_interrupt)]
extern crate alloc;

mod agent;
mod apps;
mod clock;
mod disk;
mod files;
mod firewall;
mod pkg;
mod fs;
mod gdt;
mod gfx;
mod interrupts;
mod io;
mod mem;
mod net;
mod sched;
mod theme;
mod gate;
mod perm;
mod security;
mod unix;
mod ui;

use alloc::{format, string::String, vec::Vec};
use core::arch::{asm, global_asm};
use core::sync::atomic::Ordering;

global_asm!(include_str!("boot.s"));
global_asm!(include_str!("user.s"));

macro_rules! program {
    ($name:literal, $start:ident, $end:ident) => {{
        extern "C" { static $start: u8; static $end: u8; }
        let (a, b) = (core::ptr::addr_of!($start), core::ptr::addr_of!($end));
        ($name, unsafe { core::slice::from_raw_parts(a, b as usize - a as usize) })
    }};
}
pub fn programs() -> [(&'static str, &'static [u8]); 4] {
    [program!("hello", prog_hello, prog_hello_end), program!("crash", prog_crash, prog_crash_end),
     program!("spin", prog_spin, prog_spin_end), program!("count", prog_count, prog_count_end)]
}

#[global_allocator]
static ALLOCATOR: mem::Allocator = mem::Allocator;

extern "C" { static __kernel_end: u8; }

#[panic_handler]
fn panic(info: &core::panic::PanicInfo) -> ! {
    unsafe { asm!("cli") }
    // Written straight to the serial port: after a crash the heap cannot be trusted.
    struct Serial;
    impl core::fmt::Write for Serial {
        fn write_str(&mut self, s: &str) -> core::fmt::Result { io::serial_write(io::COM1, s); Ok(()) }
    }
    let _ = core::fmt::write(&mut Serial, format_args!("KERNEL PANIC: {}\nrestarting\n", info.message()));
    // Restart instead of hanging. The disk keeps its last complete save.
    for _ in 0..3_000_000 { unsafe { io::inb(0x80) }; }
    unsafe { io::outb(0x64, 0xFE) }
    loop { unsafe { asm!("hlt") } }
}

pub fn pci_list() -> Vec<String> {
    let read = |bus: u32, dev: u32, func: u32, off: u32| unsafe {
        io::outl(0xCF8, 0x8000_0000 | bus << 16 | dev << 11 | func << 8 | off);
        io::inl(0xCFC)
    };
    let mut out = Vec::new();
    for bus in 0..256 {
        for dev in 0..32 {
            if read(bus, dev, 0, 0) & 0xFFFF == 0xFFFF { continue; }
            let funcs = if read(bus, dev, 0, 0x0C) & 0x80_0000 != 0 { 8 } else { 1 };
            for func in 0..funcs {
                let id = read(bus, dev, func, 0);
                if id & 0xFFFF == 0xFFFF { continue; }
                let class = read(bus, dev, func, 8) >> 16;
                out.push(format!("{bus:02x}:{dev:02x}.{func} {:04x}:{:04x} class {class:04x}", id & 0xFFFF, id >> 16));
            }
        }
    }
    out
}

extern "C" fn autosave_task() -> ! {
    let mut last = 0;
    loop {
        if sched::uptime() >= last + 5 {
            last = sched::uptime();
            fs::autosave();
        }
        sched::idle();
    }
}

#[no_mangle]
pub extern "C" fn kmain(info: *const u8) -> ! {
    io::serial_init(io::COM1);
    io::serial_init(io::COM2);
    io::log("NovaOS kernel booting");

    // Read the multiboot2 information: memory map (tag 6) and framebuffer (tag 8).
    let mut regions = [(0u64, 0u64); 32];
    let mut count = 0;
    let mut fb = None;
    let mut recovery = false;
    let total = unsafe { *(info as *const u32) } as usize;
    let mut off = 8;
    while off + 8 <= total {
        unsafe {
            let tag = info.add(off);
            let (kind, size) = (*(tag as *const u32), *(tag.add(4) as *const u32) as usize);
            if kind == 0 { break; }
            if kind == 1 {
                let text = core::slice::from_raw_parts(tag.add(8), size.saturating_sub(9));
                recovery = text.windows(8).any(|w| w == b"recovery");
            }
            if kind == 6 {
                let entry = *(tag.add(8) as *const u32) as usize;
                let mut e = 16;
                while e + entry <= size && count < 32 {
                    let p = tag.add(e);
                    if (p.add(16) as *const u32).read_unaligned() == 1 {
                        regions[count] = ((p as *const u64).read_unaligned(), (p.add(8) as *const u64).read_unaligned());
                        count += 1;
                    }
                    e += entry;
                }
            }
            if kind == 8 {
                fb = Some(((tag.add(8) as *const u64).read_unaligned(), *(tag.add(16) as *const u32),
                    *(tag.add(20) as *const u32), *(tag.add(24) as *const u32), *tag.add(28), *tag.add(29)));
            }
            off += (size + 7) & !7;
        }
    }
    let kernel_end = core::ptr::addr_of!(__kernel_end) as u64;
    mem::init(&regions[..count], kernel_end.max(info as u64 + total as u64));
    io::log("memory: frames and heap ready");

    let Some((addr, pitch, w, h, bpp, kind)) = fb else { panic!("no framebuffer") };
    assert!(kind == 1 && (bpp == 32 || bpp == 24) && addr < (1 << 32), "unsupported framebuffer");
    let mut screen = gfx::Screen::new(addr, pitch, w, h, bpp);

    io::log(if fs::mount() { if fs::locked() { "fs: disk is encrypted" } else { "fs: loaded from disk" } } else { "fs: in memory (disk not formatted)" });
    gdt::init();
    sched::init();
    sched::spawn("autosave", autosave_task);
    interrupts::init();
    io::log("interrupts and scheduler running");

    let mut desk = ui::Desktop::new(&screen);
    let mut packet = [0u8; 3];
    let mut have = 0;
    // The "NovaOS Recovery" boot entry passes this word to the kernel.
    if recovery { desk.recovery(); }
    let (mut last_second, mut last_frame) = (u64::MAX, 0);
    io::log("desktop ready");
    loop {
        while let Some(code) = interrupts::KEYS.pop() { desk.key(code); }
        while let Some(b) = interrupts::MOUSE.pop() {
            if have == 0 && b & 8 == 0 { continue; } // resynchronise
            packet[have] = b;
            have += 1;
            if have == 3 {
                have = 0;
                if packet[0] & 0xC0 != 0 { continue; } // overflowed packet
                let dx = packet[1] as i32 - if packet[0] & 0x10 != 0 { 256 } else { 0 };
                let dy = packet[2] as i32 - if packet[0] & 0x20 != 0 { 256 } else { 0 };
                desk.mouse(&screen, dx, -dy, packet[0] & 1 != 0);
            }
        }
        desk.ai_bytes();
        desk.background();
        sched::reap();
        let tick = sched::TICKS.load(Ordering::Relaxed);
        if tick >= last_frame + 2 {
            let moving = desk.step(&screen);
            if moving || desk.dirty || sched::uptime() != last_second {
                desk.dirty = false;
                last_second = sched::uptime();
                desk.draw(&mut screen);
                screen.present();
                last_frame = tick;
            }
        }
        sched::idle();
    }
}
