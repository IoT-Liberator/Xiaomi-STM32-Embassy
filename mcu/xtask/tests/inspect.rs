//! Check the CLI projection of the product resource plan and probe limits.

use purifier_profiles::Target;
use std::process::{Command, Output};

fn inspect(product: &str, options: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_xtask"))
        .args(["inspect", "--product", product])
        .args(options)
        .output()
        .unwrap()
}

fn successful(output: Output) -> String {
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).unwrap()
}

fn assert_shows(output: &str, product: &str, expected: &str) {
    assert!(output.contains(expected), "{product}: missing {expected}");
}

#[test]
fn explain_uses_each_purifier_resources_and_bus_settings() {
    let mut count = 0;
    for target in Target::all() {
        count += 1;
        let id = target.id();
        let product = target.product();
        let board = product.board;
        let clocks = board.clocks;
        let plan = product.resolve_resources().unwrap();
        let output = successful(inspect(id, &["--explain"]));
        let shows = |line: &str| assert_shows(&output, id, line);

        shows(&format!(
            "{}  APB1 {}  APB2 {}  timer {}",
            clocks.sys, clocks.apb1, clocks.apb2, clocks.timer,
        ));
        if let Some(spi) = board.buses.spi {
            let config = spi.resolve(clocks);
            let (_, kernel) = spi.source(clocks);
            shows(&format!(
                "{kernel} Hz / {} = {} Hz, minimum device cycle {} ns",
                config.divider, config.hz, spi.device.cycle_ns
            ));
        }
        for uart in board.buses.serial {
            let settings = uart.resolve(clocks);
            let (domain, kernel) = uart.source(clocks);
            shows(&format!(
                "{domain} {kernel} Hz / {} = {} baud (rounded)",
                settings.brr, settings.actual_baud,
            ));
        }
        for i2c in board.buses.i2c {
            shows(&format!("{} Hz limited by {}", i2c.hz(), i2c.limiter()));
            for device in i2c.devices {
                shows(&format!("0x{:02x} {}", device.address, device.name));
            }
        }
        if let Some(buffered) = plan.buffered() {
            let wiring = board.schematic().unwrap();
            shows(&format!(
                "TIM{}.TRGO -> TIM{}.ITR{}, IRQ {} P0",
                wiring.deadline,
                buffered.motor.timer.timer,
                buffered.cutoff.trigger,
                buffered.cutoff.deadline_irq.0,
            ));
            for (wire, irq) in wiring.serial.iter().zip(buffered.serial_irqs) {
                shows(&format!("{} IRQ {} P7", wire.controller, irq.unwrap().0));
            }
            if let Some(irq) = buffered.shared_tone_irq {
                shows(&format!("Shared tone update IRQ {}", irq.0));
            }
        }
        if let Some(segment) = plan.segment() {
            shows(&format!("LOAD {}", segment.safety.systick_reload));
            shows(&format!(
                "DMA1 channel {}, polling",
                segment.radio_dma_channel,
            ));
            shows(&format!("TIMINGR 0x{:08x}", segment.eeprom.setup.timing));
        }
        for bank in board.indicators {
            let registers = plan.indicators.timer(bank.timer).unwrap();
            shows(&format!(
                "TIM{} PWM {} Hz, PSC {}, ARR {}",
                bank.timer,
                bank.carrier_hz,
                registers.period.prescaler,
                registers.period.steps - 1
            ));
        }
    }
    assert!(
        count >= 8,
        "all eight existing purifier boards must be covered"
    );
}

#[test]
fn explanation_is_opt_in_and_probe_only_products_cannot_audit_an_elf() {
    assert!(!successful(inspect("mb3", &[])).contains("minimum device cycle"));
    for id in ["ca4", "za3", "za4", "za5"] {
        let output = successful(inspect(id, &["--explain"]));
        let compact = successful(inspect(id, &[]));
        assert!(!compact.contains("compatibility model"));
        assert_shows(
            &output,
            id,
            "checked against STM32F030C8 (compatibility model)",
        );
        assert_shows(&output, id, "Radio BRR 417 at nominal clock");
        if id == "ca4" {
            assert_shows(&output, id, "Auxiliary BRR 5000 at nominal clock");
            assert_shows(&output, id, "RX DMA observed; lane and IRQ unconfirmed");
        } else {
            assert_shows(
                &output,
                id,
                "TIM15.CH2 PA3 AF0, source and scale unconfirmed",
            );
        }
        assert_shows(&output, id, "unverified, probe only");
        let rejected = inspect(id, &["--elf", "unqualified.elf"]);
        assert!(!rejected.status.success());
        assert!(
            String::from_utf8_lossy(&rejected.stderr).contains("no installable firmware contract")
        );
    }
}

#[test]
fn the_schematic_explains_startup_levels_and_actual_pulse_durations() {
    for (board, lines) in [
        (
            "mb3",
            [
                "PA15 High",
                "PC10 High",
                "control after I2C",
                "recovery low 1001 ms",
            ],
        ),
        (
            "mb5",
            [
                "PA15 Low",
                "PB8 Low",
                "control before I2C",
                "recovery low 1101 ms",
            ],
        ),
    ] {
        let text = successful(inspect(board, &["--explain"]));
        for expected in lines {
            assert_shows(&text, board, expected);
        }
    }
}
