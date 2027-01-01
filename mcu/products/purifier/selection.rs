//! Cargo builds the host catalogue and simulator probes with all declarations.
//! On a board, only selected application data enters the Rust module tree.
use std::env;

#[path = "registry.rs"]
mod registry;

pub fn select() -> Option<&'static str> {
    macro_rules! names {
        (buffered_io: $($name:ident => $module:ident,)* ;
         polled_io: $($short:ident => $segment:ident,)*) => {
            [ $(stringify!($module),)* $(stringify!($segment),)* ]
        };
    }
    let ids = registry::products!(names);
    println!("cargo:rerun-if-env-changed=PURIFIER_PRODUCT");
    let requested = (env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("arm"))
        .then(|| env::var("PURIFIER_PRODUCT").ok())
        .flatten();
    let selected = requested.as_deref().map(|name| {
        ids.into_iter()
            .find(|id| *id == name)
            .unwrap_or_else(|| panic!("unknown purifier product {name}"))
    });
    println!("cargo:rustc-check-cfg=cfg(full_catalogue)");
    if selected.is_none() {
        // Host tools and selector-free ARM probes enumerate the catalogue.
        println!("cargo:rustc-cfg=full_catalogue");
    }
    for id in ids {
        println!("cargo:rustc-check-cfg=cfg({id})");
        if selected.is_none_or(|name| name == id) {
            println!("cargo:rustc-cfg={id}");
        }
    }
    selected
}
