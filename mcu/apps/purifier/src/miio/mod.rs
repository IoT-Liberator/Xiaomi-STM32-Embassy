//! MIIO UART input for every purifier. The buffered adapter passes a byte
//! slice to `HostLink`. The polling adapter feeds one byte to `miot_session`.
//!
//! GET 91:5 reports the compiled application version. Paths below start at `mcu/`.
//! - Buffered requests queue a GET in `crates/miio-device/src/device/downlink.rs`.
//!   `HostLink::poll_tx` obtains the startup identity through
//!   `crates/link-service/src/host_link/property_state.rs`.
//! - Polled requests reach `read_numeric` in the adjacent `numeric/mod.rs`
//!   through `crates/miot-session/src/numeric.rs`.
//!
//! Both use `FwVersion::running` in `crates/link-service/src/firmware_version.rs`
//! and the encoder in `crates/miio-device/src/wire_value.rs`. For the complete
//! exchange before and after the probe see `apps/purifier/tests/miio.rs`.
mod numeric;

use crate::{Appliance, Numeric, Polling};
use miot_session::{Frame, Link, Reports, session::Endpoint};
pub(crate) use numeric::telemetry::Telemetry;

impl Appliance {
    /// Process a complete or fragmented MIIO line.
    pub fn receive(&mut self, now: u64, bytes: &[u8]) {
        self.io.link.on_bytes(now, bytes, &mut self.ctl);
    }
}

impl Polling {
    /// Dispatch numeric and companion requests through the same radio session.
    #[inline(never)]
    pub fn receive_radio(
        &mut self,
        link: &mut Link,
        reports: &mut Reports<Appliance<Numeric>>,
        byte: u8,
        now: u64,
        unit: &mut Appliance<Numeric>,
    ) -> Option<Frame> {
        reports.receive_with(link, byte, now, unit, |id, unit, line, command| {
            if command.starts_with("air_") || command == "get_properties 91 50" {
                return self.air_reply(unit, command, now);
            }
            if let Some(query) = miio_device::range::parse(command) {
                return unit.range_reply(query);
            }
            id.respond(unit, line, command)
        })
    }
}
