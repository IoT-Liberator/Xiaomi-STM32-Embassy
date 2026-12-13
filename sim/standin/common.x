/* Shared by boot.x and app.x: vectors first, code, then zero-size checks. Nothing is copied to
   RAM at start-up, so initialised data is refused at link time. */
ENTRY(reset)
SECTIONS
{
  .vectors ORIGIN(FLASH) : { KEEP(*(.vectors)) } > FLASH
  .text : { *(.text.entry) *(.text .text.*) *(.rodata .rodata.*) . = ALIGN(4); } > FLASH
  .data : { *(.data .data.*) } > RAM AT > FLASH
  .bss (NOLOAD) : { *(.bss .bss.*) *(COMMON) } > RAM
  /DISCARD/ : { *(.ARM.exidx .ARM.exidx.* .ARM.extab .ARM.extab.*) }
}
ASSERT(SIZEOF(.data) == 0, "stand-in: initialised data is not supported")
ASSERT(SIZEOF(.vectors) == 0x1C4, "stand-in: vector table is not 16 + 97 entries")
