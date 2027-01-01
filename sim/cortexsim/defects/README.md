# Inject a reproducible fault

The [runner](../../../mcu/xtask/src/defects.rs) builds a fresh copy with one
patch applied. The unmodified scenario must pass first. A compiler error,
timeout or unrelated assertion cannot stand in for the expected failure.

From [mcu](../../../mcu/), run one defect on each relevant adapter.

```sh
cargo xtask sim-defects --only auto-waits-for-the-mean
cargo xtask sim-defects --segmented --only auto-waits-for-the-mean
```

1. Add the normal regression in [tests](../tests/). Use independent inputs,
   a precise observable condition and a diagnostic that identifies it.
2. Write a minimal unified diff relative to the repository root. Start with
   [a shared example](auto-waits-for-the-mean.patch). Keep a register-only
   fault under [segmented](segmented/).
3. In the [header](../../../mcu/xtask/src/defects/patch_file.rs), list the
   applicable product IDs on `Board`, the test target on `Suite`, then one
   `Fails` line per expected test and diagnostic prefix. Use `{board}` where
   the fixture substitutes the selected product. Repeat the block when
   another adapter detects the same fault in a different suite.
4. Run both commands above as applicable, using the new filename without
   its extension. Check the named failure and the untouched baseline.

See [validation](../../../docs/validation/README.md) for the full suites.
