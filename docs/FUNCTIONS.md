# How model functions are tested

[Expected functions by model](../sim/cortexsim/tests/functions/model_expectations.md)
lists the features of each appliance and the reasons for any omissions.
The [test runner](../sim/cortexsim/tests/functions/main.rs) includes that file at
compile time. Every row has an independent check. A missing feature must also
be tested, for example by requesting the property and checking the refusal.

From `mcu/`, run `cargo xtask sim --board mb3 --suite functions`. Replace
`mb3` with the product selector to test another image. The suite validates
the column labels against the simulator profiles and the row names against
the checks before comparing observations with the selected column.

The update row checks entry into the [update procedure](UPDATE_ENTRY.md).
The simulated host offers an update without sending a file and observes
a reset. Separate [Elite transfers](../sim/cortexsim/tests/update/receiver.rs) and
[slot tests](../sim/stock-bootloader/README.md) exercise reception and
recovery. [Restart tests](../sim/cortexsim/tests/restart.rs) examine what
runs after a reset.
