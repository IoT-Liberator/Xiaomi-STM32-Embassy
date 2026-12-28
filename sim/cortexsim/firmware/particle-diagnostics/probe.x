/* CortexSim only. No flash segment, vector table, loader header or startup data.
 * The peer owns the first KiB of SRAM. The top 16 KiB hold the stack on
 * the smallest emulated controller (48 KiB SRAM). */
ENTRY(reset)
MEMORY {
    CODE : ORIGIN = 0x20000400, LENGTH = 31K
}
SECTIONS {
    .text : { *(.text .text.*) *(.rodata .rodata.*) } > CODE
    .data : { *(.data .data.*) } > CODE
    .bss (NOLOAD) : { *(.bss .bss.*) } > CODE
    /DISCARD/ : { *(.ARM.exidx* .ARM.extab*) }
}
ASSERT(SIZEOF(.data) + SIZEOF(.bss) == 0, "probe has no RAM initialization code")
