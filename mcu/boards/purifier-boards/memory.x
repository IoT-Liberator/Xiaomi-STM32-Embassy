/* Sectors 0-1: stock bootloader; sector 2: stock mode flag, never ours.
 * Primary slot starts 0x0800C000 with a 512-byte stock header.
 * The stock bootloader selects the vector table at 0x0800C200 and calls its reset entry with
 * interrupts enabled. That address holds the start-up-only table (EARLY, .early_vectors, see
 * purifier/src/boot/slot_entry.rs); the run-time table of cortex-m-rt (.vector_table) starts FLASH.
 * VTOR constraint: both addresses are 512-byte aligned, so each table must stay <= 512 bytes
 * (F412: 16 + 97 vectors = 452 bytes; cortex-m-rt asserts this for its table at link time).
 * Staging slot starts 0x08040000 and occupies the final 256 KiB. */
MEMORY
{
  EARLY : ORIGIN = 0x0800C200, LENGTH = 512
  FLASH : ORIGIN = 0x0800C400, LENGTH = 208K - 1024
  /* Last 16 bytes: call entry word (src/boot/call_record.rs) and motor
   * history (src/boot/retained_state/ram.rs). No section may touch them. */
  RAM : ORIGIN = 0x20000000, LENGTH = 256K - 16
}

SECTIONS
{
  .early_vectors ORIGIN(EARLY) :
  {
    KEEP(*(.early_vectors));
  } > EARLY
}
