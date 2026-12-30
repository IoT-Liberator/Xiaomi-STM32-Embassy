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
//! and `Service91Identity::write` in `crates/miio-device/src/service91.rs`.
//! Both replies are `result 91 5 0 "major.minor.patch+0123abcd"` followed by CR.
//! `runtime/control.rs` sends a buffered line, `runtime/segments/radio.rs`
//! drains a line incrementally. See `apps/purifier/tests/miio.rs` for both.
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
            // Host input precedes sensor I/O in a pass. Age the existing
            // sample at CR without reading a byte or renewing its timestamp.
            self.sample_particles(unit, now, None);
            // Downlink expiry precedes dispatch. A successful 91:1 GET can
            // rearm reports before the next control pass sees the timeout.
            if unit.io.extension_until == 0 && self.air_session.close(&mut self.air) {
                unit.io.demand.invalidate();
            }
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
