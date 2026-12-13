# Temperature and humidity sensor driver

## Facts

I2C1 uses PB6/PB7 at 100 kHz, address `0x44`. The v17 module is at `0x08020318`–`0x0802053C`: periodic start `0x21 0x26` at `0x0802048E` and `0x08020534`, fetch `0xE0 0x00` at `0x0802042C`–`0x08020460`. A read returns two big-endian words, each followed by a CRC byte. Conversion is at `0x080204E0`–`0x08020508`: temperature in tenths of a degree is raw × 1750 / 65535 − 450; humidity in whole percent is raw × 100 / 65535 (integer division in both). Raw `0xFFFF` is rejected (`0x080204BE`–`0x080204DE`). v17 does not check CRC and re-sends start after a failed read (`0x0802048A`–`0x08020492`).

## Design

`drv-sht3x` is a `no_std` crate without hardware types. `decode` checks both CRC bytes, then the `0xFFFF` values, and
converts; `Sht3x::step` is one asynchronous step over `embedded_hal_async::i2c::I2c`: the first step sends the start
command and returns no reading, every later step sends the fetch command, reads six bytes in a separate transfer and
decodes them. A bus error makes the next step send the start command again (as v17 does); so do three rejected frames
in a row.

`board-3h` builds I2C1 on PB6/PB7 (PINMAP [C]: open-drain with pull-up, 100 kHz) in the HAL's blocking mode, because
its asynchronous mode for this chip needs DMA, which the pinned simulator's I2C model does not offer. Blocking transfers
use no interrupt; the HAL enables the two I2C1 interrupt lines all the same, so `init` masks them again (no handler is
bound, and an unhandled interrupt ends in the fault stop). `app-3h::th` wraps the bus in an adapter that runs one
blocking transfer per call and then yields, and polls the sensor once per `TH_POLL_MS` in thread mode. The supervisor
runs on the interrupt executor and is not delayed by any of this.

The control task keeps the reading in a `purifier_core::air::Fresh` tracker (the generic form of the PM2.5 tracker).
While a reading is younger than `TH_STALE_MS`, `Telemetry::Air` carries `temp` (0.1 °C) and `rh` (0.1 %). After that
time without a valid reading, also counted from boot, both are absent, `Status.faults` has the `ThSensor` bit and a
reliable `Event::Fault` reports the change, exactly as for the PM sensor. The reading does not influence the fan demand.

## Differences from v17

- The CRC bytes are checked (CRC-8, polynomial `0x31`, initial value `0xFF`, from the public data sheet of the sensor
  family). v17 ignores them.
- Humidity is reported in 0.1 % (`raw * 1000 / 65535`), because the link carries that unit; v17 computes whole percent.
- Three rejected frames in a row restart the measurement; v17 restarts only after a failed read.
- A reading older than the stale limit is withdrawn and reported as a fault. What v17 does with an old reading was not
  traced.

## Placeholders (WP-0.4)

`TH_POLL_MS` (1000), `TH_STALE_MS` (5000) and `TH_BUS_TIMEOUT_MS` (5) are simulation values. v17's own poll period was
not traced.

## Known limits

- The part number is inferred from the address and the command set; nothing reads it from the part.
- A real sensor of this family does not acknowledge a fetch when no new measurement is ready. With a poll period equal
  to the measurement period that will happen now and then; the driver then sees a bus error and sends the start command
  again, as v17 does. Whether that costs readings must be measured at the bench.
- The start command is sent again while the sensor may still be in periodic mode. The data sheet recommends the break
  command first; v17 does not send it, and its sequence is the only one known to be used with this board, so it is
  kept. If the bench shows that the part refuses the second start, the break command is the fix (review finding 1).
- The simulation cannot refuse a transfer: an absent or unready sensor is modelled as bytes of `0xFF`. A missing
  acknowledge, a stuck bus and the time-out path are covered by host tests of `step` only (scripted bus errors).
- One fetch is two blocking transfers of about 1 ms each at 100 kHz, each bounded by the bus time-out, with a yield
  between them: other thread-mode tasks (link, control) can be held for up to 5 ms at a time, twice per poll, while
  the bus is stuck.
- The bus is shared with the EEPROM and the RFID reader: one task owns I2C1 (`app-3h/src/i2c1.rs`) and a bus mutex
  gives each user the bus for one transaction or sensor step at a time.
- Heater, status register and soft reset are not used.

## Simulation

`sim/renode/models/Sht3xModel.cs` answers the two commands with scripted values (temperature, humidity, corrupt CRC,
silent, loss of the periodic mode) and counts what it received. `climate.robot` (five tests): values including a
negative temperature reach `Telemetry::Air`; a frame with bad CRCs is never published; a silent sensor becomes "no
reading" plus status bit plus event, leaves the fan clock alone and recovers; a sensor that never answers is a fault
from boot; a sensor that lost its mode is started again. Mutants, each rejected by `cargo xtask sim-mutants`:
`mutant-th-crc-ignored`, `mutant-th-stale-ignored`, `mutant-th-fault-dropped`, `mutant-th-no-restart`.

## Review record

A review of each layer, plus one independent static review of the whole branch.
Its findings: (1, high) restart without the break command — not changed, see "Known limits"; (2, medium) one poll
could hold thread mode for two time-outs in a row — the adapter now yields after every transfer and the bound is
stated above; (3, low) the fault test could combine observations from different states — the tests now also require
the state to hold for 1.5 s after the transition and check humidity as well as temperature; (4, low) the CRC test only
looked for one value — it now requires every record in the window to carry the last valid pair. Single-CRC and
single-bit corruption are covered by the crate's property tests, not in Renode.
