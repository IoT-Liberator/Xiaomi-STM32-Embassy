//! Product selection supplies the startup ABI and generated memory.x.
//! Both startup templates use the same resolved map. For the application
//! build identifier in GET 91:5, see xtask/src/cargo.rs and the decoder
//! in crates/link-service/src/firmware_version.rs, relative to mcu/.
#[path = "../../boards/purifier-boards/build/boot.rs"]
mod boot;
#[path = "build/linker.rs"]
mod linker;
use purifier_profiles::{Target, boot::Entry, sensors::ClimateSensor};
use std::{env, fs, path::PathBuf};

#[path = "../../products/purifier/selection.rs"]
mod selection;
fn main() {
    println!("cargo:rustc-check-cfg=cfg(oled)");
    println!("cargo:rustc-check-cfg=cfg(factory_hal)");
    println!("cargo:rustc-check-cfg=cfg(sparse_storage)");
    let selected = selection::select().and_then(Target::selected);
    println!(r#"cargo:rustc-check-cfg=cfg(execution, values("cooperative", "async_tasks"))"#);
    boot::select(selected.and_then(Target::boot));
    println!("cargo:rustc-check-cfg=cfg(climate_sensor, values(\"sht3x\", \"sht4x\"))");
    println!("cargo:rustc-check-cfg=cfg(sgp30)");
    if env::var_os("CARGO_FEATURE_FIRMWARE").is_none() {
        return;
    }
    let Some(target) = selected else {
        panic!("choose a single product through cargo xtask build --board MODEL");
    };
    let product = target.product();
    if matches!(product.ui, purifier_profiles::catalogue::Ui::Oled(_)) {
        println!("cargo:rustc-cfg=oled");
    }
    let enabled = |name| env::var_os(format!("CARGO_FEATURE_{name}")).is_some();
    let executor = match product.execution {
        appliance::Execution::AsyncTasks => "async_tasks",
        appliance::Execution::Cooperative => "cooperative",
    };
    let resources = product
        .resolve_resources()
        .unwrap_or_else(|error| panic!("{} on {}: {error:?}", target.id(), product.board.id));
    if let Err(reason) = product.check_bindings() {
        panic!("{} on {}: {reason}", target.id(), product.board.id);
    }
    let buffered = target.buffered().is_some();
    if matches!(
        product.storage,
        purifier_profiles::catalogue::Storage::Sparse(_)
    ) {
        println!("cargo:rustc-cfg=sparse_storage");
    }
    if buffered
        && matches!(
            product.protocol,
            purifier_profiles::catalogue::Protocol::Numeric(
                purifier_profiles::numeric::Session::Factory(_)
            )
        )
    {
        println!("cargo:rustc-cfg=factory_hal");
    }
    assert!(
        enabled("BOARD") == buffered && enabled("SEGMENTS") != buffered,
        "select the declared peripheral bindings through cargo xtask build --board {}",
        target.id()
    );
    assert_eq!(
        enabled("DIRECT_RESET"),
        matches!(product.loader.handoff(), Some((Entry::Reset, _))),
        "runtime reset features disagree with the declared loader"
    );
    println!("cargo:rustc-cfg=execution={executor:?}");
    println!("cargo:rustc-env=PRODUCT={}", target.id());
    println!("cargo:rustc-link-arg-bins=--undefined=PURIFIER_MODEL");
    let out = PathBuf::from(env::var_os("OUT_DIR").unwrap());
    fs::write(out.join("memory.x"), linker::memory_script(target)).unwrap();
    println!("cargo:rustc-link-search={}", out.display());
    if product.board.routing.traps_external_irqs() {
        assert!(
            resources.memory.vector_ram.len != 0,
            "register startup needs SRAM aliasing for its interrupt table"
        );
        // The processor aliases SRAM at zero. This startup does not use cortex-m-rt.
        let map = out.join("segments.x");
        fs::write(
            out.join("startup.rs"),
            format!(
                concat!(
                    "const EXTERNAL_IRQS: u32 = {};\n",
                    "const VECTOR_WORDS: u32 = {};\n",
                    "const POWER_ON: u32 = {};\n",
                ),
                target.processor().external_irqs,
                target.processor().vector_bytes() / 4,
                target.product().board.reset.power_mask,
            ),
        )
        .unwrap();
        fs::copy("segments.x", &map).expect("copy SRAM-remapping startup");
        println!("cargo:rerun-if-changed=segments.x");
        println!("cargo:rustc-link-arg-bins=-T{}", map.display());
        println!("cargo:rustc-link-arg-bins=--nmagic");
    }
    if let Some((entry, _)) = target.loader().handoff() {
        println!("cargo:rustc-link-arg-bins=--undefined=PURIFIER_HANDS_OVER");
        if entry == Entry::Reset {
            // Enter reset_entry.rs before set-sp and set-vtor.
            println!("cargo:rustc-link-arg-bins=--wrap=Reset");
            println!("cargo:rustc-link-arg-bins=--entry=__wrap_Reset");
        }
    }
    if target.hal_binding().is_some() {
        println!("cargo:rustc-link-arg-bins=-Tdefmt.x");
        let sensor = match product.board.climate_sensor() {
            Some(ClimateSensor::Sht3x(_)) => Some("sht3x"),
            Some(ClimateSensor::Sht4x { .. }) => Some("sht4x"),
            None => None,
        };
        if let Some(sensor) = sensor {
            println!("cargo:rustc-cfg=climate_sensor={sensor:?}");
        }
        if product
            .board
            .gas_sensor()
            .expect("gas attachment")
            .is_some()
        {
            println!("cargo:rustc-cfg=sgp30");
        }
    }
}
