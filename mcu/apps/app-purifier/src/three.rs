//! The 3H. It keeps the memory layout, the calibrated speeds and the gestures of its
//! original, so it has an appliance of its own beside [`crate::Appliance`]. The main loop,
//! the drivers, the link and the reader of the filter's tag are those of the others.
pub mod nv;
mod speeds;

use crate::{Outputs, TagUser};
use board_3h as board;
use core::num::{NonZeroU16, NonZeroU32};
use eeprom_3h::Cell;
use link_service::{Commission, Front, Identity, Motor, NetState, QrRequest, Snapshot};
use nv::Words;
use product_inputs::{Model, Particles, Reading, Sample};
use purifier_core::{
    BRIGHTNESS_MAX, Controller, Door, Drive, Instant, Mode, MotorParams, Request, RpmMeter,
    Settings, SpeedTable, StallState, Standstill, Wear, WearBands, curve, door::DoorFilter, panel,
    profile::Rpm,
};
use purifier_profiles::tone::Tone;
use purifier_runtime::{Cycle, Effects, Inputs, Supervisor};
use purifier_sensors::{
    filter::{Accounting, accept_replacement_or_newer},
    rfid::TagRead,
};
use ui_3h::{
    Edge, NetUi, Note, Overlay, Status, Ui,
    input::{Effect, Key, Panel},
    screens::{BrightnessView, Functions, ModeView, TempUnit},
};

/// Running seconds between two entries in the memory and on the tag.
const SAVE_PASSES: u32 = 300;
/// The door counts as closed after so long. A pass of the main loop is much shorter than
/// the gap between two looks at it that starts this again.
const CLOSED_MS: NonZeroU32 = board::DOOR_CLOSE_STABLE_MS;
const GAP_MS: NonZeroU32 = NonZeroU32::new(120).unwrap();

const STOCK_BANDS: WearBands = match WearBands::from_thresholds(board::STOCK_PM25_BANDS) {
    Some(bands) => bands,
    None => panic!("stock PM2.5 bands"),
};

/// What a pass decided.
pub struct Decision {
    /// Apply only this supervised speed to the timer.
    pub speed: Option<Rpm>,
    /// For the host and the panel.
    pub snapshot: Snapshot,
    /// The other outputs.
    pub outputs: Outputs,
}

/// Single owner of the link, the settings, the sensors and the motor's safety.
pub struct Three {
    /// UART session and negotiated capabilities.
    pub link: Front,
    /// The panel and the UART both issue requests to this controller.
    pub ctl: Controller,
    /// The memory. Its owner reads and writes it.
    pub words: Words,
    motor: Option<MotorParams>,
    cycle: Cycle,
    pm: Particles,
    latest: Option<(u64, Sample)>,
    extra: link_service::Particles,
    climate: Option<(u64, Reading)>,
    safety: purifier_core::Supervisor,
    door: DoorFilter,
    levels: Supervisor,
    meter: RpmMeter,
    rpm: Option<u16>,
    standstill: Standstill,
    speed: Option<NonZeroU16>,
    demand: u16,
    previous_pulses: u32,
    settled: bool,
    storage_fault: bool,
    filter: Option<Accounting<SAVE_PASSES>>,
    next_second: u64,
    tag: Option<TagRead>,
    write_tag: bool,
    rescan: bool,
    favorite_seen: u8,
    persisted: Option<Settings>,
    was_powered: bool,
    door_was_open: bool,
    keys: Panel,
    chirp: Option<Tone>,
    clear_fault: bool,
}

impl Three {
    /// A stopped controller. `latched`: the motor was latched before a restart.
    #[must_use]
    pub fn new(identity: Identity, now: u64, latched: bool) -> Self {
        let motor = MotorParams::new(board::motor_params()).ok();
        let table = motor.and_then(|motor| SpeedTable::new(board::speed_table(), motor));
        let mut safety = purifier_core::Supervisor::new(motor);
        if latched {
            safety.latch();
        }
        let settings = board::boot_settings();
        Self {
            link: Front::new(identity, now),
            ctl: Controller::new(settings, table),
            words: Words::default(),
            motor,
            cycle: Cycle::new(
                now,
                motor,
                NonZeroU16::new(board::RPM_PER_HZ).unwrap(),
                board::PM_STALE_MS,
                board::TH_STALE_MS,
            ),
            pm: Particles::new(Model::Mb3),
            latest: None,
            extra: link_service::Particles::default(),
            climate: None,
            safety,
            door: DoorFilter::new(CLOSED_MS, GAP_MS),
            levels: Supervisor::default(),
            meter: RpmMeter::new(board::TACH_PULSES_PER_REV),
            rpm: None,
            standstill: Standstill::new(board::STANDSTILL_QUIET_MS),
            speed: None,
            demand: 0,
            previous_pulses: 0,
            settled: false,
            storage_fault: false,
            filter: None,
            next_second: 0,
            tag: None,
            write_tag: false,
            rescan: false,
            favorite_seen: settings.favorite_level,
            persisted: None,
            was_powered: settings.power,
            door_was_open: false,
            keys: Panel::new(),
            chirp: None,
            clear_fault: false,
        }
    }

    /// The memory was read, `image`, or cannot be. The motor waits for this: a stored Off
    /// must not run it.
    pub fn restore(&mut self, image: Option<&[u8; nv::LEN]>) {
        if core::mem::replace(&mut self.settled, true) {
            return;
        }
        if !image.is_some_and(|image| self.words.take(image)) {
            self.storage_fault = true;
            return;
        }
        if let Some(stock) = self.load_stock() {
            self.restore_settings(&stock);
            self.apply_speeds(&stock);
            self.favorite_seen = self.ctl.settings().favorite_level;
            self.link.set_stock(Some(stock));
        }
        if let Some((used, max)) = self
            .words
            .value(Cell::FILTER_USE)
            .zip(self.words.value(Cell::FILTER_MAX))
        {
            self.filter = Some(Accounting::from_stored(used, max));
        }
    }

    /// Whether the motor is latched, for the next start.
    #[must_use]
    pub const fn latched(&self) -> bool {
        self.levels.now.latched
    }

    /// Process a complete or fragmented MIIO line.
    pub fn receive(&mut self, now: u64, bytes: &[u8]) {
        self.link.on_bytes(now, bytes, &mut self.ctl);
    }

    /// Timestamp at checksum completion, independently of host polling.
    pub fn particle_byte(&mut self, now: u64, byte: u8) {
        if let Some(value) = self.pm.push(byte) {
            self.extra.pm1 = value.pm1;
            self.extra.pm10 = value.pm10;
            self.extra.fan = value.fan;
            self.latest = Some((now, value));
        }
    }

    /// A failed transaction leaves the previous sample to expire.
    pub fn climate(&mut self, now: u64, reading: Reading) {
        self.climate = Some((now, reading));
    }

    /// The climate sensor's bus failed, after it had worked or at the start.
    pub fn bus_failed(&mut self) {
        self.words.add(Cell::I2C_ERRORS, 1);
    }

    fn drive(&mut self, now: Instant, contacts: u8, pulses: u32) -> StallState {
        let door = self.door.sample(now, contacts != 0);
        if let Some(rpm) = self.meter.add(now.as_millis(), pulses) {
            self.rpm = Some(rpm);
        }
        self.safety.request(self.demand);
        if core::mem::take(&mut self.clear_fault) {
            self.safety.clear_fault();
        }
        let out = self.safety.step(
            now,
            purifier_core::Inputs {
                door,
                tach_pulses: pulses,
            },
        );
        self.speed = match out.drive {
            Drive::Run(hz) => Some(hz),
            Drive::Stop => None,
        };
        let levels = link_service::SupervisorLevels {
            door_open: door == Door::Open,
            stall_backoff: matches!(out.stall, StallState::Backoff { .. }),
            latched: out.stall == StallState::Latched,
        };
        self.levels = Supervisor {
            now: levels,
            seen: levels,
        };
        out.stall
    }

    /// Apply a mask of open contacts and the cumulative tach counter.
    pub fn step(&mut self, now_ms: u64, contacts: u8, total: u32) -> Decision {
        let now = Instant::from_millis(now_ms);
        let pulses = total.wrapping_sub(self.previous_pulses);
        self.previous_pulses = total;
        let line = self.pm.line(now_ms);
        self.extra.serial = self.pm.serial();
        self.extra.kind = self.pm.kind().map(drv_pms::Kind::header);
        self.drive(now, contacts, pulses);
        let reading = self.latest.take().map(|(at, v)| (at, v.pm25));
        let Effects {
            hz,
            pm,
            th,
            pm_fault,
            th_fault,
            curve_out,
            led,
            duty,
        } = self.cycle.step(
            Inputs {
                now_ms,
                nv_handed_over: self.settled,
                supervisor: self.levels,
                pm: reading,
                climate: self
                    .climate
                    .take()
                    .map(|(at, r)| (at, (r.temp_decic, r.rh_permille))),
            },
            &mut self.ctl,
            &mut self.link,
        );
        self.demand = hz;
        let standstill = self.standstill.step(now, self.speed.is_some(), pulses);
        self.link.observe_standstill(now_ms, standstill);
        if now_ms >= self.next_second {
            self.next_second = now_ms.saturating_add(1000);
            self.wear(pm);
        }
        self.persist();
        let now_levels = self.levels.now;
        if now_levels.door_open != self.door_was_open {
            // A filter may have been changed: read its tag again.
            self.rescan |= !now_levels.door_open;
        }
        let rpm = |hz: NonZeroU16| hz.get().saturating_mul(board::RPM_PER_HZ);
        let snapshot = Snapshot {
            filter: self.filter.as_ref().map(Accounting::life),
            temp: th.map(|v| v.0),
            rh: th.map(|v| v.1),
            th_fault,
            nvm_fault: self.storage_fault,
            standstill,
            door_open: now_levels.door_open,
            stall_backoff: now_levels.stall_backoff,
            latched: now_levels.latched,
            pm25: pm,
            pm_fault,
            curve: Some(link_service::curve_state(&self.ctl, curve_out)),
            motor: self.rpm.map(|measured| Motor {
                rpm: measured,
                target_rpm: self.speed.map_or(0, rpm),
            }),
            filter_tag: self.tag.map(|tag| link_service::FilterTag {
                uid: tag.uid,
                pages: tag.pages,
            }),
            // Only with a fresh PM2.5: the other values come from the same frames.
            particles: if pm.is_some() {
                self.extra
            } else {
                self.extra.stale()
            },
        };
        let mut outputs = Outputs {
            sensor: line.hold.unwrap_or(true),
            ask: line.send,
            tone: if self.link.take_update_silence() {
                Some(Tone::Update)
            } else {
                self.chirp.take().filter(|_| !self.link.update_hold())
            },
            ..Outputs::default()
        };
        if let Some(lamp) = led.and_then(|led| outputs.lights.get_mut(usize::from(led))) {
            *lamp = duty;
        }
        Decision {
            speed: self.speed.and_then(|hz| Rpm::new(rpm(hz))),
            snapshot,
            outputs,
        }
    }

    /// A second of the filter. Only a turning fan wears it, bad air faster.
    fn wear(&mut self, pm25: Option<u16>) {
        let Some(filter) = &mut self.filter else {
            return;
        };
        let [_, b1, b2, b3, b4, b5] = curve::anchor_x(self.words.value(Cell::AQI_GOOD));
        let bands = WearBands::from_thresholds([b1, b2, b3, b4, b5]).unwrap_or(STOCK_BANDS);
        let wear = bands.classify(self.speed.is_some(), pm25);
        let demand = u32::from(self.demand);
        if let Some(stats) = filter.tick(
            wear.map(Wear::half_seconds),
            pm25,
            demand,
            speeds::cleaned_air,
        ) {
            self.words.add(Cell::USE_TIME, stats.running_s);
            self.words.add(Cell::PURIFY_VOLUME, stats.volume);
            self.words.add(Cell::AQI_SUM, stats.aqi);
            self.words.add(Cell::AQI_SAMPLES, 1);
            self.words.want(Cell::FILTER_USE, filter.stored_use());
            self.write_tag = true;
        }
    }

    /// The use of the filter is set from outside: the memory and the tag get it now.
    fn set_use(&mut self, used: u32) {
        if let Some(filter) = &mut self.filter {
            filter.set_use(used);
            self.words.want(Cell::FILTER_USE, used);
            self.write_tag = true;
        }
    }

    /// Run the gestures and draw into `ui` what the link asked for. The status is what the
    /// screen has to show.
    pub fn panel(
        &mut self,
        now: u64,
        snap: &Snapshot,
        edges: impl Iterator<Item = Edge<Key>>,
        ui: &mut Ui,
    ) -> Status {
        match self.link.take_qr() {
            // The link checked the request with the same encoder, so this does not fail.
            Some(QrRequest::Show(show)) => {
                let _ = ui.show_qr(show.payload(), show.manual(), show.timeout_s.into(), now);
            }
            Some(QrRequest::Window(seconds)) => ui.show_window(seconds.into(), now),
            Some(QrRequest::Hide) => ui.hide_qr(),
            None => {}
        }
        if let Some(seconds) = self.link.take_identify() {
            // A request to be found beeps even with the buzzer off.
            if seconds > 0 {
                self.chirp = Some(Tone::Key);
            }
            ui.identify(seconds.into(), now);
        }
        if let Some(Commission::Refused) = self.link.take_commissioning() {
            ui.show(Overlay::Note(Note::NoControllerSlot), now);
        }
        if snap.door_open != self.door_was_open {
            self.door_was_open = snap.door_open;
            ui.input(now);
        }
        let power = self.ctl.settings().power;
        if power
            && !core::mem::replace(&mut self.was_powered, power)
            && let Some(life) = snap.filter
        {
            ui.show(Overlay::Note(Note::FilterLife(life.life_pct)), now);
        }
        self.was_powered = power;
        let status = self.status(now, snap);
        let mut wanted = [None; 8];
        let mut places = wanted.iter_mut();
        self.keys.dispatch(ui, &status, edges, now, |effect| {
            if let Some(place) = places.next() {
                *place = Some(effect);
            }
        });
        for effect in wanted.into_iter().flatten() {
            // The panel ignores keys during an update.
            if !self.link.update_hold() {
                self.apply(effect, now);
            }
        }
        status
    }

    /// Whether a gesture is under way, which the screen follows more closely.
    #[must_use]
    pub const fn busy(&self) -> bool {
        self.keys.busy()
    }

    fn requests(&mut self, requests: impl IntoIterator<Item = Request>) {
        for request in requests {
            let _ = self.ctl.apply(request);
        }
    }

    fn apply(&mut self, effect: Effect, now: u64) {
        match effect {
            Effect::Chirp | Effect::Beep => {
                if self.ctl.settings().buzzer {
                    self.chirp = Some(Tone::Key);
                }
            }
            Effect::NextMode => self.requests(panel::next_mode_for(&self.ctl).requests()),
            Effect::LockedTouch => self.link.child_lock_trigger(),
            Effect::NextBrightness => {
                self.requests(panel::next_brightness(self.ctl.settings()).requests());
            }
            Effect::SetPower(on) => self.requests([Request::SetPower(on)]),
            Effect::SetSound(on) => self.requests([Request::SetBuzzer(on)]),
            Effect::MatterCode => {
                self.link.request_commissioning();
            }
            Effect::Pairing { unlock } => {
                if unlock {
                    self.requests([Request::SetChildLock(false)]);
                }
                self.link.request_commissioning();
            }
            Effect::NetworkReset { unlock } => {
                if unlock {
                    self.requests([Request::SetChildLock(false)]);
                }
                // Our ESP32 takes it for a factory reset, and it may not have asked for
                // 91:1 yet.
                if self.link.plain_host(now) {
                    self.link.request_restore();
                }
            }
            Effect::Unlock => self.requests([Request::SetChildLock(false)]),
            Effect::FactoryReset => {
                let d = board::boot_settings();
                self.requests([
                    Request::SetChildLock(d.child_lock),
                    Request::SetMode(d.mode),
                    Request::SetFanLevel(d.fan_level),
                    Request::SetFavoriteLevel(d.favorite_level),
                    Request::SetBuzzer(d.buzzer),
                    Request::SetBrightness(d.brightness),
                    Request::SetPower(d.power),
                ]);
                self.link.request_restore();
            }
            Effect::ResetFilter => {
                if let Some(filter) = &mut self.filter {
                    filter.reset();
                }
                self.set_use(0);
            }
            Effect::RestartFan => self.clear_fault = true,
        }
    }

    fn status(&self, now: u64, snap: &Snapshot) -> Status {
        let settings = self.ctl.settings();
        // MIIO 15:12, kept in the memory: 1 shows Fahrenheit.
        let temp_unit = if self.link.stock().is_some_and(|s| s.temp_unit == 1) {
            TempUnit::Fahrenheit
        } else {
            TempUnit::Celsius
        };
        let net = match self.link.network() {
            // `stop`: the ESP32 turned its network off.
            None | Some(NetState::Stop) => NetUi::Unknown,
            Some(NetState::Unprov) => NetUi::Unprovisioned,
            Some(NetState::Uap) => NetUi::Commissioning,
            Some(NetState::Offline) => NetUi::Connecting,
            Some(NetState::Local) => NetUi::Local,
            Some(NetState::Cloud) => NetUi::Online,
            Some(NetState::Updating) => NetUi::Updating,
        };
        Status {
            powered: settings.power,
            mode: match settings.mode {
                Mode::Auto => ModeView::Auto,
                Mode::Sleep => ModeView::Sleep,
                Mode::Favorite => ModeView::Favorite(settings.favorite_level),
                Mode::Manual => ModeView::Level(settings.fan_level),
            },
            pm25: snap.pm25,
            temp: snap.temp.map(|t| temp_unit.from_tenths_c(t)),
            temp_unit,
            rh: snap
                .rh
                .map(|r| u8::try_from(r.saturating_add(5) / 10).map_or(100, |r| r.min(100))),
            net,
            child_lock: settings.child_lock,
            door_open: snap.door_open,
            cover_open: false,
            functions: Functions::default(),
            second: None,
            // The original numbers the stopped-fan fault 1.
            fault: snap.latched.then_some(1),
            // The MCU's own update has no percentage, the ESP32's shows the highest reached.
            update: if self.link.update_hold() {
                Some(None)
            } else if net == NetUi::Updating {
                Some(self.link.update_progress().shown())
            } else {
                None
            },
            brightness: match settings.brightness {
                0 => BrightnessView::Off,
                1 => BrightnessView::Dim,
                _ => BrightnessView::Bright,
            },
            sound: settings.buzzer,
            matter: self.link.extended(),
            original: self.link.plain_host(now),
        }
    }
}

impl TagUser for Three {
    fn tag_read(&mut self, uid: [u8; 7], use_s: u32) -> bool {
        let known = self
            .words
            .value(Cell::FILTER_UID_LO)
            .zip(self.words.value(Cell::FILTER_UID_HI))
            .and_then(|(low, high)| eeprom_3h::filter_uid([low, high]));
        let tag = TagRead {
            uid,
            use_s: Some(use_s),
            pages: self.tag.filter(|t| t.uid == uid).and_then(|t| t.pages),
        };
        self.tag = Some(tag);
        let Some(filter) = &mut self.filter else {
            return false;
        };
        if let Some(decision) = filter.reconcile(tag, known, accept_replacement_or_newer) {
            if decision.adopted {
                self.words.want(Cell::FILTER_USE, filter.stored_use());
            }
            let [low, high] = eeprom_3h::uid_words(uid);
            self.words.want(Cell::FILTER_UID_LO, low);
            self.words.want(Cell::FILTER_UID_HI, high);
        }
        self.write_tag && filter.stored_use() != use_s
    }
    fn tag_unnamed(&self) -> bool {
        self.tag.is_some_and(|tag| tag.pages.is_none())
    }
    fn tag_pages(&mut self, pages: [u8; 16]) {
        if let Some(tag) = &mut self.tag {
            tag.pages = Some(pages);
        }
    }
    /// The last tag stands until another one is read, as with the original.
    fn tag_missing(&mut self) {}
    fn tag_present(&mut self, _present: bool) {}
    fn filter_use(&self) -> u32 {
        self.filter.as_ref().map_or(0, Accounting::stored_use)
    }
    fn tag_written(&mut self) {
        self.write_tag = false;
    }
    fn take_scan(&mut self) -> bool {
        core::mem::take(&mut self.rescan) || self.write_tag
    }
    fn tag_known(&self) -> bool {
        self.tag.is_some()
    }
}

/// Brightness as the original counts it, 0 bright.
const fn inverted(brightness: u8) -> u32 {
    BRIGHTNESS_MAX.saturating_sub(brightness) as u32
}
