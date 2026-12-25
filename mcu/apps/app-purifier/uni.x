
/* One program, the same bytes on every board. What only the boards with an STM32F412 need
   comes last: the file of the Smartmi ends at 0x0803BC91, all the others go on to
   0x0803F7FC. */
MEMORY {
  BIG : ORIGIN = 0x2000C000, LENGTH = 0x4000
  PARTS : ORIGIN = 0x08037600, LENGTH = 0x0803F7FC - 0x08037600
}
SECTIONS {
  .only_smartmi : ALIGN(4) { *(.text.*ports_gd5board4gd327smartmi*) . = ALIGN(4); } > PARTS
  .only_gd : ALIGN(512) { *(.rodata.only_gd.*) *(.text.*ports_gd* .rodata.*ports_gd* .text.*embassy_stm32_f1* .rodata.*embassy_stm32_f1*) . = ALIGN(4); __smartmi_end = .; } > PARTS
  .only_elite : ALIGN(4) { *(.text.*ports_st5board7receive* .text.*ports_st5board4f4125elite*) . = ALIGN(4); } > PARTS
  .only_st : ALIGN(512) { *(.rodata.only_st.*) *(.text.*ports_st* .rodata.*ports_st* .text.*embassy_stm32_f4* .rodata.*embassy_stm32_f4*) . = ALIGN(4); } > PARTS
}
INSERT BEFORE .text;
ASSERT(__smartmi_end <= 0x0803BC91, "the file of the Smartmi ends before its part does");
/* Only an STM32F412 has this memory. The program clears it itself. */
SECTIONS {
  .big (NOLOAD) : ALIGN(4) { __sbig = .; *(.bss.*app_purifier*5three*POOL*) . = ALIGN(4); __ebig = .; } > BIG
}
INSERT BEFORE .bss;
