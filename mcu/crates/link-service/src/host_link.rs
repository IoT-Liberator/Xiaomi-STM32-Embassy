//! Original MIIO and service 91. Returning 91:1 enables spontaneous extension reports.
//! The application feeds UART bytes to [`HostLink`] and asks it for lines.
//! For reads see `property_state.rs` and `miio-device/src/service91.rs`. The
//! `write_*` modules apply incoming SET requests.
//!
//! The link is not a safety input. A missing peer or a garbage byte stream leaves the
//! controller's last settings in place. The touch panel does not go through here.
//! A GET received after `get_down` queues a reply. At the next `poll_tx`,
//! `host_link/property_state.rs` supplies the current values to
//! `miio-device/src/device/downlink.rs`. For 91:5, `firmware_version.rs` supplies the
//! version and build compiled into the running application on every board.
//! `tests/service91.rs` checks it alongside the transfer length and CRC at 91:4.
//! For firmware transfers, `on_bytes` records the request. The application
//! selects the receiver in `mcu/apps/purifier/src/runtime/update.rs`.

mod actions;
mod external_air_session;
pub use external_air_session::Session as AirSession;
mod property_state;
mod write_models;
mod write_property;
mod write_service91;
mod write_v17;

use miio_device::{CommissioningAnswer, Device, DeviceState, LastStop};
use purifier_core::{Controller, Settings};

use crate::firmware_version::version_digits;
use crate::{EepromValues, FwVersion, QrRequest, Snapshot};

/// Longest wait for a standstill between a MIIO `down update_fw` and the hand-over to the stock
/// bootloader. The stock application waits about 250 ms and does not look at the fan; the stock
/// ESP32 offers again to the bootloader, which polls within a few seconds of the reset. The fan
/// clock is off from the request on, and the entry stops it again before touching flash.
pub const MIIO_UPDATE_STOP_MAX_MS: u64 = 1000;

/// Largest line the link writes, CR included.
pub const LINE_OUT: usize = miio_device::LINE_MAX + 1;

/// What service 91 says about this MCU and does not change while it runs.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Identity {
    /// Firmware version (91:5, and `mcu_version`).
    pub fw: FwVersion,
    /// Length and CRC-32 of the running image (91:4).
    pub image: Option<(u32, u32)>,
    /// The MCU's unique id (91:6).
    pub uid: Option<[u8; 12]>,
    /// How the run before this one ended (91:7). None: only the cause is known.
    pub last_stop: Option<LastStop>,
}

/// The one owner of the MCU UART.
pub struct HostLink {
    /// Factory speed defaults, motor limits and the original radio conventions.
    product: &'static purifier_profiles::wire::Product,
    /// Model-specific telemetry and requested settings of the Elite, 4, 4 Pro and Smartmi.
    pub model_state: miio_device::profile::ModelState,
    miio: Device,
    /// The OLED application binds a single sensor session at startup.
    pub particles: Option<particle_diagnostics::Monitor>,
    /// Independent of the physical sensor properties published to the radio.
    pub air: Option<external_air::Sources>,
    air_session: external_air_session::Session,
    received_ms: u64,
    identity: Identity,
    /// The latest 91:20 request, until the display takes it ([`Self::take_qr`]).
    qr: Option<QrRequest>,
    /// The latest 91:21 identify request, seconds (0 stops).
    identify: Option<u16>,
    /// When a MIIO `down update_fw` arrived. Cleared only by the reset that follows.
    miio_update_at: Option<u64>,
    /// Silence the buzzer once for a MIIO update request.
    miio_update_silence: bool,
    /// Last standstill reading given to [`Self::observe_standstill`].
    standstill: bool,
    /// Door state at the last [`Self::poll_tx`], for the MIIO door event.
    door_was_open: bool,
    grille_was_open: bool,
    /// Filter life was 0 at the last [`Self::poll_tx`], for the MIIO filter event.
    filter_was_spent: bool,
    was_stalled: bool,
    /// EEPROM-backed stock values; `None` without a recognised image.
    eeprom_values: Option<EepromValues>,
    /// A MIIO write changed [`Self::eeprom_values`] since [`Self::take_eeprom_values_changed`].
    eeprom_values_changed: bool,
    /// Filter use asked by MIIO 9:2, weighted seconds.
    filter_use_set: Option<u32>,
    /// Last MIIO 13:9.
    aqi_heartbeat: i32,
    /// Brightness before MIIO 6:6 switched the display off, in settings units.
    saved_brightness: Option<u8>,
    /// Direct speed and the power/mode generation when MIIO 10:8 was accepted.
    motor_set: Option<(u32, u16)>,
    /// MIIO 15:6: why the MCU last started (0 hardware, 1 software, 3 watchdog).
    reboot_cause: u8,
    /// The board has a curve: 91:31 and 91:32 are taken (latest snapshot).
    curve_ready: bool,
    start_interlock: crate::StartInterlock,
}

/// OEM properties interleaved with a Service 91 command on a delegated link.
pub trait FactoryProperties {
    /// Controller whose accepted changes the application publishes.
    fn controller(&mut self) -> &mut Controller;
    /// Read one ordinary OEM property.
    fn read(&self, siid: u16, piid: u16) -> Result<miio_device::WireValue, i32>;
    /// Apply one ordinary OEM write, after the complete reply has been bounded.
    fn write(&mut self, item: miio_device::PropertyWrite, text: Option<&[u8]>) -> i32;
    /// Report a domain belonging to the OEM dialect.
    fn domain(&self, query: miio_device::range::Query) -> Result<miio_device::range::Domain, i32>;
}

impl HostLink {
    /// Use the wire profile of the same model selected for the board and loader.
    #[must_use]
    pub fn new(identity: Identity, now_ms: u64, model: purifier_profiles::BufferedModel) -> Self {
        Self::with_product(identity, now_ms, purifier_profiles::wire::product(model))
    }

    /// Use the same buffered UART for an independently composed product.
    #[must_use]
    pub fn with_product(
        identity: Identity,
        now_ms: u64,
        product: &'static purifier_profiles::wire::Product,
    ) -> Self {
        Self {
            product,
            model_state: miio_device::profile::ModelState::default(),
            particles: None,
            air: None,
            air_session: external_air_session::Session::default(),
            received_ms: now_ms,
            miio: Device::with_profile(now_ms, version_digits(identity.fw), &product.wire),
            identity,
            qr: None,
            identify: None,
            miio_update_at: None,
            miio_update_silence: false,
            standstill: false,
            door_was_open: false,
            grille_was_open: false,
            filter_was_spent: false,
            was_stalled: false,
            eeprom_values: None,
            eeprom_values_changed: false,
            filter_use_set: None,
            aqi_heartbeat: 0,
            saved_brightness: None,
            motor_set: None,
            reboot_cause: 0,
            curve_ready: false,
            start_interlock: crate::StartInterlock {
                contact_open: false,
                latched: false,
            },
        }
    }

    /// Physical stages supported by the controller behind this link.
    #[must_use]
    pub const fn treatment(&self) -> purifier_profiles::wire::Treatment {
        self.product.treatment
    }

    /// Requested stages shared by the panel and drive before power and contact inhibits.
    #[must_use]
    pub fn requested_treatment(
        &self,
        mode: purifier_core::Mode,
    ) -> purifier_profiles::wire::Treatment {
        let fitted = self.treatment();
        purifier_profiles::wire::Treatment {
            ionizer: fitted.ionizer && self.model_state.ionizer,
            plasma: fitted.plasma
                && self
                    .model_state
                    .plasma
                    .runs(mode == purifier_core::Mode::Sleep),
            uv: fitted.uv && self.model_state.uv,
        }
    }

    /// MIIO 15:6, read once at start from the reset flags.
    pub fn set_reboot_cause(&mut self, cause: u8) {
        self.reboot_cause = cause;
    }

    /// Take the direct RPM and generation together. A later property in the
    /// same batch can already have superseded the speed.
    pub fn take_motor_speed(&mut self) -> Option<(u32, u16)> {
        self.motor_set.take()
    }

    /// Install the EEPROM-backed values (none without a recognised image).
    pub fn set_eeprom_values(&mut self, values: Option<EepromValues>) {
        self.eeprom_values = values;
    }

    /// The EEPROM-backed values.
    #[must_use]
    pub const fn eeprom_values(&self) -> Option<&EepromValues> {
        self.eeprom_values.as_ref()
    }

    /// The EEPROM-backed values, for the statistics the application counts. A change here is
    /// not a MIIO write: [`Self::take_eeprom_values_changed`] does not report it.
    pub const fn eeprom_values_mut(&mut self) -> Option<&mut EepromValues> {
        self.eeprom_values.as_mut()
    }

    /// Whether a MIIO write changed the stock values since the previous call.
    pub fn take_eeprom_values_changed(&mut self) -> bool {
        core::mem::take(&mut self.eeprom_values_changed)
    }

    /// Filter use set by MIIO 9:2, weighted seconds, once.
    pub fn take_filter_use(&mut self) -> Option<u32> {
        self.filter_use_set.take()
    }

    /// Take the pending pairing request. Host loss queues a hide request.
    pub fn take_qr(&mut self) -> Option<QrRequest> {
        self.qr.take()
    }

    /// Take the pending Identify duration in seconds. Zero stops the pattern.
    /// Host loss queues zero independently of [`Self::take_qr`].
    pub fn take_identify(&mut self) -> Option<u16> {
        self.identify.take()
    }

    /// Update progress the ESP32 reported with `MIIO_net_change updating <percent>`.
    #[must_use]
    pub const fn update_progress(&self) -> miio_device::UpdateProgress {
        self.miio.update_progress()
    }

    /// Last MIIO network state, before presentation-specific mapping.
    #[must_use]
    pub const fn network(&self) -> Option<miio_device::NetState> {
        self.miio.network()
    }

    /// Send `restore` to the ESP32 (the panel's network reset or factory reset).
    pub fn request_restore(&mut self) {
        self.close_air_session();
        self.miio.request_restore();
    }

    /// Report a key touched while the child lock is on.
    pub fn report_locked_touch(&mut self) {
        if let Some((s, e)) = self.miio.profile().locked_key_event {
            let _ = self.miio.push_event(s, e);
        }
    }

    /// Whether the host read 91:1 and still answers polls. This enables
    /// extension reports and panel requests for commissioning.
    #[must_use]
    pub const fn extended(&self) -> bool {
        self.miio.extended()
    }

    /// Whether the panel may ask this host to forget its network ([`Device::is_original_host`]).
    #[must_use]
    pub fn is_original_host(&self, now_ms: u64) -> bool {
        self.miio.is_original_host(now_ms)
    }

    /// Ask the host to open a commissioning window (`event_occured 91 1`); `false` when it
    /// cannot go out.
    pub fn request_commissioning(&mut self) -> bool {
        self.miio.request_commissioning()
    }

    /// How the host answered the last commissioning request, once.
    pub fn take_commissioning(&mut self) -> Option<CommissioningAnswer> {
        self.miio.take_commissioning()
    }

    /// Take the latched transition into update hold.
    pub fn take_update_silence(&mut self) -> bool {
        core::mem::take(&mut self.miio_update_silence)
    }

    /// An accepted `down update_fw` requires zero speed on every board.
    /// Elite starts its own receiver once the motor executor cuts power.
    /// It uses this flag directly. See `runtime/update.rs` in the application.
    #[must_use]
    pub const fn update_hold(&self) -> bool {
        self.miio_update_at.is_some()
    }

    /// For transfers received by the loader, wait for standstill or the deadline.
    /// The 3H checks again after draining its UART. The other loader-driven
    /// boards set a page mark. Elite uses [Self::update_hold] instead.
    #[must_use]
    pub fn handover_due(&self, now_ms: u64) -> bool {
        self.miio_update_at.is_some_and(|at| {
            self.standstill || now_ms >= at.saturating_add(MIIO_UPDATE_STOP_MAX_MS)
        })
    }

    /// Update the safe-state observation before processing incoming bytes.
    pub fn observe_standstill(&mut self, standstill: bool) {
        self.standstill = standstill;
    }

    /// The motor may assert an inhibit between get_down and the reply.
    pub fn observe_interlocks(&mut self, contact_open: bool, latched: bool) {
        self.start_interlock = crate::StartInterlock {
            contact_open,
            latched,
        };
    }

    /// Refresh the precondition of a filter-use write. The reader can lose
    /// the tag between a poll and its reply, even with the door closed.
    pub fn observe_filter_tag(&mut self, door_open: bool, current: bool) {
        self.model_state.tag_writable = !door_open && current;
    }

    // At the peer deadline a pending get_down can receive a new direct SET
    // or a probe. Retire the old feedback before applying that command.
    fn check_host_session(&mut self) {
        let lost = self.miio.take_extension_lost();
        if lost {
            self.qr = Some(QrRequest::Hide);
            self.identify = Some(0);
        }
        if lost || !self.extended() || self.update_hold() {
            self.close_air_session();
        }
    }

    /// Drop the damaged radio line through its terminator. Keep the pending
    /// exchange and its original deadline, as for a non-ASCII byte.
    pub fn receive_error(&mut self) {
        self.miio.receive_error();
    }

    /// Consume UART bytes. Applies a `set_properties` or an action before returning, so the
    /// result line the next [`Self::poll_tx`] sends matches what the controller did.
    pub fn on_bytes(&mut self, now_ms: u64, bytes: &[u8], ctl: &mut Controller) {
        self.received_ms = now_ms;
        self.miio.push(now_ms, bytes);
        if self.miio.take_update_request() && self.miio_update_at.is_none() {
            self.miio_update_at = Some(now_ms);
            self.miio_update_silence = true;
        }
        self.check_host_session();
        self.settle(ctl);
    }

    /// Next line, CR included.
    pub fn poll_tx<'a>(
        &mut self,
        now_ms: u64,
        settings: Settings,
        snap: Snapshot,
        out: &'a mut [u8; LINE_OUT],
    ) -> Option<&'a [u8]> {
        self.observe_interlocks(snap.door_open || self.model_state.grille_open, snap.latched);
        self.observe_filter_tag(
            snap.door_open,
            snap.filter_tag.is_some_and(|tag| tag.use_readable),
        );
        self.curve_ready = snap.curve.is_some_and(|c| c.ready);
        let view = self.build_property_state(settings, snap, now_ms);
        self.miio_events(settings, &view, snap.latched);
        self.fill_extension_reply(now_ms);
        let n = self.miio.poll_tx(now_ms, &view, out);
        self.check_host_session();
        if n == 0 {
            return None;
        }
        out.get(..n)
    }

    /// Observe the Factory link's accepted command poll without starting a second schedule.
    pub fn factory_peer(&mut self, now_ms: u64, downlink: bool) {
        self.miio.delegated_peer(now_ms, downlink);
        self.check_host_session();
    }

    /// A complete solicited command from the Factory scheduler. Ordinary
    /// Factory requests continue to use their existing endpoint and frame.
    pub fn factory_extension(
        &mut self,
        now_ms: u64,
        line: &[u8],
        settings: Settings,
        snap: Snapshot,
        factory: &mut impl FactoryProperties,
        out: &mut [u8; LINE_OUT],
    ) -> Option<usize> {
        self.factory_peer(now_ms, true);
        if self.miio.delegated_command(line, out)?.is_err() {
            let error = b"error \"command error\" -5001\r";
            out.get_mut(..error.len())?.copy_from_slice(error);
            return Some(error.len());
        }
        self.received_ms = now_ms;
        self.curve_ready = snap.curve.is_some_and(|c| c.ready);
        let mut codes = [miio_device::code::UNKNOWN; miio_device::BATCH_MAX];
        for (index, status) in codes
            .iter_mut()
            .enumerate()
            .take(self.miio.pending_set_len())
        {
            if let Some(item) = self.miio.pending_write(index) {
                *status = if item.siid == miio_device::EXTENSION_SERVICE {
                    self.write_service91_property(factory.controller(), index, item)
                } else {
                    let text = (self.miio.pending_text_index() == index
                        && self.miio.pending_text_complete())
                    .then(|| self.miio.pending_text());
                    factory.write(item, text)
                };
            }
        }
        self.miio.answer_set(&codes);
        self.fill_extension_reply(now_ms);
        let view = self.build_property_state(settings, snap, now_ms);
        self.miio.delegated_result(
            now_ms,
            &view,
            out,
            |s, p| factory.read(s, p),
            |q| factory.domain(q),
        )
    }

    /// A negotiated notification. Factory still owns the UART opportunity.
    pub fn factory_notice(
        &mut self,
        now_ms: u64,
        settings: Settings,
        snap: Snapshot,
        out: &mut [u8; LINE_OUT],
    ) -> Option<usize> {
        let view = self.build_property_state(settings, snap, now_ms);
        self.miio.delegated_notice(now_ms, &view, out)
    }

    /// Pass bytes for an outstanding negotiated notice to the shared ACK parser.
    pub fn factory_notice_input(&mut self, now_ms: u64, bytes: &[u8]) {
        self.miio.push(now_ms, bytes);
    }

    fn fill_extension_reply(&mut self, now_ms: u64) {
        if let (Some(piid), Some(sensor)) = (self.miio.diagnostic_get(), &self.particles) {
            let mut out = [0; 60];
            let n = sensor.read(now_ms, piid, &mut out);
            if let Some(value) = out.get(..n) {
                self.miio.set_hex_reply(value);
            }
        }
        if let Some(piid) = self.miio.air_get() {
            self.reply_air(now_ms, piid);
        }
    }

    /// Absolute time of the next useful [`Self::poll_tx`].
    #[must_use]
    pub fn next_deadline_ms(&self) -> u64 {
        if let Some(at) = self.miio_update_at {
            at.saturating_add(MIIO_UPDATE_STOP_MAX_MS)
        } else {
            self.miio.next_deadline_ms()
        }
    }

    /// Notify the host of supported events at the addresses defined by the product.
    /// Only the first poll after a change counts.
    fn miio_events(&mut self, settings: Settings, view: &DeviceState, stalled: bool) {
        let profile = self.miio.profile();
        if stalled
            && !self.was_stalled
            && let Some((s, e)) = profile.motor_stalled_event
        {
            let _ = self.miio.push_event(s, e);
        }
        self.was_stalled = stalled;
        let spent = view.filter_life == Some(0);
        if !self.miio.ready() {
            // A door already open when the host comes up is no opening.
            self.door_was_open = view.door_open;
        }
        if view.door_open
            && !self.door_was_open
            && settings.power
            && let Some((s, e)) = profile.door_opened_event
        {
            let _ = self.miio.push_event(s, e);
        }
        {
            if self.miio.ready()
                && settings.power
                && view.model_state.grille_open
                && !self.grille_was_open
                && let Some((s, e)) = profile.grille_opened_event
            {
                let _ = self.miio.push_event(s, e);
            }
            self.grille_was_open = view.model_state.grille_open;
        }
        if spent
            && !self.filter_was_spent
            && let Some((s, e)) = profile.filter_spent_event
        {
            let _ = self.miio.push_event(s, e);
        }
        self.door_was_open = view.door_open;
        self.filter_was_spent = spent;
    }
}
