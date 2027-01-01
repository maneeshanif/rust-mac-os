//! Port I/O, an interrupt-safe lock and serial ports.
use core::arch::asm;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicUsize, AtomicU8, Ordering};

pub unsafe fn outb(port: u16, v: u8) { asm!("out dx, al", in("dx") port, in("al") v, options(nomem, nostack)) }
pub unsafe fn outw(port: u16, v: u16) { asm!("out dx, ax", in("dx") port, in("ax") v, options(nomem, nostack)) }
pub unsafe fn outl(port: u16, v: u32) { asm!("out dx, eax", in("dx") port, in("eax") v, options(nomem, nostack)) }
pub unsafe fn inb(port: u16) -> u8 { let v; asm!("in al, dx", in("dx") port, out("al") v, options(nomem, nostack)); v }
pub unsafe fn inw(port: u16) -> u16 { let v; asm!("in ax, dx", in("dx") port, out("ax") v, options(nomem, nostack)); v }
pub unsafe fn inl(port: u16) -> u32 { let v; asm!("in eax, dx", in("dx") port, out("eax") v, options(nomem, nostack)); v }

/// Single-core lock: interrupts stay off while held, so nothing can preempt us.
pub struct Lock<T> { held: AtomicBool, data: UnsafeCell<T> }
unsafe impl<T: Send> Sync for Lock<T> {}
impl<T> Lock<T> {
    pub const fn new(t: T) -> Self { Lock { held: AtomicBool::new(false), data: UnsafeCell::new(t) } }
    pub fn with<R>(&self, f: impl FnOnce(&mut T) -> R) -> R {
        let flags: u64;
        unsafe { asm!("pushfq", "pop {}", "cli", out(reg) flags) };
        assert!(!self.held.swap(true, Ordering::Acquire), "lock re-entered");
        let r = f(unsafe { &mut *self.data.get() });
        self.held.store(false, Ordering::Release);
        if flags & 0x200 != 0 { unsafe { asm!("sti") } }
        r
    }
}

/// Bytes from an interrupt handler (one writer) to the main loop (one reader).
pub struct Queue { buf: [AtomicU8; 4096], head: AtomicUsize, tail: AtomicUsize }
impl Queue {
    pub const fn new() -> Self {
        Queue { buf: [const { AtomicU8::new(0) }; 4096], head: AtomicUsize::new(0), tail: AtomicUsize::new(0) }
    }
    pub fn push(&self, b: u8) {
        let h = self.head.load(Ordering::Relaxed);
        if h.wrapping_sub(self.tail.load(Ordering::Acquire)) < 4096 {
            self.buf[h % 4096].store(b, Ordering::Relaxed);
            self.head.store(h.wrapping_add(1), Ordering::Release);
        }
    }
    pub fn pop(&self) -> Option<u8> {
        let t = self.tail.load(Ordering::Relaxed);
        if t == self.head.load(Ordering::Acquire) { return None; }
        let b = self.buf[t % 4096].load(Ordering::Relaxed);
        self.tail.store(t.wrapping_add(1), Ordering::Release);
        Some(b)
    }
}

pub const COM1: u16 = 0x3F8; // kernel log
pub const COM2: u16 = 0x2F8; // AI bridge

pub fn serial_init(p: u16) {
    unsafe {
        for (off, v) in [(1, 0), (3, 0x80), (0, 1), (1, 0), (3, 3), (2, 0xC7), (4, 0x0B)] { outb(p + off, v) }
    }
}
pub fn serial_write(p: u16, s: &str) {
    for b in s.bytes() {
        unsafe {
            let mut n = 0;
            while inb(p + 5) & 0x20 == 0 && n < 100_000 { n += 1; }
            outb(p, b);
        }
    }
}
pub fn log(s: &str) { serial_write(COM1, s); serial_write(COM1, "\n"); }
