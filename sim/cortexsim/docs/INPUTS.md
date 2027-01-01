# Fixture and diagnostic inputs

Environment inputs are local test and diagnostic configuration. The firmware and assembly declarations determine the selected appliance. See [virtual boards](BOARDS.md) for what each assembly models.

## Application scenarios

| Input | Meaning |
| --- | --- |
| `SIM_PRODUCT` | Exact product selector for the buffered test harness. The legacy fallback `SIM_BOARD` takes the same selector when `SIM_PRODUCT` is absent. |
| `SIM_ELF`, `SIM_FILE` | Paired candidate ELF and optional native packed image. The ELF supplies symbols. Defect-only runs can execute the ELF directly where the scenario permits it. Use the same build for both files. |
| `SIM_VERSION`, `SIM_BUILD` | Expected version and build identity for assertions that consume them. |
| `PEMU_<ID>_PACK` | Native image for the segmented board scenario named by uppercase `<ID>`. The deliberate defect runner supplies only `PEMU_<ID>_ELF` with `PEMU_DEFECT_TREE=1`. Mixed inputs fail. The launcher clears inherited choices. |
| `SIM_FRAME_DIR` | Optional output directory for frames from the display test. The default is under Cargo's test scratch directory. |
| `SIM_MB3_CLOCK_MHZ` | Selects the independent 48, 56 or 96 MHz oracle for the 3H clock experiment. Defaults to 56. This variable does not change the firmware clock. |
| `PARTICLE_PROBE_ELF` | Probe firmware built by the [particle diagnostic fixture script](../firmware/particle-diagnostics/test.sh). |

The [test planner](../../../mcu/xtask/src/sim.rs) sets the main scenario inputs. The [buffered image harness](../tests/harness/image.rs) and [segmented scenarios](../tests/segmented.rs) describe their entry points. Bind a run to the selected assembly and keep the result with the image identity.

## Local runner diagnostics

The five `PEMU_` diagnostics are read by [the local runner](../runner/diagnostics.rs). These inspect simulation state.

| Input | Meaning |
| --- | --- |
| `PEMU_EXC_LOG` | Enable the exception trace. |
| `PEMU_STEP_FROM` | Run to a decimal MCU cycle with a bare core hook, then step up to 200 instructions. This path does not use normal timed device and host scheduling. |
| `PEMU_RFID_LOG` | Record reader register accesses. Requires a modeled tag reader. |
| `PEMU_PROFILE` | Enable the instruction profile. |
| `PEMU_DUMP_SP` | Print 16 words from the simulated stack pointer. Use with synthetic inputs and keep raw output local. |

The old upstream `PEMU_APP3H_*_ELF`, `PEMU_<ID>_ELF` and `PEMU_<ID>_TRANSFER` product-test inputs, `PEMU_PRODUCTS_VERSION`, `PEMU_FAN`, `PEMU_GOLDEN_UI` and `PEMU_FRAME_DIR` belong to the legacy suites. The project keeps comparable fixtures through the inputs above. `PEMU_<ID>_ELF` is separately recognized here by the segmented defect harness. The old `PEMU_V17_FLASH` entry in upstream stock tests is not a candidate-test input. Use the [authorized comparison workflow](../../comparison/README.md) for reference inputs.

## External fixture dependencies

[Run the stdio tests](../test-server.sh) with Rust and `jq`. The script builds
the UART probe from the pinned CortexSim checkout and passes its ELF via
`CORTEXSIM_COSIM_PROBE`. The [tests](../tests/cosim_server.rs) start this
repository's server by default. Set `CORTEXSIM_COSIM` for comparison against a
protocol-1 reference. The board list check always runs on the built binary.

Tests that drive the companion updater also require the boot and application stand-ins, a signed development package, its verification public point and a compatible external `update-host` executable. The [co-simulation test contract](../tests/cosim_update/README.md) lists the exact inputs and scope. The stand-ins and server do not supply the companion executable or a signing identity.

Candidate-only and authorized stock comparison use their own `PEMU_` fixture inputs. See the [provider documentation](../../comparison/README.md) and [source decoder](../../comparison/purifiers/source.rs) for the mode-specific contract. Keep private reference images and raw traces outside the repository. Older runner binaries and these locally adapted sources should be checked independently for their available switches and fixture requirements.
