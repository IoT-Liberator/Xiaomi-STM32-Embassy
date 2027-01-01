# Buffered MIIO UART

The [transport budget](../../mcu/products/purifier/protocol.rs) reserves
**512 bytes for RX and 512 bytes for TX** on every buffered purifier.
The [HAL adapter](../../mcu/boards/purifier-boards/src/init.rs) gives each
ring its own static array. The processor and board select the UART and pins.
The [wire format](../../mcu/crates/miio-device/src/lib.rs) determines the
size of a complete line, 511 printable bytes and a carriage return.

- **RX** holds one entire response to `get_down` even if the foreground
  task is busy throughout its arrival. At 115200 baud, 8N1, 512 bytes take
  about 44.44 ms. The interrupt handler collects bytes while the
  [control task](../../mcu/apps/purifier/src/runtime/control.rs) drains the
  ring in chunks of up to 128 bytes.
- **TX** must accept the [reply](../../mcu/apps/purifier/src/runtime/radio/queued.rs)
  as one write. Embassy STM32 0.6.0 returns `BufferTooLong` if that write
  exceeds the entire ring. A nearly empty ring of insufficient capacity
  still cannot transmit the reply.

The companion sends a request on a poll and acknowledges the result. It
does not pipeline a second command behind the first. These rings cover that
exchange. An interrupt blackout can still lose bytes in the UART itself.
The [polled DMA transport](../../mcu/apps/purifier/src/runtime/segments/radio.rs)
uses a separate 32-byte RX reservation and streams reply bytes on 3C and
4 Lite.

## Reproduce the boundary

From `mcu/`, run the [full-line scenario](../../sim/cortexsim/tests/link/radio_buffers.rs)
on the packed application for each buffered product.

```sh
for product in mb3 meb1 mb5 vb4 za1; do
    cargo xtask inspect --product "$product" --explain
    cargo xtask sim --product "$product" --suite link full_miio_lines -- --nocapture
done
```

The test fills both lines with one 32-entry GET. Its final property
checks that the response reaches the last entry. It delays thread mode
for 46 ms from the start of reception with interrupts enabled, resumes,
then checks nine more exchanges at three host polling intervals. It
compares every reply, checks the next independent read and verifies that
the fan is running without a reset. The host timestamps include the delay
until its next poll.

## Sizing experiment

These are CortexSim observations on release-mode builds of the
`d7842e10` source archive with the buffer sizes selected independently,
Rust 1.99.1, local build identifier zero and CortexSim `a2e2691c`. They
describe a controlled comparison. Physical timing and the maximum stack
requirement remain unqualified.

Each row compares the same product, compiler options and stimulus.
Static RAM excludes separately retained bytes. The stack column reports the
deepest observed write into painted stack space during startup, mixed
traffic and repeated full lines with 512-byte rings. The final column
gives the flash measurement for both 512 and 1024 bytes per ring.

| Product | Static RAM at 256 B | At 512 B | At 1024 B | Stack observed (B) | Flash (B) |
| --- | ---: | ---: | ---: | ---: | ---: |
| 3H `mb3` | 36,180 | 36,692 | 37,716 | 9,580 | 202,552 |
| Elite `meb1` | 28,512 | 29,024 | 30,048 | 9,644 | 209,432 |
| 4 `mb5` | 28,060 | 28,572 | 29,596 | 9,540 | 201,824 |
| 4 Pro `vb4` | 28,052 | 28,564 | 29,588 | 9,540 | 201,904 |
| Smartmi `za1` | 29,384 | 29,896 | 30,920 | 9,644 | 204,284 |

The 512-byte and 1024-byte configurations each completed 41 exchanges
per product. The synthetic host started a passive sensor capture, replayed
the first nine [external-air vectors](../protocols/service-91/external-air-v1.tsv),
read 91:40, 41 and 46 individually, queried 91:62, read the 30/60/63
batch and probed 91:1. It then queued eight full-line Service 91 batches
at each of 1, 20 and 80 ms host intervals and one with the 46 ms stall.
Each batch read 91:5 fourteen times, 91:60 seven times and 91:1 eleven
times, padding the request to 511 characters with spaces before CR.
The fan, display, particle sensor and tag reader ran concurrently.

The table reports 512-byte rings. RX peak covers the 40 exchanges with
normal scheduling. The delayed request filled all 512 bytes on every
product. Sampling the HAL read and write indices at 50 µs intervals can
miss a transient maximum. In particular, TX can start draining before the
next sample. The UART trace independently confirmed each 512-byte reply.
Times run from host dispatch to the last simulated stop bit of the result.
The slowest host observation, including its polling delay, was 160 ms.

| Product | Sampled RX peak (B) | Sampled TX peak (B) | Mixed max (ms) | Full lines max (ms) | Delayed (ms) |
| --- | ---: | ---: | ---: | ---: | ---: |
| `mb3` | 62 | 511 | 11.537 | 90.793 | 93.603 |
| `meb1` | 73 | 510 | 11.397 | 90.427 | 92.856 |
| `mb5` | 54 | 512 | 11.320 | 90.365 | 92.927 |
| `vb4` | 81 | 512 | 13.752 | 90.569 | 97.610 |
| `za1` | 29 | 512 | 11.264 | 89.823 | 91.951 |

Reducing either ring by one byte broke the boundary test on every
product. With **RX 511 / TX 512**, the delayed request lost its final
byte. All 24 full exchanges under normal scheduling still succeeded
per product. With **RX 512 / TX 511**, the receiver consumed every byte
but no full result appeared, even under normal scheduling. With 256 bytes
per ring the delayed request lost 256 bytes and the transmitter could
only handle shorter replies.

A separate continuous stream of 8192 bytes at line rate drained
completely on every product with 512-byte rings in
711–713 ms. With the foreground deliberately stopped for 121 ms, an
unsolicited 1280-byte stream overflowed every tested size. The 512-byte
rings lost 768 bytes and the 1024-byte rings lost 256. Doubling both
rings costs another 1024 bytes of static RAM and buys no additional
valid exchange in this test.
