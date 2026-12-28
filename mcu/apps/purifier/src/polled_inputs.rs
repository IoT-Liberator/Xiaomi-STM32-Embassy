//! Particles, contact and feedback sampling on a board without a qualified interrupt path.
//! A stalled polling loop cannot enforce a deadline. The OLED hardware gate
//! and interrupt executor remain mandatory on every installable image.
use crate::{Appliance, SegmentPanel};
use drv_pms::Driver;
use purifier_core::{Fresh, Instant, freshness::PM_STALE_MS};

/// Keep receive buffers and edge timestamps outside the radio's cloned state.
pub struct PolledInputs {
    /// The minute history belongs to the sampling loop. Cloning the ring
    /// in MIoT write and report snapshots would exhaust the 8 KiB SRAM.
    pub(super) curve: purifier_runtime::CurveRun,
    driver: Driver,
    /// None is idle. An empty pending slice awaits the final stop bit.
    tx: Option<&'static [u8]>,
    tx_since: u64,
    particles: Fresh<product_inputs::Sample>,
    last_edge_ms: u64,
    feedback_high: bool,
}

impl PolledInputs {
    /// Seed the pin level before starting the timer so a high input is not a pulse.
    pub fn new(feedback_high: bool) -> Self {
        Self {
            curve: purifier_runtime::CurveRun::new(0),
            // No qualified GPIO recovery on these boards. PA8 is an enable.
            driver: Driver::new(None),
            tx: None,
            tx_since: 0,
            particles: Fresh::new(PM_STALE_MS),
            last_edge_ms: 0,
            feedback_high,
        }
    }

    /// Only a complete, validated reading renews the common particle lifetime.
    pub fn particles(&mut self, now_ms: u64, byte: Option<u8>) -> Option<(u64, u16)> {
        let now = Instant::from_millis(now_ms);
        if let Some(sample) = byte.and_then(|b| self.driver.push(now_ms, b)) {
            self.particles
                .update(now, product_inputs::Sample::from_measurement(sample));
        }
        self.particles
            .current_sample(now)
            .map(|(at, sample)| (at.as_millis(), sample.pm25))
    }

    /// Deliver every channel from the same frame and drop them together on expiry.
    pub fn sample_particles(
        &mut self,
        unit: &mut Appliance<SegmentPanel>,
        now: u64,
        byte: Option<u8>,
    ) {
        let fine = self.particles(now, byte);
        if unit.io.pm != fine || byte.is_some() {
            if unit.io.sensor_kind != self.driver.kind() || (unit.io.pm.is_some() && fine.is_none())
            {
                unit.invalidate_particle_reports();
            }
            unit.io.pm = fine;
            unit.io.particle_fields = self.particles.current(Instant::from_millis(now));
            unit.io.sensor_kind = self.driver.kind();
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
        if now.saturating_sub(self.tx_since) >= 60 {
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

    /// Sample before accepting key releases. The conservative six-second limit
    /// applies only while a clock was actually commanded on the previous pass.
    pub fn feedback(
        &mut self,
        app: &mut Appliance<SegmentPanel>,
        now_ms: u64,
        high: bool,
        driving: bool,
    ) {
        let pulse = !self.feedback_high && high;
        self.feedback_high = high;
        app.sample_feedback(now_ms, u32::from(pulse));
        if pulse || !driving {
            self.last_edge_ms = now_ms;
        } else if now_ms.saturating_sub(self.last_edge_ms) > 6000 {
            app.stall();
        }
    }
}
