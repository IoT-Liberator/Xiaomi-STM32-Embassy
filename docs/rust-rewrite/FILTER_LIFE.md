# Filter life

## Stock v17 rule

`FILTER_USE` (slot 0x59, offset 0x0244, u32 little-endian) is weighted run time in seconds. The remaining-life routine at `0x08018CC4` divides it by 3600 to get whole hours. It compares those hours with `FILTER_MAX_TIME` (slot 0x69, offset 0x0298, u32 little-endian, hours). The maximum is valid from 2000 through 6000; the default is 3500. Remaining percent is `(max - used_h) * 100 / max` with integer division. At or beyond the maximum the stock routine returns -1; we report zero.

The setter at `0x08018C50` stores `a + 3b/2 + 2c`. The periodic routine at `0x0800F274` increments exactly one counter per pass while running. Classes 0–1 select a, 2–3 select b, and 4–5 select c. It stores the aggregate every 300 passes. On load the stored value goes into a, while b and c start at zero (`0x0800D036`). The class byte is the PM2.5 band, set at `0x0800DDA4`..`0x0800DEF2` from the five band limits read through `0x08018174`: 35, the EEPROM "good" threshold (default 75), 115, 150 and 250. Class 0 is PM2.5 up to 35, class 1 up to the threshold, class 2 up to 115, class 3 up to 150, class 4 below 250 and class 5 from 250. A zero reading is raised to 1 first, so it is class 0. Light wear is therefore PM2.5 up to the threshold, medium up to 150, heavy above. A one-second pass is inferred from the division by 3600, not measured.

## Our rule

`purifier_core::filter` provides `Wear` and `WearBands`, built from the five band limits; it refuses a zero or out-of-order threshold. A stopped fan gives no wear; a running second takes the class of the latest PM2.5 value, light without one. Light, Medium and Heavy add 2, 3 and 4 half-seconds per running second. `FilterAccount::from_stored` validates the maximum and saturates the stored seconds when doubling. `second` accumulates with saturation; `stored_use`, `max_hours` and `life` expose the result. `FilterLife` holds percent and whole used hours, saturated to u16.

The supervisor publishes the frequency actually applied to the fan clock. Zero means stopped, including power off, open door, stall back-off, latch and update hold. The control loop hands the filter task the PM2.5 value it used each tick, so a silent sensor counts as light. The bands use the stock limits with the threshold from the recognised image, through the same `curve::anchor_x` range check as the Auto curve.

Only a recognised EEPROM image supplies the initial maximum and, until a filter tag is read, the initial use. The first tag read after a start replaces the use with the value on the tag (page 8), as v17 does, and the use is written back to that tag at later reads and at once after a reset; see [DRIVER_RFID.md](DRIVER_RFID.md). An unrecognised or unreadable image leaves the state unknown, and no Filter telemetry is sent. The use is saved to the EEPROM (`FILTER_USE`) every 300 running seconds, as the stock firmware saved its aggregate every 300 passes, and at once after a reset; at most the last 299 running seconds are lost at a restart. Saves wait until the host has confirmed the EEPROM backup ([DRIVER_EEPROM.md](DRIVER_EEPROM.md)). A reset comes from the panel gesture ([PANEL_INPUT.md](PANEL_INPUT.md)), which also sends `Event::FilterReplace` to the host, or from the host's `ResetFilter`; both start the account at zero, save it and write the tag. Known state is sent on change or refresh and again in a new session.

Host tests cover accounting. `filter.robot` exercises seeded values, wear by PM2.5 class at a fan level that differs from the class, stopped operation and unknown state. The three simulation mutants check stopped counting, flat wear and ignored seed.

## Open

- Pass period: one second is inferred, not measured.
- Units of the neighbouring `PURIFY_VOLUME` field.
