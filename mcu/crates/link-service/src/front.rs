//! The host link: stock MIIO, plus service 91 once the host read 91:1 (`docs/MIIO_EXTENSIONS.md`).
//!
//! The link is not a safety input. A missing peer or a garbage byte stream leaves the
//! controller's last settings in place. The touch panel does not go through here.

#[cfg(feature = "product-io")]
use miio_device::profile::Extra;
use miio_device::profile::{Field, Profile, Properties};
use miio_device::{
    BATCH, Commission, Device, Ext, Ext16, LastStop, Pending, Scalar, SetProp, View, caps, code,
};
#[cfg(feature = "product-io")]
use purifier_core::Mode;
use purifier_core::{Controller, CurveReject, CurveSet, Request, Settings, panel};

use super::{FwVersion, QrRequest, Snapshot, fault_mask, mode_code, mode_from_code};
use crate::stock::{self, Stock};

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
pub struct Front {
    /// Model-specific telemetry and requested settings for the simulated boards.
    #[cfg(feature = "product-io")]
    pub product: miio_device::profile::ProductData,
    miio: Device,
    identity: Identity,
    /// The wire changed: a pairing code shown belongs to a host that is gone.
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
    #[cfg(feature = "product-io")]
    grille_was_open: bool,
    /// Filter life was 0 at the last [`Self::poll_tx`], for the MIIO filter event.
    filter_was_spent: bool,
    was_stalled: bool,
    /// EEPROM-backed stock values; `None` without a recognised image.
    stock: Option<Stock>,
    /// A MIIO write changed [`Self::stock`] since [`Self::take_stock_changed`].
    stock_changed: bool,
    /// Filter use asked by MIIO 9:2, weighted seconds.
    filter_use_set: Option<u32>,
    /// Last MIIO 13:9.
    aqi_heartbeat: i32,
    /// Brightness before MIIO 6:6 switched the display off, in settings units.
    saved_brightness: Option<u8>,
    /// A filter tag was read (MIIO 9:2 needs one, as v17 reads the tag first).
    tag_present: bool,
    /// MIIO 10:8: a motor speed written directly (rpm), for the application to run.
    motor_set: Option<u32>,
    /// MIIO 15:6: why the MCU last started (0 hardware, 1 software, 3 watchdog).
    reboot_cause: u8,
    /// The curve rows are active: 91:31 and 91:32 are taken (latest snapshot).
    curve_active: bool,
}

impl Front {
    /// Start on MIIO.
    #[must_use]
    pub fn new(identity: Identity, now_ms: u64) -> Self {
        Self::start(identity, now_ms, &miio_device::profile::MB3)
    }

    /// Select protocol and speed table together. The original constructor remains
    /// available for a 3H controller using its calibrated clock and EEPROM.
    #[must_use]
    pub fn for_product(
        identity: Identity,
        now_ms: u64,
        initial: Settings,
        product: &'static purifier_profiles::wire::Product,
    ) -> Option<(Self, Controller)> {
        let ctl = Controller::for_profile(initial, product.speeds)?;
        Some((Self::start(identity, now_ms, &product.wire), ctl))
    }

    fn start(identity: Identity, now_ms: u64, profile: &'static Profile) -> Self {
        Self {
            #[cfg(feature = "product-io")]
            product: miio_device::profile::ProductData::default(),
            miio: Device::with_profile(now_ms, version_digits(identity.fw), profile),
            identity,
            qr: None,
            identify: None,
            miio_update_at: None,
            miio_update_silence: false,
            standstill: false,
            door_was_open: false,
            #[cfg(feature = "product-io")]
            grille_was_open: false,
            filter_was_spent: false,
            was_stalled: false,
            stock: None,
            stock_changed: false,
            filter_use_set: None,
            aqi_heartbeat: 0,
            saved_brightness: None,
            tag_present: false,
            motor_set: None,
            reboot_cause: 0,
            curve_active: false,
        }
    }

    /// MIIO 15:6, read once at start from the reset flags.
    pub fn set_reboot_cause(&mut self, cause: u8) {
        self.reboot_cause = cause;
    }

    /// Take a MIIO 10:8 motor speed (rpm) the ESP32 wrote.
    pub fn take_motor_set(&mut self) -> Option<u32> {
        self.motor_set.take()
    }

    /// Install the EEPROM-backed values (none without a recognised image).
    pub fn set_stock(&mut self, stock: Option<Stock>) {
        self.stock = stock;
    }

    /// The EEPROM-backed values.
    #[must_use]
    pub const fn stock(&self) -> Option<&Stock> {
        self.stock.as_ref()
    }

    /// The EEPROM-backed values, for the statistics the application counts. A change here is
    /// not a MIIO write: [`Self::take_stock_changed`] does not report it.
    pub const fn stock_mut(&mut self) -> Option<&mut Stock> {
        self.stock.as_mut()
    }

    /// Whether a MIIO write changed the stock values since the previous call.
    pub fn take_stock_changed(&mut self) -> bool {
        core::mem::take(&mut self.stock_changed)
    }

    /// Filter use set by MIIO 9:2, weighted seconds, once.
    pub fn take_filter_use(&mut self) -> Option<u32> {
        self.filter_use_set.take()
    }

    /// Take the latest pairing-code request for the display. Disarming hides the code.
    pub fn take_qr(&mut self) -> Option<QrRequest> {
        if self.miio.take_disarmed() {
            // A Show written in the same read is from a host that is gone too.
            self.qr = None;
            // Identify belongs to the host that is gone too.
            self.identify = Some(0);
            return Some(QrRequest::Hide);
        }
        self.qr.take()
    }

    /// Take the latest identify request (91:21): seconds to identify, 0 to stop. Call after
    /// [`Self::take_qr`], which stops identify when the host is gone.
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
        self.miio.request_restore();
    }

    /// A key touched while the child lock is on: event 8:1 (child-lock trigger).
    pub fn child_lock_trigger(&mut self) {
        let (s, e) = self.miio.profile().locked;
        let _ = self.miio.push_event(s, e);
    }

    /// Whether the host speaks our extension (it read 91:1 and still answers): the pairing
    /// code and the Matter steps of the panel exist only then.
    #[must_use]
    pub const fn extended(&self) -> bool {
        self.miio.armed()
    }

    /// Whether the panel may ask this host to forget its network ([`Device::plain_host`]).
    #[must_use]
    pub fn plain_host(&self, now_ms: u64) -> bool {
        self.miio.plain_host(now_ms)
    }

    /// Ask the host to open a commissioning window (`event_occured 16 1`); `false` when it
    /// cannot go out.
    pub fn request_commissioning(&mut self) -> bool {
        self.miio.request_commissioning()
    }

    /// How the host answered the last commissioning request, once.
    pub fn take_commissioning(&mut self) -> Option<Commission> {
        self.miio.take_commissioning()
    }

    /// Take the latched transition into update hold.
    pub fn take_update_silence(&mut self) -> bool {
        core::mem::take(&mut self.miio_update_silence)
    }

    /// Whether the application must request zero speed.
    #[must_use]
    pub const fn update_hold(&self) -> bool {
        self.miio_update_at.is_some()
    }

    /// Whether a MIIO `down update_fw` is being served (the stock update path).
    #[must_use]
    pub const fn miio_update_requested(&self) -> bool {
        self.miio_update_at.is_some()
    }

    /// Whether the hand-over to the stock bootloader is due: the fan stands still, or the
    /// longest wait for it has passed.
    #[must_use]
    pub fn handover_due(&self, now_ms: u64) -> bool {
        self.miio_update_at.is_some_and(|at| {
            self.standstill
                || cfg!(feature = "mutant-update-fan-running")
                || now_ms >= at.saturating_add(MIIO_UPDATE_STOP_MAX_MS)
        })
    }

    /// Update the safe-state observation before processing incoming bytes.
    pub fn observe_standstill(&mut self, _now_ms: u64, standstill: bool) {
        self.standstill = standstill;
    }

    /// Consume UART bytes. Applies a `set_properties` or an action before returning, so the
    /// result line the next [`Self::poll_tx`] sends matches what the controller did.
    pub fn on_bytes(&mut self, now_ms: u64, bytes: &[u8], ctl: &mut Controller) {
        self.miio.push(now_ms, bytes);
        if self.miio.take_update_request() && self.miio_update_at.is_none() {
            self.miio_update_at = Some(now_ms);
            self.miio_update_silence = true;
        }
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
        self.tag_present = snap.filter_tag.is_some();
        self.curve_active = snap.curve.is_some_and(|c| c.active);
        let view = self.view_of(settings, snap);
        self.miio_events(settings, &view, snap.latched);
        let n = self.miio.poll_tx(now_ms, &view, out);
        if n == 0 {
            return None;
        }
        out.get(..n)
    }

    /// Whether the host has answered this MCU since start.
    #[must_use]
    pub const fn host_acknowledged(&self) -> bool {
        self.miio.exchanged()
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

    /// Stock MIIO events (v17): 9:2 when the door opens while the purifier is on, 9:1 when the
    /// filter life reaches 0. Only the first poll after a change counts.
    fn miio_events(&mut self, settings: Settings, view: &View, stalled: bool) {
        let profile = self.miio.profile();
        if stalled
            && !self.was_stalled
            && let Some((s, e)) = profile.stalled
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
            && !cfg!(feature = "mutant-door-event-dropped")
            && let Some((s, e)) = profile.door
        {
            let _ = self.miio.push_event(s, e);
        }
        #[cfg(feature = "product-io")]
        {
            if self.miio.ready()
                && settings.power
                && view.product.grille_open
                && !self.grille_was_open
                && let Some((s, e)) = profile.grille
            {
                let _ = self.miio.push_event(s, e);
            }
            self.grille_was_open = view.product.grille_open;
        }
        if spent && !self.filter_was_spent {
            let (s, e) = profile.spent;
            let _ = self.miio.push_event(s, e);
        }
        self.door_was_open = view.door_open;
        self.filter_was_spent = spent;
    }

    fn settle(&mut self, ctl: &mut Controller) {
        if let Some((siid, aiid)) = self.miio.action() {
            let result = action_code(self.miio.profile(), ctl, (siid, aiid));
            self.miio.settle_action(result);
            return;
        }
        if !matches!(self.miio.pending(), Pending::Set) {
            return;
        }
        let mut codes = [code::UNKNOWN; BATCH];
        let mut index = 0usize;
        while index < self.miio.set_len() {
            let Some(slot) = codes.get_mut(index) else {
                break;
            };
            if let Some(prop) = self.miio.set_prop(index) {
                *slot = self.code_for(ctl, index, prop);
            }
            index = index.saturating_add(1);
        }
        self.miio.settle_set(&codes);
    }

    /// The quoted value of property `index` of the pending set, whole; `None` otherwise.
    fn text_of(&self, index: usize) -> Option<&[u8]> {
        (self.miio.set_text_index() == index && self.miio.set_text_complete())
            .then(|| self.miio.set_text())
    }

    /// A write of service 91 (MIIO_EXTENSIONS.md §3–§5).
    fn ext16_code(&mut self, ctl: &mut Controller, index: usize, prop: SetProp) -> i32 {
        let piid = prop.piid;
        if !miio_device::ext16_listed(piid) {
            return code::UNKNOWN;
        }
        if !miio_device::ext16_writable(piid) {
            return code::NOT_WRITABLE;
        }
        if piid == 21 {
            return match prop.value {
                Scalar::Int(n) if (0..=i32::from(IDENTIFY_MAX_S)).contains(&n) => {
                    self.identify = u16::try_from(n).ok();
                    code::OK
                }
                _ => code::BAD_VALUE,
            };
        }
        let Some(text) = self.text_of(index).filter(|_| prop.value == Scalar::Text) else {
            return code::BAD_VALUE;
        };
        if piid == 20 {
            return match crate::qr::parse(text) {
                Ok(request) => {
                    self.qr = Some(request);
                    code::OK
                }
                Err(status) => status,
            };
        }
        let mut fields = [None::<i32>; 5];
        let Some(n) = csv(text, &mut fields) else {
            return code::BAD_VALUE;
        };
        let accepted = match (piid, n, fields) {
            (31, 5, [Some(set), Some(rev), Some(gamma), Some(offset), Some(cap)]) => {
                if !self.curve_active {
                    return code::UNKNOWN;
                }
                let (Some(set), Ok(rev), Ok(gamma_x100), Ok(offset), Ok(cap)) = (
                    curve_set(set),
                    u16::try_from(rev),
                    u16::try_from(gamma),
                    i8::try_from(offset),
                    u8::try_from(cap),
                ) else {
                    return code::BAD_VALUE;
                };
                let result = ctl.set_curve(
                    set,
                    rev,
                    purifier_core::CurveParams {
                        gamma_x100,
                        offset,
                        cap,
                    },
                );
                if result.is_ok() {
                    // Also when the set is the same as before.
                    self.miio.owe_curve_report();
                }
                result
            }
            (32, 5, [Some(mode), Some(expect), Some(set), Some(rev), Some(start)]) => {
                if !self.curve_active {
                    return code::UNKNOWN;
                }
                let (Some(mode), Ok(expect), Some(set), Ok(rev), Some(start)) = (
                    mode_from_code(mode),
                    u16::try_from(expect),
                    curve_set(set),
                    u16::try_from(rev),
                    flag(start),
                ) else {
                    return code::BAD_VALUE;
                };
                ctl.set_mode_if(mode, expect, set, rev, start).map(|_| ())
            }
            (33, 3, [Some(expect), power, mode, ..]) => {
                let Ok(expect) = u16::try_from(expect) else {
                    return code::BAD_VALUE;
                };
                let power = match power.map(flag) {
                    Some(None) => return code::BAD_VALUE,
                    other => other.flatten(),
                };
                let mode = match mode.map(mode_from_code) {
                    Some(None) => return code::BAD_VALUE,
                    other => other.flatten(),
                };
                ctl.set_if_gen(expect, power, mode).map(|_| ())
            }
            _ => return code::BAD_VALUE,
        };
        match accepted {
            Ok(()) => code::OK,
            Err(CurveReject::OutOfRange) => code::BAD_VALUE,
            Err(CurveReject::Unsupported) => code::UNKNOWN,
            Err(CurveReject::Stale) => code::STALE,
        }
    }
}

/// Split `a,b,-,c` into `fields`; `-` is `None`. The number of fields, or `None` when a field is
/// not an integer or `-`, or there are more fields than room.
fn csv(text: &[u8], fields: &mut [Option<i32>]) -> Option<usize> {
    let mut n = 0usize;
    for part in text.split(|&b| b == b',') {
        let slot = fields.get_mut(n)?;
        *slot = if part == b"-" {
            None
        } else {
            Some(core::str::from_utf8(part).ok()?.parse::<i32>().ok()?)
        };
        n = n.checked_add(1)?;
    }
    Some(n)
}

const fn curve_set(value: i32) -> Option<CurveSet> {
    match value {
        0 => Some(CurveSet::Auto),
        1 => Some(CurveSet::Sleep),
        _ => None,
    }
}

const fn flag(value: i32) -> Option<bool> {
    match value {
        0 => Some(false),
        1 => Some(true),
        _ => None,
    }
}

/// Four digits for `mcu_version`. The ESP32 copies them into a 4-character field
/// (`main/miot_protocol.h`) and does not use the number for control. Minor and patch,
/// each capped at 99.
fn version_digits(fw: FwVersion) -> [u8; 4] {
    let (minor_hi, minor_lo) = two_digits(fw.minor);
    let (patch_hi, patch_lo) = two_digits(fw.patch);
    [minor_hi, minor_lo, patch_hi, patch_lo]
}

fn two_digits(value: u16) -> (u8, u8) {
    let value = value.min(99);
    let tens = value.checked_div(10).unwrap_or(0);
    let ones = value.checked_rem(10).unwrap_or(0);
    (
        b'0'.saturating_add(u8::try_from(tens).unwrap_or(0)),
        b'0'.saturating_add(u8::try_from(ones).unwrap_or(0)),
    )
}

/// One stock fault number. `main/matter_features.cpp` labels 1 m1_run, 2 m1_stuck,
/// 3 no_sensor, 4 a temperature/humidity fault. The map does not rank them; a latched
/// motor fault wins, then a stall backoff, then the PM sensor, then the TH sensor.
/// Door and the NVM flag are not stock fault numbers.
fn stock_fault(snap: &Snapshot) -> u8 {
    if snap.latched {
        2
    } else if snap.stall_backoff {
        1
    } else if snap.pm_fault {
        3
    } else if snap.th_fault {
        4
    } else {
        0
    }
}

/// MIIO 3:7 is an integer percent (`main/miot_map_3h.c`). The snapshot is 0.1 %RH.
fn humidity_percent(rh_permille: Option<u16>) -> Option<u8> {
    let permille = rh_permille?;
    let rounded = permille.saturating_add(5).checked_div(10)?;
    u8::try_from(rounded.min(100)).ok()
}

/// Actions and properties have independent namespaces, even at the same address.
fn action_code(profile: &Profile, ctl: &mut Controller, id: (u16, u16)) -> i32 {
    let settings = ctl.settings();
    let [power, mode, level] = profile.actions;
    let applied = if Some(id) == power {
        ctl.apply(Request::SetPower(!settings.power)).is_ok()
    } else if Some(id) == mode {
        panel::next_mode_for(ctl)
            .requests()
            .all(|request| ctl.apply(request).is_ok())
    } else if Some(id) == level {
        let next = if settings.fan_level >= 3 {
            1
        } else {
            settings.fan_level.saturating_add(1)
        };
        ctl.apply(Request::SetFanLevel(next)).is_ok()
    } else {
        return code::UNKNOWN;
    };
    if applied { code::OK } else { code::FAILED }
}

fn mapped_code(ctl: &mut Controller, profile: &Profile, prop: SetProp) -> i32 {
    use Field::{Brightness, Buzzer, ChildLock, Favorite, Mode, Power, Preset};
    let Some(field) = profile.field((prop.siid, prop.piid)) else {
        return code::UNKNOWN;
    };
    let request = match (field, prop.value) {
        (Power, Scalar::Bool(on)) => Some(Request::SetPower(on)),
        (Mode, Scalar::Int(n)) => mode_from_code(n).map(Request::SetMode),
        (Preset, Scalar::Int(n)) => u8::try_from(n).ok().map(Request::SetFanLevel),
        (Favorite, Scalar::Int(n)) => u8::try_from(n).ok().map(Request::SetFavoriteLevel),
        (Brightness, Scalar::Int(n)) => u8::try_from(n)
            .ok()
            .filter(|&n| n <= 2)
            .map(|n| Request::SetBrightness(profile.brightness(n))),
        (Buzzer, Scalar::Bool(on)) => Some(Request::SetBuzzer(on)),
        (ChildLock, Scalar::Bool(on)) => Some(Request::SetChildLock(on)),
        (Power | Mode | Preset | Favorite | Brightness | Buzzer | ChildLock, _) => None,
        _ => return code::NOT_WRITABLE,
    };
    request.map_or(code::BAD_VALUE, |r| apply_code(ctl, r, code::BAD_VALUE))
}

/// Writes of 4 and 4 Pro to the favorite speed and the manual level.
#[cfg(feature = "product-io")]
fn speed_code(ctl: &mut Controller, extra: Extra, value: Scalar) -> i32 {
    let Scalar::Int(n) = value else {
        return code::BAD_VALUE;
    };
    let request = match extra {
        Extra::FavoriteRpm => u16::try_from(n).ok().map(Request::SetFavoriteRpm),
        Extra::FavoriteLevel => u8::try_from(n).ok().map(Request::SetFavoriteLevel),
        _ => u8::try_from(n).ok().map(Request::SetFanLevel),
    };
    let result = request.map_or(code::BAD_VALUE, |r| apply_code(ctl, r, code::BAD_VALUE));
    if result == code::OK && matches!(extra, Extra::SpeedBand | Extra::ManualLevel) {
        return apply_code(ctl, Request::SetMode(Mode::Manual), code::FAILED);
    }
    result
}

/// Longest identify 91:21 accepts, in seconds.
pub const IDENTIFY_MAX_S: u16 = 600;

/// Largest value of MIIO 13:9 (AQI update heartbeat) the schema allows.
const AQI_HEARTBEAT_MAX: i32 = 65_534;

/// MIIO 6:1 counts down (0 brightest, 2 off); the settings count up (2 bright, 0 off).
const fn miio_brightness(level: u8) -> u8 {
    purifier_core::BRIGHTNESS_MAX.saturating_sub(level)
}

/// Result of switching on with an open contact. Positive, unlike every error.
#[cfg(feature = "product-io")]
const OPEN: i32 = 1;

impl Front {
    /// Fault number of a missing filter, the last in rank.
    const fn missing_filter(&self) -> u8 {
        #[cfg(feature = "product-io")]
        if self.product.filter_missing {
            return 4;
        }
        0
    }

    fn view_of(&self, settings: Settings, snap: Snapshot) -> View {
        let particles = snap.particles;
        let mut ext_caps = caps::PAIRING_CODE | caps::WINDOW_INDICATOR | caps::IDENTIFY;
        if self.curve_active {
            ext_caps |= caps::CURVES;
        }
        if particles.pm1.is_some() || particles.pm10.is_some() {
            ext_caps |= caps::PM1_PM10;
        }
        if particles.fan.is_some() {
            ext_caps |= caps::SENSOR_FAN;
        }
        if particles.serial.is_some() {
            ext_caps |= caps::SENSOR_SERIAL;
        }
        let fw = self.identity.fw;
        let mut faults = fault_mask(&snap);
        if cfg!(feature = "mutant-th-fault-dropped") {
            faults &= !crate::fault::TH_SENSOR;
        }
        if cfg!(feature = "mutant-nvm-fault-dropped") {
            faults &= !crate::fault::NVM;
        }
        let ext16 = Ext16 {
            caps: ext_caps,
            faults,
            image: self.identity.image,
            version: (fw.major, fw.minor, fw.patch, fw.build),
            uid: self.identity.uid,
            last_stop: self.identity.last_stop.unwrap_or(LastStop {
                cause: self.reboot_cause,
                note: None,
            }),
            pm1: particles.pm1,
            pm10: particles.pm10,
            sensor_fan: particles.fan,
            sensor_serial: particles.serial,
            sensor_kind: particles.kind,
            curve: snap.curve.map(|c| c.fields),
        };
        let bands = self.stock.map_or(stock::STOCK_BANDS, |s| s.bands());
        let ext = Ext {
            filter_max_h: self.stock.map(|s| s.filter_max_h),
            filter_use_h: snap.filter.map(|life| u32::from(life.used_hours)),
            speeds: self.stock.map(|s| s.speeds),
            favorite_index: self.stock.map(|s| s.favorite_index()),
            use_time_s: self.stock.map(|s| s.use_time_s),
            purify_volume: self.stock.map(|s| s.purify_volume),
            aqi_sum: self.stock.map(|s| s.aqi_sum),
            aqi_samples: self.stock.map(|s| s.aqi_samples),
            aqi_bands: Some(bands),
            aqi_level: snap.pm25.map(|pm| stock::aqi_band(pm, bands)),
            aqi_heartbeat: self.aqi_heartbeat,
            tag_uid: snap.filter_tag.map(|tag| tag.uid),
            tag_pages: snap.filter_tag.and_then(|tag| tag.pages),
            app_extra: self.stock.map(|s| s.app_extra),
            country: self.stock.map(|s| s.country),
            channel: 0,
            cola: self.stock.map(|s| s.cola),
            reboot_cause: self.reboot_cause,
            hw_version: self.stock.map(|s| s.hw_version),
            i2c_errors: self.stock.map(|s| s.i2c_errors),
            temp_unit: self.stock.map(|s| s.temp_unit),
        };
        View {
            #[cfg(feature = "product-io")]
            product: self.product,
            power: settings.power,
            mode: mode_code(settings.mode),
            preset: settings.fan_level,
            favorite: settings.favorite_level,
            pm25: snap.pm25,
            pm25_wide: self.miio.armed(),
            humidity: humidity_percent(snap.rh),
            temp_deci: snap.temp,
            fault: if self.miio.profile().stalled.is_some() {
                if snap.pm_fault {
                    1
                } else if snap.th_fault {
                    2
                } else {
                    self.missing_filter()
                }
            } else {
                stock_fault(&snap)
            },
            filter_life: snap.filter.map(|life| life.life_pct),
            filter_hours: snap
                .filter
                .map(|life| life.used_hours.min(self.miio.profile().hours_limit)),
            child_lock: settings.child_lock,
            brightness: self.miio.profile().brightness(settings.brightness),
            buzzer: settings.buzzer,
            motor_rpm: snap.motor.map(|motor| motor.rpm),
            motor_set_rpm: snap.motor.map(|motor| motor.target_rpm),
            door_open: snap.door_open,
            ext,
            ext16,
        }
    }

    /// One property of a `set_properties`, with the v17 checks and result codes (the SET
    /// table at RAM `0x20014704`).
    fn code_for(&mut self, ctl: &mut Controller, index: usize, prop: SetProp) -> i32 {
        let siid = prop.siid;
        if siid == miio_device::EXT_SIID {
            return self.ext16_code(ctl, index, prop);
        }
        let profile = self.miio.profile();
        if let Properties::Mapped(..) = profile.properties {
            #[cfg(feature = "product-io")]
            if self.product.power_refused
                && profile.field((siid, prop.piid)) == Some(Field::Power)
                && prop.value == Scalar::Bool(true)
            {
                return OPEN;
            }
            #[cfg(feature = "product-io")]
            if let Some(Field::Product(extra)) = profile.field((siid, prop.piid)) {
                return match extra {
                    Extra::FavoriteRpm
                    | Extra::FavoriteLevel
                    | Extra::SpeedBand
                    | Extra::ManualLevel => speed_code(ctl, extra, prop.value),
                    _ => self.product.write(extra, prop.value),
                };
            }
            return mapped_code(ctl, profile, prop);
        }
        self.mb3_code(ctl, index, prop)
    }

    fn mb3_code(&mut self, ctl: &mut Controller, index: usize, prop: SetProp) -> i32 {
        let (siid, piid) = (prop.siid, prop.piid);
        match (siid, piid, prop.value) {
            // 3:6 is in the stock set table with no handler.
            (3, 6, _) => code::NOT_WRITABLE,
            // 13:9: the ESP32 writes 60 every 60 s as a keep-alive. Stored for the GET; the
            // sensor is read on its own schedule.
            (13, 9, Scalar::Int(value)) => {
                if (0..=AQI_HEARTBEAT_MAX).contains(&value) {
                    self.aqi_heartbeat = value;
                    code::OK
                } else {
                    code::BAD_VALUE
                }
            }
            // 6:6 switches the display (v17 `0x08011EB0`): off keeps the brightness and turns
            // the display off; on gives back the kept brightness when the display is off.
            (6, 6, Scalar::Bool(on)) => {
                let now = ctl.settings().brightness;
                let target = if on {
                    if now == 0 {
                        self.saved_brightness
                            .take()
                            .unwrap_or(purifier_core::BRIGHTNESS_MAX)
                    } else {
                        now
                    }
                } else {
                    if now != 0 {
                        self.saved_brightness = Some(now);
                    }
                    0
                };
                apply_code(ctl, Request::SetBrightness(target), code::FAILED)
            }
            // 10:8 sets the motor speed directly in v17 (`0x08012044`): the fan runs at it
            // until the next power or mode change.
            (10, 8, Scalar::Int(value)) => {
                if stock::SPEED_RPM.contains(&value) {
                    self.motor_set = Some(value.unsigned_abs());
                    code::OK
                } else {
                    code::BAD_VALUE
                }
            }
            // 15:4 (v17 `0x0801253C`): the string fills the two 16-byte cola fields.
            (15, 4, Scalar::Text) => {
                // As v17: at most the two fields, a longer value is cut.
                let mut cola = [0u8; 32];
                if self.miio.set_text_index() == index {
                    for (dst, src) in cola.iter_mut().zip(self.miio.set_text()) {
                        *dst = *src;
                    }
                }
                let Some(stock) = self.stock.as_mut() else {
                    return code::FAILED;
                };
                stock.cola = cola;
                self.stock_changed = true;
                code::OK
            }
            (9, 1 | 2, _) | (10, 2 | 3 | 5..=7, _) | (13, 6, _) | (15, 1 | 11 | 12, _) => {
                self.stock_code(ctl, siid, piid, prop.value)
            }
            (10, 10, Scalar::Int(value)) => {
                let Ok(level) = u8::try_from(value) else {
                    return code::BAD_VALUE;
                };
                let result = apply_code(ctl, Request::SetFavoriteLevel(level), code::BAD_VALUE);
                if result == code::OK
                    && let (Some(stock), Some(&rpm)) = (
                        self.stock.as_mut(),
                        stock::FAVORITE_RPM.get(usize::from(level)),
                    )
                {
                    // v17 `0x08018890`: the favorite speed becomes the listed speed.
                    stock.speeds[stock::SPEED_FAVORITE] = rpm;
                    self.stock_changed = true;
                }
                result
            }
            _ if !writable(siid, piid) => code::UNKNOWN,
            _ => match request_of(prop) {
                Some(request) => apply_code(ctl, request, code::BAD_VALUE),
                None => code::BAD_VALUE,
            },
        }
    }

    /// The EEPROM-backed properties. Without a recognised image they fail (-4004).
    fn stock_code(&mut self, ctl: &mut Controller, siid: u16, piid: u16, value: Scalar) -> i32 {
        let Scalar::Int(value) = value else {
            return code::BAD_VALUE;
        };
        let tag_present = self.tag_present;
        let Some(stock) = self.stock.as_mut() else {
            return code::FAILED;
        };
        match (siid, piid) {
            (9, 1) if stock::FILTER_MAX_H.contains(&value) => {
                stock.filter_max_h = value.unsigned_abs();
            }
            // 9:2 sets the filter use in hours (v17 `0x0801223C`): up to the lifetime, and
            // only with a tag to write it to.
            (9, 2) => {
                if value < 0 || value.unsigned_abs() > stock.filter_max_h {
                    return code::BAD_VALUE;
                }
                if !tag_present {
                    return code::NOT_WRITABLE;
                }
                self.filter_use_set = Some(value.unsigned_abs().saturating_mul(3600));
                return code::OK;
            }
            (10, piid) if stock::SPEED_RPM.contains(&value) => {
                let Some(slot) = usize::from(piid)
                    .checked_sub(1)
                    .and_then(|i| stock.speeds.get_mut(i))
                else {
                    return code::UNKNOWN;
                };
                *slot = value.unsigned_abs();
                if usize::from(piid) == stock::SPEED_FAVORITE + 1
                    && let Some(level) = stock::favorite_index(value.unsigned_abs())
                {
                    // A listed speed is also that favorite level.
                    let _ = ctl.apply(Request::SetFavoriteLevel(level));
                }
            }
            (13, 6) if Stock::aqi_good_ok(value) => stock.aqi_good = value.unsigned_abs(),
            (15, 1) => stock.app_extra = value,
            (15, 11) => stock.country = value,
            // v17 `0x08019198`: 0 or 1, taken only while the country is 1.
            (15, 12) if value == 0 || value == 1 => {
                if stock.country != 1 {
                    return code::OK;
                }
                stock.temp_unit = value;
            }
            _ => return code::BAD_VALUE,
        }
        self.stock_changed = true;
        code::OK
    }
}

fn apply_code(ctl: &mut Controller, request: Request, refused: i32) -> i32 {
    if ctl.apply(request).is_ok() {
        code::OK
    } else {
        refused
    }
}

/// Properties this device writes through [`request_of`].
fn writable(siid: u16, piid: u16) -> bool {
    matches!((siid, piid), (2, 2 | 4 | 5) | (5, 1) | (6, 1) | (7, 1))
}

fn request_of(prop: SetProp) -> Option<Request> {
    match (prop.siid, prop.piid, prop.value) {
        (2, 2, Scalar::Bool(value)) => Some(Request::SetPower(value)),
        (2, 5, Scalar::Int(value)) => mode_from_code(value).map(Request::SetMode),
        (2, 4, Scalar::Int(value)) => u8::try_from(value)
            .ok()
            .map(|level| {
                if cfg!(feature = "mutant-level-unchecked") {
                    level.min(3)
                } else {
                    level
                }
            })
            .map(Request::SetFanLevel),
        (5, 1, Scalar::Bool(value)) => Some(Request::SetBuzzer(value)),
        (6, 1, Scalar::Int(value)) => u8::try_from(value)
            .ok()
            .filter(|level| *level <= purifier_core::BRIGHTNESS_MAX)
            .map(|level| Request::SetBrightness(miio_brightness(level))),
        (7, 1, Scalar::Bool(value)) => Some(Request::SetChildLock(value)),
        _ => None,
    }
}
