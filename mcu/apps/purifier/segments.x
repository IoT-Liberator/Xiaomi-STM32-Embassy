/* Application only. Leave the first 8 KiB and unobserved flash outside
 * the padded executable untouched. The Cortex-M0 maps SRAM to address 0. */
ENTRY(reset)
INCLUDE memory.x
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
        . += RADIO_RX_BYTES;
        _motor_latch = .;
        . += MOTOR_LATCH_BYTES;
        _stack_limit = .;
    } > RAM
    .data : { *(.data .data.*) } > RAM
    .bss (NOLOAD) : { *(.bss .bss.*) } > RAM
    /DISCARD/ : { *(.ARM.exidx* .ARM.extab*) }
}
ASSERT(SIZEOF(.vector_table) == VECTOR_BYTES, "vector count disagrees with processor")
ASSERT(SIZEOF(.data) + SIZEOF(.bss) == 0, "static RAM would overlap remapped vectors")
