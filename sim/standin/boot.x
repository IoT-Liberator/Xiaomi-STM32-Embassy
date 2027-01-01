/* Stand-in bootloader: sectors 0-1 (docs/firmware/bootloaders.md section 2). Its RAM is the lowest 16 KiB,
   far from the record our application keeps at the top of RAM across a reset. */
MEMORY
{
  FLASH : ORIGIN = 0x08000000, LENGTH = 0x8000
  RAM   : ORIGIN = 0x20000000, LENGTH = 0x4000
}
_stack_top = ORIGIN(RAM) + LENGTH(RAM);
INCLUDE common.x
