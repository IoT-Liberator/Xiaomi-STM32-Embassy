use super::*;
use crate::{gd32f30x::GD32F30X_RC, stm32f030::STM32F030C8, stm32f412::STM32F412RE};
use bus_config::Oscillator;

#[test]
fn schematic_tokens_preserve_the_controller_number() {
    assert_eq!(timer_instance("TIM12"), 12);
    assert_eq!(uart_instance("USART1"), 1);
    assert_eq!(uart_instance("UART4"), 4);
    assert_eq!(i2c_instance("I2C2"), 2);
    assert_eq!(spi_instance("SPI3"), 3);
}

#[test]
#[should_panic(expected = "instance from 1 to 99")]
fn zero_is_not_a_controller_number() {
    uart_instance("USART0");
}

#[test]
#[should_panic(expected = "expected a UART or USART controller")]
fn a_timer_cannot_replace_the_radio_port() {
    uart_instance("TIM2");
}

#[test]
#[should_panic(expected = "expected an I2C controller")]
fn spi_cannot_claim_an_i2c_bus_of_the_same_number() {
    i2c_instance("SPI2");
}

#[test]
#[should_panic(expected = "expected an SPI controller")]
fn uart_cannot_claim_the_display_bus() {
    spi_instance("UART2");
}

#[test]
#[should_panic(expected = "expected a TIM peripheral")]
fn serial_cannot_provide_a_motor_timer() {
    timer_instance("USART2");
}

fn resolver(chip: Processor, frequency: u32) -> ResourceResolver {
    ResourceResolver::new(chip, chip.clocks.resolve(Oscillator::Internal, frequency))
}

#[test]
fn crystal_claims_both_package_pads_only_on_external_clock_plans() {
    for (chip, hz, port) in [
        (STM32F412RE, 56_000_000, 7),
        (GD32F30X_RC, 72_000_000, 3),
        (crate::gd32f30x::GD32F30X_RE, 72_000_000, 3),
    ] {
        let clocks = chip.clocks.resolve(Oscillator::Crystal(16_000_000), hz);
        let mut external = ResourceResolver::new(chip, clocks);
        let mut internal = resolver(chip, hz);
        for pin in [0, 1] {
            assert_eq!(
                external.reserve_pin("output", port, pin),
                Err(ResourceError::Conflict {
                    owner: "output",
                    prior: "HSE crystal",
                    resource: Resource::Pin { port, pin },
                }),
            );
            internal.reserve_pin("output", port, pin).unwrap();
        }
    }
}

const fn channel(timer: u8, channel: u8) -> TimerChannel {
    TimerChannel { timer, channel }
}

#[test]
fn three_h_resources_resolve_in_const_context() {
    const ROUTES: (u8, PwmPeriod, Irq, Irq, DmaRoute) = {
        let chip = STM32F412RE;
        let mut assign = ResourceResolver::new(
            chip,
            chip.clocks
                .resolve(Oscillator::Crystal(16_000_000), 56_000_000),
        );
        let Ok(drive) = assign.timer_output("motor", 0, 1, Selection::On(channel(5, 2))) else {
            panic!("eligible motor output rejected");
        };
        let Ok(gate) = assign.gate("motor cutoff", drive.timer, 4) else {
            panic!("eligible gate rejected");
        };
        let Ok(led) = assign.pwm(
            "green",
            0,
            6,
            Selection::On(channel(13, 1)),
            10_000,
            PwmResolution::Prefer(700),
        ) else {
            panic!("eligible indicator rejected");
        };
        let Ok(touch) = assign.exti("touch", 2, 7, 7) else {
            panic!("eligible touch interrupt rejected");
        };
        let Ok(dma) = assign.spi_tx_dma("display", 2, Selection::Any) else {
            panic!("eligible display DMA rejected");
        };
        (gate.trigger, led.period, gate.deadline_irq, touch.irq, dma)
    };
    assert_eq!(ROUTES.0, 2);
    assert_eq!(
        ROUTES.1,
        PwmPeriod {
            prescaler: 7,
            steps: 700
        }
    );
    assert_eq!(ROUTES.2, Irq(30));
    assert_eq!(ROUTES.3, Irq(23));
    assert_eq!(ROUTES.4.irq_name(), "DMA1_STREAM4");
    assert_eq!(
        ROUTES.4,
        DmaRoute {
            channel: DmaChannel {
                controller: 1,
                channel: 4
            },
            request: Some(0),
            irq: Irq(15),
        }
    );
}

#[test]
fn required_route_conflict_and_preferred_fallback_identify_real_owners() {
    let mut assign = resolver(STM32F412RE, 56_000_000);
    assign.reserve_timer("motor timebase", 3).unwrap();
    let preferred = channel(3, 1);
    assert_eq!(
        assign.timer_output("lamp", 0, 6, Selection::On(preferred)),
        Err(ResourceError::Conflict {
            owner: "lamp",
            prior: "motor timebase",
            resource: Resource::Timer(3),
        }),
    );
    let route = assign
        .timer_output("lamp", 0, 6, Selection::Prefer(preferred))
        .unwrap();
    assert_eq!(
        route,
        TimerOutput {
            timer: channel(13, 1),
            af: 9
        }
    );
}

#[test]
fn shared_timer_requires_identical_registers_and_distinct_channels() {
    let mut assign = resolver(GD32F30X_RC, 72_000_000);
    let duty = PwmResolution::Exact(1000);
    let a = assign
        .pwm("green", 0, 6, Selection::Any, 1000, duty)
        .unwrap();
    assert_eq!(
        assign.pwm("red", 1, 0, Selection::Any, 500, duty),
        Err(ResourceError::Conflict {
            owner: "red",
            prior: "green",
            resource: Resource::Period(3),
        }),
    );
    let b = assign.pwm("red", 1, 0, Selection::Any, 1000, duty).unwrap();
    assert_eq!(a.period, b.period);
    assert_eq!(b.timer, channel(3, 3));
    assert_eq!(
        b.period,
        PwmPeriod {
            prescaler: 71,
            steps: 1000
        }
    );
}

#[test]
fn clock_change_propagates_only_to_period() {
    let route = |hz| {
        resolver(STM32F412RE, hz)
            .pwm(
                "lamp",
                0,
                6,
                Selection::On(channel(13, 1)),
                10_000,
                PwmResolution::Prefer(700),
            )
            .unwrap()
    };
    let original = route(56_000_000);
    assert_eq!(
        route(48_000_000),
        PwmRoute {
            period: PwmPeriod {
                prescaler: 7,
                steps: 600
            },
            ..original
        }
    );
    assert_eq!(
        route(96_000_000),
        PwmRoute {
            period: PwmPeriod {
                prescaler: 14,
                steps: 640
            },
            ..original
        }
    );
    assert_eq!(
        PwmPeriod::resolve(48_000_000, 10_000, PwmResolution::Exact(700)),
        None
    );
}

#[test]
fn gpio_exti_and_group_ownership_are_independent() {
    let mut assign = resolver(STM32F412RE, 56_000_000);
    assign.exti("touch", 2, 7, 7).unwrap();
    assert_eq!(
        assign.exti("door", 1, 7, 7),
        Err(ResourceError::Conflict {
            owner: "door",
            prior: "touch",
            resource: Resource::Exti(7)
        }),
    );
    assert_eq!(
        assign.exti("button", 0, 8, 0),
        Err(ResourceError::Conflict {
            owner: "button",
            prior: "touch",
            resource: Resource::Interrupt(Irq(23))
        }),
    );
    assert_eq!(
        assign.exti("button", 0, 8, 7).unwrap(),
        ExtiRoute {
            line: 8,
            irq: Irq(23)
        }
    );
    assert_eq!(
        assign.reserve_pin("latch", 2, 7),
        Err(ResourceError::Conflict {
            owner: "latch",
            prior: "touch",
            resource: Resource::Pin { port: 2, pin: 7 }
        }),
    );
}

#[test]
fn segment_profile_has_fixed_dma_and_no_validated_hardware_gate() {
    let mut assign = resolver(STM32F030C8, 48_000_000);
    let drive = assign
        .timer_output("motor", 1, 0, Selection::On(channel(3, 3)))
        .unwrap();
    assert_eq!(drive.af, 1);
    assert!(matches!(
        assign.gate("motor cutoff", drive.timer, 14),
        Err(ResourceError::Unsupported { .. })
    ));
    assert!(
        assign
            .timer_output("buzzer", 0, 7, Selection::On(channel(14, 1)))
            .is_ok()
    );
    assign.reserve_i2c("climate", 2).unwrap();
    assign.reserve_pin("climate SCL", 5, 6).unwrap();
    assign.reserve_pin("climate SDA", 5, 7).unwrap();
    assert!(matches!(
        assign.reserve_i2c("EEPROM", 2),
        Err(ResourceError::Conflict {
            prior: "climate",
            ..
        })
    ));
    assign.reserve_uart("radio", 2).unwrap();
    assert!(matches!(
        assign.reserve_uart("particle", 2),
        Err(ResourceError::Conflict { prior: "radio", .. })
    ));
    let route = assign.uart_rx_dma("radio", 2, Selection::Any).unwrap();
    assert_eq!(
        route.channel,
        DmaChannel {
            controller: 1,
            channel: 5
        }
    );
    assert_eq!(route.irq, Irq(11));
    assert_eq!(route.irq_name(), "DMA1_CHANNEL4_5");
    assert!(matches!(
        assign.uart_rx_dma("particle", 2, Selection::Any),
        Err(ResourceError::Conflict { prior: "radio", .. })
    ));
    assert_eq!(SoftwareVector::Spi3.irq(PeripheralMap::Stm32f030c8), None);
}

#[test]
fn physical_ownership_and_selected_function_are_independent() {
    const OWNER: &str = "front panel";
    let common = || {
        let mut assign = resolver(STM32F412RE, 56_000_000);
        assign.reserve_pin("motor contact", 1, 4).unwrap();
        assign.reserve_timer("motor timebase", 2).unwrap();
        assign
    };
    let mut gpio_plan = common();
    gpio_plan.reserve_pin(OWNER, 0, 6).unwrap();

    let mut pwm_plan = common();
    let pwm = pwm_plan
        .pwm(
            OWNER,
            0,
            6,
            Selection::On(channel(13, 1)),
            10_000,
            PwmResolution::Prefer(700),
        )
        .unwrap();
    assert_eq!(pwm.af, 9);
    assert_eq!(
        gpio_plan.pwm(
            OWNER,
            0,
            6,
            Selection::On(channel(13, 1)),
            10_000,
            PwmResolution::Prefer(700),
        ),
        Err(ResourceError::Conflict {
            owner: OWNER,
            prior: OWNER,
            resource: Resource::Pin { port: 0, pin: 6 }
        }),
    );
    assert_eq!(
        pwm_plan.reserve_pin(OWNER, 0, 6),
        Err(ResourceError::Conflict {
            owner: OWNER,
            prior: OWNER,
            resource: Resource::Pin { port: 0, pin: 6 }
        }),
    );

    assert!(matches!(
        pwm_plan.reserve_timer(OWNER, 13),
        Err(ResourceError::Conflict {
            owner: OWNER,
            prior: OWNER,
            ..
        })
    ));
    pwm_plan.reserve_spi(OWNER, 2).unwrap();
    assert!(matches!(
        pwm_plan.reserve_spi(OWNER, 2),
        Err(ResourceError::Conflict {
            owner: OWNER,
            prior: OWNER,
            ..
        })
    ));
    pwm_plan.spi_tx_dma(OWNER, 2, Selection::Any).unwrap();
    assert!(matches!(
        pwm_plan.spi_tx_dma(OWNER, 2, Selection::Any),
        Err(ResourceError::Conflict {
            owner: OWNER,
            prior: OWNER,
            ..
        })
    ));

    let assigned = pwm_plan.exti(OWNER, 2, 7, 7).unwrap();
    assert!(matches!(
        pwm_plan.exti(OWNER, 1, 7, 7),
        Err(ResourceError::Conflict {
            owner: OWNER,
            prior: OWNER,
            resource: Resource::Exti(7)
        })
    ));
    assert!(matches!(
        pwm_plan.reserve_irq(OWNER, assigned.irq, 7),
        Err(ResourceError::Conflict {
            owner: OWNER,
            prior: OWNER,
            resource: Resource::Interrupt(Irq(23))
        })
    ));
}

#[test]
fn timer_interrupts_follow_processor_grouping() {
    let f0 = PeripheralMap::Stm32f030c8;
    let f4 = PeripheralMap::Stm32f412re;
    let gd = PeripheralMap::Stm32f103rc;
    assert_eq!(timer_irq(f0, 6), Some(Irq(17)));
    assert_eq!(timer_irq(f0, 4), None);
    assert_eq!(timer_irq(f4, 8), Some(Irq(44)));
    assert_eq!(timer_irq(f4, 14), Some(Irq(45)));
    assert_eq!(timer_irq(gd, 8), Some(Irq(44)));
    assert_eq!(timer_irq(gd, 14), None);
    let route = resolver(GD32F30X_RC, 72_000_000)
        .spi_tx_dma("panel", 2, Selection::Any)
        .unwrap();
    assert_eq!(route.irq_name(), "DMA1_CHANNEL5");
}

#[test]
fn the_processor_sets_the_full_extent_of_interrupt_ownership() {
    for (chip, hz) in [
        (STM32F412RE, 56_000_000),
        (GD32F30X_RC, 72_000_000),
        (crate::gd32f30x::GD32F30X_RE, 72_000_000),
        (STM32F030C8, 48_000_000),
    ] {
        let mut plan = resolver(chip, hz);
        let count = u8::try_from(chip.external_irqs).unwrap();
        let last = Irq(count - 1);
        assert_eq!(plan.reserve_irq("output", last, 0), Ok(()));
        assert!(matches!(
            plan.reserve_irq("output", last, 0),
            Err(ResourceError::Conflict { .. })
        ));
        assert!(matches!(
            plan.reserve_irq("output", Irq(count), 0),
            Err(ResourceError::Unsupported { .. })
        ));
    }
}
