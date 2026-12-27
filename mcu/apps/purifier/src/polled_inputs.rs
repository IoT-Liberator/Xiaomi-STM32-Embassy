//! Contact and feedback sampling on a board without a qualified interrupt path.
//! A stalled polling loop cannot enforce a deadline. The OLED hardware gate
//! and interrupt executor remain mandatory on every installable image.
use crate::{Appliance, SegmentPanel};
use purifier_core::{Fresh, Instant, air::PM_STALE_MS};

/// Keep receive buffers and edge timestamps outside the radio's cloned state.
pub struct PolledInputs {
    /// The minute history belongs to the sampling loop. Cloning the ring
    /// in MIoT write and report snapshots would exhaust the 8 KiB SRAM.
    pub(super) curve: purifier_runtime::CurveRun,
    parser: drv_pms::Parser,
    particles: Fresh<u16>,
    last_edge_ms: u64,
    feedback_high: bool,
}

impl PolledInputs {
    /// Seed the pin level before starting the timer so a high input is not a pulse.
    pub fn new(feedback_high: bool) -> Self {
        Self {
            curve: purifier_runtime::CurveRun::new(0),
            parser: drv_pms::Parser::new(),
            particles: Fresh::new(PM_STALE_MS),
            last_edge_ms: 0,
            feedback_high,
        }
    }

    /// Only a complete, validated reading renews the common particle lifetime.
    pub fn particles(&mut self, now_ms: u64, byte: Option<u8>) -> Option<(u64, u16)> {
        let now = Instant::from_millis(now_ms);
        if let Some(frame) = byte.and_then(|byte| self.parser.push(byte))
            && frame.error() == 0
        {
            self.particles.update(now, frame.reported_pm25());
        }
        self.particles
            .current_sample(now)
            .map(|(at, pm)| (at.as_millis(), pm))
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
