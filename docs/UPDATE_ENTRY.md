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
[the link service](LINK_SERVICE.md) for normal polling. The
[update dispatcher](../mcu/apps/purifier/src/runtime/update.rs) selects
the OLED receiver. [Startup from the loader](HANDOFF.md) runs in the opposite direction.

| Controller | After the request |
| --- | --- |
| 3H | The MCU waits for standstill or the one-second limit, writes the boot flag and resets. The stock loader polls the sender. |
| 4, 4 Pro and Smartmi | The MCU waits for standstill or the one-second limit, writes a mark below or behind the application and resets into the [original loader](#4-4-pro-and-smartmi). |
| Elite | The MCU erases the upper half of its flash, takes the file by XMODEM, checks it, writes a mark and [resets](#elite). |
| 3C and 4 Lite | All three [request forms](../sim/cortexsim/tests/segmented/operation.rs) return `error "command error" -5001`. The current fan command stays in effect. The MCU writes no loader mark and accepts no file. |

The [handoff scenarios](../sim/cortexsim/tests/update/handover.rs) sample
the `HAND_OVER` marker every millisecond on 3H, 4, 4 Pro and Smartmi.
The application records it with interrupts masked before starting the
flash erase. The tests cover quiet feedback with no further radio replies
and a rotor that keeps reporting movement up to the deadline. They time
entry into the handoff routine. Reset time would include flash latency.
Running the actual loader requires a separate test.

The [percentage screen](UI_GALLERY.md#update-progress) shows progress for
a separate ESP32 update. The OLED shows no percentage during an MCU transfer.

## 3H handoff

The [link controller](../mcu/crates/link-service/src/host_link.rs) waits for
the first standstill indication after the request, up to
`MIIO_UPDATE_STOP_MAX_MS` (1 s). The standstill heuristic uses a stopped
drive and 500 ms without tachometer pulses. Reaching the time limit does
not prove the rotor is stationary.

[The entry routine](../mcu/boards/purifier-boards/src/boot/update_entry.rs) masks
interrupts and stops the fan's clock. The timer gate works with
interrupts masked too. The routine erases sector 2 and programs the single flag byte at `0x08008000`
to `0x01`. **Only successful read-back without flash errors clears the
[boot-attempt counter](BOOT_ATTEMPT.md).** A reported failure still
leads to a reset, and unsuccessful attempts remain counted.

The application sends no acknowledgement. The ESP32 repeats its offer
when the [stock loader](STOCK_BOOTLOADER.md) polls. That loader answers
and receives the transfer. [Runs on real units](UNITS.md) says where this was seen.

## 4, 4 Pro and Smartmi

Every image of these three and of the Elite carries its product selector followed by
` stock-loader`. `cargo xtask pack --board mb3` refuses an ELF without it. **An application without
such a way could be replaced only over SWD.**

These three have the [hand-over](../mcu/boards/purifier-boards/src/boot/loader.rs).

The controller stops the fan and what charges the air, waits for standstill or one
second and masks interrupts. It erases one page of 2 KiB, programs `01 ff ff ff` at its
start and resets, as the original firmware does.

| Board | Page of the mark | Place |
| --- | --- | --- |
| 4, 4 Pro | `0x08007800` | Below the application |
| Smartmi | `0x0807F800` | Last page of the flash, behind the largest application |

The 3H's flag address would hit the application's vector table on 4 and 4 Pro. The
build fails if the page could be part of the image.

On request, only a mark that reads back clears the count of failed starts. After three
failed starts the same hand-over follows by itself. The count begins again there, so a
mark that could not be written leads to three more starts. Radio silence alone
leaves the purifier in local operation and does not request the loader.

| Board | What was seen |
| --- | --- |
| 4 Pro | On one unit with its original ESP32 firmware the loader took such an image, and later the original image from it, both over `miIO.ota` with `mcu_url`. From the companion it took one over the local network, at the first attempt. The hand-over after failed starts, and a power cut between erase and write, have not been tried |
| 4, Smartmi | The original firmware writes this mark in the simulation. **No unit has taken a file this way yet** |

## Elite

The original application receives the file itself. So does [this firmware](../mcu/boards/purifier-boards/src/boot/receive.rs),
and it leaves the same bytes and the same mark behind:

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

Without the mark the old application starts again in its mode: after a power cut, a hang,
a damaged or incomplete file, a file that is too long, a host that goes silent. None of
these counts as a [late stop](FAULT_STOP.md#after-a-stop-on-the-five-oled-profiles).

| | Original application | This firmware |
| --- | --- | --- |
| Checksum of the code in the header | Checked | Checked |
| CRC over the whole file | Not checked | Checked |
| First two words of the code | Not checked | Checked |
| Block that the sender repeats | Written twice, so the file fails | Written once |
| Mark of an earlier update | Stays until the next right file. A broken transfer then leaves it in front of half a file | Erased before anything else |
| Wrong file | `mcu_boot fail` until the host answers | Three times at most, then a reset |

**What the loader does with file and mark has not been seen, neither in the simulation
nor on a unit, and no file for the Elite is published.** After three failed starts in a
row the application stays stopped. The loader is not known to have a way back, and the
receiver needs a running application. An image that fails at every start can be
replaced only over SWD.

## The file for each model

What an updater on the ESP32 has to know. **Unit**: seen on a real unit. **Sim**: seen
in the simulation with the original application. **File**: the layout of the
original files. All numbers are little-endian. The CRC is CRC-32 with the reflected
polynomial `0xEDB88320`, start value 0 and no final inversion.

| | 4 | 4 Pro | Smartmi | Elite |
| --- | --- | --- | --- | --- |
| Length on the line | 227330 (File) | 227330 (Unit) | 236695 (File) | Code + 12, at most 229388 (Sim) |
| Code | 0, 227324 bytes, filled with `ff` | 0, 227324 bytes, filled with `ff` | 0, 236689 bytes, filled with `ff` | 8, as long as it is |
| Before the code | — | — | — | CRC of the code, length of the code |
| Behind the code | 1 byte sum, 1 byte XOR of the code | 1 byte sum, 1 byte XOR of the code | 1 byte sum, 1 byte XOR of the code | — |
| Last 4 bytes | CRC of all before | CRC of all before | CRC of all before | CRC of all before |
| Load address | `0x08008000` | `0x08008000` | `0x08002000` | `0x08008000` |
| Highest initial stack pointer | `0x2000C000` | `0x2000C000` | `0x20010000` | `0x20040000` |
| Who takes it | The loader, not seen | The loader (Unit) | The loader, not seen | The application, the original's and ours (Sim). Installing is the loader's part, not seen |
| Interrupted transfer | Unknown | Unknown | Unknown | The old application starts again (Sim) |

The [packer](../mcu/crates/purifier-models/src/lib.rs) requires the first
word to be an 8-byte-aligned stack pointer above `0x20000000`, up to and
including the limit shown. The second word must be odd. Its address after
clearing bit 0 must lie in the program region at least eight bytes past
the load address. Which checks the loaders perform remains unknown.

The 4 and 4 Pro share an envelope and load address. The envelope alone
cannot identify the board. Our applications embed the selector before
`stock-loader`. A [signed file](IMAGE_FORMAT.md#signed-files) also
identifies the image kind in its header.

## Interruption and coverage

On 3H with an initially clear flag, loss of power before erase leaves the
existing application selected. After a completed erase (`0xff`) or
successful programming (`0x01`), the loader opens its update window.
The simulation models cuts between operations. It cannot establish the
result of a partially completed erase or program. The entry runs from
flash. A flash stall that prevents instruction execution can also
prevent the timeout and reset.

- [CortexSim loader tests](../sim/stock-bootloader/application/update.rs)
  cover the flag writes, reset, offer, installation and interruption points.
- [3H simulation tests](../sim/cortexsim/tests/update/slot_flag.rs) exercise both
  ordinary and extension-aware hosts.
- [Loader mark tests](../sim/cortexsim/tests/update/page_mark.rs) check on 4, 4 Pro and Smartmi
  the page, its neighbours, the order of fan stop, erase and reset, and
  recovery after three failed starts. The [silent-radio startup scenario](../sim/cortexsim/tests/startup.rs)
  checks that local Auto keeps running without a radio reply.
- [Elite tests](../sim/cortexsim/tests/update/receiver.rs) send our own file and damaged,
  short, long and interrupted ones, and cut the power at 36 moments.
- [Product tests](../sim/cortexsim/tests/link/start_and_link.rs) check that the word at the
  3H flag address never changes.
