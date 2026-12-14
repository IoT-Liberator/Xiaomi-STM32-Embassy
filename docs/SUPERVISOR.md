# Motor supervision

The [supervisor](../mcu/crates/purifier-core/src/supervisor.rs) accepts
a request, a monotonic time, the door state and tachometer pulses since
the last step. It returns the permitted drive and fault state. Door
and stall stops take precedence over a requested speed. A host or panel
command cannot write the motor timer directly.

The 3H operates in whole Hz. [RpmSupervisor](../mcu/crates/purifier-core/src/motor.rs)
uses the same rules in nominal RPM on the other boards. The configured
minimum equals the stall threshold in all current applications.

| Build | Running range | Spin-up grace | Stall window | Backoff | Retries | Healthy reset |
| --- | --- | ---: | ---: | ---: | ---: | ---: |
| 3H firmware | 97–550 Hz | 5 s | 2 s | 10 s | 2 | 30 s |
| 3H simulator | 200–3,200 Hz | 1 s | 1 s | 2 s | 2 | 10 s |
| Elite, 4, 4 Pro, Smartmi simulators | Sleep to highest Auto speed in the [selected profile](../mcu/crates/profiles/src/lib.rs) | 5 s | 2 s | 10 s | 2 | 30 s |

The common minimum interval between running speed changes is 500 ms.
The [3H settings](../mcu/boards/board-3h/src/lib.rs) separate synthetic
timings from hardware settings. For [the simulator ports](../mcu/apps/app-purifier/src/lib.rs),
these values describe a control policy. They are not measurements of each motor.

```mermaid
stateDiagram-v2
    Healthy --> Backoff: stall, retries remain
    Healthy --> Latched: stall, retries exhausted
    Backoff --> Healthy: backoff expires
    Latched --> Healthy: clear fault
```

## Rules and boundaries

The rule numbers also appear in the [unit tests](../mcu/crates/purifier-core/tests/supervisor.rs)
and [property tests](../mcu/crates/purifier-core/tests/supervisor_prop.rs).

| Rules | Behavior |
| --- | --- |
| R1–R2 | Missing parameters or a door that is open or unknown inhibit running. |
| R3–R5 | Stop takes effect immediately and counts as a change. The latest running request wins after the minimum interval. Requests survive door and backoff inhibits. |
| R6–R7 | Running above or at the threshold starts a grace period. A pulse must arrive strictly before the stall deadline. A stall enters backoff or latches the fault. Stops and speed changes cannot erase retry history. Continuous healthy operation resets the counter. |
| R8–R11 | Invalid limits are rejected. Time arithmetic saturates. Equal timestamps add zero elapsed time. Below the threshold there is no stall detection. |
| R12 | Cumulative monitored time without an accepted pulse survives stops. Cycling power demand or the door cannot restart the grace period indefinitely. Pulses reported while stopped do not count as recovery. |
| R13–R14 | A sampling gap at least as long as the stall window after monitored running counts as a stall, even with pulses. Backward time after any running output also records a stall. Neither case shortens backoff. |

The supervisor accepts only ordered nonzero limits, a nonzero stall
window, a change interval of at least 500 ms, a backoff at least as
long as that interval, a healthy reset at least as long as the window
and at most ten retries. Zero retries latches on the first stall.

## Fault clearing and timing

A clear only affects a latched stall. The 3H exposes a local, confirmed
[fan restart](UI_GALLERY.md#animated-gestures). In the four emulator
targets, an off-to-on power transition requests a latch clear. Neither
action bypasses an open contact or the minimum change interval.

A positive pulse count is evidence of edges, not adequate fan speed.
The algorithm also needs continuing control passes and a working time
source. [Door and motor drivers](DRIVERS_DOOR_FAN.md) describe the
different IRQ paths. [Deadline supervision](SUPERVISOR_DEADLINE.md)
covers the 3H hardware gate and the separate Pro timeout.
[Service 91](MIIO_EXTENSIONS.md#applicability) reports faults.
