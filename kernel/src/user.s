/* Ring 3 programs. Each is position independent and copied into its own pages.
   System calls: int 0x80 with rax = 0 exit, 1 write(rdi ptr, rsi len), 2 sleep(rdi ticks) */
.section .rodata
.macro PROG name
.global prog_\name
.global prog_\name\()_end
prog_\name:
.endm

PROG hello
  lea rdi, [rip + 1f]
  mov rsi, 31
  mov rax, 1
  int 0x80
  xor rax, rax
  int 0x80
1: .ascii "hello from ring 3 user process\n"
prog_hello_end:

PROG crash
  mov rax, 0x100000
  mov rax, [rax]
  ud2
prog_crash_end:

PROG spin
1: jmp 1b
prog_spin_end:

PROG count
  mov rbx, 5
2: lea rdi, [rip + 1f]
  mov rsi, 5
  mov rax, 1
  int 0x80
  mov rdi, 100
  mov rax, 2
  int 0x80
  dec rbx
  jnz 2b
  xor rax, rax
  int 0x80
1: .ascii "tick\n"
prog_count_end:
