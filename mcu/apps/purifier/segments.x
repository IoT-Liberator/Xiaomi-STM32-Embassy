/* Application only. Leave the first 8 KiB and unobserved flash outside
 * the padded executable untouched. The Cortex-M0 maps SRAM to address 0. */
ENTRY(reset)
MEMORY {
    FLASH : ORIGIN = APP_BASE, LENGTH = PROGRAM_BYTES
    RAM : ORIGIN = 0x20000000, LENGTH = RAM_BYTES
}
_stack_start = ORIGIN(RAM) + LENGTH(RAM);
SECTIONS {
    .vector_table : {
        LONG(_stack_start)
        LONG(reset)
        LONG(HardFault)
        LONG(HardFault)
        . = . + 7 * 4;
        LONG(HardFault) /* SVC */
        . = . + 2 * 4;
        LONG(HardFault) /* PendSV */
        LONG(HardFault) /* SysTick deadline */
        KEEP(*(.irq_vectors))
    } > FLASH
    .text : { *(.HardFault.user) *(.text .text.*) *(.rodata .rodata.*) } > FLASH
    /* The M0 aliases this table at address zero. DMA, the reset latch
       and the downward-growing stack have disjoint ownership. */
    .reserved (NOLOAD) : {
        _ram_vectors = .;
        . += SIZEOF(.vector_table);
        _radio_rx = .;
        . += 32;
        _motor_latch = .;
        . += 4;
        _stack_limit = .;
    } > RAM
    .data : { *(.data .data.*) } > RAM
    .bss (NOLOAD) : { *(.bss .bss.*) } > RAM
    /DISCARD/ : { *(.ARM.exidx* .ARM.extab*) }
}
ASSERT(SIZEOF(.vector_table) == 192, "expected 16 exceptions and 32 IRQ vectors")
ASSERT(SIZEOF(.data) + SIZEOF(.bss) == 0, "static RAM would overlap remapped vectors")
