//! The private air verbs carry one packet. The poll and acknowledgement
//! still belong to the numeric link. No source state enters a SET clone.
use crate::{Appliance, PolledInputs, SegmentPanel};
use core::fmt::Write;
use miot_session::{Frame, Link, Reports, session::Endpoint, wire::Line};

impl PolledInputs {
    /// Feed a radio byte to the session that owns these sources.
    #[inline(never)]
    pub fn receive_radio(
        &mut self,
        link: &mut Link,
        reports: &mut Reports<Appliance<SegmentPanel>>,
        byte: u8,
        now: u64,
        unit: &mut Appliance<SegmentPanel>,
    ) -> Option<Frame> {
        reports.receive_with(link, byte, now, unit, |id, unit, line, command| {
            if command.starts_with("air_") || command == "get_properties 91 50" {
                return self.air_reply(unit, command, now);
            }
            id.respond(unit, line, command)
        })
    }

    #[inline(never)]
    fn air_reply(
        &mut self,
        unit: &mut Appliance<SegmentPanel>,
        command: &str,
        now: u64,
    ) -> Option<Frame> {
        use miot_session::code;
        let mut out = Line::new();
        // The companion sends exactly one decimal PIID (50 through 59).
        // No ordinary SET or batched request can enter this path.
        let (set, body) = if command == "get_properties 91 50" {
            (false, "50")
        } else if let Some(body) = command.strip_prefix("air_get 91 ") {
            (false, body)
        } else {
            (true, command.strip_prefix("air_set 91 ")?)
        };
        let [b'5', digit @ b'0'..=b'9', tail @ ..] = body.as_bytes() else {
            return None;
        };
        let piid = 50 + u16::from(digit - b'0');
        out.write_str("result 91").ok()?;
        out.field(piid.into()).ok()?;
        let status = if !unit.extension_active() {
            code::FAILED
        } else if set {
            let mut packet = [0; 48];
            let len = tail
                .strip_prefix(b" \"")
                .and_then(|v| v.strip_suffix(b"\""))
                .and_then(|v| miio_device::decode_service91_hex(v, &mut packet));
            let status = self
                .air_session
                .write(&mut self.air, now, piid, packet, len, false);
            if status == 0 {
                unit.io.auto_clock = None;
            }
            status
        } else if tail.is_empty() {
            // The numeric climate driver reports only whole degrees and
            // percent. Convert to tenths without changing acquisition time.
            if piid == 54 {
                use external_air::Channel;
                let climate = unit.io.climate;
                for (ch, value) in [
                    (
                        Channel::Temperature,
                        climate.map(|(temp, _)| i32::from(temp)),
                    ),
                    (Channel::Humidity, climate.map(|(_, rh)| i32::from(rh))),
                ] {
                    // A CRC or bus failure withdraws both words immediately,
                    // including any value cached by an earlier detail query.
                    self.air.local(
                        ch,
                        value.map(|n| n * 10),
                        unit.io.last_climate_ms,
                        purifier_core::freshness::TH_STALE_MS.get(),
                    );
                }
            }
            if let Some(data) = self.air_session.read(&self.air, now, piid, &mut [0; 60]) {
                out.write_str(" 0 ").ok()?;
                out.quoted_hex(data).ok()?;
                return Some(out.finish());
            }
            code::FAILED
        } else {
            code::BAD_VALUE
        };
        out.field(status).ok()?;
        Some(out.finish())
    }
}
