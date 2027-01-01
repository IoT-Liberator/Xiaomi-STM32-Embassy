//! Bind models to the addresses and controllers declared for this assembly.
//! A probe-only location describes traffic, not a fitted responder.
use bus_config::{AmbiguousI2cRole, I2cBus, I2cDevice};
use cortexsim_core::{board::Board, soc::I2cRef};

#[derive(Clone, Copy)]
pub(crate) struct I2cDevices(&'static [I2cBus]);

impl I2cDevices {
    pub(crate) const fn resolve(buses: &'static [I2cBus]) -> Self {
        Self(buses)
    }

    pub(crate) fn contains(self, kind: I2cDevice) -> bool {
        self.route(kind).is_ok_and(|route| route.is_some())
    }

    pub(crate) fn validate(self) -> Result<(), String> {
        I2cBus::check_roles(self.0).map_err(ambiguous)?;
        I2cBus::check_addresses(self.0).map_err(str::to_owned)
    }

    pub(crate) fn route(self, kind: I2cDevice) -> Result<Option<(usize, u8)>, String> {
        I2cBus::route(self.0, kind.role, None)
            .map(|route| route.map(|route| (usize::from(route.instance), route.address)))
            .map_err(ambiguous)
    }

    pub(crate) fn memory(
        self,
        kind: I2cDevice,
    ) -> Result<Option<bus_config::SerialMemory>, String> {
        let Some((port, address)) = self.route(kind)? else {
            return Ok(None);
        };
        self.0
            .iter()
            .find(|bus| usize::from(bus.instance) == port)
            .and_then(|bus| bus.memory_at(address))
            .map(Some)
            .ok_or_else(|| format!("{} requires serial memory geometry", kind.name))
    }

    pub(crate) fn attach(
        self,
        board: &impl Board,
        kind: I2cDevice,
        device: I2cRef,
    ) -> Result<(), String> {
        let (port, address) = self
            .route(kind)?
            .ok_or_else(|| format!("{} has no I2C route", kind.name))?;
        let controllers = board.soc().i2c_devs.borrow();
        let bus = controllers
            .get(port)
            .ok_or_else(|| format!("{} requires unavailable I2C{port}", kind.name))?;
        if bus.iter().any(|(id, _)| *id == address) {
            return Err(format!(
                "{} conflicts with I2C{port} address {address:#04x}",
                kind.name
            ));
        }
        drop(controllers);
        board.attach_i2c(port, address, device);
        Ok(())
    }
}

fn ambiguous(error: AmbiguousI2cRole) -> String {
    format!(
        "ambiguous I2C role {}: I2C{} {:#04x} and I2C{} {:#04x}",
        error.role.key(),
        error.first.instance,
        error.first.address,
        error.second.instance,
        error.second.address,
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use purifier_profiles::devices::{RFID, SHT3X};

    #[test]
    fn address_conflict_is_rejected_even_without_a_probe_responder() {
        use purifier_profiles::devices::GAS_PROBE;

        const DEVICES: &[I2cBus] = &[I2cBus::standard(
            3,
            &[
                GAS_PROBE,
                I2cDevice {
                    address: GAS_PROBE.address,
                    ..SHT3X
                },
            ],
        )];
        assert_eq!(
            I2cDevices::resolve(DEVICES).validate().unwrap_err(),
            "two I2C devices use the same address on one controller",
        );
    }

    #[test]
    fn duplicate_roles_are_ambiguous_even_with_distinct_labels_and_addresses() {
        const DEVICES: &[I2cBus] = &[
            I2cBus::standard(1, &[RFID]),
            I2cBus::standard(
                3,
                &[
                    SHT3X,
                    I2cDevice {
                        name: "replacement",
                        address: 0x2a,
                        ..RFID
                    },
                ],
            ),
        ];
        let parts = I2cDevices::resolve(DEVICES);
        assert_eq!(parts.route(SHT3X), Ok(Some((3, 0x44))));
        assert_eq!(
            parts.route(RFID).unwrap_err(),
            "ambiguous I2C role rfid: I2C1 0x28 and I2C3 0x2a"
        );
        assert_eq!(parts.validate(), parts.route(RFID).map(|_| ()));
        let scoped = I2cBus::route(DEVICES, RFID.role, Some(3)).unwrap().unwrap();
        assert_eq!(scoped.address, 0x2a);
    }
}
