# Synthetic purifier composition

Run `sim/cortexsim/composition_trial.sh EXISTING_SCRATCH_DIRECTORY` from the
repository with its locked Cargo dependencies available locally. Use a
scratch directory on the project volume. The script keeps a separate copy of
the source, native transfers and matching ELFs for inspection. It runs the
normal `pack`, `inspect` and `verify` commands on each variant, then executes
the packed bytes in CortexSim at the revision in the existing lockfile.

The trial copy adds one `Synth => synth` registry row and one product
directory. All four variants use AC-M6-B01 wiring, whole-Hz motor drive,
full EEPROM records, the original keys and buzzer. Their UART identity is
`example.airpurifier.synth`. Only the presentation declaration or radio
profile changes. Signed release product kinds and eligibility stay unchanged.

| Variant | Presentation | Radio binding | Main observations |
|---|---|---|---|
| `oled` | OLED | Buffered DirectRpm | Numeric control, feedback, full EEPROM cold start, five-minute operating counters, Identify and OLED traffic |
| `headless` | None | Buffered DirectRpm | Same control, persistence and Identify with an idle OLED bus |
| `factory-direct` | OLED | Timed Factory DirectRpm | Startup and polling, countdown, numeric RPM on the wire, whole-Hz fan, EEPROM power, OLED enable, local touch and unavailable wear |
| `factory-indexed` | OLED | Timed Factory Indexed | Startup polls, region echo, countdown, accepted reset of a readable tag and refusal with the door open |

The [fixture](../../examples/composition.rs) selects the AC-M6-B01 simulator
fixture independently of the synthetic declaration. It checks bounds, the
native header, an independently calculated CRC, both vector tables and the
bytes from each ELF load segment. It then boots the packed image and uses
literal MIIO UART expectations. It keeps the independent timing, wear and
I/O expectations in the fixture. The example stays outside the normal
scenario inventory.

Indexed describes the radio property layout. It uses the same full-record
EEPROM as the other variants. These are simulator observations. They provide
no physical qualification or Factory upgrade/handoff validation.
