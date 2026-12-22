# Firmware scenarios on CortexSim

The scenarios of [`sim/renode/tests`](../renode/README.md) as Rust tests on [CortexSim](https://github.com/IoT-Liberator/CortexSim). Each
scenario has the name, the steps and the failure messages of its Robot test,
and the same registered mutants must be rejected by it.

```sh
cd mcu
cargo xtask sim --cortexsim
cargo xtask sim --cortexsim --board meb1       # or mb5, vb4, za1
cargo xtask sim-mutants --cortexsim            # or --only NAME, --shard 1/4
```

`xtask` builds the 3H variants, or the image and the transfer file of another
board ([`tests/products.rs`](tests/products.rs)), and names them in the environment
([`tests/common/mod.rs`](tests/common/mod.rs)). The full run fails when a
variant is missing. The simulator's revision is fixed in
[`Cargo.toml`](Cargo.toml) and `Cargo.lock`. Its models and their tests live
in the CortexSim repository. A scenario fails when the firmware uses a
register or an address that the simulator does not model.

Times that differ from the Robot suites, with the reason, are listed in
CortexSim's `docs/RENODE_COMPARISON.md`.
