//! Segments for ring 0 and ring 3, plus the task state segment.
use core::arch::asm;
use core::ptr::{addr_of, addr_of_mut};

#[repr(C, packed)]
struct Tss { r0: u32, rsp: [u64; 3], r1: u64, ist: [u64; 7], r2: u64, r3: u16, iomap: u16 }
static mut TSS: Tss = Tss { r0: 0, rsp: [0; 3], r1: 0, ist: [0; 7], r2: 0, r3: 0, iomap: 104 };
static mut GDT: [u64; 7] = [0, 0x00209A0000000000, 0x0000920000000000, 0x0000F20000000000, 0x0020FA0000000000, 0, 0];
static mut FAULT_STACK: [u128; 1024] = [0; 1024];

pub fn init() {
    unsafe {
        (*addr_of_mut!(TSS)).ist[0] = addr_of!(FAULT_STACK) as u64 + 16 * 1024;
        let base = addr_of!(TSS) as u64;
        let gdt = &mut *addr_of_mut!(GDT);
        gdt[5] = 103 | (base & 0xFF_FFFF) << 16 | 0x89 << 40 | ((base >> 24) & 0xFF) << 56;
        gdt[6] = base >> 32;
        #[repr(C, packed)]
        struct Ptr { limit: u16, base: u64 }
        let ptr = Ptr { limit: 55, base: addr_of!(GDT) as u64 };
        asm!("lgdt [{}]", in(reg) &ptr);
        asm!("ltr {0:x}", in(reg) 0x28u16);
    }
}
pub fn set_kernel_stack(top: u64) { unsafe { (*addr_of_mut!(TSS)).rsp[0] = top } }
