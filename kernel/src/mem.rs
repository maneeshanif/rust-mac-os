//! Physical frames, kernel heap and page tables.
use crate::io::Lock;
use alloc::alloc::{GlobalAlloc, Layout};
use core::ptr::null_mut;

const FRAME: u64 = 4096;
const MAX_FRAMES: usize = 1 << 20; // 4 GiB, the identity-mapped range
const HEAP: u64 = 48 * 1024 * 1024;

struct Node { size: usize, next: *mut Node }
struct Heap { free: *mut Node, used: usize, total: usize }
unsafe impl Send for Heap {}
struct Frames { bits: [u64; MAX_FRAMES / 64], total: usize, used: usize }

static HEAP_STATE: Lock<Heap> = Lock::new(Heap { free: null_mut(), used: 0, total: 0 });
static FRAMES: Lock<Frames> = Lock::new(Frames { bits: [u64::MAX; MAX_FRAMES / 64], total: 0, used: 0 });

const fn up(x: usize, a: usize) -> usize { (x + a - 1) & !(a - 1) }

pub struct Allocator;
unsafe impl GlobalAlloc for Allocator {
    unsafe fn alloc(&self, l: Layout) -> *mut u8 {
        let (size, align) = (up(l.size().max(16), 16), l.align().max(16));
        HEAP_STATE.with(|h| {
            let mut link: *mut *mut Node = &mut h.free;
            while !(*link).is_null() {
                let node = *link;
                let start = up(node as usize, align);
                let pad = start - node as usize;
                if (*node).size >= pad + size {
                    let rest = (*node).size - pad - size;
                    let mut after = (*node).next;
                    if rest > 0 {
                        let tail = (start + size) as *mut Node;
                        tail.write(Node { size: rest, next: after });
                        after = tail;
                    }
                    if pad > 0 { (*node).size = pad; (*node).next = after; } else { *link = after; }
                    h.used += size;
                    return start as *mut u8;
                }
                link = &mut (*node).next;
            }
            null_mut()
        })
    }
    unsafe fn dealloc(&self, ptr: *mut u8, l: Layout) {
        let size = up(l.size().max(16), 16);
        HEAP_STATE.with(|h| { h.used -= size; insert(h, ptr as *mut Node, size) })
    }
}

/// Insert a block keeping the list sorted, merging neighbours.
unsafe fn insert(h: &mut Heap, block: *mut Node, size: usize) {
    let mut prev: *mut Node = null_mut();
    let mut next = h.free;
    while !next.is_null() && next < block { prev = next; next = (*next).next; }
    block.write(Node { size, next });
    if !next.is_null() && block as usize + size == next as usize {
        (*block).size += (*next).size;
        (*block).next = (*next).next;
    }
    if prev.is_null() { h.free = block; }
    else if prev as usize + (*prev).size == block as usize {
        (*prev).size += (*block).size;
        (*prev).next = (*block).next;
    } else { (*prev).next = block; }
}

/// `regions` are usable (base, length) ranges from the firmware memory map.
pub fn init(regions: &[(u64, u64)], reserved_end: u64) {
    let mut heap_base = 0;
    for &(base, len) in regions {
        let start = up(base.max(reserved_end) as usize, FRAME as usize) as u64;
        let end = (base + len).min(1 << 32);
        if heap_base == 0 && end > start && end - start >= HEAP {
            heap_base = start;
            HEAP_STATE.with(|h| unsafe { h.total = HEAP as usize; insert(h, start as *mut Node, HEAP as usize) });
        }
    }
    assert!(heap_base != 0, "not enough memory for the heap (need 128 MB+)");
    FRAMES.with(|f| {
        for &(base, len) in regions {
            let mut a = up(base.max(reserved_end) as usize, FRAME as usize) as u64;
            while a + FRAME <= (base + len).min(1 << 32) {
                if a < heap_base || a >= heap_base + HEAP {
                    let i = (a / FRAME) as usize;
                    f.bits[i / 64] &= !(1 << (i % 64));
                    f.total += 1;
                }
                a += FRAME;
            }
        }
    });
}

pub fn alloc_frame() -> Option<u64> {
    FRAMES.with(|f| {
        let w = f.bits.iter().position(|&w| w != u64::MAX)?;
        let b = f.bits[w].trailing_ones() as usize;
        f.bits[w] |= 1 << b;
        f.used += 1;
        Some(((w * 64 + b) as u64) * FRAME)
    })
}
pub fn free_frame(addr: u64) {
    FRAMES.with(|f| {
        let i = (addr / FRAME) as usize;
        if f.bits[i / 64] & (1 << (i % 64)) != 0 { f.bits[i / 64] &= !(1 << (i % 64)); f.used -= 1; }
    })
}

pub const USER_BASE: u64 = 0x80_0000_0000;
pub const USER_STACK_TOP: u64 = USER_BASE + 0x10_000;

/// A new address space: the kernel stays supervisor-only, the program gets one
/// code page at USER_BASE and one stack page. Returns (cr3, frames to free).
pub fn user_space(code: &[u8]) -> Result<(u64, alloc::vec::Vec<u64>), &'static str> {
    if code.len() > 4096 { return Err("program too large"); }
    let mut f = alloc::vec::Vec::new();
    for _ in 0..6 {
        match alloc_frame() {
            Some(x) => f.push(x),
            None => { f.into_iter().for_each(free_frame); return Err("out of memory"); }
        }
    }
    let (pml4, pdpt, pd, pt, text, stack) = (f[0], f[1], f[2], f[3], f[4], f[5]);
    unsafe {
        for &t in &f { core::ptr::write_bytes(t as *mut u8, 0, 4096); }
        let cr3: u64;
        core::arch::asm!("mov {}, cr3", out(reg) cr3);
        *(pml4 as *mut u64) = *((cr3 & !0xfff) as *const u64); // shared kernel mapping
        *(pml4 as *mut u64).add(1) = pdpt | 7;
        *(pdpt as *mut u64) = pd | 7;
        *(pd as *mut u64) = pt | 7;
        *(pt as *mut u64) = text | 5; // present, user, read-only
        *(pt as *mut u64).add(15) = stack | 7;
        core::ptr::copy_nonoverlapping(code.as_ptr(), text as *mut u8, code.len());
    }
    Ok((pml4, f))
}

/// Check a pointer from the running process before the kernel reads it.
pub fn user_slice<'a>(ptr: u64, len: u64) -> Option<&'a [u8]> {
    let end = ptr.checked_add(len)?;
    let within = |base: u64| ptr >= base && end <= base + 4096;
    if len > 1024 || !(within(USER_BASE) || within(USER_STACK_TOP - 4096)) { return None; }
    Some(unsafe { core::slice::from_raw_parts(ptr as *const u8, len as usize) })
}

/// (heap used, heap total, frames used, frames total)
pub fn stats() -> (usize, usize, usize, usize) {
    let h = HEAP_STATE.with(|h| (h.used, h.total));
    let f = FRAMES.with(|f| (f.used, f.total));
    (h.0, h.1, f.0, f.1)
}

/// Maps a frame at a high virtual address, writes through it, then undoes it all.
pub fn vm_test() -> Result<(), &'static str> {
    const VIRT: u64 = 0x80_0000_0000;
    let mut used = [0u64; 4];
    for slot in used.iter_mut() { *slot = alloc_frame().ok_or("out of frames")?; }
    let [pdpt, pd, pt, page] = used;
    let cr3: u64;
    unsafe {
        core::arch::asm!("mov {}, cr3", out(reg) cr3);
        for t in [pdpt, pd, pt, page] { core::ptr::write_bytes(t as *mut u8, 0, 4096); }
        let pml4 = (cr3 & !0xfff) as *mut u64;
        *(pdpt as *mut u64) = pd | 3;
        *(pd as *mut u64) = pt | 3;
        *(pt as *mut u64) = page | 3;
        pml4.add(1).write_volatile(pdpt | 3);
        (VIRT as *mut u64).write_volatile(0xC0FFEE);
        let seen = (page as *const u64).read_volatile();
        pml4.add(1).write_volatile(0);
        core::arch::asm!("mov cr3, {}", in(reg) cr3);
        for f in used { free_frame(f); }
        if seen == 0xC0FFEE { Ok(()) } else { Err("mapping did not reach the frame") }
    }
}
