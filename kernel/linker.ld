ENTRY(_start)
SECTIONS {
  . = 1M;
  .boot   : { KEEP(*(.multiboot2)) }
  .text   : ALIGN(4K) { *(.text .text.*) }
  .rodata : ALIGN(4K) { *(.rodata .rodata.*) }
  .data   : ALIGN(4K) { *(.data .data.*) *(.got .got.*) }
  .bss    : ALIGN(4K) { *(.bss .bss.*) *(COMMON) }
  __kernel_end = ALIGN(4K);
  /DISCARD/ : { *(.eh_frame) *(.note.*) }
}
