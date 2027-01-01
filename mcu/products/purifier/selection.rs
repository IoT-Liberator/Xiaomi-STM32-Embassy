//! Cargo builds the host catalogue and simulator probes with all declarations.
//! On a board, only selected application data enters the Rust module tree.
use std::env;

#[path = "registry.rs"]
mod registry;

pub fn select() {
    macro_rules! names {
        (panels: $($name:ident => $module:ident $feature:literal,)* ;
         segments: $($short:ident => $segment:ident $option:literal,)*) => {
            [ $(($feature, "buffered_product"),)* $(($option, "numeric_product"),)* ]
        };
    }
    let ids = registry::products!(names);
    let selected =
        |id: &str| env::var_os(format!("CARGO_FEATURE_{}", id.to_ascii_uppercase())).is_some();
    let single = env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("arm")
        && ids.iter().any(|(id, _)| selected(id));
    println!("cargo:rustc-check-cfg=cfg(buffered_product)");
    println!("cargo:rustc-check-cfg=cfg(numeric_product)");
    for (id, bindings) in ids {
        println!("cargo:rustc-check-cfg=cfg(product, values({id:?}))");
        if !single || selected(id) {
            println!("cargo:rustc-cfg={bindings}");
            println!("cargo:rustc-cfg=product={id:?}");
        }
    }
}
