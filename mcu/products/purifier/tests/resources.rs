//! Hardware substitutions change the active set without claiming a HAL handle.
use processors::resources::{Resource, ResourceError};
use purifier_profiles::boards::{AC_M6_B01, AC_M15_SC_B01, MB5_BOARD, MEB1_BOARD, ZA1_BOARD};
use purifier_profiles::{Board, Product, Target, boards::Schematic, catalogue::mb3::PRODUCT};

const BASE: &Board = PRODUCT.board;
const ROUTES: Schematic = BASE.schematic().unwrap();

const fn on(board: &'static Board) -> Product {
    Product { board, ..PRODUCT }
}

#[test]
fn all_images_have_one_adapter_and_the_exact_loader_layout() {
    for target in Target::all() {
        let plan = target.product().resolve_resources().unwrap();
        assert_eq!(plan.memory, target.memory());
        assert_eq!(plan.buffered().is_some(), target.buffered().is_some());
        assert_ne!(plan.segment().is_some(), plan.buffered().is_some());
    }
}

#[test]
fn an_output_on_the_crystal_input_requires_an_internal_clock() {
    static EXTERNAL: Board = Board {
        routing: BASE.routing.with_schematic(&Schematic {
            hold_high: &["PH0"],
            ..ROUTES
        }),
        ..*BASE
    };
    static INTERNAL: Board = Board {
        clocks: BASE
            .processor
            .clocks
            .resolve(bus_config::Oscillator::Internal, BASE.clocks.sys)
            .with_rtc(),
        ..EXTERNAL
    };
    assert_eq!(
        on(&EXTERNAL).resolve_resources().unwrap_err(),
        ResourceError::Conflict {
            owner: "held output",
            prior: "HSE crystal",
            resource: Resource::Pin { port: 7, pin: 0 },
        },
    );
    on(&INTERNAL).resolve_resources().unwrap();
}

#[test]
fn preserved_debug_lines_cannot_be_driven_even_with_an_internal_clock() {
    static OUTPUT: Board = Board {
        clocks: BASE
            .processor
            .clocks
            .resolve(bus_config::Oscillator::Internal, BASE.clocks.sys)
            .with_rtc(),
        routing: BASE.routing.with_schematic(&Schematic {
            hold_high: &["PA13"],
            ..ROUTES
        }),
        ..*BASE
    };
    assert_eq!(
        on(&OUTPUT).resolve_resources().unwrap_err(),
        ResourceError::Conflict {
            owner: "held output",
            prior: "SWDIO",
            resource: Resource::Pin { port: 0, pin: 13 },
        },
    );
}

#[test]
fn trace_is_reserved_only_on_the_board_wired_for_it() {
    for (board, trace) in [
        (&AC_M6_B01, Some("PB3")),
        (&MEB1_BOARD, None),
        (&MB5_BOARD, None),
        (&AC_M15_SC_B01, None),
        (&ZA1_BOARD, None),
    ] {
        let wiring = board.schematic().unwrap();
        assert_eq!(wiring.pin("SWDIO"), Some("PA13"));
        assert_eq!(wiring.pin("SWCLK"), Some("PA14"));
        assert_eq!(wiring.pin("SWO"), trace);
    }
    assert_eq!(MEB1_BOARD.schematic().unwrap().pin("uv"), Some("PB3"));
}

#[test]
fn a_new_owner_cannot_reuse_a_motor_or_unconfigured_pad() {
    static COLLISION: Board = Board {
        routing: BASE.routing.with_schematic(&Schematic {
            hold_high: &["PA1"],
            ..ROUTES
        }),
        ..*BASE
    };
    static UNKNOWN: Board = Board {
        routing: BASE.routing.with_schematic(&Schematic {
            hold_high: &["PC2"],
            ..ROUTES
        }),
        ..*BASE
    };
    for (board, port, pin) in [(&COLLISION, 0, 1), (&UNKNOWN, 2, 2)] {
        let ResourceError::Conflict {
            resource,
            owner,
            prior,
        } = on(board).resolve_resources().unwrap_err()
        else {
            panic!("expected owner conflict")
        };
        assert_eq!(resource, Resource::Pin { port, pin });
        assert_ne!(prior, owner);
    }
}

#[test]
fn independent_static_alternatives_do_not_acquire_each_others_resources() {
    static OTHER: Board = Board {
        routing: BASE.routing.with_schematic(&Schematic {
            hold_high: &["PC13"],
            ..ROUTES
        }),
        ..*BASE
    };
    static ALTERNATIVE: Board = Board {
        routing: BASE.routing.with_schematic(&Schematic {
            hold_high: &["PC14"],
            ..ROUTES
        }),
        ..*BASE
    };
    static BOTH: Board = Board {
        routing: BASE.routing.with_schematic(&Schematic {
            hold_high: &["PC14", "PC14"],
            ..ROUTES
        }),
        ..*BASE
    };
    let a = on(&OTHER).resolve_resources().unwrap().buffered().unwrap();
    let b = on(&ALTERNATIVE)
        .resolve_resources()
        .unwrap()
        .buffered()
        .unwrap();
    assert_eq!(a.cutoff, b.cutoff);
    assert_eq!(a.motor, b.motor);
    assert_eq!(a.display, b.display);
    assert_eq!(a.serial_irqs, b.serial_irqs);
    assert!(matches!(
        on(&BOTH).resolve_resources(),
        Err(ResourceError::Conflict {
            prior: "held output",
            owner: "held output",
            ..
        })
    ));
}

#[test]
fn no_fallback_on_an_impossible_cutoff_and_no_shared_software_vectors() {
    static BROKEN: Board = Board {
        routing: BASE.routing.with_schematic(&Schematic {
            deadline: 3,
            ..ROUTES
        }),
        ..*BASE
    };
    assert!(matches!(
        on(&BROKEN).resolve_resources(),
        Err(ResourceError::Unsupported {
            resource: Resource::Gate {
                drive: 5,
                deadline: 3
            },
            ..
        })
    ));
    static ALIASED: Board = Board {
        routing: BASE.routing.with_schematic(&Schematic {
            dispatch: ROUTES.executor,
            ..ROUTES
        }),
        ..*BASE
    };
    assert!(matches!(
        on(&ALIASED).resolve_resources(),
        Err(ResourceError::Conflict {
            owner: "motor executor",
            prior: "motor dispatch",
            ..
        })
    ));
}

#[test]
fn a_routable_pwm_pad_alone_does_not_supply_the_tone_interrupt_driver() {
    use processors::resources::TimerChannel;
    // Remove the indicator banks to free PA6 and TIM3 for the experiment.
    static BOARD: Board = Board {
        routing: BASE.routing.with_schematic(&Schematic {
            buzzer: "PA6",
            tone: TimerChannel {
                timer: 3,
                channel: 1,
            },
            ..ROUTES
        }),
        indicators: &[],
        ..*BASE
    };
    let mut product = on(&BOARD);
    product.outputs.indicators = None;
    assert!(matches!(
        product.resolve_resources(),
        Err(ResourceError::Unsupported {
            owner: "buzzer driver",
            resource: Resource::Timer(3)
        })
    ));
}
