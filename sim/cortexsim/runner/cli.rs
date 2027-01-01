// Adapted from IoT-Liberator/CortexSim 72932f29. See CortexSim-LICENSE and CortexSim-NOTICE.
//! Run one local executable, native transfer or complete flash fixture.
mod diagnostics;
use cortexsim_core::mcu::Stop;
use firmware_scenarios::{
    assembly::{AfterReset, Product, ProductBoard},
    devices::fan::FanParams,
    runner::reference_stimuli,
};
use std::time::Instant;

fn main() -> Result<(), String> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.iter().any(|arg| arg == "--help") {
        println!("ambassador-run --board ID [--flash-image] FILE [--ms N] [--ask MS LINE] [--pms-control] [--eeprom FILE] [--no-host] [--bench-fan] [--watch HEXADDR] [--log UART FILE] [--defmt] [--frame FILE.png] [--no-stop-on-strict]");
        return Ok(());
    }
    let id = args
        .windows(2)
        .find(|a| a[0] == "--board")
        .ok_or("specify --board ID")?;
    let product = Product::by_id(&id[1]).ok_or_else(|| format!("unknown board {}", id[1]))?;
    let mut opts = reference_stimuli(product);
    opts.after_reset = AfterReset::Boot;
    let mut watch = Vec::new();
    let (mut file, mut ms, mut strict) = (None, 5000u64, true);
    let (mut asks, mut log, mut frame) = (Vec::<(u64, String)>::new(), None, None);
    let (mut flash, mut defmt) = (false, false);
    let mut it = args.into_iter();
    while let Some(a) = it.next() {
        let mut next = || it.next().ok_or_else(|| format!("{a} needs a value"));
        match a.as_str() {
            "--board" => {
                if next()? != product.id {
                    return Err("select only one board".into());
                }
            }
            "--ms" => ms = next()?.parse().map_err(|_| "--ms N")?,
            "--ask" => asks.push((next()?.parse().map_err(|_| "--ask MS LINE")?, next()?)),
            "--eeprom" => opts.eeprom = Some(read(next()?)?),
            "--flash-image" => flash = true,
            "--defmt" => defmt = true,
            "--no-host" => opts.host_step_ms = 0,
            "--bench-fan" => opts.fan = FanParams::direct_feedback(),
            "--pms-control" => opts.pms_control = true,
            "--no-stop-on-strict" => strict = false,
            "--watch" => watch.push(
                u32::from_str_radix(next()?.trim_start_matches("0x"), 16)
                    .map_err(|_| "--watch HEXADDR")?,
            ),
            "--log" => {
                log = Some((
                    next()?.parse::<usize>().map_err(|_| "--log UART FILE")?,
                    next()?,
                ))
            }
            "--log-usart2" => log = Some((2, next()?)),
            "--frame" => frame = Some(next()?),
            _ if a.starts_with('-') => return Err(format!("unknown option {a}")),
            _ if file.is_none() => file = Some(a),
            _ => return Err("select one firmware file".into()),
        }
    }
    let bytes = read(file.ok_or("supply a firmware file")?)?;
    let mut b = if flash {
        ProductBoard::from_flash_image(product, &bytes, opts)
    } else if bytes.starts_with(b"\x7fELF") {
        ProductBoard::new(product, &bytes, opts)
    } else {
        ProductBoard::from_transfer(product, &bytes, opts)
    }?;
    b.mcu.stop_on_strict = strict;
    for w in watch {
        b.mcu.sys.swd.add_watch(1, w, 4);
    }
    if diagnostics::prepare(&mut b)? {
        return Ok(());
    }
    asks.sort_by_key(|(t, _)| *t);
    let start = Instant::now();
    let mut stop = Stop::Reached;
    for (at, line) in asks
        .into_iter()
        .filter(|(t, _)| *t <= ms)
        .map(|(t, l)| (t, Some(l)))
        .chain([(ms, None)])
    {
        stop = diagnostics::run_to(&mut b, at);
        if stop != Stop::Reached {
            break;
        }
        b.host.queue.extend(line);
    }
    diagnostics::report(&mut b, &stop, start.elapsed());
    diagnostics::save(&b, &bytes, defmt, log, frame)?;
    if stop == Stop::Reached {
        Ok(())
    } else {
        Err(format!("simulation stopped early: {stop:?}"))
    }
}
fn read(path: String) -> Result<Vec<u8>, String> {
    std::fs::read(&path).map_err(|e| format!("{path}: {e}"))
}
