//! Timed Factory schedule on a buffered UART. Each control pass consumes
//! one response at most. Keep any subsequent bytes for the next pass.
use crate::{status, storage};
use embassy_time::Duration;
use embedded_io_async::Write;
use link_service::Snapshot;
use purifier::Appliance;
use purifier::{FactoryHal, FactoryHalInputs};
use purifier_boards::retained_state::note_step;
use purifier_core::boot::step;
use purifier_profiles::transport;

pub(super) struct Radio {
    session: FactoryHal,
    frame: Option<miot_session::Frame>,
    consumed: usize,
    pending: usize,
    lost_boundary: bool,
}

impl Radio {
    pub(super) fn new(app: &Appliance) -> Self {
        Self {
            session: FactoryHal::for_selected_product(app),
            frame: None,
            consumed: 0,
            pending: 0,
            lost_boundary: false,
        }
    }

    pub(super) fn pending(&self) -> usize {
        self.pending
    }

    pub(super) fn receive_error(&mut self, app: &mut Appliance) {
        self.session.receive_error(app);
    }

    pub(super) fn receive(
        &mut self,
        now: u64,
        app: &mut Appliance,
        open: u8,
        refusal: bool,
        bytes: Option<&[u8]>,
    ) {
        let bytes = bytes.unwrap_or_default();
        let inputs = FactoryHalInputs {
            doors_open: open != 0 || refusal,
            motor_latched: status::latched(),
            refuses_power: refusal || open != 0 || app.refuses_power(open),
            current_tag_readable: storage::tag_task::observation(app)
                .is_some_and(|tag| tag.use_readable),
        };
        (self.consumed, self.frame) = self.session.service(now, app, inputs, bytes);
        self.pending = bytes.len().saturating_sub(self.consumed);
        app.link_mut().model_state.fahrenheit = self.session.fahrenheit();
    }

    pub(super) fn display_enabled(&self) -> bool {
        self.session.display_enabled()
    }

    pub(super) async fn finish(
        &mut self,
        uart: &mut impl Write,
        app: &mut Appliance,
        snap: Snapshot,
        input: &mut [u8],
    ) {
        self.session.set_snapshot(snap);
        if let Some(frame) = self.frame.take() {
            note_step(step::HOST);
            let transmit = async {
                if self.lost_boundary {
                    // Close the incomplete line before sending a new frame.
                    uart.write_all(b"\r").await?;
                }
                uart.write_all(frame.as_bytes()).await
            };
            self.lost_boundary = !matches!(
                embassy_time::with_timeout(
                    Duration::from_millis(transport::HOST_WRITE_MS),
                    transmit
                )
                .await,
                Ok(Ok(())),
            );
            if self.lost_boundary {
                // A command may already have changed the appliance. Discard
                // the tail and wait for an independent exchange.
                self.receive_error(app);
                self.pending = 0;
            }
        }
        if self.pending != 0 {
            input.copy_within(self.consumed..self.consumed + self.pending, 0);
        }
    }
}
