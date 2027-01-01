//! IDT, interrupt controller, timer and PS/2 keyboard/mouse.
use crate::io::*;
use core::arch::asm;

pub static KEYS: Queue = Queue::new();
pub static MOUSE: Queue = Queue::new();
pub static AI_RX: Queue = Queue::new();

#[derive(Clone, Copy)]
#[repr(C)]
struct Entry { low: u16, selector: u16, ist: u8, kind: u8, mid: u16, high: u32, zero: u32 }
static mut IDT: [Entry; 256] = [Entry { low: 0, selector: 0, ist: 0, kind: 0, mid: 0, high: 0, zero: 0 }; 256];

#[repr(C)]
pub struct Frame { ip: u64, cs: u64, flags: u64, sp: u64, ss: u64 }

extern "C" { fn timer_entry(); fn syscall_entry(); }

unsafe fn set(vector: usize, handler: usize) {
    let h = handler as u64;
    (*core::ptr::addr_of_mut!(IDT))[vector] =
        Entry { low: h as u16, selector: 8, ist: 0, kind: 0x8E, mid: (h >> 16) as u16, high: (h >> 32) as u32, zero: 0 };
}

// A fault inside a user process only ends that process; in the kernel it halts.
fn die(what: &str, f: &Frame) -> ! {
    if f.cs & 3 == 3 { crate::sched::kill_current(what) }
    panic!("{what} at {:#x}", f.ip)
}
// Every processor exception has a handler, so none can escalate into a silent reset.
macro_rules! fault {
    ($($f:ident = $what:literal;)*) => { $(extern "x86-interrupt" fn $f(f: Frame) { die($what, &f) })* };
}
macro_rules! fault_code {
    ($($f:ident = $what:literal;)*) => { $(extern "x86-interrupt" fn $f(f: Frame, _code: u64) { die($what, &f) })* };
}
fault! {
    divide = "divide by zero"; debug = "debug trap"; nmi = "non-maskable interrupt"; breakpoint = "breakpoint";
    overflow = "overflow"; bound = "bound range exceeded"; invalid_op = "invalid opcode"; no_fpu = "device not available";
    x87 = "x87 floating point"; simd = "SIMD floating point"; virt = "virtualisation"; reserved = "reserved exception";
}
fault_code! {
    bad_tss = "invalid TSS"; no_segment = "segment not present"; stack = "stack fault";
    gp_fault = "general protection fault"; page_fault = "page fault (memory protection)";
    alignment = "alignment check"; control = "control protection"; vmm = "VMM communication"; secure = "security exception";
}
extern "x86-interrupt" fn double_fault(f: Frame, _code: u64) -> ! { die("double fault", &f) }
extern "x86-interrupt" fn machine_check(f: Frame) -> ! { die("machine check", &f) }

// A latched interrupt may arrive after its byte was already polled, so check the
// controller status (bit 0: data waiting, bit 5: it came from the mouse) first.
extern "x86-interrupt" fn keyboard(_f: Frame) { unsafe { if inb(0x64) & 0x21 == 0x01 { KEYS.push(inb(0x60)) } outb(0x20, 0x20) } }
extern "x86-interrupt" fn mouse(_f: Frame) { unsafe { if inb(0x64) & 0x21 == 0x21 { MOUSE.push(inb(0x60)) } outb(0xA0, 0x20); outb(0x20, 0x20) } }
extern "x86-interrupt" fn com2(_f: Frame) {
    unsafe {
        while inb(COM2 + 5) & 1 != 0 && inb(COM2 + 5) != 0xFF { AI_RX.push(inb(COM2)); }
        outb(0x20, 0x20)
    }
}
extern "x86-interrupt" fn spurious(_f: Frame) {}

fn wait_write() { let mut n = 0; while unsafe { inb(0x64) } & 2 != 0 && n < 100_000 { n += 1 } }
fn wait_read() { let mut n = 0; while unsafe { inb(0x64) } & 1 == 0 && n < 100_000 { n += 1 } }
fn ps2(port: u16, v: u8) { wait_write(); unsafe { outb(port, v) } }

pub fn init() {
    unsafe {
        set(0, divide as *const () as usize);
        set(1, debug as *const () as usize);
        set(2, nmi as *const () as usize);
        set(3, breakpoint as *const () as usize);
        set(4, overflow as *const () as usize);
        set(5, bound as *const () as usize);
        set(6, invalid_op as *const () as usize);
        set(7, no_fpu as *const () as usize);
        set(8, double_fault as *const () as usize);
        set(9, reserved as *const () as usize);
        set(10, bad_tss as *const () as usize);
        set(11, no_segment as *const () as usize);
        set(12, stack as *const () as usize);
        set(13, gp_fault as *const () as usize);
        set(14, page_fault as *const () as usize);
        set(15, reserved as *const () as usize);
        set(16, x87 as *const () as usize);
        set(17, alignment as *const () as usize);
        set(18, machine_check as *const () as usize);
        set(19, simd as *const () as usize);
        set(20, virt as *const () as usize);
        set(21, control as *const () as usize);
        set(22, reserved as *const () as usize);
        set(23, reserved as *const () as usize);
        set(24, reserved as *const () as usize);
        set(25, reserved as *const () as usize);
        set(26, reserved as *const () as usize);
        set(27, reserved as *const () as usize);
        set(28, reserved as *const () as usize);
        set(29, vmm as *const () as usize);
        set(30, secure as *const () as usize);
        set(31, reserved as *const () as usize);
        set(0x20, timer_entry as *const () as usize);
        set(0x80, syscall_entry as *const () as usize);
        (*core::ptr::addr_of_mut!(IDT))[0x80].kind = 0xEE; // callable from ring 3
        (*core::ptr::addr_of_mut!(IDT))[8].ist = 1;
        set(0x21, keyboard as *const () as usize);
        set(0x23, com2 as *const () as usize);
        set(0x27, spurious as *const () as usize);
        set(0x2C, mouse as *const () as usize);
        set(0x2F, spurious as *const () as usize);
        #[repr(C, packed)]
        struct Ptr { limit: u16, base: u64 }
        let ptr = Ptr { limit: 4095, base: core::ptr::addr_of!(IDT) as u64 };
        asm!("lidt [{}]", in(reg) &ptr);

        // Remap the PICs to vectors 0x20..0x2F and unmask timer, keyboard, COM2, mouse.
        for (p, v) in [(0x20, 0x11), (0xA0, 0x11), (0x21, 0x20), (0xA1, 0x28), (0x21, 4), (0xA1, 2),
                       (0x21, 1), (0xA1, 1), (0x21, 0xF0), (0xA1, 0xEF)] { outb(p, v) }
        // 100 Hz timer.
        outb(0x43, 0x36);
        outb(0x40, (11932u16 & 0xFF) as u8);
        outb(0x40, (11932u16 >> 8) as u8);
        outb(COM2 + 1, 1); // receive interrupt

        // Enable the PS/2 mouse.
        while inb(0x64) & 1 != 0 { inb(0x60); }
        ps2(0x64, 0xA8);
        ps2(0x64, 0x20);
        wait_read();
        let config = (inb(0x60) | 2) & !0x20;
        ps2(0x64, 0x60);
        ps2(0x60, config);
        for cmd in [0xF6, 0xF4] { ps2(0x64, 0xD4); ps2(0x60, cmd); wait_read(); inb(0x60); }
        asm!("sti");
    }
}
