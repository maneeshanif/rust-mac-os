/* Multiboot2 entry: GRUB leaves us in 32-bit mode; switch to 64-bit long mode. */
.section .multiboot2, "a"
.align 8
mb_start:
  .long 0xe85250d6
  .long 0
  .long mb_end - mb_start
  .long 0x100000000 - (0xe85250d6 + 0 + (mb_end - mb_start))
  .short 5
  .short 0
  .long 20
  .long 1024
  .long 768
  .long 32
  .align 8
  .short 0
  .short 0
  .long 8
mb_end:

.section .text
.code32
.global _start
_start:
  cli
  cld
  mov esi, ebx
  mov esp, offset boot_stack_top
  mov eax, offset pdpt
  or eax, 3
  mov dword ptr [pml4], eax
  mov ecx, 0
1:
  mov eax, ecx
  shl eax, 12
  add eax, offset page_dirs
  or eax, 3
  mov dword ptr [pdpt + ecx*8], eax
  inc ecx
  cmp ecx, 4
  jne 1b
  mov ecx, 0
2:
  mov eax, ecx
  shl eax, 21
  or eax, 0x83
  mov dword ptr [page_dirs + ecx*8], eax
  inc ecx
  cmp ecx, 2048
  jne 2b
  mov eax, offset pml4
  mov cr3, eax
  mov eax, cr4
  or eax, 0x20
  mov cr4, eax
  mov ecx, 0xC0000080
  rdmsr
  or eax, 0x100
  wrmsr
  mov eax, cr0
  or eax, 0x80000000
  mov cr0, eax
  lgdt [gdt_ptr]
  mov eax, offset long_start
  push 0x08
  push eax
  retf

.code64
long_start:
  mov ax, 0x10
  mov ds, ax
  mov es, ax
  mov ss, ax
  xor eax, eax
  mov fs, ax
  mov gs, ax
  mov edi, esi
  call kmain
3:
  hlt
  jmp 3b

/* Timer and system call: save registers, call Rust, resume whichever stack it returns. */
.macro ENTRY name, func
.global \name
\name:
  push rax
  push rbx
  push rcx
  push rdx
  push rsi
  push rdi
  push rbp
  push r8
  push r9
  push r10
  push r11
  push r12
  push r13
  push r14
  push r15
  mov rdi, rsp
  cld
  call \func
  mov rsp, rax
  pop r15
  pop r14
  pop r13
  pop r12
  pop r11
  pop r10
  pop r9
  pop r8
  pop rbp
  pop rdi
  pop rsi
  pop rdx
  pop rcx
  pop rbx
  pop rax
  iretq
.endm

ENTRY timer_entry, timer_tick
ENTRY syscall_entry, syscall_dispatch

.section .data
.align 8
gdt:
  .quad 0
  .quad 0x00209A0000000000
  .quad 0x0000920000000000
gdt_ptr:
  .short 23
  .long gdt

.section .bss
.align 4096
pml4: .skip 4096
pdpt: .skip 4096
page_dirs: .skip 16384
.align 16
boot_stack: .skip 65536
boot_stack_top:
