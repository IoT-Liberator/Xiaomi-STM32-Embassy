//! Inspect the catalogue without a cross build. Actual sizes require an
//! independently supplied ELF and are checked against the selected contract.
use crate::{purifier, selection::Product};
use anyhow::{Result, ensure};
use appliance::{Evidence, Execution, Identity};
use object::{Object, ObjectSymbol, SymbolKind};
use purifier_profiles::{
    Target,
    boards::{
        Routing,
        segment_pins::{Pin, UartPins},
    },
};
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

fn pin_name(pin: Pin) -> String {
    use Pin::{Pa, Pb, Pc, Pf};
    let (port, index) = match pin {
        Pa(n) => ('A', n),
        Pb(n) => ('B', n),
        Pc(n) => ('C', n),
        Pf(n) => ('F', n),
    };
    format!("P{port}{index}")
}

fn print_usart_wiring(pins: UartPins) {
    println!(
        "                USART{} TX {} RX {}, 8N1, AF{}",
        pins.instance,
        pin_name(pins.tx),
        pin_name(pins.rx),
        pins.alternate_function
    );
}

// Probe boards expose observed addresses. An address alone does not identify a device.
macro_rules! observed_i2c {
    ($role:literal, $bus:expr) => {{
        let bus = $bus;
        let controller = match bus.peripheral {
            Some((instance, af)) => format!("I2C{instance} AF{af}"),
            None => "software I2C".to_string(),
        };
        println!(
            "  I2C wiring    {} ({}) SCL {} SDA {}, electrical limits unconfirmed",
            $role,
            controller,
            pin_name(bus.scl),
            pin_name(bus.sda)
        );
        for target in bus.targets {
            println!(
                "                0x{:02x} {} (observed address, 7-bit)",
                target.address(),
                target.role.description()
            );
        }
    }};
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
            print_usart_wiring(b.radio_uart);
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
        Product::Fan(spec) => {
            describe_spec!(spec, "fan");
            let board = spec.board;
            if board.radio_uart_dma {
                println!("                DMA configured");
            }
            observed_i2c!("main bus", board.main_i2c);
            if let Some(bus) = board.display_i2c.value() {
                observed_i2c!("display", bus);
            }
        }
        Product::Humidifier(spec) => {
            describe_spec!(spec, "humidifier");
            let board = spec.board;
            println!("  Auxiliary     USART peer unconfirmed");
            print_usart_wiring(board.auxiliary_uart);
            observed_i2c!("storage and climate probes", board.climate_and_eeprom);
            observed_i2c!("unidentified device", board.auxiliary_i2c);
            println!(
                "                IRQ GPIO {}, association with I2C target unconfirmed",
                pin_name(board.auxiliary_interrupt)
            );
            let display = board.display;
            println!(
                "  GPIO display  clock {} data {} strobe {}, LSB first",
                pin_name(display.clock),
                pin_name(display.data),
                pin_name(display.strobe)
            );
        }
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
    println!("Bus wiring (MCU directions, I2C addresses are 7-bit)");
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
        println!(
            "                {:?}, pad slew {:?}, max signal transition {} ns",
            port.device.mode, port.pads.slew, port.pads.signal_ns
        );
        if let Some(wiring) = b.host_routing {
            print!("                ");
            for (label, role) in [
                ("SCK", "oled_sck"),
                ("MOSI", "oled_mosi"),
                ("CS", "oled_cs"),
                ("DC", "oled_dc"),
                ("reset", "oled_rst"),
            ] {
                if let Some(pad) = wiring.pin(role) {
                    print!("{label} {pad}  ");
                }
            }
            println!();
        }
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
        let hal = b
            .host_routing
            .and_then(|wiring| wiring.i2c.iter().find(|pins| pins.instance == bus.instance));
        if let Some(pins) = hal {
            let pullups = if pins.internal_pullups {
                "enabled"
            } else {
                "disabled"
            };
            println!(
                "                SCL {} SDA {}, {} mode ceiling, {} slew, internal pull-ups {pullups}",
                pins.scl, pins.sda, pins.mode, pins.slew
            );
        }
        if let Routing::Segment(pins) = b.routing {
            for wire in [Some(&pins.eeprom), pins.climate.as_ref()]
                .into_iter()
                .flatten()
            {
                if wire.instance == bus.instance {
                    println!(
                        "                SCL {} SDA {}, standard mode, {:?} mux",
                        pin_name(wire.scl),
                        pin_name(wire.sda),
                        wire.pin_mux
                    );
                }
            }
        }
        for d in bus.devices {
            println!("                0x{:02x} {}", d.address, d.name);
            if let Some(pins) = hal {
                for control in pins.controls.iter().filter(|pin| pin.address == d.address) {
                    println!("                  {} {}", control.signal, control.pin);
                }
            }
        }
    }
    for port in b.buses.serial {
        let u = port.resolve(c);
        println!(
            "  UART{}         {} {} baud, BRR {}, actual {} ({:+} ppm)",
            port.instance, port.device.name, port.device.baud, u.brr, u.actual_baud, u.error_ppm
        );
        if let Some(pins) = b.host_routing.and_then(|wiring| {
            wiring
                .serial
                .iter()
                .find(|pins| pins.instance == port.instance)
        }) {
            println!(
                "                {} TX {} RX {}, 8N1",
                pins.controller, pins.tx, pins.rx
            );
            for (signal, pad) in pins.control {
                println!("                  {signal} {pad}");
            }
        }
        if let Routing::Segment(pins) = b.routing {
            for uart in [pins.radio_uart, pins.pms_uart] {
                if uart.instance == port.instance {
                    print_usart_wiring(uart);
                    if uart == pins.pms_uart
                        && let Some(control) = pins.particle_enable
                    {
                        println!("                  control {}", pin_name(control));
                    }
                }
            }
        }
    }
    if let Routing::Segment(pins) = b.routing
        && let Some(panel) = pins.panel
    {
        print!(
            "  GPIO display  clock {} data {}",
            pin_name(panel.clock),
            pin_name(panel.data)
        );
        if let Some(strobe) = panel.strobe {
            print!(" strobe {} (active low)", pin_name(strobe));
        }
        println!();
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
