//! Inspect the catalogue without a cross build. Actual sizes require an
//! independently supplied ELF and are checked against the selected contract.
use crate::{purifier, selection::Product};
use anyhow::{Result, ensure};
use appliance::{Evidence, Execution, Identity};
use object::{Object, ObjectSymbol, SymbolKind};
use purifier_profiles::{
    Target,
    boards::{
        Board, Routing,
        segment_pins::{I2cPads, Pin, UartPins},
    },
};
use std::{fs, path::Path};

mod resources;
mod transport;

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

pub fn run(id: &str, elf: Option<&Path>, stack: Option<u32>, explain: bool) -> Result<()> {
    macro_rules! describe_spec {
        ($spec:expr, $family:literal, $plan:expr) => {{
            let p = $spec;
            let plan = $plan;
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
            if explain {
                println!(
                    "  Resources     observed ownership checked against {} (compatibility model)",
                    plan.reference_map
                );
                println!(
                    "                Radio BRR {} at nominal clock, error {} ppm",
                    plan.radio.brr, plan.radio.error_ppm
                );
            }
        }};
    }
    match Product::select(id)? {
        Product::Purifier(target) => {
            if let Err(reason) = target.product().check_bindings() {
                anyhow::bail!("{} on {}: {reason}", target.id(), target.product().board.id);
            }
            let plan = target.product().resolve_resources().map_err(|error| {
                anyhow::anyhow!(
                    "{} on {}: {error:?}",
                    target.id(),
                    target.product().board.id
                )
            })?;
            describe(target, &plan, explain)?;
            if let Some(path) = elf {
                measure(target, path, stack)?;
            } else {
                println!("  Linked usage  supply --elf <path> for measurements");
            }
        }
        Product::Fan(spec) => {
            let plan = spec
                .resolve_resources()
                .map_err(|error| anyhow::anyhow!("{id} on {}: {error:?}", spec.board.id))?;
            describe_spec!(spec, "fan", plan);
            let board = spec.board;
            if board.radio_uart_dma {
                println!("                DMA observed; lane and IRQ unconfirmed");
            }
            observed_i2c!("main bus", board.main_i2c);
            if let Some(bus) = board.display_i2c.value() {
                observed_i2c!("display", bus);
            }
            for route in board.timer_outputs {
                println!(
                    "  Observed mux  TIM{}.CH{} {} AF{}, load unconfirmed",
                    route.timer,
                    route.channel,
                    pin_name(route.pin),
                    route.alternate_function
                );
            }
            let capture = plan.capture;
            println!(
                "  Capture       TIM{}.CH{} {} AF{}, source and scale unconfirmed",
                capture.timer,
                capture.channel,
                pin_name(capture.pin),
                capture.alternate_function
            );
            if explain {
                println!("                Bus electrical timing, drive and IRQ setup unqualified");
            }
        }
        Product::Humidifier(spec) => {
            let plan = spec
                .resolve_resources()
                .map_err(|error| anyhow::anyhow!("{id} on {}: {error:?}", spec.board.id))?;
            describe_spec!(spec, "humidifier", plan);
            let board = spec.board;
            println!("  Auxiliary     USART peer unconfirmed");
            print_usart_wiring(board.auxiliary_uart);
            println!("                RX DMA observed; lane and IRQ unconfirmed");
            if explain {
                println!(
                    "                Auxiliary BRR {} at nominal clock, error {} ppm",
                    plan.auxiliary.brr, plan.auxiliary.error_ppm
                );
            }
            observed_i2c!("storage and climate probes", board.climate_and_eeprom);
            observed_i2c!("unidentified device", board.auxiliary_i2c);
            println!(
                "                IRQ GPIO {}, priority and association with I2C target unconfirmed",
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

fn describe(
    target: Target,
    plan: &purifier_profiles::resources::Resources,
    explain: bool,
) -> Result<()> {
    let product = target.product();
    describe_product(product);
    describe_clocks(product.board);
    println!("Bus wiring (MCU directions, I2C addresses are 7-bit)");
    describe_spi(product.board, explain);
    describe_i2c(product.board, explain);
    describe_serial(product.board, plan.segment(), explain);
    describe_gpio_display(product.board);
    resources::describe(product, plan, explain)?;
    describe_memory(target);
    Ok(())
}

fn describe_product(p: &purifier_profiles::Product) {
    let b = p.board;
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
}

fn describe_clocks(board: &Board) {
    let clocks = board.clocks;
    println!("Clock tree (Hz)");
    println!("  Source        {:?} {:?}", clocks.oscillator, clocks.pll);
    println!(
        "  SYS/AHB       {}  APB1 {}  APB2 {}  timer {}",
        clocks.sys, clocks.apb1, clocks.apb2, clocks.timer
    );
}

fn describe_spi(board: &Board, explain: bool) {
    if let Some(port) = board.buses.spi {
        let r = port.resolve(board.clocks);
        let (bus, kernel) = port.source(board.clocks);
        println!(
            "  SPI{}          {}  {} Hz /{}  limit {} Hz ({})",
            port.instance, port.device.name, r.hz, r.divider, r.limit_hz, r.limiter
        );
        if explain {
            println!(
                "                {bus} {kernel} Hz / {} = {} Hz, minimum device cycle {} ns",
                r.divider, r.hz, port.device.cycle_ns
            );
        }
        println!(
            "                {:?}, pad slew {:?}, max signal transition {} ns",
            port.device.mode, port.pads.slew, port.pads.signal_ns
        );
        if let Some(wiring) = board.schematic() {
            print!("                ");
            for (label, role) in [
                ("SCK", "oled_sck"),
                ("MOSI", "oled_mosi"),
                ("CS (active low)", "oled_cs"),
                ("DC (command low)", "oled_dc"),
                ("reset (active low)", "oled_rst"),
            ] {
                if let Some(pad) = wiring.pin(role) {
                    print!("{label} {pad}  ");
                }
            }
            if let Some((cs, sck)) = wiring.display_pulls {
                print!("pulls CS {cs} SCK {sck}");
            }
            println!();
        }
        if explain && r.divider > 2 {
            let faster = r.divider / 2;
            println!(
                "                /{faster} would need {} Hz, above the {} limit",
                kernel.div_ceil(faster),
                r.limiter
            );
        }
    }
}

fn describe_i2c(board: &Board, explain: bool) {
    for bus in board.buses.i2c {
        println!(
            "  I2C{}          {} Hz limited by {}",
            bus.instance,
            bus.hz(),
            bus.limiter()
        );
        let hal = board
            .schematic()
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
        if let Routing::Segment(pins) = board.routing {
            for wire in pins.i2c {
                if wire.instance == bus.instance {
                    let pads = match wire.pads {
                        I2cPads::OpenDrainWithInternalPullUps => {
                            "open drain, internal pull-ups enabled"
                        }
                    };
                    println!(
                        "                SCL {} SDA {}, standard mode, {:?} mux, {pads}",
                        pin_name(wire.scl),
                        pin_name(wire.sda),
                        wire.pin_mux
                    );
                }
            }
        }
        for d in bus.devices {
            println!("                0x{:02x} {}", d.address, d.name);
            if explain {
                println!("                  driver limit {} Hz", d.max_hz);
                if let Some(memory) = d.memory {
                    let bytes = |size: Option<usize>| {
                        size.map_or_else(|| "unknown".to_owned(), |n| format!("{n} B"))
                    };
                    println!(
                        "                  address {} B, capacity {}, write page {}",
                        memory.address_bytes,
                        bytes(memory.capacity),
                        bytes(memory.page_bytes)
                    );
                }
            }
            if let Some(pins) = hal {
                for control in pins.controls.iter().filter(|pin| pin.address == d.address) {
                    println!("                  {} {}", control.signal, control.pin);
                }
            }
        }
    }
}

fn describe_serial(
    board: &Board,
    segment: Option<purifier_profiles::segment_resources::SegmentResources>,
    explain: bool,
) {
    if let Some(routes) = board.schematic()
        && let Some(controller) = routes.diagnostic
    {
        println!(
            "  {controller}  TX {} RX {}, reserved for diagnostics (inactive)",
            routes.pin("diagnostic_tx").expect("reserved TX"),
            routes.pin("diagnostic_rx").expect("reserved RX"),
        );
    }
    for port in board.buses.serial {
        let u = match (segment, board.routing) {
            (Some(plan), Routing::Segment(pins)) if port.instance == pins.radio_uart.instance => {
                plan.radio
            }
            (Some(plan), Routing::Segment(_)) => plan.particles,
            _ => port.resolve(board.clocks),
        };
        println!(
            "  UART{}         {} {} baud, BRR {}, actual {} ({:+} ppm)",
            port.instance, port.device.name, port.device.baud, u.brr, u.actual_baud, u.error_ppm
        );
        if explain {
            let (domain, kernel) = port.source(board.clocks);
            println!(
                "                {domain} {kernel} Hz / {} = {} baud (rounded), 8N1 idle high",
                u.brr, u.actual_baud
            );
        }
        if let Some(pins) = board.schematic().and_then(|wiring| {
            wiring
                .serial
                .iter()
                .find(|pins| pins.instance == port.instance)
        }) {
            println!(
                "                {} TX {} RX {}, 8N1, pads {}",
                pins.controller, pins.tx, pins.rx, pins.pads
            );
            for (signal, pad) in pins.control {
                println!("                  {signal} {pad}");
            }
        }
        if let Routing::Segment(pins) = board.routing {
            for uart in [pins.radio_uart, pins.particles.uart] {
                if uart.instance == port.instance {
                    print_usart_wiring(uart);
                    if uart == pins.particles.uart
                        && let Some(control) = pins.particles.control
                    {
                        println!("                  control {}", pin_name(control));
                    }
                }
            }
        }
    }
}

fn describe_gpio_display(board: &Board) {
    if let Routing::Segment(pins) = board.routing
        && let Some(panel) = pins.panel
    {
        print!(
            "  GPIO display  clock {} data {}",
            pin_name(panel.clock),
            pin_name(panel.data)
        );
        if let Some(strobe) = panel.strobe {
            print!(" strobe {} (active low), LSB first", pin_name(strobe));
        } else {
            print!(", MSB first, framing on data");
        }
        println!();
    }
}

fn describe_memory(t: Target) {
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
