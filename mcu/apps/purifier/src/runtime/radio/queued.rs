//! Buffered property queue. The controller link consumes each incoming
//! chunk and owns any incomplete request through the next poll.
use crate::{status, storage};
use core::sync::atomic::Ordering;
use embassy_time::{Duration, Timer};
use embedded_io_async::Write;
use link_service::Snapshot;
use purifier::Appliance;
use purifier_boards::retained_state::note_step;
use purifier_core::boot::step;
use purifier_profiles::transport;

pub(super) struct Radio {
    output: [u8; link_service::LINE_OUT],
}

impl Radio {
    pub(super) fn new(_: &Appliance) -> Self {
        Self {
            output: [0; link_service::LINE_OUT],
        }
    }

    pub(super) fn pending(&self) -> usize {
        0
    }

    pub(super) fn receive_error(&mut self, app: &mut Appliance) {
        app.link_mut().receive_error();
    }

    pub(super) fn receive(
        &mut self,
        now: u64,
        app: &mut Appliance,
        open: u8,
        refusal: bool,
        bytes: Option<&[u8]>,
    ) {
        if let Some(bytes) = bytes {
            let current = storage::tag_task::observation(app).is_some_and(|tag| tag.use_readable);
            app.link_mut()
                .observe_interlocks(open != 0 || refusal, status::latched());
            app.link_mut()
                .observe_standstill(crate::motor::STANDSTILL.load(Ordering::Relaxed));
            app.link_mut().observe_filter_tag(open != 0, current);
            app.receive(now, bytes);
        }
    }

    pub(super) fn display_enabled(&self) -> bool {
        true
    }

    pub(super) async fn finish(
        &mut self,
        uart: &mut impl Write,
        app: &mut Appliance,
        snap: Snapshot,
        _: &mut [u8],
    ) {
        let settings = app.settings();
        send_reply(uart, app.link_mut(), settings, snap, &mut self.output).await;
        super::update::handover(app.link_mut(), uart).await;
    }
}

/// Sending a line arms the peer wait in miio-device/src/device/send.rs.
/// Return to input and handover after one write, even on a congested link.
async fn send_reply(
    uart: &mut impl Write,
    link: &mut link_service::HostLink,
    settings: purifier_core::Settings,
    snap: link_service::Snapshot,
    output: &mut [u8; link_service::LINE_OUT],
) {
    if let Some(frame) = link.poll_tx(
        embassy_time::Instant::now().as_millis(),
        settings,
        snap,
        output,
    ) {
        note_step(step::HOST);
        if !matches!(
            embassy_time::with_timeout(
                Duration::from_millis(transport::HOST_WRITE_MS),
                uart.write_all(frame)
            )
            .await,
            Ok(Ok(()))
        ) {
            Timer::after_millis(transport::HOST_ERROR_MS).await;
        }
    }
}
