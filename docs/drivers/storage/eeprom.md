# Settings EEPROM

The [board declaration](../../boards/purifier/ac-m6-b01.md) supplies the EEPROM
bus and address. The [product selects the field layout](../../apps/purifier/eeprom-layout.md).
The five OLED profiles share a driver. The [3C and 4 Lite](#3c-and-4-lite)
read individual records in the polling loop. The number of bytes read
per pass describes the mapping. Physical capacity requires separate evidence.

| Profile | Storage bus, SCL/SDA | Rate | Bytes read per pass | Layout selection |
| --- | --- | ---: | ---: | --- |
| [3H](../../boards/purifier/ac-m6-b01.md) | I2C1 PB6/PB7 | 100 kHz | 8192 | `smartmi_air_ma4` + NUL at `0x0020` |
| [Elite](../../boards/purifier/meb1-board.md) | I2C1 PB8/PB9 | 400 kHz | 368 | Selected by product |
| [4](../../boards/purifier/mb5-board.md) | I2C1 PB6/PB7 | 100 kHz | 256 | `smartmi_air_va2` + NUL at `0x0020` |
| [4 Pro](../../boards/purifier/ac-m15-sc-b01.md) | I2C2 PB10/PB11 | 100 kHz | 256 | `smartmi_air_va2` + NUL at `0x0020` |
| [Smartmi](../../boards/purifier/za1-board.md) | I2C1 PB6/PB7 | 100 kHz | 768 | Selected by product |
| [3C mb4](../../boards/purifier/mb4-board.md), [3C mb4a](../../boards/purifier/mb4a-board.md) | I2C2 PB10/PB11 | 100 kHz | 19 across five records | Selected by product |
| [4 Lite](../../boards/purifier/rmb1-board.md) | I2C1 PB8/PB9 | 100 kHz | 10 across seven records | Selected by product |

On OLED boards the [RFID reader](rfid.md) shares this bus. On 3H, 4 and
4 Pro the [climate sensor](../sensors/climate.md) shares it too.

## Shared transfers

Every board uses [the controller's preference ownership](../../../mcu/crates/purifier-core/src/controller.rs).
Accepted requests claim just the setting they address, even when they
repeat the boot default. A read or a rejected command claims nothing.
Favorite level and Favorite RPM refer to the same choice. A verified
group is restored in one control pass, so a mode cannot take effect
halfway through loading its speed.

On all five OLED profiles, [Settings](../../../mcu/apps/purifier/src/storage/settings.rs)
starts one [EEPROM worker](../../../mcu/apps/purifier/src/storage/eeprom.rs).
It publishes an immutable boot image, then programs only requested
changes. The first comparison uses the decoded image, so requests
accepted during startup reach storage. The codec keeps foreign images,
unmapped bytes and read-only fields out of writes. The [RFID bus probe](rfid.md#start-of-the-reader)
waits for the initial read to finish, including on failure.

[`drv-ee24`](../../../mcu/crates/drivers/ee24/src/lib.rs) uses 7-bit address `0x50`
and two address bytes, high first. A random read writes the starting address
then reads data in the same transaction. `load_verified` reads the configured
region twice in 16-byte chunks, with up to three attempts per chunk on bus
errors. A random read costs 180 clocks for the two slave addresses, two
offset bytes and 16 data bytes with acknowledgements. That takes 1.8 ms at
100 kHz or 0.45 ms at 400 kHz before start, stop and clock stretching. The
[driver](../../../mcu/crates/drivers/ee24/src/lib.rs) checks this nominal cost
against the shared bus timeout of 5 ms at build time.
It reports the first mismatching offset. A matching second pass checks
repeatability. The application still has to recognise the layout.

The [device declarations](../../../mcu/crates/drivers/timing.rs) describe
the internal address width and any known physical capacity and page size.
The FT24C64A on the 3H has 8192 bytes and 32-byte pages. For the other
four shared-bus assemblies these dimensions remain unknown. The driver
retains a 32-byte write boundary for those assemblies. It rejects a write
that crosses the selected boundary, exceeds 32 data bytes or passes the
end of the layout window before sending any bytes. The transmit buffer
also reserves two bytes for the address.
An empty write sends nothing. All five OLED models keep requested and confirmed
values separately, so a change arriving during read-back can still be saved.
A successful MIIO write acknowledges a change in RAM before EEPROM confirmation.

## 3H

The [shared bus](../../../mcu/apps/purifier/src/runtime/shared_bus.rs) of the 3H
allows climate sampling between EEPROM transfers. A clean boot read takes 1024 transactions,
about two seconds at 100 kHz. A blocking transfer has a 5 ms timeout and yields
afterwards. The motor supervisor runs on a separate interrupt executor.

The [shared EEPROM task](../../../mcu/apps/purifier/src/storage/eeprom.rs)
allows up to three verified loads, 100 ms apart. On 3H the controller
requests zero speed until this finishes. A host or panel command accepted
during the read takes precedence over the corresponding stored field.
The first persistence pass compares the resulting settings with the boot
image. A recognised image supplies the
[settings records and counters](../../../mcu/apps/purifier/src/storage/settings/records.rs).
The [layout](../../../mcu/crates/purifier-storage/src/layout.rs) defines which
record supports those fields. The [calibration adapter](../../../mcu/apps/purifier/src/storage/settings/calibration.rs)
applies accepted speeds to the motor controller in nominal RPM.
An unreadable image or a verified image with a missing marker leaves the
boot defaults in effect (off, Auto), disables EEPROM writes and sets
bit 5 of the [service 91 fault mask](../../protocols/service-91/README.md) at `91:3`.
A blank device follows the missing-marker path. The firmware retains a
verified startup snapshot and logs its digest. MIIO has no full-image readout.

The [storage service](../../../mcu/crates/purifier-storage/src/sync.rs) writes
individual four-byte settings. The [filter identity and use](../../apps/purifier/filter-life.md#3h-tag-reconciliation)
have a separate sequence across two pages. For each of up to three write attempts it polls for
read-back every 2 ms, up to ten reads. A mismatching reply ends that attempt.
The task scans pending changes on request and every five seconds. It keeps
the original startup snapshot separate from the live cells.

Settings, speeds and MIIO-backed fields change on demand. The
[control loop](../../../mcu/apps/purifier/src/runtime/control.rs) checkpoints the
[filter account](../../apps/purifier/filter-life.md) and running statistics every 300 running seconds.
The EEPROM worker and [tag reader](rfid.md) have separate tasks and share the physical bus. Control also queues use on a tag change that supplies a new
value, a reset or an accepted use override. No host backup acknowledgement
participates in the write path.

## Elite, 4, 4 Pro and Smartmi

[The settings adapter](../../../mcu/apps/purifier/src/storage/settings.rs) verifies a prefix
rounded up to a 16-byte boundary before processing operator inputs. It rejects
the 3H marker on all four targets. Elite and Smartmi also reject the 4 family
marker. Neither has a verified positive identity marker here, so an erased
prefix can supply defaults on those two boards. On 4 and 4 Pro a matching
marker is required even on a synthetic blank image.

A failed load or rejected image leaves the application stopped by default.
It accepts subsequent operator commands in RAM with writes disabled.
All profiles report a storage fault at bit 5 of `91:3`.

The EEPROM worker leaves a 5 ms turn between dirty fields on prefix
boards. The cursor advances after each attempt so an unreadable cell
cannot starve the following ones. After an unverified write, the field stays dirty even
if the requested value returns to its last verified value. Smartmi checkpoints
its 24-byte gas record in one write at `0x02E0` on a power-off transition.
This fits the driver's 32-byte window. The physical page size is unconfirmed.
The [settings codec](../../../mcu/crates/purifier-storage/src/layout/settings.rs) leaves
unknown values and neighbouring bytes intact when a setting is unchanged.

## 3C and 4 Lite

The [I²C adapter](../../../mcu/apps/purifier/src/runtime/cooperative/settings.rs)
uses the address declared with the attachment (`0x50` on all three
profiles) and sends a two-byte offset, high byte first. Each
visit moves at most one data byte. A transaction has a 10 ms deadline.
A program operation waits until the tick 6 ms after STOP before read-back.
This covers the simulated 5 ms write cycle and a partial millisecond.

The [3C](../../../mcu/products/purifier/three_c.rs) and
[4 Lite](../../../mcu/products/purifier/rmb1/mod.rs) declarations select
a [preference map and filter format](../../../mcu/products/purifier/storage.rs).
[`BoardProfile::storage`](../../../mcu/boards/purifier-boards/src/board/profile.rs)
binds the selected layout to the physical bus. The EEPROM and radio adapters apply the same
[decoded preferences](../../../mcu/apps/purifier/src/numeric/preferences.rs).
Changing the radio map leaves storage addresses, units and checksums intact.

The [record manager](../../../mcu/crates/purifier-storage/src/sparse.rs) reads
the filter record twice, then the preferences in two passes. Matching
filter readings establish a separate [wear account](../../apps/purifier/filter-life.md#3c-and-4-lite).
Invalid or conflicting filter records disable counter writes. They do
not prevent preference restore. All mapped preferences must agree and
be in range before the controller restores untouched preferences as a group.
A live change during startup stays in force and is written back against
the confirmed bytes. For example, a short press that selects Sleep keeps
that mode and restores the saved Favorite speed and buzzer preference.
The [radio baseline](../../../mcu/crates/miot-session/src/session/reports.rs)
absorbs only restored fields. Pending changes and events retain their
acknowledgement state. Power always starts off and remains under live
control. An early power key press cannot cancel preference restore.
The [control pass](../../architecture/execution.md) holds the drive off
while startup reads are pending, even after acknowledging an ON command.

The [preference contract test](../../../mcu/apps/purifier/tests/segmented/restore.rs)
varies one stored field at a time through all its byte or word values on
each board. It compares the record manager with the numeric writer and
checks the resulting GET. This matters because the controller applies
the verified fields in sequence without rollback. All three profiles
accept the same three modes. Both 3Cs accept brightness 0–8 and Favorite
300–2200 RPM. The 4 Lite accepts brightness 0–2, Favorite levels 0–14
and temperature units 1–2. Buzzer and lock records encode booleans.
A new layout must keep its decoded values within the receiving profile.

A bad preference leaves the group unchanged and sets bit 5 of `91:3`.
An independently verified filter can still advance. A transfer failure
or failed write verification halts all EEPROM writes until reboot and
sets the same fault. The firmware never initializes an erased image.
The [layout](../../apps/purifier/eeprom-layout.md#3c-and-4-lite) describes which values survive
restart. Page size and write timing on the physical chips remain unverified.

The [sparse codec](../../../mcu/crates/purifier-storage/src/sparse.rs)
checks address width, mapped fields and any known capacity at build time.
For unknown page sizes it divides writes on eight-byte boundaries. This
covers the 8, 16 and 32 byte page hypotheses. The 4 Lite counter occupies
`0x0d–0x10`. A single write on a 16-byte part would wrap the final byte
to `0x00`, potentially even passing readback if the high byte was already
zero. Normally the controller programs three bytes, waits for the write
cycle, then programs the fourth and verifies the whole counter. A transfer
or verification failure halts further writes.

When increasing usage carries into the fourth byte, either ordinary write
order can leave a plausible but incorrect age. The [checkpoint sequence](../../../mcu/crates/purifier-storage/src/sparse.rs)
first writes and verifies `0xFE` at `0x10`, outside the valid seconds range.
It then writes the low three bytes and verifies the entire intermediate
record before replacing the marker with the final high byte. A final
read checks all four bytes. No other EEPROM address is involved.

After a restart with that marker the controller leaves usage unknown.
It reports the exhausted values (0% remaining, 1,000 days used, 0 days left)
and storage fault 32 on `91:3`. It never silently reconstructs an age from
the low bytes. An explicit filter reset can restore a valid record.

The [full-image tests](../../../sim/cortexsim/tests/segmented/storage.rs)
cover the page hypotheses and restart between completed write cycles.
The format has no journal. Neither the behavior during an interrupted
programming pulse nor the physical page size has been established.

## Simulation coverage

- [Segment host tests](../../../mcu/crates/purifier-storage/src/sparse/tests.rs)
  and [packed scenarios](../../../sim/cortexsim/tests/segmented/storage.rs) cover
  startup races with power alone or power followed by a mode change,
  read disagreement, delayed programming, read-back failure
  and byte preservation on synthetic images.
- [Driver tests](../../../mcu/crates/drivers/ee24/tests/driver.rs) cover addressing,
  range checks, bus errors and page boundaries.
- [Synchronisation tests](../../../mcu/crates/purifier-storage/tests/sync.rs) cover
  verified writes, failed read-back and changes that arrive during a write.
- [3H EEPROM scenarios](../../../sim/cortexsim/tests/settings_memory.rs) exercise both passes,
  blank and inconsistent images, climate polling and delayed motor start.
- [Product scenarios](../../../sim/cortexsim/tests/link/start_and_link.rs) seed model-specific
  prefixes and check persisted byte counts, selected values and saved power.
- The [EEPROM model](../../../sim/cortexsim/assembly/i2c.rs)
  withholds its acknowledgement during a write cycle, wraps writes inside a page
  and supports injected read errors. Its write time is a datasheet value.

## Settings across a firmware replacement

[Cold-start scenarios](../../../sim/cortexsim/tests/restart/saved_settings.rs)
use synthetic values in the 0.9.4 formats recorded at `d4c6150`. They distinguish
a four-byte 3H mode from the single-byte 4 Pro mode, preserve adjacent bytes
and test saved OFF and ON separately. The 3H uses a non-default calibration.
Run `cargo xtask sim --board mb3 --suite restart saved_settings` from `mcu/`
and repeat with `vb4`. These checks cover settings compatibility, independent
of a loader transfer or a physical EEPROM.
