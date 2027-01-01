//! Nonblocking byte I/O and acquisition timestamps for the shared particle driver.
use super::{Appliance, Numeric, Polling};
use purifier_core::Instant;
use purifier_runtime::publish_particle_sample;

impl Polling {
    /// Only a complete, validated reading renews the common particle lifetime.
    pub fn particles(&mut self, now_ms: u64, byte: Option<u8>) -> Option<(u64, u16)> {
        let now = Instant::from_millis(now_ms);
        if let Some(sample) = byte.and_then(|b| self.driver.push(now_ms, b)) {
            publish_particle_sample(&mut self.air, sample);
            self.particles.update(
                Instant::from_millis(sample.at_ms),
                product_inputs::Sample::from_measurement(sample),
            );
        }
        self.particles
            .current_sample(now)
            .map(|(at, sample)| (at.as_millis(), sample.pm25))
    }

    /// Deliver every channel from the same frame and drop them together on expiry.
    pub fn sample_particles(&mut self, unit: &mut Appliance<Numeric>, now: u64, byte: Option<u8>) {
        let fine = self.particles(now, byte);
        if unit.io.sensors.pm != fine || byte.is_some() {
            if unit.io.sensors.particles.kind != self.driver.kind().map(drv_pms::Kind::header)
                || (unit.io.sensors.pm.is_some() && fine.is_none())
            {
                unit.invalidate_particle_reports();
            }
            let sample = self.particles.current(Instant::from_millis(now));
            let coarse = sample.and_then(|s| s.coarse);
            if unit.io.sensors.pm != fine || unit.io.sensors.coarse != coarse {
                unit.io.demand.invalidate();
            }
            unit.io.sensors.pm = fine;
            unit.io.sensors.particles = crate::particle_fields(sample, Some(&self.driver));
            unit.io.sensors.coarse = coarse;
        }
    }

    /// Poll before RX so an answer already in RDR can follow completion on
    /// the same pass. TXE admits one byte, TC starts the response window.
    /// Both stages share the nonblocking 60 ms deadline for this command.
    pub fn particle_tx(
        &mut self,
        now: u64,
        send: impl FnOnce(u8) -> bool,
        complete: impl FnOnce() -> bool,
    ) {
        if self.tx.is_none() {
            self.tx = self.driver.poll(now).send;
            self.tx_since = now;
        }
        let Some(bytes) = self.tx else {
            return;
        };
        if now.saturating_sub(self.tx_since) >= drv_pms::WRITE_MS {
            self.tx = None;
            self.driver.transmitted(now, false);
        } else if let Some((&byte, remaining)) = bytes.split_first() {
            if send(byte) {
                self.tx = Some(remaining);
            }
        } else if complete() {
            self.tx = None;
            self.driver.transmitted(now, true);
        }
    }

    /// The UART reported a framing, noise, parity or overrun error.
    pub fn particle_error(&mut self) {
        self.driver.uart_error();
    }

    /// The Auto floor expires with the same frame as the fine reading.
    pub(super) fn coarse(&self, now_ms: u64) -> Option<u16> {
        self.particles
            .current(Instant::from_millis(now_ms))?
            .coarse
            .map(|index| u16::from(index.get()))
    }
}
