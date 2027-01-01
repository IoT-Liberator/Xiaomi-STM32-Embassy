//! Inspect the catalogue without a cross build. Actual sizes require an
//! independently supplied ELF and are checked against the selected contract.
use crate::{purifier, selection::Product};
use anyhow::{Result, ensure};
use appliance::{Evidence, Execution, Identity};
use object::{Object, ObjectSymbol, SymbolKind};
use purifier_profiles::Target;
use std::{fs, path::Path};

fn identity(i: Identity, family: &str, execution: Execution) {
    println!("{} ({})", i.name, i.id);
    match i.model_number {
        Evidence::Confirmed(n) => println!("  Model         {n}"),
        Evidence::Inferred(n) => println!("  Model         {n} (inferred)"),
        Evidence::Unknown => println!("  Model         unconfirmed"),
    }
    println!("  Application   {family}");
    println!("  Execution     {execution:?}");
}

pub fn run(id: &str, elf: Option<&Path>, stack: Option<u32>) -> Result<()> {
    // The two Smartmi probe families expose the same evidence fields.
    macro_rules! describe_spec {
        ($spec:expr, $family:literal) => {{
            let p = $spec;
            ensure!(elf.is_none(), "no installable firmware contract for {id}");
            identity(p.identity, $family, p.execution);
            let b = p.board;
            println!("  Board         {}", b.id);
            println!("  Processor     {}, {} Hz", b.processor, b.clocks.sys);
            println!(
                "  Radio         {} {:?} USART{} {} baud",
                p.protocol.model, p.protocol.dialect, b.radio_uart.instance, b.radio_uart.baud
            );
            println!("  Revisions     {:?}", p.protocol.revisions);
            println!("  Loader        unverified, probe only");
        }};
    }
    match Product::select(id)? {
        Product::Purifier(target) => {
            if let Err(reason) = target.product().check_bindings() {
                anyhow::bail!("{} on {}: {reason}", target.id(), target.product().board.id);
            }
            describe(target);
            if let Some(path) = elf {
                measure(target, path, stack)?;
            } else {
                println!("  Linked usage  supply --elf <path> for measurements");
            }
        }
        Product::Fan(spec) => describe_spec!(spec, "fan"),
        Product::Humidifier(spec) => describe_spec!(spec, "humidifier"),
    }
    Ok(())
}

fn describe(t: Target) {
    let p = t.product();
    let b = p.board;
    let c = b.clocks;
    identity(p.identity, "purifier", p.execution);
    println!("  Cargo flags   --features {}", crate::board::features(p));
    println!("  Board         {}  {:?}", b.id, b.revision);
    println!(
        "  Processor     {} {:?}, HAL {}",
        b.processor.family, b.marking, b.processor.hal
    );
    println!("  Presentation  {:?}", p.ui);
    println!("  Inputs        {:?}", p.inputs);
    println!("  Buzzer        {:?}", b.buzzer);
    println!("  Treatment     {:?}", b.stages);
    println!("  Radio         {}", p.protocol.radio_id());
    println!("  Factory RPM   {:?}", p.motor.auto_rpm);
    if let Some(speeds) = p.motor.speeds() {
        println!("  Auto RPM      {:?}", speeds.auto_rpm);
    }
    println!("Clock tree (Hz)");
    println!("  Source        {:?} {:?}", c.oscillator, c.pll);
    println!(
        "  SYS/AHB       {}  APB1 {}  APB2 {}  timer {}",
        c.sys, c.apb1, c.apb2, c.timer
    );
    if let Some(port) = b.buses.spi {
        let r = port.resolve(c);
        let (bus, kernel) = port.source(c);
        println!(
            "  SPI{}          {}  {} Hz /{}  limit {} Hz ({})",
            port.instance, port.device.name, r.hz, r.divider, r.limit_hz, r.limiter
        );
        println!(
            "                {bus} {kernel} Hz / {} = {} Hz, minimum device cycle {} ns",
            r.divider, r.hz, port.device.cycle_ns
        );
        if r.divider > 2 {
            let faster = r.divider / 2;
            println!(
                "                /{faster} would need {} Hz, above the {} limit",
                kernel.div_ceil(faster),
                r.limiter
            );
        }
    }
    for bus in b.buses.i2c {
        println!(
            "  I2C{}          {} Hz limited by {}",
            bus.instance,
            bus.hz(),
            bus.limiter()
        );
        for d in bus.devices {
            println!("                0x{:02x} {}", d.address, d.name);
        }
    }
    for port in b.buses.serial {
        let u = port.resolve(c);
        println!(
            "  UART{}         {} {} baud, BRR {}, actual {} ({:+} ppm)",
            port.instance, port.device.name, port.device.baud, u.brr, u.actual_baud, u.error_ppm
        );
    }
    let m = t.memory();
    println!(
        "Native transfer {:?}, {} installed header bytes",
        t.transfer(),
        t.loader().header_bytes()
    );
    println!(
        "  Vector table  {} B at 0x{:08x}",
        t.processor().vector_bytes(),
        m.runtime.start
    );
    for (name, region) in [
        ("Application", m.application),
        ("Early vectors", m.early),
        ("Linker FLASH", m.runtime),
        ("Executable", m.program),
        ("RAM", m.ram),
        ("Vector remap", m.vector_ram),
        ("Radio RX", m.radio_rx),
        ("Motor latch", m.motor_latch),
        ("Retained", m.retained),
    ] {
        if region.len != 0 {
            println!("  {name:<16} 0x{:08x}  {} B", region.start, region.len);
        }
    }
}

fn measure(t: Target, path: &Path, stack: Option<u32>) -> Result<()> {
    let bytes = fs::read(path)?;
    let report = purifier::audit(t, &bytes, None)?;
    let file = object::File::parse(&*bytes)?;
    let m = t.memory();
    let ram = purifier::ram_usage(&file, m)?;
    println!(
        "  Program       {} B sections, {} B linked span, {} B free",
        report.total, report.linked_span, report.free
    );
    println!(
        "  Static RAM    {} B, {} B retained",
        ram.static_ram, ram.retained
    );
    println!("  Stack space   {} B linked capacity", ram.stack_capacity);
    if let Some(used) = stack {
        ensure!(
            used <= ram.stack_capacity,
            "observed stack exceeds linked capacity by {} B",
            used - ram.stack_capacity
        );
        println!(
            "  Observed      {used} B (supplied sample), {} B untouched",
            ram.stack_capacity - used
        );
    } else {
        println!("  Observed      unknown without a runtime sample");
    }
    // Avoid charging aliases, merged string pools or inlined functions to an
    // arbitrary owner. Symbols are individual ranges, never an additive budget.
    let mut symbols: Vec<_> = file
        .symbols()
        .filter(|s| {
            s.is_definition()
                && s.size() > 0
                && matches!(s.kind(), SymbolKind::Text | SymbolKind::Data)
        })
        .filter_map(|s| Some((s.size(), s.address(), s.name().ok()?)))
        .collect();
    symbols.sort_unstable_by(|a, b| b.cmp(a));
    symbols.dedup_by_key(|s| (s.0, s.1));
    println!("Largest retained symbols (post-LTO, non-additive)");
    for (n, _, name) in symbols.into_iter().take(10) {
        println!("  {n:>7} B   {name}");
    }
    Ok(())
}
