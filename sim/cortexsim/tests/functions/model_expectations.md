# Expected functions on the five OLED profiles

[The test runner](main.rs) compiles this table into the CortexSim suite.
Each **yes** must work on the packed image. Each letter requires the
corresponding absence and names the reason below. Keep the columns in
[registry order](../../../../mcu/products/purifier/registry.rs) for the buffered profiles.
See [how the tests work](../../../../docs/validation/functions.md) for what each run proves.
The [segment panel suite](../segmented.rs) checks the two 3C revisions and
4 Lite separately. Their [service 91 subset](../../../../docs/protocols/service-91/README.md#segment-panel-profiles)
and key layouts differ from these five.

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
| `91:12` fan of the particle sensor | yes | yes | yes | yes | yes |
| `91:13` serial number of the particle sensor | yes | yes | yes | yes | yes |
| `91:14` kind of particle sensor | yes | yes | yes | yes | yes |
| `91:15` fresh H44 index | yes | yes | yes | yes | yes |
| `91:16`, `91:17` local TVOC with the default sensor fixture | G | G | G | G | yes |
| `91:20` pairing code on the display | yes | yes | yes | yes | yes |
| `91:20` time left of a pairing window | yes | yes | yes | yes | yes |
| `91:21` identify on the display | yes | yes | yes | yes | yes |
| `91:21` identify with a sound | yes | yes | yes | yes | yes |
| `91:30` curve state | yes | yes | yes | yes | yes |
| Sleep defaults to the minimum | yes | yes | yes | yes | yes |
| `91:31` curve with its gamma | yes | yes | yes | yes | yes |
| Coarse particles hold the curve up | yes | yes | yes | yes | yes |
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

- **G** The default simulation has no gas sensor on this board. [I²C scenarios](../sensor_bus/gas.rs) also exercise an optional sensor on Elite.
- **I** This model has no ionizer.
- **K** The keys of this model have no light of their own.
- **T** The original of this model does not count them.
- **U** This model has no UV lamp.
