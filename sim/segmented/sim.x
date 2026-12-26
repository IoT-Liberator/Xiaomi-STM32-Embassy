/* Simulation only. The first SRAM word is the peer's execution permit. */
ENTRY(reset)
MEMORY {
    FLASH : ORIGIN = 0x08002000, LENGTH = 56K
    RAM : ORIGIN = 0x20000004, LENGTH = 8K - 4
}
SECTIONS {
    .vectors : { LONG(ORIGIN(RAM) + LENGTH(RAM)); LONG(reset); } > FLASH
    .text : { *(.text .text.*) *(.rodata .rodata.*) } > FLASH
    .data : { *(.data .data.*) } > RAM
    .bss (NOLOAD) : { *(.bss .bss.*) } > RAM
    /DISCARD/ : { *(.ARM.exidx* .ARM.extab*) }
}
ASSERT(SIZEOF(.data) + SIZEOF(.bss) == 0, "no static RAM initialization")
