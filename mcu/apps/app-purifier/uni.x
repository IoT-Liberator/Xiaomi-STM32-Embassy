
/* One program, five places. FLASH is in the file of every board. These hold what only some
   boards need, where the files of the others have nothing or something else. The first
   512 bytes of a file are the table that its loader jumps through. */
MEMORY {
  BIG : ORIGIN = 0x2000C000, LENGTH = 0x4000
  GD : ORIGIN = 0x08008200, LENGTH = 0x0800C400 - 0x08008200
  ST : ORIGIN = 0x0803BE00, LENGTH = 0x0803FFE8 - 0x0803BE00
  ELITE : ORIGIN = 0x08008200, LENGTH = 0x0800C400 - 0x08008200
  SMARTMI : ORIGIN = 0x08002200, LENGTH = 0x08008000 - 0x08002200
}
SECTIONS {
  .only_elite : ALIGN(4) { *(.rodata.only_elite.*) *(.text.*ports_st5board7receive* .text.*ports_st5board4f4125elite*) . = ALIGN(4); } > ELITE
  .only_smartmi : ALIGN(4) { *(.rodata.only_smartmi.*) *(.text.*ports_gd5board4gd327smartmi*) . = ALIGN(4); } > SMARTMI
  .only_gd : ALIGN(512) { *(.rodata.only_gd.*) *(.text.*ports_gd* .rodata.*ports_gd* .text.*embassy_stm32_f1* .rodata.*embassy_stm32_f1*) . = ALIGN(4); } > GD
  .only_st : ALIGN(512) { *(.rodata.only_st.*) *(.text.*ports_st* .rodata.*ports_st* .text.*embassy_stm32_f4* .rodata.*embassy_stm32_f4*) . = ALIGN(4); } > ST
}
INSERT BEFORE .text;
/* Only an STM32F412 has this memory. The program clears it itself. */
SECTIONS {
  .big (NOLOAD) : ALIGN(4) { __sbig = .; *(.bss.*app_purifier*5three*POOL*) . = ALIGN(4); __ebig = .; } > BIG
}
INSERT BEFORE .bss;
