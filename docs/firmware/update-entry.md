# Firmware update requests

On OLED boards the MCU polls the host with `get_down`. An exact `down update_fw`
reply stops normal MIIO traffic and removes fan demand. Elite, 4,
4 Pro and Smartmi also accept `down update_fw auto` and `down update_fw force`.
The application ignores unsolicited commands and other suffixes.
The 3C and 4 Lite applications refuse MCU updates. In CortexSim a plain
`update_fw` was followed by an independent watchdog reset on the two original
3C references and a system reset request on 4 Lite. No reference includes
the receiving loader for these profiles. A reset cannot demonstrate handoff,
transfer, power-loss recovery or restoration. See
[the link service](../protocols/miio/README.md) for normal polling. The
[update dispatcher](../../mcu/apps/purifier/src/runtime/update.rs) selects
the OLED receiver. [Startup from the loader](handoff.md) runs in the opposite direction.

| Controller | After the request |
| --- | --- |
| 3H | The MCU waits for standstill or the one-second limit, writes the boot flag and resets. The stock loader polls the sender. |
| 4, 4 Pro and Smartmi | The MCU waits for standstill or the one-second limit, writes a mark below or behind the application and resets into the [original loader](#4-4-pro-and-smartmi). |
| Elite | The MCU erases the upper half of its flash, takes the file by XMODEM, checks it, writes a mark and [resets](#elite). |
| 3C and 4 Lite | All three [request forms](../../sim/cortexsim/tests/segmented/operation.rs) return `error "command error" -5001`. The current fan command stays in effect. The MCU writes no loader mark and accepts no file. |

The [handoff scenarios](../../sim/cortexsim/tests/update/handover.rs) sample
the `HAND_OVER` marker every millisecond on 3H, 4, 4 Pro and Smartmi.
The application records it with interrupts masked before starting the
flash erase. The tests cover quiet feedback with no further radio replies
and a rotor that keeps reporting movement up to the deadline. They time
entry into the handoff routine. Reset time would include flash latency.
Running the actual loader requires a separate test.

The [percentage screen](../gallery/walkthrough/README.md#update-progress) shows progress for
a separate ESP32 update. The OLED shows no percentage during an MCU transfer.

## What crosses the radio link

The [loader contract](../../mcu/loaders/purifier.rs) selects
the update path and native format. The sender must authenticate the complete
[signed package](signing.md), check the product, version and integrity,
and select a supported format before sending any bytes to the MCU.
The receiver expects only the native bytes. This file contract does not
qualify a product for installation.

| Signed input | Native file before transport framing |
| --- | --- |
| Version 2, any of the five OLED profiles | Extract the complete native file after the first 512 bytes. For 3H this retains the native CRC, length and entire 512-byte slot header. |
| Version 1, 3H including 0.9.4 | Send the whole authenticated file unchanged. Its slot CRC includes the signing metadata. |
| Version 1, Elite, 4, 4 Pro or Smartmi | Extract the complete native file after the first 512 bytes. |

The [UART sender](image-formats.md#signed-files) passes the entire 3H and
Elite native files to XMODEM. For 4, 4 Pro and Smartmi it verifies and
omits the last four CRC bytes before XMODEM framing. Padding in the last
XMODEM block belongs to the transport.

For a new 3H package, the native part of `mb3.signed.bin` must match
`target/pack/mb3.bin` byte for byte. The ESP32 local signing guide uses
the identical copy `target/pack/app-3h.slot.bin`. The ESP32 simulator
requests this name explicitly through `--out`. Neither local file
supplies a distribution signature. A radio that cannot verify version 2
must reject it. The [offline extractor](../../mcu/xtask/src/package.rs)
checks the same format distinction without contacting a device.

On restart, compare [`91:4` and `91:5`](../protocols/service-91/README.md#faults-and-identity)
with the expected **installed** identity and compiled build. On 3H,
[`91:4`](../../mcu/boards/purifier-boards/src/boot/slot_identity.rs)
reads the stored native length and CRC. On the other OLED products it
[measures the program](../../mcu/boards/purifier-boards/src/boot/identity.rs),
including fixed padding where applicable. A completed transfer alone
does not confirm a matching restart. The application version comes
from the build on every profile.

The [ELF audit](../../mcu/xtask/src/product.rs) checks the selected
product marker on every profile. For every declared handoff contract
it also checks `PURIFIER_HANDS_OVER`, which holds the product selector
followed by ` stock-loader`. A missing marker stops packing. Recovery
on a physical loader requires separate evidence.

## 3H handoff

The [link controller](../../mcu/crates/link-service/src/host_link.rs) waits for
the first standstill indication after the request, up to
`MIIO_UPDATE_STOP_MAX_MS` (1 s). The standstill heuristic uses a stopped
drive and 500 ms without tachometer pulses. The slot path gives the
UART up to 60 ms to drain, waits another 5 ms, then checks the motor
and deadline again. Reaching the time limit does
not prove the rotor is stationary.

[The entry routine](../../mcu/boards/purifier-boards/src/boot/update_entry.rs) masks
interrupts and stops the fan's clock. The timer gate works with
interrupts masked too. The routine erases sector 2 and programs the single flag byte at `0x08008000`
to `0x01`. **Only successful read-back without flash errors clears the
[boot-attempt counter](boot-attempt.md).** A reported failure still
leads to a reset, and unsuccessful attempts remain counted.

The application sends no acknowledgement. The ESP32 repeats its offer
when the [stock loader](bootloaders.md) polls. That loader answers
and receives the transfer. The [unit records](../validation/units.md) identify the observed transfers.

## 4, 4 Pro and Smartmi

The [page-mark routine](../../mcu/boards/purifier-boards/src/boot/loader.rs)
uses the selected loader's mark address and verifies the erase unit against
the peripheral description. The controller stops the fan and air treatment,
waits for standstill or one second and masks interrupts. It erases one page
of 2 KiB, programs `01 ff ff ff` at its start and resets.

| Board | Page of the mark | Place |
| --- | --- | --- |
| 4, 4 Pro | `0x08007800` | Below the application |
| Smartmi | `0x0807F800` | Last page in the modelled flash bank, above the application |

The 3H's flag address would hit the application's vector table on 4 and 4 Pro. The
build fails if the page could be part of the image.

On request, only a mark that reads back clears the count of failed starts. After three
failed starts the same hand-over follows by itself. The count begins again there, so a
mark that could not be written leads to three more starts. Radio silence alone
leaves the purifier in local operation and does not request the loader.

| Board | What was seen |
| --- | --- |
| 4 Pro | On one unit with its original ESP32 firmware the loader took such an image, and later the original image from it, both over `miIO.ota` with `mcu_url`. From the companion it took one over the local network, at the first attempt. The hand-over after failed starts, and a power cut between erase and write, have not been tried |
| 4, Smartmi | The original firmware writes this mark in the simulation. Transfer and recovery on hardware remain unverified. |

## Elite

Both the original application and
[the current receiver](../../mcu/boards/purifier-boards/src/boot/receive.rs)
stage the native file before resetting. The following steps describe the
current implementation.

1. The fan, its supply, plasma and UV go off. The receiver clears a previous
   update mark before erasing `0x08040000` through `0x0807FFFF`. The MCU
   does not listen during the erase.
2. It sends `result "ready"` and waits up to 2 s in total for an `ok`.
   An incomplete line cannot extend that deadline.
3. It sends `C` and takes the file with XMODEM, 128 bytes to a block, with CRC. The file
   goes into the flash as it comes, with header and checksums, from `0x08040000` on.
4. After 140 ms of silence it asks with `NAK`. After 20 such requests in a row it sends
   three `CAN` and gives up. The same 21 intervals limit time without a
   new block, including noise, repeated blocks and draining a damaged frame.
5. After `EOT` it checks what is in the flash. If all of it is right, it erases
   `0x08004000` to `0x08007FFF`, writes `0xAAAAAAAA` at the start and resets. If not, it
   sends `mcu_boot fail` and resets.

In the simulator a restart without the mark returns to the previous application.
The tests cover cuts between flash operations, a stalled transfer, damaged,
incomplete or oversized files and a silent sender. Entering the receiver
records `HAND_OVER`, which excludes a restart during transfer from the
[late-stop count](../apps/purifier/fault-stop.md#after-a-stop-on-the-five-oled-profiles).

| | Original application | This firmware |
| --- | --- | --- |
| Checksum of the code in the header | Checked | Checked |
| CRC over the whole file | Not checked | Checked |
| First two words of the code | Not checked | Checked |
| Block that the sender repeats | Written twice, so the file fails | Written once |
| Mark of an earlier update | Stays until the next right file. A broken transfer then leaves it in front of half a file | Erased before anything else |
| Wrong file | `mcu_boot fail` until the host answers | Three times at most, then a reset |

**The Elite loader's handling of the staged file and mark remains unverified.**
The receiver needs a running application. After three consecutive failed
starts the next entry stays stopped. SWD is the only known recovery route
for an image that cannot start. Elite remains outside the distribution set.

## The file for each model

These four [native transfer files](image-formats.md) have a trailing CRC.
The [3H slot](bootloaders.md#distribution-boundary) has its own layout.
The table distinguishes hardware observations (**Unit**), simulations with
the original application (**Sim**) and observations from original files
(**File**). Fields are little-endian. The CRC is CRC-32 with the reflected
polynomial `0xEDB88320`, start value 0 and no final inversion.

| | 4 | 4 Pro | Smartmi | Elite |
| --- | --- | --- | --- | --- |
| Native file bytes | 227,330 (File) | 227,330 (Unit) | 236,695 (File) | Code + 12, at most 229,388 (Sim) |
| Sender bytes before block padding | 227,326 | 227,326 | 236,691 | Complete native file |
| Code | 0, 227324 bytes, filled with `ff` | 0, 227324 bytes, filled with `ff` | 0, 236689 bytes, filled with `ff` | 8, as long as it is |
| Before the code | — | — | — | CRC of the code, length of the code |
| Behind the code | 1 byte sum, 1 byte XOR of the code | 1 byte sum, 1 byte XOR of the code | 1 byte sum, 1 byte XOR of the code | — |
| Last 4 bytes | CRC of all before | CRC of all before | CRC of all before | CRC of all before |
| Load address | `0x08008000` | `0x08008000` | `0x08002000` | `0x08008000` |
| Highest initial stack pointer | `0x2000C000` | `0x2000C000` | `0x20010000` | `0x20040000` |
| Who takes it | The loader, not seen | The loader (Unit) | The loader, not seen | The application, the original's and ours (Sim). Installing is the loader's part, not seen |
| Interrupted transfer | Unknown | Unknown | Unknown | The old application starts again (Sim) |

The [transfer codec](../../mcu/products/purifier/lib.rs) requires the first
word to be an 8-byte-aligned stack pointer above `0x20000000`, up to and
including the limit shown. The second word must be odd. Its address after
clearing bit 0 must lie in the program region at least eight bytes past
the load address. Which checks the loaders perform remains unknown.

The 4 and 4 Pro share an envelope and load address. The envelope alone
cannot identify the board. Our applications embed the selector before
`stock-loader`. The [signed package](image-formats.md) identifies the intended
product in its authenticated header. The version 2 verifier requires
the matching selector in these four native programs and rejects a conflicting marker.

## Interruption and coverage

On 3H with an initially clear flag, loss of power before erase leaves the
existing application selected. After a completed erase (`0xff`) or
successful programming (`0x01`), the loader opens its update window.
The simulation models cuts between operations. It cannot establish the
result of a partially completed erase or program. The entry runs from
flash. A flash stall that prevents instruction execution can also
prevent the timeout and reset.

- [CortexSim loader tests](../../sim/stock-bootloader/application/update.rs)
  cover the flag writes, reset, offer, installation and interruption points.
- [3H simulation tests](../../sim/cortexsim/tests/update/slot_flag.rs) exercise both
  ordinary and extension-aware hosts.
- [Loader mark tests](../../sim/cortexsim/tests/update/page_mark.rs) check on 4, 4 Pro and Smartmi
  the page, its neighbours, the order of fan stop, erase and reset, and
  recovery after three failed starts. The [silent-radio startup scenario](../../sim/cortexsim/tests/startup.rs)
  checks that local Auto keeps running without a radio reply.
- [Elite tests](../../sim/cortexsim/tests/update/receiver.rs) send our own file and damaged,
  short, long and interrupted ones, and cut the power at 36 moments.
- [Product tests](../../sim/cortexsim/tests/link/start_and_link.rs) check that the word at the
  3H flag address never changes.
