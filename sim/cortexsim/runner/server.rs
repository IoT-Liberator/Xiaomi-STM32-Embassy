//! Protocol 1 over stdio, with one entry per registered virtual assembly.
use cortexsim_host::cosim::{serve_command_line, BoardEntry, CosimBoard, Setup};
use firmware_scenarios::{
    assembly::{metadata_json, Product, MB5A, PRODUCTS},
    runner::open_product,
};
use purifier_profiles::Model;
use std::process::ExitCode;

#[path = "../../../mcu/products/purifier/registry.rs"]
mod registry;

// BoardEntry needs a function pointer, not a closure that borrows the
// current board. Generate the constructors from the firmware registry.
type Open = fn(Setup) -> Result<Box<dyn CosimBoard>, String>;

fn build(model: Model) -> &'static Product {
    Product::by_id(model.product().identity.id).expect("registered firmware assembly")
}

macro_rules! constructors {
    ($($model:ident => $module:ident,)*) => {
        fn constructor(board: &Product) -> Open {
            $(if board.id == Model::$model.product().identity.id {
                return |setup| open_product(build(Model::$model), setup);
            })*
            // Additional observed wiring, without a firmware target.
            assert_eq!(board.id, MB5A.id);
            |setup| open_product(&MB5A, setup)
        }
    };
}
registry::products!(constructors);

fn main() -> ExitCode {
    if std::env::args_os().skip(1).eq(["--boards"]) {
        println!("{}", metadata_json());
        return ExitCode::SUCCESS;
    }
    serve_command_line(&PRODUCTS.map(|board| BoardEntry {
        name: board.id,
        about: board.name,
        app_vectors: board.vectors,
        open: constructor(board),
    }))
}
