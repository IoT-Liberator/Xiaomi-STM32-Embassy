//! Cargo builds the host catalogue and simulator probes with all declarations.
//! On a board, only selected application data enters the Rust module tree.
use std::env;

#[path = "registry.rs"]
mod registry;

pub fn select() -> Option<&'static str> {
    macro_rules! names {
        (buffered: $($name:ident => $module:ident $feature:literal $path:literal,)* ;
         numeric: $($short:ident => $segment:ident $option:literal $location:literal,)*) => {
            [ $(($feature, "buffered_product"),)* $(($option, "numeric_product"),)* ]
        };
    }
    let ids = registry::products!(names);
    println!("cargo:rerun-if-env-changed=PURIFIER_PRODUCT");
    let requested = (env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("arm"))
        .then(|| env::var("PURIFIER_PRODUCT").ok())
        .flatten();
    let selected = requested.as_deref().map(|name| {
        ids.iter()
            .find(|(id, _)| *id == name)
            .unwrap_or_else(|| panic!("unknown purifier product {name}"))
            .0
    });
    println!("cargo:rustc-check-cfg=cfg(full_catalogue)");
    if selected.is_none() {
        // Host tools and selector-free ARM probes enumerate the catalogue.
        println!("cargo:rustc-cfg=full_catalogue");
    }
    println!("cargo:rustc-check-cfg=cfg(buffered_product)");
    println!("cargo:rustc-check-cfg=cfg(numeric_product)");
    for (id, bindings) in ids {
        println!("cargo:rustc-check-cfg=cfg(product, values({id:?}))");
        if selected.is_none_or(|name| name == id) {
            println!("cargo:rustc-cfg={bindings}");
            println!("cargo:rustc-cfg=product={id:?}");
        }
    }
    selected
}
