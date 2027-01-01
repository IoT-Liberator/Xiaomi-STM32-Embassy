//! Lower passive Smartmi observations shared by the fan and humidifier.
//! The compatible register map checks the muxes. Unknown electrical limits
//! never become a bus rate, DMA allocation or permission to drive a pin.
use stm32f0_wiring::{
    I2cBus, I2cPinMux, I2cRole, I2cTarget, Pin, UartPins, i2c_instance, uart_instance,
};

pub(super) const fn uart(name: &str, tx: &str, rx: &str, baud: u32) -> UartPins {
    assert!(
        matches!(name.as_bytes(), [b'U', b'S', b'A', b'R', b'T', ..]),
        "expected a probe USART"
    );
    UartPins::on(uart_instance(name), Pin::named(tx), Pin::named(rx), baud)
}

pub(super) const fn bus(name: &str, scl: &str, sda: &str, targets: &'static [I2cTarget]) -> I2cBus {
    let scl = Pin::named(scl);
    let sda = Pin::named(sda);
    let peripheral = match name.as_bytes() {
        b"gpio" => None,
        [b'I', b'2', b'C', ..] => {
            let controller = i2c_instance(name);
            let I2cPinMux::Alternate(af) = I2cPinMux::resolve(controller, scl, sda) else {
                panic!("an observed I2C mux needs a programmable alternate function")
            };
            Some((controller, af))
        }
        _ => panic!("expected a probe I2C controller or gpio"),
    };
    I2cBus {
        scl,
        sda,
        peripheral,
        targets,
    }
    .checked()
}

/// Follow the EEPROM transaction to its bus, independently of declaration order.
pub(super) const fn split_buses(a: I2cBus, b: I2cBus) -> (I2cBus, I2cBus) {
    const fn has_storage(bus: I2cBus) -> bool {
        let mut targets = bus.targets;
        while let [first, rest @ ..] = targets {
            if matches!(first.role, I2cRole::Eeprom) {
                return true;
            }
            targets = rest;
        }
        false
    }
    match (has_storage(a), has_storage(b)) {
        (true, false) => (a, b),
        (false, true) => (b, a),
        _ => panic!("the probe requires one identified EEPROM bus"),
    }
}

pub(super) const fn target(name: &str, address: u8) -> I2cTarget {
    match name.as_bytes() {
        b"EEPROM" => I2cRole::Eeprom,
        b"HDC_PROBE" => I2cRole::HdcProbe,
        b"SHT3X_PROBE" => I2cRole::Sht3xProbe,
        b"DISPLAY" => I2cRole::Display,
        b"UNIDENTIFIED" => I2cRole::Unidentified,
        _ => panic!("unknown probe transaction"),
    }
    .at(address)
}

// Each family accepts only its own observed signal groups in components!.
macro_rules! connect {
    (revisions {
        $($(#[$doc:meta])* pub const $symbol:ident; id: $id:literal, revision: Unknown,)+
    } $($shared:tt)+) => {
        const fn revision(id: &'static str) -> $crate::Board {
            connect!(@assembly id, $($shared)+)
        }
        $($(#[$doc])* pub const $symbol: $crate::Board = revision($id);)+
    };
    ($(#[$doc:meta])* pub const $symbol:ident; id: $id:literal, revision: Unknown,
        $($assembly:tt)+) => {
        $(#[$doc])* pub const $symbol: $crate::Board = connect!(@assembly $id, $($assembly)+);
    };
    (@assembly $id:expr,
        processor: Inferred(STM32F0) {
            marking: Unknown, oscillator: Internal, frequency: $mhz:literal MHz,
        }
        serial {
            $radio:ident (tx: $tx:ident, rx: $rx:ident) radio pads Unknown $(transfer $transfer:ident)?,
            $($aux:ident (tx: $atx:ident, rx: $arx:ident) unidentified pads Unknown baud $baud:literal transfer DmaRx,)?
        }
        i2c {
            $($bus:ident (scl: $scl:ident, sda: $sda:ident) unknown [
                $($role:ident at $address:literal),+ $(,)?
            ]),+ $(,)?
        }
        $($signals:tt)+
    ) => {
        components! {
            id: $id,
            processor: "STM32F0-compatible Cortex-M0 (inferred)",
            clocks: stm32f0_wiring::internal_clock($mhz * 1_000_000),
            radio: $crate::probe::uart(stringify!($radio), stringify!($tx), stringify!($rx), 115_200),
            $(transfer: $transfer,)?
            $(auxiliary: $crate::probe::uart(stringify!($aux), stringify!($atx), stringify!($arx), $baud),)?
            i2c: [$($crate::probe::bus(stringify!($bus), stringify!($scl), stringify!($sda),
                const { &[$($crate::probe::target(stringify!($role), $address)),+] }
            )),+]
            $($signals)+
        }
    };
}
