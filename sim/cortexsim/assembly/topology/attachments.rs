//! Bind models to the addresses and controllers declared for this assembly.
//! A probe-only location describes traffic, not a fitted responder.
use bus_config::{I2cBus, I2cDevice};
use cortexsim_core::f4::I2cRef;

#[derive(Clone, Copy)]
pub(crate) struct I2cDevices(&'static [I2cBus]);

impl I2cDevices {
    pub(crate) const fn resolve(buses: &'static [I2cBus]) -> Self {
        Self(buses)
    }

    pub(crate) fn contains(self, kind: I2cDevice) -> bool {
        self.0
            .iter()
            .any(|bus| bus.devices.iter().any(|d| d.name == kind.name))
    }

    pub(crate) fn route(self, kind: I2cDevice) -> Result<Option<(usize, u8)>, String> {
        let mut routes = self.0.iter().flat_map(|bus| {
            bus.devices
                .iter()
                .filter(move |peer| peer.name == kind.name)
                .map(move |peer| (usize::from(bus.instance), peer.address))
        });
        let route = routes.next();
        if routes.next().is_some() {
            return Err(format!("ambiguous I2C routes for {}", kind.name));
        }
        Ok(route)
    }

    pub(crate) fn attach(
        self,
        controllers: &mut [Vec<(u8, I2cRef)>],
        kind: I2cDevice,
        device: I2cRef,
    ) -> Result<(), String> {
        let (port, address) = self
            .route(kind)?
            .ok_or_else(|| format!("{} has no I2C route", kind.name))?;
        let bus = controllers
            .get_mut(port)
            .ok_or_else(|| format!("{} requires unavailable I2C{port}", kind.name))?;
        if bus.iter().any(|(id, _)| *id == address) {
            return Err(format!(
                "{} conflicts with I2C{port} address {address:#04x}",
                kind.name
            ));
        }
        bus.push((address, device));
        Ok(())
    }
}
