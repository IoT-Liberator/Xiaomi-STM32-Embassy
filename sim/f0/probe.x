/* No vector table or boot header. CortexSim supplies the initial SP and PC.
 * The first 256 bytes of SRAM belong to the simulation peer. All other
 * mutable state lives on the stack, descending from 0x20002000. */
ENTRY(probe)
MEMORY {
    FLASH : ORIGIN = 0x08002000, LENGTH = 56K
    RAM : ORIGIN = 0x20000100, LENGTH = 8K - 256
}
SECTIONS {
    .text : { *(.text .text.*) *(.rodata .rodata.*) } > FLASH
    .data : { *(.data .data.*) } > RAM
    .bss (NOLOAD) : { *(.bss .bss.*) } > RAM
    /DISCARD/ : { *(.ARM.exidx* .ARM.extab*) }
}
ASSERT(SIZEOF(.data) + SIZEOF(.bss) == 0, "probe has no RAM initialization code")
