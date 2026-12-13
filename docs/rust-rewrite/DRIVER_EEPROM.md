# Settings EEPROM: start-up read-out (WP-2.4e) and the filter-use write

Status: runs on the 3H's STM32 (2026-12-11: the filter life, which needs a recognised read-out, is shown there). Layout and field meanings: [EEPROM_LAYOUT.md](EEPROM_LAYOUT.md).
The device is read at start. v17's own fields are written as v17 writes them, only into a recognised image (see "Writes").

## What the firmware does

- `drv-ee24` (`mcu/crates/drivers/ee24`) is the driver for 24C64-class devices: random reads of at most 16 bytes, each
  one I2C transaction (two address bytes, high byte first, then the read), and `load_verified`, which reads the whole device,
  reads it a second time and compares. A failed transfer is tried three times; a difference between the passes fails the load
  with the address of the first differing byte. I2C has no checksum, so the second pass is the only protection the image has
  against a corrupted transfer; the retained image is used for backup.
- `app-3h/src/nv.rs` runs up to three verified loads (100 ms apart, placeholders) into a static 8 KiB buffer and classifies the
  result: **recognised** (v17 model marker present, EEPROM_LAYOUT §2), **unrecognised** (verified, no marker; a blank device is
  this case) or **unreadable** (no verified load). It logs the state and a 32-bit digest of the image, never content.
- Unrecognised and unreadable are reported to the host as `FaultCode::Nvm`: bit 5 of `Status.faults` and, when the level
  changes after the link is up, a reliable `Event::Fault` ([LINK_SERVICE.md](LINK_SERVICE.md)). A read-out that ends before the
  link's first Status is part of that baseline and sends no event.
- `app-3h/src/i2c1.rs` owns I2C1. The read-out and the T/RH polling run concurrently in that one task: the read-out takes
  the bus for one chunk at a time, a T/RH step for its two transfers (fetch command and read stay adjacent on the bus),
  so the T/RH path does not wait for the EEPROM: on hardware a clean read-out takes about 2 s at
  100 kHz (1024 transfers of about 1.7 ms), and one with bus time-outs can take much longer than the T/RH stale limit.
  Each transfer blocks thread mode for at most the 5 ms bus time-out and then yields; the supervisor runs on the interrupt
  executor and is not affected.

- The retained image stays as it was read at start; the host has no read-out of it (the binary link that carried one was removed on 2026-12-09, and the units are backed up over SWD).

## Writes

Writes go only into a recognised v17 image. The owner withdrew the backup-before-write gate on 2026-12-05: the units are
backed up over SWD, and the bench that tests the writes has a backup.

- `drv-ee24` has one write, `write_page`: two address bytes and at most 32 data bytes in one transaction, refused (`Range`,
  nothing sent) when the bytes would cross a 32-byte page or the end of the device. Host tests check the transaction, the
  refusals and, as a property, every start and length. A load is still only address writes followed by reads.
- `app-3h/src/nv.rs` keeps a table of v17 words (`Cell`): stored and wanted value per word. It writes them only when the
  image is recognised. A wanted value equal to the stored one is not written. Each write is read back every 2 ms for up to 20 ms (the
  device does not answer while it programs, at most 5 ms); a mismatch or no answer is retried twice, then the writer tries
  again 5 s later.
- What is written, as v17 does (MIIO_PARITY.md): `FILTER_USE` and `USE_TIME`, `PURIFY_VOLUME`, `AQI_SUM`, `AQI_SAMPLES`
  every 300 running passes (`0x0800F336`..`0x0800F478`), a new filter tag's use and a filter reset at once; the settings
  (mode word, LED level, run state, child lock, beep) when they change; the speeds, filter lifetime, AQI threshold, app
  extra, country and temperature unit when a MIIO write changes them. The settings and speeds are read back at start.
  The factory reset still writes nothing of its own (EEPROM_LAYOUT §10).
- In simulation the EEPROM model counts data bytes written; `nv.robot` never confirms a backup with the fan running for
  300 s, so every test there still requires zero.

## Not done here

- An unrecognised device is only reported. v17 would initialise it; we must not write.

## Simulation

`sim/renode/models/Ee24Model.cs` on I2C1 at 0x50 (marker present after reset; `Blank`, `Poke`, `Peek`, `Digest`, `Reads`,
`DataWrites`, `GlitchOnRead`, `Noisy`). Limits of the pinned simulator (SIMULATION.md): a peripheral cannot refuse a transfer,
so an absent device and a bus error cannot be simulated (the retry and bus-error paths are covered by host tests only; an
absent device would read as blank); the master asks the model for a block and consumes what it needs, so the model's address
counter does not advance; no write-cycle time; transfers take almost no virtual time (a verified load ends about 0.3 to 0.4 s after
start, against about 2 s expected on hardware).

`nv.robot`: the whole device is read twice, the logged digest equals the model's, nothing is written; a blank device is a
storage fault; one glitched transfer is caught by the second pass and the retried load is correct; a device that never reads
the same twice is unreadable, reported as level and event, and the T/RH readings start on time all the same.

The storage fault reaches the host as bit 5 of the service 91 fault mask (91:3).

Until the read-out has ended, the firmware asks for no motor speed: the start-up settings are a placeholder (power on), so a
stored Off would otherwise run the motor for the length of the read-out. After a recognised read-out the stored settings
apply; after an unrecognised or unreadable one the start-up settings stay (power on, Auto). `nv.robot` checks both: a stored
Off with a read-out slowed by a retry never runs the motor, and after a failed read-out the motor starts only once no EEPROM
read is left.

Mutants (all must be rejected by `cargo xtask sim-mutants`): `mutant-nv-no-verify`, `mutant-nv-marker-ignored`,
`mutant-nv-writes`, `mutant-nv-confirm-unchecked`, `mutant-nv-fault-dropped`, `mutant-nv-blocks-th`,
`mutant-nv-demand-early`.

## For the bench (WP-0.4)

Read-out time and error rate on the real bus; whether the T/RH sensor and the RFID reader tolerate the interleaved traffic;
the part marking (the plan names an FT24C64A, SITE_PLAN §3).
