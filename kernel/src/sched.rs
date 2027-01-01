//! Preemptive round-robin scheduler: kernel threads and isolated user processes.
use crate::{io::{outb, Lock}, mem};
use alloc::{boxed::Box, string::{String, ToString}, vec, vec::Vec};
use core::arch::asm;
use core::sync::atomic::{AtomicU64, Ordering};

const STACK: usize = 2048; // u128 words = 32 KiB

pub struct Task {
    pub id: u64,
    pub name: &'static str,
    pub user: bool,
    rsp: u64,
    cr3: u64,
    pub ticks: u64,
    halted: bool,
    dead: bool,
    wake: u64,
    stack: Option<Box<[u128]>>,
    frames: Vec<u64>,
}
struct Sched { tasks: Vec<Task>, current: usize, next_id: u64 }

static SCHED: Lock<Sched> = Lock::new(Sched { tasks: Vec::new(), current: 0, next_id: 0 });
/// Text written by user processes, drained by the desktop.
static CONSOLE: Lock<Vec<String>> = Lock::new(Vec::new());
pub static TICKS: AtomicU64 = AtomicU64::new(0);

fn cr3() -> u64 { let v; unsafe { asm!("mov {}, cr3", out(reg) v) }; v }

fn push(name: &'static str, rsp: u64, cr3: u64, user: bool, stack: Option<Box<[u128]>>, frames: Vec<u64>) -> u64 {
    SCHED.with(|s| {
        let id = s.next_id;
        s.next_id += 1;
        s.tasks.push(Task { id, name, user, rsp, cr3, ticks: 0, halted: false, dead: false, wake: 0, stack, frames });
        id
    })
}

pub fn init() { push("desktop", 0, cr3(), false, None, Vec::new()); }

/// Builds the interrupt frame a new task "returns" into.
fn new_stack(entry: u64, cs: u64, ss: u64, user_rsp: Option<u64>) -> (Box<[u128]>, u64) {
    let mut stack = vec![0u128; STACK].into_boxed_slice();
    let top = unsafe { stack.as_mut_ptr().add(STACK) } as *mut u64;
    unsafe {
        let frame = [ss, user_rsp.unwrap_or(top as u64 - 8), 0x202, cs, entry];
        for (i, v) in frame.iter().enumerate() { top.sub(i + 1).write(*v); }
        for i in 6..=20 { top.sub(i).write(0); }
        let rsp = top.sub(20) as u64;
        (stack, rsp)
    }
}

pub fn spawn(name: &'static str, entry: extern "C" fn() -> !) {
    let (stack, rsp) = new_stack(entry as *const () as u64, 0x08, 0x10, None);
    push(name, rsp, cr3(), false, Some(stack), Vec::new());
}

/// Loads a program into a fresh address space and runs it in ring 3.
pub fn spawn_user(name: &'static str, code: &[u8]) -> Result<u64, &'static str> {
    if SCHED.with(|s| s.tasks.len()) >= 32 { return Err("too many processes"); }
    let (root, frames) = mem::user_space(code)?;
    let (stack, rsp) = new_stack(mem::USER_BASE, 0x23, 0x1B, Some(mem::USER_STACK_TOP - 8));
    Ok(push(name, rsp, root, true, Some(stack), frames))
}

/// Picks the next runnable task. Task 0 is always runnable.
fn switch(s: &mut Sched, rsp: u64) -> u64 {
    let c = s.current;
    s.tasks[c].rsp = rsp;
    let now = TICKS.load(Ordering::Relaxed);
    let n = s.tasks.len();
    let next = (1..=n).map(|k| (c + k) % n).find(|&i| !s.tasks[i].dead && s.tasks[i].wake <= now).unwrap_or(0);
    s.current = next;
    let t = &s.tasks[next];
    if let Some(stack) = &t.stack {
        crate::gdt::set_kernel_stack(unsafe { stack.as_ptr().add(STACK) } as u64);
    }
    if t.cr3 != cr3() { unsafe { asm!("mov cr3, {}", in(reg) t.cr3) } }
    t.rsp
}

#[no_mangle]
extern "C" fn timer_tick(rsp: u64) -> u64 {
    TICKS.fetch_add(1, Ordering::Relaxed);
    unsafe { outb(0x20, 0x20) };
    SCHED.with(|s| {
        if s.tasks.is_empty() { return rsp; }
        let c = s.current;
        if !s.tasks[c].halted { s.tasks[c].ticks += 1; }
        switch(s, rsp)
    })
}

#[no_mangle]
extern "C" fn syscall_dispatch(rsp: u64) -> u64 {
    // Stack layout after the pushes: r15..r8, rbp, rdi, rsi, rdx, rcx, rbx, rax
    let regs = rsp as *const u64;
    let (rax, rdi, rsi) = unsafe { (*regs.add(14), *regs.add(9), *regs.add(10)) };
    match rax {
        1 => {
            // Only ever read memory that belongs to the calling process.
            let text = mem::user_slice(rdi, rsi).map(|b| String::from_utf8_lossy(b).to_string());
            let text = text.unwrap_or_else(|| "[bad pointer in write]".into());
            CONSOLE.with(|c| if c.len() < 100 { c.push(text) });
            rsp
        }
        2 => SCHED.with(|s| {
            let c = s.current;
            s.tasks[c].wake = TICKS.load(Ordering::Relaxed) + rdi.min(6000);
            switch(s, rsp)
        }),
        _ => SCHED.with(|s| { let c = s.current; s.tasks[c].dead = true; switch(s, rsp) }),
    }
}

/// A user process faulted: end it and wait for the timer to switch away for good.
pub fn kill_current(why: &str) -> ! {
    let name = SCHED.with(|s| { let c = s.current; s.tasks[c].dead = true; (s.tasks[c].name, s.tasks[c].id) });
    CONSOLE.with(|c| c.push(alloc::format!("process {} ({}) killed: {why}", name.1, name.0)));
    loop { unsafe { asm!("sti", "hlt") } }
}

pub fn kill(id: u64) -> bool {
    SCHED.with(|s| s.tasks.iter_mut().find(|t| t.id == id && t.user && !t.dead).map(|t| t.dead = true).is_some())
}

/// Free dead processes. Only the desktop task (index 0) calls this.
pub fn reap() {
    let dead: Vec<Task> = SCHED.with(|s| {
        if s.current != 0 { return Vec::new(); }
        let mut out = Vec::new();
        let mut i = 1;
        while i < s.tasks.len() {
            if s.tasks[i].dead { out.push(s.tasks.remove(i)); } else { i += 1; }
        }
        out
    });
    for t in dead { for f in t.frames { mem::free_frame(f); } }
}

pub fn take_console() -> Vec<String> { CONSOLE.with(core::mem::take) }
pub fn list() -> Vec<(u64, &'static str, bool, u64)> {
    SCHED.with(|s| s.tasks.iter().map(|t| (t.id, t.name, t.user, t.ticks)).collect())
}
pub fn uptime() -> u64 { TICKS.load(Ordering::Relaxed) / 100 }

/// Sleep until the next interrupt. Time spent here is not billed to the task.
pub fn idle() {
    let mine = SCHED.with(|s| { let c = s.current; s.tasks[c].halted = true; s.tasks[c].id });
    unsafe { asm!("hlt") }
    SCHED.with(|s| if let Some(t) = s.tasks.iter_mut().find(|t| t.id == mine) { t.halted = false });
}
