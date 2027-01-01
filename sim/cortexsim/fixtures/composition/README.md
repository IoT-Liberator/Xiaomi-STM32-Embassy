# Synthetic purifier composition

Run `sim/cortexsim/composition_trial.sh EXISTING_SCRATCH_DIRECTORY` from the
repository with its locked Cargo dependencies available locally. Use a
scratch directory on the project volume. The script keeps a separate copy of
the source, native transfers and matching ELFs for inspection. It runs the
normal `pack`, `inspect` and `verify` commands on each variant, then executes
the packed bytes in CortexSim at the revision in the existing lockfile.

The trial copy adds one `Synth => synth` registry row and one product
directory. Each variant starts from AC-M6-B01 with the same motor drive,
keys, buzzer and UART identity `example.airpurifier.synth`. The first
four use the full EEPROM layout and unchanged wiring. The remaining
variants remove specific components from the scratch board declaration.
Host tools reuse the donor modules already in the full catalogue. The
private ARM build includes only the donor motor, outputs and the radio
profile needed for that variant. Signed release product kinds and
eligibility stay unchanged.

| Variant | Presentation | Radio binding | Main observations |
|---|---|---|---|
| `oled` | OLED | Buffered DirectRpm | Numeric control, feedback, full EEPROM cold start, five-minute operating counters, Identify and OLED traffic |
| `headless` | None | Buffered DirectRpm | Same control, persistence and Identify with an idle OLED bus |
| `factory-direct` | OLED | Timed Factory DirectRpm | Startup and polling, countdown, numeric RPM on the wire, whole-Hz fan, EEPROM power, OLED enable, local touch and unavailable wear |
| `factory-indexed` | OLED | Timed Factory Indexed | Startup polls, region echo, countdown, accepted reset of a readable tag and refusal with the door open |
| `sparse-crc` | OLED | Timed Factory DirectRpm | No reader, CRC-protected minutes, mute and Favorite RPM, verified after cold start |
| `sparse-bytes` | OLED | Timed Factory Indexed | No reader, seconds, Favorite level and temperature unit, verified after cold start |
| `without-panel-and-reader` | None | Buffered DirectRpm | No SPI panel or RFID client, full records, touch, Identify and running-motor door interlock |

The [fixture](../../examples/composition.rs) selects the AC-M6-B01 simulator
fixture independently of the synthetic declaration. It checks bounds, the
native header, an independently calculated CRC, both vector tables and the
bytes from each ELF load segment. It then boots the packed image and uses
literal MIIO UART expectations. It keeps the independent timing, wear and
I/O expectations in the fixture. The example stays outside the normal
scenario inventory.

The two timed sessions also check a rejected range query before the
Service 91 probe, then the accepted query, air descriptor, passive sensor
diagnostics and carbon setting after negotiation. These checks use the
same UART as the timed reports.

Indexed describes the radio property layout. The [sparse cases](../../examples/composition/sparse.rs)
verify each byte of a cold-start image, including the unmapped bytes.
The wear record belongs to the unit and has no tag identity. On a board
with a reader it cannot seed or reset a tag. Both cases verify the door
interlock during active drive. These observations cover simulation only.
Physical qualification and Factory upgrade handoff require separate tests.
