//! Render the same allocations consumed by the two firmware adapters.
use super::pin_name;
use anyhow::{Context, Result};
use purifier_profiles::{
    Product,
    boards::{Routing, Schematic, segment_pins::SegmentPins},
    protocol::{BUFFERED_RADIO_RX_BYTES, BUFFERED_RADIO_TX_BYTES},
    resources::{Buffered, DEFAULT, DISPATCH, EXECUTOR, INPUT, Resources},
    segment_resources::{SegmentResources, WATCHDOG_MS},
};

pub(super) fn describe(product: &Product, plan: &Resources, explain: bool) -> Result<()> {
    let board = product.board;
    println!("Resource assignments");
    if let Some([input, output]) = board.processor.hal.crystal_pads(board.clocks.oscillator) {
        println!("  HSE crystal   {input} OSC_IN, {output} OSC_OUT");
    }
    match board.routing {
        Routing::Hal(..) => {
            let wiring = board.schematic().context("missing buffered schematic")?;
            let buffered = plan.buffered().context("missing buffered resource plan")?;
            describe_buffered(wiring, buffered, product, explain)?;
        }
        Routing::Segment(pins) => {
            let segment = plan
                .segment()
                .context("missing cooperative resource plan")?;
            describe_segment(pins, segment, product, explain);
        }
    }

    for bank in board.indicators {
        let timer = plan
            .indicators
            .timer(bank.timer)
            .context("missing indicator PWM allocation")?;
        let div = u32::from(timer.period.prescaler) + 1;
        println!(
            "  Indicators    TIM{} PWM {} Hz, PSC {}, ARR {}, full-scale compare {}",
            bank.timer,
            bank.carrier_hz,
            timer.period.prescaler,
            timer.period.steps - 1,
            timer.duty.full_scale(timer.period.steps),
        );
        if explain {
            println!(
                "                {} Hz / {div} / {} = {} Hz, resolution {:?}, duty {:?}",
                board.clocks.timer,
                timer.period.steps,
                bank.carrier_hz,
                bank.resolution,
                timer.duty
            );
        }
        for output in bank.outputs {
            let af = timer.af(output.channel);
            let mux = if af == 0 {
                "AFIO default".to_owned()
            } else {
                format!("AF{af}")
            };
            let function = match output.lamp {
                Some(index) => format!("panel brightness {index}; starts at zero"),
                None => "compare disabled".to_owned(),
            };
            println!(
                "                CH{} {} {} ({mux}), {function}",
                output.channel, output.role, output.pin
            );
        }
    }
    Ok(())
}

fn describe_buffered(
    wiring: Schematic,
    r: Buffered,
    product: &Product,
    explain: bool,
) -> Result<()> {
    let mux = |af| {
        if af == 0 {
            "AFIO default".to_owned()
        } else {
            format!("AF{af}")
        }
    };
    println!(
        "  Motor         {} TIM{}.CH{} {}, active {}, {} slew, initially disabled",
        wiring.fan,
        r.motor.timer.timer,
        r.motor.timer.channel,
        mux(r.motor.af),
        if wiring.motor_active_low {
            "low"
        } else {
            "high"
        },
        wiring.slew,
    );
    println!(
        "  Cutoff        TIM{}.TRGO -> TIM{}.ITR{}, IRQ {} P0",
        wiring.deadline, r.motor.timer.timer, r.cutoff.trigger, r.cutoff.deadline_irq.0
    );
    if explain {
        println!(
            "                Hardware gates the motor waveform even when interrupts are masked."
        );
    }
    println!(
        "  Buzzer        {} TIM{}.CH{} {}, IRQ {} P{DEFAULT}",
        wiring.buzzer,
        r.buzzer.timer.timer,
        r.buzzer.timer.channel,
        mux(r.buzzer.af),
        r.buzzer_irq.0,
    );
    if let Some(irq) = r.shared_tone_irq {
        println!(
            "                Shared tone update IRQ {} P{DEFAULT}",
            irq.0
        );
    }
    println!(
        "  Timebase      TIM{}, IRQ {} P{DEFAULT}",
        wiring.timebase, r.timebase_irq.0
    );
    let dispatch = format!("{:?}", wiring.dispatch).to_ascii_uppercase();
    let executor = format!("{:?}", wiring.executor).to_ascii_uppercase();
    println!(
        "  Dispatch      {dispatch}, IRQ {} P{DISPATCH}; executor {executor}, IRQ {} P{EXECUTOR}",
        r.dispatch.0, r.executor.0,
    );
    println!("  Radio buffers RX {BUFFERED_RADIO_RX_BYTES} B, TX {BUFFERED_RADIO_TX_BYTES} B");
    if explain {
        println!(
            "                Each ring holds a full MIIO line including CR. TX accepts whole writes."
        );
    }
    for (index, uart) in wiring.serial.iter().enumerate() {
        let irq = r.serial_irqs[index].context("missing buffered UART interrupt binding")?;
        println!("  Serial IRQ    {} IRQ {} P{INPUT}", uart.controller, irq.0);
    }
    if explain {
        println!(
            "                Dispatch and executor are software bindings without PCB signals."
        );
    }
    if let Some(startup) = wiring.display_startup {
        let (width, height) = wiring
            .display_geometry
            .context("missing display geometry")?;
        println!(
            "  OLED startup  {width} x {height}, {:?}, reset low {} ms, settle {} ms",
            startup.sequence, startup.reset_ms.0, startup.reset_ms.1
        );
    }
    if let Some(dma) = r.display {
        let (kind, request) = match dma.request {
            Some(request) => ("stream", format!(", request {request}")),
            None => ("channel", String::new()),
        };
        println!(
            "  Display DMA   DMA{} {kind} {}{request}, IRQ {} P{DEFAULT}",
            dma.channel.controller, dma.channel.channel, dma.irq.0
        );
    }

    for (pad, level) in wiring.initial_levels {
        println!("  Initial level {pad} {level}");
    }
    let order = if wiring.sensor_after_i2c {
        "after I2C"
    } else {
        "before I2C"
    };
    let control = product.board.particle_control;
    println!("  Particles     control {order}, {control:?}");
    if let Some(ms) = control.recovery_ms() {
        println!("                recovery low {ms} ms including timestamp compensation");
    }
    if wiring.pin("rfid_rst").is_some() {
        let when = if wiring.reader_before_display {
            "before display"
        } else {
            "after display pins"
        };
        println!("  Reader        reset {when}");
    }
    if let Some((width, height)) = wiring.display_geometry {
        println!("  OLED geometry {width} x {height}");
    }
    println!("  Inputs        feedback {:?}", wiring.feedback);
    let primary_priority = if wiring.touch_irq { INPUT } else { DEFAULT };
    for (role, route, priority) in [
        ("tach", Some(r.feedback), DEFAULT),
        ("door", Some(r.door), DEFAULT),
        ("key", Some(r.key), primary_priority),
        ("lid", r.lid, DEFAULT),
    ] {
        if let Some(route) = route {
            let pin = wiring.pin(role).expect("EXTI binding has an owning GPIO");
            println!(
                "                {role} {pin}, EXTI{}, IRQ {} P{priority}",
                route.line, route.irq.0
            );
        }
    }
    println!(
        "                door open {:?}, pull {}; lid open {:?}; key {:?}, pull {}",
        product.board.contacts.door,
        wiring.door_pull,
        product.board.contacts.lid,
        wiring.key_line,
        wiring.key_pull
    );
    for (name, pull) in ["secondary", "tertiary"].iter().zip(wiring.auxiliary_pulls) {
        println!("                {name} active low, pull {pull}");
    }
    for &(role, pin) in wiring.pins.iter().chain(wiring.reserved_pads) {
        println!("  Pad           {pin:<4} {role}");
    }
    if let Some(pin) = wiring.handoff_high {
        println!("  Boot hold     {pin} high through loader handoff and peripheral reset");
    }
    for pin in wiring.hold_high {
        println!("  Held output   {pin} high");
    }
    if let Some(pin) = wiring.pulled_high {
        println!("  Held output   {pin} high with internal pull-up");
    }
    for pin in wiring.untouched {
        println!("  Reserved pad  {pin} unconfigured");
    }
    Ok(())
}

fn describe_segment(pins: &SegmentPins, r: SegmentResources, p: &Product, explain: bool) {
    for (name, output) in [("Motor", r.motor), ("Buzzer", r.buzzer)] {
        let div = u32::from(output.prescaler) + 1;
        println!(
            "  {name:<13} {} TIM{}.CH{} AF{}, PSC {}, {} Hz counter",
            pin_name(output.pin),
            output.timer.timer,
            output.timer.channel,
            output.alternate_function,
            output.prescaler,
            p.board.clocks.timer / div,
        );
        if explain {
            println!(
                "                {} Hz / {div}, period follows the commanded waveform",
                p.board.clocks.timer
            );
        }
    }
    let safety = r.safety;
    let cutoff_ms = (u64::from(safety.systick_reload) + 1) * 1000 / u64::from(p.board.clocks.sys);
    let clock_div = u32::from(safety.timebase_prescaler) + 1;
    println!(
        "  Timebase      TIM{}, PSC {}, ARR {}, {} Hz counter",
        safety.timebase_timer,
        safety.timebase_prescaler,
        safety.timebase_reload,
        p.board.clocks.timer / clock_div,
    );
    println!(
        "  Cutoff        SysTick {cutoff_ms} ms, LOAD {}; IWDG {WATCHDOG_MS} ms nominal, PR {}, RLR {}",
        safety.systick_reload, safety.watchdog.pr, safety.watchdog.rlr
    );
    println!("  Interrupts    external vectors masked; cooperative polling and polled radio DMA");
    if explain {
        println!(
            "                SysTick cuts the output on a stalled pass; the independent watchdog can reset the processor."
        );
    }
    println!(
        "  Radio RX DMA  DMA1 channel {}, polling (no DMA IRQ)",
        r.radio_dma_channel,
    );
    for (name, bus) in [
        ("EEPROM", Some(r.eeprom)),
        ("Ambient", r.climate.map(|(route, _)| route)),
    ] {
        if let Some(bus) = bus {
            println!(
                "  {name:<13} I2C register base 0x{:08x}, TIMINGR 0x{:08x}, {} clock",
                bus.setup.base,
                bus.setup.timing,
                if bus.setup.select_sysclk {
                    "SYSCLK"
                } else {
                    "peripheral"
                },
            );
        }
    }
    println!(
        "  Inputs        feedback {} rising, filter door {} open {:?}, keys {} / {} active low",
        pin_name(pins.motor.feedback),
        pin_name(pins.door.pin),
        pins.door.open,
        pin_name(pins.keys[0]),
        pin_name(pins.keys[1])
    );
    for (key, label) in pins.keys.iter().zip(pins.key_labels) {
        println!(
            "                {} {label:?} input, pull Up",
            pin_name(*key)
        );
    }
    if let Some(pin) = pins.held_low {
        println!(
            "  Held output   {} low, electrical role unconfirmed",
            pin_name(pin)
        );
    }
    if let Some(pin) = pins.normal_boot_high {
        println!("  Boot strap    {} high for normal boot", pin_name(pin));
    }
}
