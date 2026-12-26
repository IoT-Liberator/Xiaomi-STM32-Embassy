# Functions of the five models

What the firmware of each model does. The [simulation](../sim/cortexsim/tests/functions/main.rs)
reads this table and tries every row on the packed file of every model. A
function marked **yes** must work there. A letter names the reason below why a
model does without one.

The update row checks entry into the [update procedure](UPDATE_ENTRY.md).
The simulated host offers an update without sending a file and observes
a reset. Separate [Elite transfers](../sim/cortexsim/tests/update/receiver.rs) and
[slot tests](../sim/stock-bootloader/README.md) exercise reception and
recovery. [Restart tests](../sim/cortexsim/tests/restart.rs) examine what
runs after a reset.

| Function | 3H | Elite | 4 | 4 Pro | Smartmi |
|---|---|---|---|---|---|
| Settings: power, mode, favorite, lock, sound, brightness | yes | yes | yes | yes | yes |
| PM2.5, temperature, humidity | yes | yes | yes | yes | yes |
| Motor speed | yes | yes | yes | yes | yes |
| Filter life and hours | yes | yes | yes | yes | yes |
| Used filter hours, set and reset by the host | yes | yes | yes | yes | yes |
| Cleaned air and mean PM2.5 | yes | T | yes | yes | yes |
| Model line on request, in every state | yes | yes | yes | yes | yes |
| `91:2` capabilities | yes | yes | yes | yes | yes |
| `91:3` sensor fault, raised and cleared | yes | yes | yes | yes | yes |
| `91:3` storage fault | yes | yes | yes | yes | yes |
| `91:4` running program | yes | yes | yes | yes | yes |
| `91:5` version and build | yes | yes | yes | yes | yes |
| `91:6` controller ID | yes | yes | yes | yes | yes |
| `91:7` cause of the last start | yes | yes | yes | yes | yes |
| `91:7` where the last run stopped | yes | yes | yes | yes | yes |
| `91:10`, `91:11` PM1.0 and PM10 | yes | yes | yes | yes | yes |
| `91:12` fan of the particle sensor | yes | S | yes | yes | S |
| `91:13` serial number of the particle sensor | yes | S | yes | yes | S |
| `91:14` kind of particle sensor | yes | yes | yes | yes | yes |
| `91:20` pairing code on the display | yes | yes | yes | yes | yes |
| `91:20` time left of a pairing window | yes | yes | yes | yes | yes |
| `91:21` identify on the display | yes | yes | yes | yes | yes |
| `91:21` identify with a sound | yes | yes | yes | yes | yes |
| `91:30` curve state | yes | yes | yes | yes | yes |
| Auto and Sleep as the original until a curve is written | yes | yes | yes | yes | yes |
| `91:31` curve with its gamma | yes | yes | yes | yes | yes |
| Coarse particles hold the curve up | N | yes | N | yes | N |
| `91:33` settings on a condition | yes | yes | yes | yes | yes |
| Ionizer, on Elite its plasma stage | I | yes | yes | yes | I |
| UV lamp | U | yes | U | U | U |
| Light for the air quality | yes | yes | yes | yes | yes |
| Light behind the keys | K | yes | K | K | yes |
| Sound for a key | yes | yes | yes | yes | yes |
| A change at a key reported to the host | yes | yes | yes | yes | yes |
| Two keys held: pairing with our companion, factory reset at 15 s | yes | yes | yes | yes | yes |
| Update of the controller at the request of the host | yes | yes | yes | yes | yes |
| Free a blocked sensor bus, running and at the start | yes | yes | yes | yes | yes |
| Start again after a hang | yes | yes | yes | yes | yes |

- **I** This model has no ionizer.
- **K** The keys of this model have no light of their own.
- **N** The original of this model does not look at coarse particles.
- **S** The sensor of this model sends neither. It takes H44 frames only.
- **T** The original of this model does not count them.
- **U** This model has no UV lamp.
