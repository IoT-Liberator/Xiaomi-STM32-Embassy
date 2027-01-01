//! MIIO UART input for every purifier. The buffered adapter passes a byte
//! slice to `HostLink`. The polling adapter feeds one byte to `miot_session`.
//!
//! GET 91:5 reports the compiled version and build identifier. The latter
//! can identify the tracked revision. Use the artifact digest for an exact
//! byte comparison. Paths below start at `mcu/`.
//! The workspace supplies the version. `xtask/src/cargo.rs` sets FIRMWARE_BUILD.
//! - Buffered requests queue a GET in `crates/miio-device/src/device/downlink.rs`.
//!   `HostLink::poll_tx` obtains the startup identity through
//!   `crates/link-service/src/host_link/property_state.rs`.
//! - Polled requests reach `read_numeric` in the adjacent `numeric/mod.rs`
//!   through `crates/miot-session/src/numeric.rs`. See Property::Firmware in
//!   `numeric/service91.rs` for the GET value.
//!
//! Both use `FwVersion::running` in `crates/link-service/src/firmware_version.rs`
//! and `Service91Identity::write` in `crates/miio-device/src/service91.rs`.
//! Both replies are `result 91 5 0 "major.minor.patch+0123abcd"` followed by CR.
//! `runtime/radio/` writes a buffered line after each pass. The polled
//! adapter in `runtime/cooperative/radio.rs` drains a line incrementally. See `apps/purifier/tests/miio.rs` for both.
#[cfg(any(feature = "board", test))]
pub mod factory;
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
    /// Service a byte or an idle reporting slot on the numeric UART.
    #[inline(never)]
    pub fn service_radio(
        &mut self,
        link: &mut Link,
        reports: &mut Reports<Appliance<Numeric>>,
        byte: Option<u8>,
        now: u64,
        unit: &mut Appliance<Numeric>,
    ) -> Option<Frame> {
        // Host I/O runs before sensor acquisition. A report can leave on
        // down none, a network change, or an idle slot without a command.
        // Age the previous sample once per clock tick, before any dispatch.
        if unit.io.telemetry.now_ms != now {
            unit.observe_time(now);
            self.sample_particles(unit, now, None);
        }
        let Some(byte) = byte else {
            return reports.poll(link, now, unit);
        };
        reports.receive_with(link, byte, now, unit, |id, unit, line, command| {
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
            // Sample at dispatch, including for a batch. Keep the source
            // history out of the copy used to stage ordinary property SETs.
            unit.io.telemetry.filter_has_carbon = self.air.has_activated_carbon();
            id.respond(unit, line, command)
        })
    }
}
