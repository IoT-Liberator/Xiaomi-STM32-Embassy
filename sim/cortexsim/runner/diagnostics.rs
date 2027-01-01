// Adapted from IoT-Liberator/CortexSim 72932f29. See CortexSim-LICENSE and CortexSim-NOTICE.
use cortexsim_core::{cpu::Memory, mcu::Stop, st::Clocks};
use cortexsim_host::png::png_gray8;
use firmware_scenarios::{
    assembly::{Display, ProductBoard},
    defmt,
};

pub fn prepare(b: &mut ProductBoard) -> Result<bool, String> {
    if std::env::var("PEMU_EXC_LOG").is_ok() {
        b.mcu.cpu.exc_log = Some(Vec::new());
    }
    if let Ok(v) = std::env::var("PEMU_STEP_FROM") {
        let from: u64 = v.parse().unwrap();
        let until = from;
        let mut h =
            |_: &cortexsim_core::system::System, _: u64| -> Result<Option<u64>, ()> { Ok(None) };
        let st = b.mcu.run_until(until, &mut h);
        println!("stepping from {} ({:?})", b.mcu.now(), st);
        for _ in 0..200 {
            let r = b.mcu.cpu.regs.r;
            println!("{:>8} {:<70} r0 {:08x} r1 {:08x} r2 {:08x} r3 {:08x} r4 {:08x} r5 {:08x} r12 {:08x} sp {:08x}", b.mcu.now(), b.describe(r[15] & !1).chars().take(70).collect::<String>(), r[0], r[1], r[2], r[3], r[4], r[5], r[12], r[13]);
            if b.mcu.step() == 0 || b.mcu.sys.strict_errors() > 0 {
                break;
            }
        }
        return Ok(true);
    }
    let rfid_log = std::env::var("PEMU_RFID_LOG").is_ok();
    if rfid_log {
        b.rfid
            .as_ref()
            .ok_or("no tag reader on this board")?
            .borrow_mut()
            .reg_log = Some(Vec::new());
    }
    if std::env::var("PEMU_PROFILE").is_ok() {
        b.mcu.profile = Some(Default::default());
    }
    Ok(false)
}
pub fn run_to(b: &mut ProductBoard, end_ms: u64) -> Stop {
    let mut stop = b.run_ms(end_ms.saturating_sub(b.now_ms()));
    while let Stop::Watch(a, _) = stop {
        let r = &b.mcu.cpu.regs.r;
        println!(
            "watch {:#x} written, now {:#010x}; pc {} r0-3 {:#x} {:#x} {:#x} {:#x} lr {}",
            a,
            b.mcu.mem.read32(a & !3),
            b.describe(r[15] & !1),
            r[0],
            r[1],
            r[2],
            r[3],
            b.describe(r[14] & !1)
        );
        b.mcu.resume_watch();
        let left = end_ms.saturating_sub(b.now_ms());
        stop = b.run_ms(left.max(1));
    }
    stop
}
pub fn report(b: &mut ProductBoard, stop: &Stop, wall: std::time::Duration) {
    let product = b.product;
    let st = b.mcu.stats;
    println!(
        "virtual: {} ms   wall: {:.3} s   ratio: {:.2}x real time",
        b.now_ms(),
        wall.as_secs_f64(),
        b.now_ms() as f64 / 1000.0 / wall.as_secs_f64()
    );
    println!(
        "cycles: executed {} slept {} slices {}  MIPS {:.1}",
        st.executed,
        st.slept,
        st.slices,
        st.executed as f64 / wall.as_secs_f64() / 1e6
    );
    println!(
        "pc: {}  lr: {}  sp: {:#x}",
        b.describe(b.mcu.cpu.regs.r[15] & !1),
        b.describe(b.mcu.cpu.regs.r[14] & !1),
        b.mcu.cpu.regs.r[13]
    );
    if std::env::var("PEMU_DUMP_SP").is_ok() {
        let sp = b.mcu.cpu.regs.r[13];
        for k in 0..16u32 {
            print!("{:#010x} ", b.mcu.mem.read32(sp + 4 * k));
        }
        println!();
    }
    if let Some(l) = &b.mcu.cpu.exc_log {
        println!("exceptions: {}", l.len());
        for (irq, pc, sp) in l.iter().rev().take(24).rev() {
            println!("  {:>6} pc {} sp {:#x}", irq, b.describe(pc & !1), sp);
        }
    }
    println!(
        "{} on {}: {stop:?} at {} ms, pc {}",
        product.name,
        product.chip.name,
        b.now_ms(),
        b.describe(b.mcu.cpu.regs.r[15] & !1)
    );
    println!(
        "clocks: {:?}",
        Clocks::from(b.mcu.sys.p.soc.clocks.borrow().current())
    );
    let errors = b.mcu.sys.strict.errors.borrow();
    println!("strict errors: {}", errors.len());
    let mut seen = std::collections::BTreeMap::new();
    for e in errors.iter() {
        *seen
            .entry((e.addr, e.write, format!("{:?}", e.kind)))
            .or_insert(0) += 1;
    }
    for ((addr, write, kind), n) in seen.iter().take(40) {
        println!(
            "  {kind} {} {addr:#010x} x{n}",
            if *write { "write" } else { "read" }
        );
    }
    drop(errors);
    for (ns, why) in &b.reset_log {
        println!("reset at {:.3} ms: {why}", *ns as f64 / 1e6);
    }
    println!("trace: {:016x} ({} events)", b.trace.hash, b.trace.events);
    println!(
        "miio: {} lines, {} polls answered",
        b.host.lines.len(),
        b.host.polls
    );
    for (t, l) in b.host.lines.iter().filter(|l| l.1 != "get_down").take(60) {
        println!("  {t:>6} ms  {l}");
    }
    if let Some(physical) = product.board {
        println!(
            "processor: {} | peripheral map: {} | simulated as: {}",
            physical.processor.family, physical.processor.hal, product.chip.name
        );
    } else {
        println!("simulation-only chip model: {}", product.chip.name);
    }
    let f = b.fan.borrow();
    let params = &f.params;
    println!("fan fixture: {} FG/period, {} pulses/rev, {} ms delay, rise/coast/brake {}/{}/{} ms, brake enabled {}",
        params.fg_per_clock, f.pulses_per_rev, params.start_delay_ms,
        params.tau_up_ms, params.tau_coast_ms, params.tau_brake_ms, params.brake_enabled);
    println!(
        "fan: clock {} Hz, {:.0} rpm, {} starts, {} tach pulses, last start {} us, stop {} us",
        f.clock_hz(),
        f.rpm(),
        f.run_episodes,
        f.fg_pulses,
        f.last_start_us,
        f.last_stop_us
    );
    drop(f);
    println!(
        "display: on {}, (data, unknown commands, ignored) {:?}",
        b.display.on(),
        b.display.counts()
    );
    println!("particle frames: {}", b.pms.borrow().frames_sent);
    let e = b.ee.borrow();
    println!(
        "eeprom: {} bytes read, {} written",
        e.read_bytes, e.data_writes
    );
    if let Some(r) = &b.rfid {
        let r = r.borrow();
        println!(
            "reader: {} exchanges, {} resets, {} refused starts",
            r.transceives, r.resets, r.nacked_starts
        );
    }
    if let Some(g) = &b.gas {
        let g = g.borrow();
        println!(
            "gas: {} measurements, {} humidity commands, {} refused, {} unknown",
            g.measurements, g.compensations, g.nacks, g.unknown_commands
        );
    }
    println!(
        "uart bytes: {:?}",
        b.serial.iter().map(Vec::len).collect::<Vec<_>>()
    );

    if let Display::Digits(d) = &b.display {
        let d = d.borrow();
        println!(
            "digits: brightness step {}, segments {:02x?}",
            d.level, d.ram
        );
    }
    if let Some(reader) = &b.rfid {
        if let Some(trace) = &reader.borrow().reg_log {
            for (ps, w, r, v) in trace.iter().take(400) {
                println!(
                    "rfid {:>10.3} ms {} {:#04x} {:#04x}",
                    *ps as f64 / 1e9,
                    if *w { "W" } else { "R" },
                    r,
                    v
                );
            }
        }
    }
    if let Some(p) = b.mcu.profile.take() {
        // Instructions per function (symbol of the chunk's first PC).
        let mut by: std::collections::HashMap<String, u64> = Default::default();
        let total: u64 = p.values().sum();
        for (pc, n) in p {
            let d = b.describe(pc);
            let name = d
                .split('<')
                .nth(1)
                .map(|x| x.split('+').next().unwrap_or(x).to_string())
                .unwrap_or(d);
            *by.entry(name).or_default() += n;
        }
        let mut v: Vec<_> = by.into_iter().collect();
        v.sort_by_key(|row| std::cmp::Reverse(row.1));
        println!("profile: {} instructions", total);
        for (name, n) in v.iter().take(30) {
            println!(
                "  {:>11} {:5.1}%  {}",
                n,
                *n as f64 * 100.0 / total as f64,
                name
            );
        }
    }
}
pub fn save(
    b: &ProductBoard,
    bytes: &[u8],
    decode: bool,
    log: Option<(usize, String)>,
    frame: Option<String>,
) -> Result<(), String> {
    let uart_bytes = |uart: usize| {
        b.serial
            .get(uart)
            .map(|stream| stream.iter().map(|x| x.1).collect::<Vec<_>>())
            .ok_or_else(|| format!("unknown UART {uart}"))
    };
    if decode {
        let table = defmt::Table::from_elf(bytes).expect("defmt table");
        for line in table.decode_stream(&uart_bytes(2)?) {
            println!("defmt: {line}");
        }
    }
    if let Some((uart, path)) = log {
        std::fs::write(path, uart_bytes(uart)?).map_err(|e| e.to_string())?;
    }
    if let Some(path) = frame {
        if matches!(b.display, Display::Digits(_) | Display::None) {
            return Err("this board has no pixel display".into());
        }
        std::fs::write(path, png_gray8(128, 96, &b.display.frame())).map_err(|e| e.to_string())?;
    }
    Ok(())
}
