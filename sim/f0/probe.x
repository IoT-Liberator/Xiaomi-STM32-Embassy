/* Simulation only. The ELF starts after the host-supplied application vectors.
 * Neither a bootloader nor a vector table is linked into this probe. */
ENTRY(reset)
EXTERN(exception)
MEMORY {
    FLASH : ORIGIN = 0x08002100, LENGTH = 56K - 256
    RAM : ORIGIN = 0x20000200, LENGTH = 8K - 512
}
SECTIONS {
    .text : { *(.text .text.*) *(.rodata .rodata.*) } > FLASH
    .data : { *(.data .data.*) } > RAM
    .bss (NOLOAD) : { *(.bss .bss.*) } > RAM
    /DISCARD/ : { *(.ARM.exidx* .ARM.extab*) }
}
ASSERT(SIZEOF(.data) + SIZEOF(.bss) == 0, "probe has no RAM initialization code")
