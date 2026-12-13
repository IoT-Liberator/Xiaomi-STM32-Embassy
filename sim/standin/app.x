/* Stand-in stock application: the primary slot behind its 0x200-byte header. */
MEMORY
{
  FLASH : ORIGIN = 0x0800C200, LENGTH = 0x33E00
  RAM   : ORIGIN = 0x20000000, LENGTH = 0x4000
}
_stack_top = ORIGIN(RAM) + LENGTH(RAM);
INCLUDE common.x
