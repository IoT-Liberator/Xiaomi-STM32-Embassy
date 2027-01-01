# Synthetic purifier composition

Run `sim/cortexsim/composition_trial.sh EXISTING_SCRATCH_DIRECTORY` from the
repository. Use a scratch directory on the project volume. The script keeps
the copied sources, native transfers and matching ELFs in a separate trial
directory. Each variant builds and packs through the regular product entry
point. The host simulator uses the CortexSim revision in the existing lockfile.
The trial uses the local Cargo dependency cache.

The only source registration is `products/purifier/synth/mod.rs` and one
buffered product row in the trial copy. The declaration combines the existing
AC-M6-B01 wiring, whole-Hz motor drive, full EEPROM records and DirectRpm
protocol. The radio model is `example.airpurifier.synth`. The two builds
differ in their presentation declaration. Both retain capacitive and rear key
bindings and the buzzer. The release packaging model list does not change.

The [fixture](../../examples/composition.rs) selects the CortexSim 3H
board independently of the product catalogue. It places each native transfer
at the established slot address and uses the paired ELF only for symbols.
It checks startup vectors, literal numeric wire transactions, physical loop
observations from the modelled fan and GPIOs, the EEPROM power and Favorite
words across a cold start, Identify audio and the existing long-touch power
gesture. One five-minute running window on each configuration checks time,
cleaned air volume and air-quality accumulation without the V17 radio cache. OLED traffic and display
capabilities must correspond to the presentation declared for that build.
The standalone example stays outside the normal scenario inventory.
