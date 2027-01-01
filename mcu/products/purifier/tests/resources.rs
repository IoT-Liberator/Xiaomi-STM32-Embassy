//! Hardware substitutions change the active set without claiming a HAL handle.
use processors::resources::{Resource, ResourceError};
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
