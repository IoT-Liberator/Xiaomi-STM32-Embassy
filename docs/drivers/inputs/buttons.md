# Button and touch inputs

The input path depends on the [board profile](../../apps/purifier/README.md). GPIO and
touch drivers convert electrical levels into logical presses. [Panel input](../../apps/purifier/controls.md)
describes which gestures change settings. MIIO reports the resulting properties
and selected events. It has no raw key stream.

| Product | Input source | Logical order |
|---|---|---|
| 3H (mb3) | PC7 rising edge, I²C3 address `0x10`, register `0x15` bit 0. PC12 polled low | Touch, back |
| Elite (meb1) | PA10 active low, I²C3 address `0x15`, register `0x22` low nibble | Power, mode, plasma, rear |
| 4 (mb5) | PB10, PB11, PC12 active low | Power, mode, rear |
| 4 Pro (vb4) | PB7, PB6, PB0 active low | Power, mode, rear |
| Smartmi (za1) | PC7 active high, PC15 active low. Separate gesture receiver on USART1 PA10 | Front, rear |
| [3C mb4](../../boards/purifier/mb4-board.md) | PB14, PB13 active low | Combined power and mode, brightness |
| [3C mb4a](../../boards/purifier/mb4a-board.md) | PB13, PB14 active low | Power, mode with lock toggle |
| [4 Lite](../../boards/purifier/rmb1-board.md) | PB14, PB15 active low | Power, mode with display wake |

All eight profiles feed [Press::sample](../../../mcu/crates/purifier-core/src/panel/tracker.rs)
the time of acquisition. On OLED boards a [32-entry FIFO](../../../mcu/apps/purifier/src/ui/keys.rs)
holds debounced edges, elapsed-time observations, masks or serial bytes. A
producer waits for space if it fills. A long control stall can therefore
delay the next physical sample. The [display task](../../../mcu/apps/purifier/src/ui/display.rs)
uses a separate signal for replaceable snapshots. It never drains or blocks
the FIFO.

## 3C and 4 Lite

The [key scanner](../../../mcu/apps/purifier/src/segment_keys.rs) checks the two
inputs each pass after contact and motor supervision. Each has an independent
[press clock](../../../mcu/crates/purifier-core/src/panel/tracker.rs). The
[product key layout](../../../mcu/products/purifier/segment_keys.rs) sets
the tap window and distinguishes a hold that fires while pressed from one
that fires on release. The scanner ignores releases
under 30 ms. Opening the contact cancels held keys. A press interrupted
by a motor stop cannot serve as a new restart request. On 4 Lite a
seven-second Mode hold can unlock while still pressed. See the
[gesture table](../../apps/purifier/controls.md#3c-and-4-lite) and the [panel scenarios](../../../sim/cortexsim/tests/segmented/panel.rs).

## 3H sampling and debounce

The [back button task](../../../mcu/apps/purifier/src/ui/keys/button.rs) treats PC12 as active
low, an inferred [3H polarity](../../boards/purifier/ac-m6-b01.md). It samples PC12 with a
10 ms delay after each sample. A change must remain stable for 30 ms. Returning
to the old level cancels a pending change. The [touch task](../../../mcu/apps/purifier/src/ui/keys/touch.rs)
reads an initial state, then waits for a rising edge. While held, another edge
or a 50 ms timer triggers a read. Touch has no additional debounce. The bus
timeout is 5 ms. A failed read counts as released. The task waits 1 s after a
read error in the loop.

The [touch interrupt](../../../mcu/boards/purifier-boards/src/drivers/contacts/interrupts.rs) masks
and acknowledges only EXTI7. The task rearms it when ready to sample again.
The [concurrent edge test](../../../sim/cortexsim/tests/key_sampling.rs) holds the
tachometer and door interrupts pending while the touch handler runs. EXTI0
and EXTI4 must both stay pending and enabled until their own handlers run.

[KeyInput](../../../mcu/crates/ui/src/panel/input.rs) adopts the first stable
level silently. A key held at startup produces no action on release. There are
two outputs from each sample.

- Timestamped transitions drive the gesture engine. Between edges the
  back button also advances the hold clock at its regular sample interval.
- [Button](../../../mcu/crates/purifier-core/src/button.rs) classifies a press as
  long once while held, or short on release. Long thresholds are 1500 ms for
  back and 2000 ms for touch, measured from the qualified down edge. The
  tasks log the classification through `defmt`. Only the edges control
  the power gesture.

## Elite, 4, 4 Pro and Smartmi sampling

[Scanned::sample](../../../mcu/boards/purifier-boards/src/resources/keys.rs) combines the level
of the first input with a latched EXTI event and samples the remaining GPIOs.
On Elite the first bit signals a pending touch read: the controller's line falls
when a key is touched and again when it is released, and rises once the status is
read. [EliteTouch](../../../mcu/crates/product-inputs/src/lib.rs) keeps the four status
bits in between, reads them at every sample while a key is down and repeats a
failed read. Bit 0 in the resulting active-high mask is the first key in the table.

[Controls::sample_with_display](../../../mcu/crates/ui/src/keys/panel.rs) measures elapsed
time between observations. It waits for all keys to be up initially and after
an ambiguous overlap. The [key task](../../../mcu/apps/purifier/src/ui/keys/scan.rs)
queues timestamped samples with a 5 ms delay between reads. It shares the
Elite climate bus for touch transactions.
The display and motor each run in a separate task.

[Smartmi gesture frames](../../../mcu/crates/product-inputs/src/lib.rs) contain five
bytes, `1A 00 id 00 check`. The check bytes for IDs 1–5 are `BF 92 66 C8 3C`,
respectively. A new `1A` restarts framing. Only validated IDs reach the gesture
qualifier. Disabling gestures clears the decoder and the pending repeat count.

The [button and touch scenarios](../../../sim/cortexsim/tests/key_sampling.rs)
exercise the 3H path. [Product tests](../../../mcu/crates/ui/tests/product_keys.rs)
cover timing and actions on all five OLED boards. The [physical runs](../../validation/units.md)
include 3H operation. Controlled electrical measurements of polarity and
timing remain open for the five boards.
