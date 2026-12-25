//! Device side of the stock MIIO UART.
//!
//! The MCU polls with `get_down` and answers the property set in `main/miot_map_3h.c`, with
//! the stock v17 grammar and result codes so the stock ESP32 works too
//! (`docs/MIIO_PARITY.md`).
//! Our extensions live in MIIO service 91 (`docs/MIIO_EXTENSIONS.md`); nothing of it goes out
//! before the host has read 91:1 (the extension is *armed*).
//!
//! No allocation. No function panics on input. A byte stream that is not MIIO is discarded
//! and does not change the [`View`] the caller supplies.
#![no_std]
#![forbid(unsafe_code)]

mod line;
mod mb3;
pub mod profile;
use profile::{Profile, Properties, Startup};
mod progress;
mod text;

use line::Parsed;
pub use progress::UpdateProgress;
use text::Writer;

/// Bytes of text before the CR. Same limit as `MIOT_LINE_MAX`.
pub const LINE_MAX: usize = 511;
/// `get_down` period while no reply is outstanding. This firmware's poll, not a stock measurement.
pub const POLL_MS: u64 = 200;
/// Outstanding reply other than the offer. Matches the ESP partial-line discard in
/// `miot_protocol_tick` (`main/miot_protocol.c`), so a missing CR cannot stall polling.
pub const REPLY_MS: u64 = 1000;
/// Pause before an identity line (`model`, `ble_config`, `mcu_version`) is sent again after a
/// reply other than `ok`. The stock MCU repeats `model` at this cadence until it is acknowledged.
pub const IDENTITY_RETRY_MS: u64 = 300;
/// The extension is disarmed after this long without an answer to `get_down` (`MIIO_EXTENSIONS.md` §2).
pub const PEER_LOST_MS: u64 = 3000;
/// Sends of the commissioning request (`event_occured 91 1`) before it is given up.
pub const COMMISSION_TRIES: u8 = 3;
/// Shortest interval between two service 91 reports.
pub const SERVICE91_REPORT_MIN_MS: u64 = 200;
/// A report the host answered with `error` is not sent again before this.
pub const REPORT_RETRY_MS: u64 = 5_000;
/// Fields of the curve state, 91:30.
pub const CURVE_FIELDS: usize = 16;

/// The `MIoT` service of our extensions (`docs/MIIO_EXTENSIONS.md`): 91, away from the services
/// stock devices use.
pub const EXT_SIID: u16 = 91;
/// Fields of 91:30 that change on their own and are read by GET, not reported.
const CURVE_RUNNING: usize = 3;

/// A host with the extension reads 91:1 long before this.
pub const PLAIN_HOST_MS: u64 = 30_000;
/// A host that starts again leaves polls unanswered for at least this long.
const HOST_GAP_MS: u64 = 1000;
/// Sends of a `restore` before giving up without an `ok`.
pub const RESTORE_TRIES: u8 = 3;

/// BLE product id the stock MCU announces with `ble_config set` after `model`.
pub const BLE_PRODUCT: u16 = 1182;
/// Properties in one `get_properties` or `set_properties`: the stock MCU's loop limit (32).
pub const BATCH: usize = 32;
/// Events waiting for the ESP32's `ok`.
pub const EVENT_QUEUE: usize = 4;
/// Sends of one event before it is dropped without an `ok`.
pub const EVENT_TRIES: u8 = 3;
/// Bytes of a quoted `set_properties` value kept for the caller (91:20, the pairing code, is the
/// longest).
pub const TEXT_MAX: usize = 96;
/// First `net` and `time posix` queries after an entry into MIIO. They go out between polls.
pub const QUERY_FIRST_MS: u64 = 5_000;
/// Period of the `time posix` query once the ESP32 gave a time.
pub const TIME_QUERY_MS: u64 = 3_600_000;
/// Retry of the `time posix` query while the ESP32 has no time.
pub const TIME_RETRY_MS: u64 = 60_000;

/// Stock result codes (v17, `docs/MIIO_PARITY.md`).
pub mod code {
    /// Accepted.
    pub const OK: i32 = 0;
    /// GET: the property is not in the device's list.
    pub const NOT_FOUND: i32 = -4001;
    /// SET: the property is listed but cannot be written.
    pub const NOT_WRITABLE: i32 = -4002;
    /// SET or action: the id is not handled.
    pub const UNKNOWN: i32 = -4003;
    /// GET or handler: the state does not allow it, or the value is not available.
    pub const FAILED: i32 = -4004;
    /// SET: the value is out of range or the wrong type.
    pub const BAD_VALUE: i32 = -4005;
    /// SET (service 91): the generation or revision it was based on is no longer current.
    pub const STALE: i32 = -4006;
}

/// Properties the ESP32 map already reads. Unknown sensors stay `None` and are reported
/// with a nonzero status so the map does not cache a fabricated reading.
#[allow(clippy::struct_excessive_bools)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct View {
    /// Readings and controls of the other four boards.
    pub product: profile::ProductData,
    /// Power, MIIO 2:2.
    pub power: bool,
    /// Mode 2:5. 0 auto, 1 sleep, 2 favorite, 3 manual.
    pub mode: u8,
    /// Preset level 2:4, in 1..=3.
    pub preset: u8,
    /// Favorite index 10:10, in 0..=14.
    pub favorite: u8,
    /// PM2.5 3:6, µg/m³.
    pub pm25: Option<u16>,
    /// 3:6 goes out up to 1000 instead of the stock 600: set while the host has probed service 91
    /// (`MIIO_EXTENSIONS.md`), so a stock host keeps the stock range.
    pub pm25_wide: bool,
    /// Relative humidity 3:7, integer percent.
    pub humidity: Option<u8>,
    /// Temperature 3:8, in 0.1 °C.
    pub temp_deci: Option<i16>,
    /// Stock fault number 2:1, in 0..=5.
    pub fault: u8,
    /// Filter life 4:3, percent.
    pub filter_life: Option<u8>,
    /// Filter hours 4:5.
    pub filter_hours: Option<u16>,
    /// Child lock 7:1.
    pub child_lock: bool,
    /// Display brightness 6:1, in 0..=2.
    pub brightness: u8,
    /// Buzzer 5:1.
    pub buzzer: bool,
    /// Measured fan speed 10:8, rpm. Read only; not reported.
    pub motor_rpm: Option<u16>,
    /// Fan speed the controller aims for 10:9, rpm. Read only; not reported.
    pub motor_set_rpm: Option<u16>,
    /// Filter door 15:5, `true` when open. Read only; not reported.
    pub door_open: bool,
    /// The stock properties beyond the ESP32 map: EEPROM settings, statistics, tag strings.
    pub ext: Ext,
    /// Service 91, our extension.
    pub service91: Service91,
}

/// Service 91 values (`docs/MIIO_EXTENSIONS.md` §3). `None` is answered [`code::FAILED`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Service91 {
    /// 91:2, capability bits ([`caps`]).
    pub caps: u16,
    /// 91:3, one bit per fault code.
    pub faults: u16,
    /// 91:4, length and CRC-32 of the running image.
    pub image: Option<(u32, u32)>,
    /// 91:5, major, minor, patch and build.
    pub version: (u16, u16, u16, u32),
    /// 91:6, the MCU's 96-bit unique id.
    pub uid: Option<[u8; 12]>,
    /// 91:7, how the start before this one ended.
    pub last_stop: LastStop,
    /// 91:10, PM1.0 in µg/m³.
    pub pm1: Option<u16>,
    /// 91:11, PM10 in µg/m³.
    pub pm10: Option<u16>,
    /// 91:12, speed of the particle sensor's own fan.
    pub sensor_fan: Option<u16>,
    /// 91:13, serial number of the particle sensor.
    pub sensor_serial: Option<[u16; 5]>,
    /// 91:14, header byte of the particle sensor's frames, which names its kind.
    pub sensor_kind: Option<u8>,
    /// 91:30, the curve state; `None` stands for an absent optional field (`-`).
    pub curve: Option<[Option<i32>; CURVE_FIELDS]>,
}

/// How the previous run of the controller ended (91:7).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct LastStop {
    /// Why it started: 0 power or reset pin, 1 software, 3 watchdog.
    pub cause: u8,
    /// Last part of the main loop, and 0 none, 1 panic, 2 fault, 3 motor
    /// deadline or 4 no host. Absent
    /// where nothing keeps them over a reset.
    pub note: Option<(u8, u8)>,
}

/// Capability bits of 91:2.
pub mod caps {
    /// 91:20, the pairing code.
    pub const PAIRING_CODE: u16 = 1;
    /// 91:30–91:33, the curves.
    pub const CURVES: u16 = 2;
    /// 91:10 and 91:11.
    pub const PM1_PM10: u16 = 4;
    /// 91:12.
    pub const SENSOR_FAN: u16 = 8;
    /// 91:13.
    pub const SENSOR_SERIAL: u16 = 16;
    /// 91:20 with a timeout only: a window opened without a code to show.
    pub const WINDOW_INDICATOR: u16 = 32;
    /// 91:21, identify.
    pub const IDENTIFY: u16 = 64;
}

/// The service 91 values a `properties_changed` carries, each `None` when it is not sent.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct Service91Report {
    faults: Option<u16>,
    pm1: Option<u16>,
    pm10: Option<u16>,
    /// The curve state without its running values.
    curve: Option<[Option<i32>; CURVE_FIELDS]>,
}

impl Service91 {
    fn report(&self) -> Service91Report {
        Service91Report {
            faults: Some(self.faults),
            pm1: self.pm1,
            pm10: self.pm10,
            curve: self.curve.map(|mut fields| {
                let start = CURVE_FIELDS.saturating_sub(CURVE_RUNNING);
                for field in fields.iter_mut().skip(start) {
                    *field = None;
                }
                fields
            }),
        }
    }
}

/// How the ESP32 answered the commissioning request ([`Device::request_commissioning`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Commission {
    /// `ok`: a commissioning window is opening.
    Accepted,
    /// `error`: refused (no controller slot, another window or a reset pending, no Matter).
    Refused,
    /// No answer after [`COMMISSION_TRIES`] sends.
    Unanswered,
}

/// Stock v17 properties the ESP32 map does not read. `None` (or the default) where this unit
/// has no value: a GET answers [`code::FAILED`].
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Ext {
    /// Filter lifetime 9:1, hours (2000–6000).
    pub filter_max_h: Option<u32>,
    /// Filter use 9:2, whole hours, unclamped (4:5 is the same value capped).
    pub filter_use_h: Option<u32>,
    /// Motor speeds 10:1–10:7, rpm, in property order.
    pub speeds: Option<[u32; 7]>,
    /// Favorite index 10:10 from the favorite speed: its place in the stock speed list, 15 when
    /// it is not one of them. Overrides [`View::favorite`] when set.
    pub favorite_index: Option<u8>,
    /// Use time 12:1, seconds.
    pub use_time_s: Option<u32>,
    /// Purified volume 13:1.
    pub purify_volume: Option<u32>,
    /// Sum and count of the AQI samples: 13:2 is the mean, 13:3 the count.
    pub aqi_sum: Option<u32>,
    /// See [`Ext::aqi_sum`].
    pub aqi_samples: Option<u32>,
    /// AQI band limits 13:4; the second is 13:6.
    pub aqi_bands: Option<[u16; 5]>,
    /// AQI band of the current reading 13:8 (0–5); `None` while there is no reading, when
    /// 13:5 is "waiting" and 13:7 is 1.
    pub aqi_level: Option<u8>,
    /// Last 13:9 written (AQI heartbeat).
    pub aqi_heartbeat: i32,
    /// Filter tag UID 14:1, as read.
    pub tag_uid: Option<[u8; 7]>,
    /// Tag pages 4–7, 14:2–14:5.
    pub tag_pages: Option<[u8; 16]>,
    /// App extra 15:1.
    pub app_extra: Option<i32>,
    /// Country 15:2 and 15:11.
    pub country: Option<i32>,
    /// Slave channel 15:3.
    pub channel: i32,
    /// Cola strings 15:4, two 16-byte EEPROM fields.
    pub cola: Option<[u8; 32]>,
    /// Reboot cause 15:6.
    pub reboot_cause: u8,
    /// Hardware version 15:8.
    pub hw_version: Option<i32>,
    /// I²C error count 15:9.
    pub i2c_errors: Option<u32>,
    /// Temperature unit 15:12 (0 Celsius, 1 Fahrenheit).
    pub temp_unit: Option<i32>,
}

impl Ext {
    /// The fields `properties_changed` carries (12:1, 13:1, 13:6, 14:1, 15:9, 15:12).
    const fn report_part(&self) -> Self {
        Self {
            filter_max_h: None,
            filter_use_h: None,
            speeds: None,
            favorite_index: self.favorite_index,
            use_time_s: self.use_time_s,
            purify_volume: self.purify_volume,
            aqi_sum: None,
            aqi_samples: None,
            aqi_bands: match self.aqi_bands {
                Some([_, good, ..]) => Some([0, good, 0, 0, 0]),
                None => None,
            },
            aqi_level: None,
            aqi_heartbeat: 0,
            tag_uid: self.tag_uid,
            tag_pages: None,
            app_extra: None,
            country: None,
            channel: 0,
            cola: None,
            reboot_cause: 0,
            hw_version: None,
            i2c_errors: self.i2c_errors,
            temp_unit: self.temp_unit,
        }
    }
}

impl View {
    /// The properties a `properties_changed` carries. A change elsewhere sends no report.
    fn report_part(&self) -> Self {
        Self {
            motor_rpm: None,
            motor_set_rpm: None,
            door_open: false,
            ext: self.ext.report_part(),
            service91: Service91::default(),
            ..*self
        }
    }
}

/// A scalar the map accepts on a writable property.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scalar {
    /// `true` or `false`.
    Bool(bool),
    /// A decimal integer in `i32` range.
    Int(i32),
    /// A quoted string; [`Device::set_text`] holds the first one of the batch.
    Text,
    /// Present on the wire, not a bool, integer or string.
    Unsupported,
}

/// One property inside `down set_properties`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SetProp {
    /// Service id.
    pub siid: u16,
    /// Property id.
    pub piid: u16,
    /// Lexical value.
    pub value: Scalar,
}

impl SetProp {
    const EMPTY: Self = Self {
        siid: 0,
        piid: 0,
        value: Scalar::Unsupported,
    };
}

/// Network token from `down MIIO_net_change`. The names are the ESP32's (`miot_protocol_network`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NetState {
    /// `unprov`.
    Unprov,
    /// `uap`.
    Uap,
    /// `offline`.
    Offline,
    /// `local`.
    Local,
    /// `cloud`.
    Cloud,
    /// `updating`.
    Updating,
    /// `stop`.
    Stop,
}

/// A `down set_properties` waiting for per-property statuses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pending {
    /// Nothing to apply.
    None,
    /// [`Device::set_len`] properties. Unsettled statuses stay rejected.
    Set,
    /// One `down action`; see [`Device::action`]. Unsettled, it is answered
    /// [`code::UNKNOWN`].
    Action,
}

#[derive(Clone, Copy)]
enum Step {
    Echo,
    Model,
    BleConfig,
    Version,
    Ready,
}

/// What follows an acknowledged identity line.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Announce {
    /// The start-up sequence: model, BLE configuration, version.
    Full,
    /// One line the ESP32 asked for with `MIIO_model_req` or `MIIO_mcu_version_req`.
    One,
}

#[derive(Clone, Copy)]
enum Ack {
    /// `event_occured 91 1`: `ok` admits it, `error` refuses it.
    Commission,
    /// `properties_changed` of service 91.
    Service91Report,
    Echo,
    Model,
    Restore,
    BleConfig,
    Version,
    Report,
    Result,
    Event,
    /// `net`: the reply is the network token.
    Net,
    /// `time posix`: the reply is the time in seconds, 0 when the ESP32 has none.
    Time,
}

#[derive(Clone, Copy)]
enum Wait {
    Ack { kind: Ack, deadline: u64 },
    Down { deadline: u64 },
}

#[derive(Clone, Copy)]
enum Phase {
    Idle,
    Await(Wait),
}

// No heap here: the batch arrays stay inline, as in the stock MCU.
#[allow(clippy::large_enum_variant)]
#[derive(Clone, Copy)]
enum Owe {
    None,
    Get {
        n: u8,
        id: [(u16, u16); BATCH],
    },
    Set {
        n: u8,
        prop: [SetProp; BATCH],
        code: [i32; BATCH],
        settled: bool,
    },
    Action {
        siid: u16,
        aiid: u16,
        code: i32,
        settled: bool,
    },
    /// `error "command error" -5001`, the stock answer to an unknown `down`.
    Unknown,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Spell {
    Bool(bool),
    Num(u16),
    Deci(i16),
    Int(i32),
    Big(u32),
    /// A fixed quoted word.
    Word(&'static str),
    /// `"35,75,115,150,250"`.
    Bands([u16; 5]),
    /// `"%x:%x:%x:%x:%x:%x:%x"` of the UID, last byte first (v17 `0x0800CECA`).
    Uid([u8; 7]),
    /// `"%02X:…"` of the UID, first byte first.
    UidText([u8; 7]),
    /// `"%x:%x:%x:%x"` of one tag page.
    Page([u8; 4]),
    /// A decimal number in quotes.
    Quoted(u16),
    /// `"%s%s"` of the two cola fields.
    Cola([u8; 32]),
    /// 91:30.
    Csv([Option<i32>; CURVE_FIELDS]),
    /// 91:7, `"<cause>,<step>,<stop>"`, `-` for what is not kept.
    LastStop(LastStop),
    /// 91:4, `"<len>,<crc32>"`.
    Image(u32, u32),
    /// 91:5, `"<major>.<minor>.<patch>+<build>"`.
    Version(u16, u16, u16, u32),
    /// 91:6 (12 bytes) and 91:13 (five words), as quoted lower-case hex with leading zeros.
    Hex([u8; 12], u8),
    /// 91:14, `"H"` and the header byte in hex.
    Kind(u8),
}

/// Sans-I/O MIIO device. The caller owns the clock and the UART.
#[allow(clippy::struct_excessive_bools)]
pub struct Device {
    profile: &'static Profile,
    rx: [u8; LINE_MAX],
    rx_len: usize,
    discard: bool,
    /// The previous byte was CR. One following LF is part of that terminator.
    after_cr: bool,
    phase: Phase,
    owe: Owe,
    exchanges: u8,
    entered_ms: u64,
    next_poll: u64,
    version: Option<[u8; 4]>,
    /// The host read 91:1: service 91 is sent (`MIIO_EXTENSIONS.md` §2).
    armed: bool,
    /// The host has read 91:1 since this device was made.
    ever_armed: bool,
    /// Since when this host answers without a gap, and its last answer to a poll.
    ready_at: Option<u64>,
    heard_ms: u64,
    /// Last answer to `get_down` while armed.
    down_seen_ms: u64,
    /// The extension was disarmed since [`Device::take_disarmed`].
    disarmed: bool,
    /// Service 91 values the host acknowledged, and the ones on their way.
    service91_reported: Service91Report,
    service91_pending: Option<Service91Report>,
    service91_report_at: u64,
    /// Last time the service 91 values were compared with the reported ones.
    service91_report_checked: u64,
    /// No stock report before this after the host refused one.
    report_retry_at: u64,
    /// A refused stock report waits for [`Self::report_retry_at`].
    report_retry_owed: bool,
    /// A 91:30 report is owed (after an accepted 91:31).
    curve_owed: bool,
    /// Sends of the commissioning request so far; `None` when none is pending.
    commission: Option<u8>,
    commission_at: u64,
    commission_outcome: Option<Commission>,
    step: Step,
    /// Earliest time of the next identity line; each line is repeated until its `ok`.
    identity_at: u64,
    reported: Option<View>,
    pending_report: Option<View>,
    net: Option<NetState>,
    /// Update percentages from `MIIO_net_change updating <n>`; kept across fallbacks.
    progress: UpdateProgress,
    /// After `down update_fw` the device sends nothing until the next [`Device::enter`]:
    /// the stock bootloader, not the application, answers the sender.
    update: UpdateFw,
    /// `restore` sends left (the panel's network reset); kept across a fallback.
    restore_left: u8,
    announce: Announce,
    /// `event_occured` lines owed, oldest first; kept across a fallback.
    events: [(u16, u16); EVENT_QUEUE],
    event_count: u8,
    /// Sends of the oldest event so far.
    event_sends: u8,
    /// First quoted value of the pending `set_properties`, and the index of its property.
    text: [u8; TEXT_MAX],
    text_len: u8,
    text_index: u8,
    /// The quoted value fitted in [`TEXT_MAX`].
    text_complete: bool,
    /// The query due at `time_at`.
    query: Query,
    /// Next query.
    time_at: u64,
    /// Posix seconds from the ESP32 and the local time they were read at.
    posix: Option<(u32, u64)>,
}

/// The next query to the ESP32: `net` once after each entry, then `time posix`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Query {
    Net,
    Time,
}

/// Progress of a MIIO `down update_fw`.
#[derive(Clone, Copy, PartialEq, Eq)]
enum UpdateFw {
    None,
    /// Arrived; the caller has not taken it yet. The device is quiet.
    Requested,
    /// Taken by the caller. The device stays quiet.
    Taken,
}

impl Device {
    /// Start on MIIO. `version` is the four digits of `mcu_version`; a non-digit skips that line.
    #[must_use]
    pub fn new(now_ms: u64, version: [u8; 4]) -> Self {
        Self::with_profile(now_ms, version, &profile::MB3)
    }

    /// Current product binding.
    #[must_use]
    pub const fn profile(&self) -> &'static Profile {
        self.profile
    }

    fn first(startup: Startup) -> Step {
        match startup {
            Startup::VersionFirst { echo_off: true, .. } => Step::Echo,
            _ => Step::Model,
        }
    }

    /// Start a session for one statically selected product.
    pub fn with_profile(now_ms: u64, version: [u8; 4], profile: &'static Profile) -> Self {
        let version = version.iter().all(u8::is_ascii_digit).then_some(version);
        Self {
            rx: [0; LINE_MAX],
            rx_len: 0,
            discard: false,
            after_cr: false,
            phase: Phase::Idle,
            owe: Owe::None,
            exchanges: 0,
            entered_ms: now_ms,
            next_poll: now_ms,
            version,
            armed: false,
            ever_armed: false,
            ready_at: None,
            heard_ms: 0,
            down_seen_ms: now_ms,
            disarmed: false,
            service91_reported: Service91Report::default(),
            service91_pending: None,
            service91_report_at: now_ms,
            service91_report_checked: 0,
            report_retry_at: 0,
            report_retry_owed: false,
            curve_owed: false,
            commission: None,
            commission_at: now_ms,
            commission_outcome: None,
            profile,
            step: Self::first(profile.startup),
            identity_at: now_ms,
            reported: None,
            pending_report: None,
            net: None,
            progress: UpdateProgress::new(),
            update: UpdateFw::None,
            restore_left: 0,
            announce: Announce::Full,
            events: [(0, 0); EVENT_QUEUE],
            event_count: 0,
            event_sends: 0,
            text: [0; TEXT_MAX],
            text_len: 0,
            text_index: u8::MAX,
            text_complete: true,
            query: Query::Net,
            time_at: now_ms.saturating_add(QUERY_FIRST_MS),
            posix: None,
        }
    }

    /// Whether the identity lines are through and the device polls.
    #[must_use]
    pub const fn ready(&self) -> bool {
        matches!(self.step, Step::Ready)
    }

    /// Whether the host read 91:1 and still answers: service 91 goes out.
    #[must_use]
    pub const fn armed(&self) -> bool {
        self.armed
    }

    /// Whether the extension was disarmed (peer lost) since the previous call.
    pub fn take_disarmed(&mut self) -> bool {
        core::mem::take(&mut self.disarmed)
    }

    fn disarm(&mut self) {
        if self.armed {
            self.armed = false;
            self.disarmed = true;
        }
        self.service91_reported = Service91Report::default();
        self.service91_pending = None;
        self.curve_owed = false;
        if self.commission.take().is_some() {
            self.commission_outcome = Some(Commission::Unanswered);
        }
    }

    /// Report 91:30 at the next chance (after an accepted 91:31).
    pub fn owe_curve_report(&mut self) {
        self.curve_owed = true;
    }

    /// Ask the ESP32 to open a commissioning window (`event_occured 91 1`). `false` when the
    /// extension is not armed or a request is already pending.
    pub fn request_commissioning(&mut self) -> bool {
        if !self.armed || self.commission.is_some() {
            return false;
        }
        self.commission = Some(0);
        self.commission_at = 0;
        true
    }

    /// How the ESP32 answered the last commissioning request, once.
    pub fn take_commissioning(&mut self) -> Option<Commission> {
        self.commission_outcome.take()
    }

    /// Send `restore` to the ESP32 (panel network reset or factory reset), as the stock MCU
    /// does. Sent once the identification lines are through.
    pub fn request_restore(&mut self) {
        self.restore_left = RESTORE_TRIES;
    }

    /// Whether the host is one that knows `restore` as the reset of its network: it answers for
    /// [`PLAIN_HOST_MS`] and has never read 91:1. A host with the extension takes `restore` for
    /// a factory reset, also while it is quiet or has just started.
    #[must_use]
    pub fn plain_host(&self, now_ms: u64) -> bool {
        !self.ever_armed
            && now_ms.saturating_sub(self.heard_ms) <= HOST_GAP_MS
            && self
                .ready_at
                .is_some_and(|since| now_ms.saturating_sub(since) >= PLAIN_HOST_MS)
    }

    /// Whether a `restore` is still to be sent or acknowledged.
    #[must_use]
    pub const fn restore_pending(&self) -> bool {
        self.restore_left > 0
    }

    /// Queue `event_occured <siid> <eiid>`, sent once the identification lines are through and
    /// repeated up to [`EVENT_TRIES`] times until the ESP32 answers `ok`. `false` when the
    /// queue is full; the event is then lost.
    pub fn push_event(&mut self, siid: u16, eiid: u16) -> bool {
        let Some(slot) = self.events.get_mut(usize::from(self.event_count)) else {
            return false;
        };
        *slot = (siid, eiid);
        self.event_count = self.event_count.saturating_add(1);
        true
    }

    /// Events still to be sent or acknowledged.
    #[must_use]
    pub const fn events_pending(&self) -> usize {
        self.event_count as usize
    }

    fn pop_event(&mut self) {
        let count = usize::from(self.event_count);
        if count == 0 {
            return;
        }
        self.events.copy_within(1..count, 0);
        self.event_count = self.event_count.saturating_sub(1);
        self.event_sends = 0;
    }

    /// Update progress reported with `updating <percent>`.
    #[must_use]
    pub const fn update_progress(&self) -> UpdateProgress {
        self.progress
    }

    /// Last stored network token.
    #[must_use]
    pub const fn network(&self) -> Option<NetState> {
        self.net
    }

    /// Posix time now from the last `time posix` answer, as the stock MCU keeps its clock.
    #[must_use]
    pub fn posix_time(&self, now_ms: u64) -> Option<u32> {
        let (posix, at) = self.posix?;
        let elapsed = u32::try_from(now_ms.saturating_sub(at) / 1000).unwrap_or(u32::MAX);
        Some(posix.saturating_add(elapsed))
    }

    /// Index in the pending `set_properties` of the property [`Self::set_text`] belongs to.
    #[must_use]
    pub fn set_text_index(&self) -> usize {
        usize::from(self.text_index)
    }

    /// The first quoted value of the pending `set_properties`, without the quotes, at most
    /// [`TEXT_MAX`] bytes. A longer value is cut: see [`Self::set_text_complete`].
    #[must_use]
    pub fn set_text(&self) -> &[u8] {
        self.text
            .get(..usize::from(self.text_len))
            .unwrap_or_default()
    }

    /// Whether [`Self::set_text`] is the whole quoted value.
    #[must_use]
    pub const fn set_text_complete(&self) -> bool {
        self.text_complete
    }

    /// Take a `down update_fw` request. From that line on the device is quiet: it sends
    /// nothing and ignores input until [`Self::enter`] (an abandoned update). The caller
    /// stops the fan and hands over to the stock bootloader, which answers the sender.
    pub fn take_update_request(&mut self) -> bool {
        if self.update == UpdateFw::Requested {
            self.update = UpdateFw::Taken;
            true
        } else {
            false
        }
    }

    /// Whether `down update_fw` silenced the device.
    #[must_use]
    pub const fn update_quiet(&self) -> bool {
        !matches!(self.update, UpdateFw::None)
    }

    /// Feed UART bytes.
    pub fn push(&mut self, now_ms: u64, bytes: &[u8]) {
        self.tick(now_ms);
        if self.update_quiet() {
            return;
        }
        for byte in bytes {
            self.ingest(now_ms, *byte);
        }
    }

    /// `Set` after `down set_properties`, until [`Self::settle_set`].
    /// Statuses must be settled before the next [`Self::poll_tx`], which sends the result.
    #[must_use]
    pub const fn pending(&self) -> Pending {
        match self.owe {
            Owe::Set { settled: false, .. } => Pending::Set,
            Owe::Action { settled: false, .. } => Pending::Action,
            _ => Pending::None,
        }
    }

    /// Number of properties in the pending set. Zero when [`Self::pending`] is `None`.
    #[must_use]
    pub fn set_len(&self) -> usize {
        match self.owe {
            Owe::Set {
                n, settled: false, ..
            } => usize::from(n),
            _ => 0,
        }
    }

    /// Property `index` of the pending set.
    #[must_use]
    pub fn set_prop(&self, index: usize) -> Option<SetProp> {
        match self.owe {
            Owe::Set {
                n,
                prop,
                settled: false,
                ..
            } if index < usize::from(n) => prop.get(index).copied(),
            _ => None,
        }
    }

    /// Statuses for the pending set, in order ([`code`]). Zero is success. Any other value is a
    /// rejection (`main/miot_protocol.c` treats a nonzero result code as rejected). Missing
    /// entries are answered [`code::UNKNOWN`].
    pub fn settle_set(&mut self, codes: &[i32]) {
        if let Owe::Set {
            n, code, settled, ..
        } = &mut self.owe
        {
            let mut index = 0usize;
            let limit = usize::from(*n);
            *settled = true;
            while index < limit {
                if let Some(slot) = code.get_mut(index) {
                    *slot = codes.get(index).copied().unwrap_or(code::UNKNOWN);
                }
                index = index.saturating_add(1);
            }
        }
    }

    /// Service and action ids of the pending action.
    #[must_use]
    pub const fn action(&self) -> Option<(u16, u16)> {
        match self.owe {
            Owe::Action {
                siid,
                aiid,
                settled: false,
                ..
            } => Some((siid, aiid)),
            _ => None,
        }
    }

    /// Result code of the pending action ([`code`]).
    pub fn settle_action(&mut self, result: i32) {
        if let Owe::Action { code, settled, .. } = &mut self.owe {
            *code = result;
            *settled = true;
        }
    }

    /// Write the next line, including CR. Zero means nothing is due.
    #[must_use]
    pub fn poll_tx(&mut self, now_ms: u64, view: &View, out: &mut [u8]) -> usize {
        self.tick(now_ms);
        if self.update_quiet() || !matches!(self.phase, Phase::Idle) {
            return 0;
        }
        if let Some(n) = self.send_owed(now_ms, view, out) {
            return n;
        }
        if matches!(self.step, Step::Echo) && now_ms >= self.identity_at {
            let Some(n) = write_line(out, |w| w.str("echo off")) else {
                return 0;
            };
            self.arm_ack(now_ms, Ack::Echo);
            return n;
        }
        if let Some(n) = self.send_model(now_ms, out) {
            return n;
        }
        if let Some(n) = self.send_ble_config(now_ms, out) {
            return n;
        }
        if let Some(n) = self.send_version(now_ms, out) {
            return n;
        }
        if let Some(n) = self.send_restore(now_ms, out) {
            return n;
        }
        if let Some(n) = self.send_event(now_ms, out) {
            return n;
        }
        if let Some(n) = self.send_commission(now_ms, out) {
            return n;
        }
        if let Some(n) = self.send_poll(now_ms, out) {
            return n;
        }
        if let Some(n) = self.send_report(now_ms, view, out) {
            return n;
        }
        if let Some(n) = self.send_service91_report(now_ms, view, out) {
            return n;
        }
        self.send_query(now_ms, out).unwrap_or(0)
    }

    /// Absolute time of the next useful [`Self::poll_tx`] or [`Self::push`].
    #[must_use]
    pub fn next_deadline_ms(&self) -> u64 {
        if self.update_quiet() {
            return u64::MAX;
        }
        match self.phase {
            Phase::Await(Wait::Ack { deadline, .. } | Wait::Down { deadline }) => deadline,
            Phase::Idle => {
                let mut when = self.next_poll;
                if !matches!(self.step, Step::Ready) {
                    when = when.min(self.identity_at);
                }
                if !matches!(self.owe, Owe::None) || self.restore_left > 0 || self.event_count > 0 {
                    when = when.min(self.entered_ms);
                }
                if matches!(self.step, Step::Ready) {
                    when = when.min(self.time_at);
                }
                if self.report_retry_owed {
                    when = when.min(self.report_retry_at);
                }
                if self.armed {
                    when = when.min(self.down_seen_ms.saturating_add(PEER_LOST_MS));
                    if self.commission.is_some() {
                        when = when.min(self.commission_at);
                    }
                    // A change held back by the rate limit goes out when it ends. Any other change
                    // comes with a wake of its own (a reading, a setting).
                    if self.service91_pending.is_none()
                        && self.service91_report_at > self.service91_report_checked
                    {
                        when = when.min(self.service91_report_at);
                    }
                }
                when
            }
        }
    }

    fn tick(&mut self, now_ms: u64) {
        if self.armed && now_ms >= self.down_seen_ms.saturating_add(PEER_LOST_MS) {
            self.disarm();
            // Announce again, as after a restart: the host takes a new `model` line for one
            // and probes 91:1 again, so the extension re-arms once it answers.
            self.step = Self::first(self.profile.startup);
            self.ready_at = None;
            self.announce = Announce::Full;
            self.identity_at = now_ms;
        }
        let Some(deadline) = self.wait_deadline() else {
            return;
        };
        if now_ms < deadline {
            return;
        }
        let result = matches!(
            self.phase,
            Phase::Await(Wait::Ack {
                kind: Ack::Result,
                ..
            })
        );
        let report = matches!(
            self.phase,
            Phase::Await(Wait::Ack {
                kind: Ack::Report,
                ..
            })
        );
        let event = matches!(
            self.phase,
            Phase::Await(Wait::Ack {
                kind: Ack::Event,
                ..
            })
        );
        let service91_report = matches!(
            self.phase,
            Phase::Await(Wait::Ack {
                kind: Ack::Service91Report,
                ..
            })
        );
        let partial = self.rx_len > 0;
        self.phase = Phase::Idle;
        self.rx_len = 0;
        // An invalid byte or an overflow already emptied the buffer and raised discard.
        // Only CR clears that. A deadline must not turn the rest of the line into a command.
        self.discard = self.discard || partial;
        if result {
            self.owe = Owe::None;
        }
        if report {
            self.pending_report = None;
        }
        if event && self.event_sends >= EVENT_TRIES {
            self.pop_event();
        }
        if service91_report {
            self.service91_pending = None;
        }
        self.commission_unanswered();
    }

    /// After a send of the commissioning request went unanswered: give up after the last one.
    fn commission_unanswered(&mut self) {
        if self
            .commission
            .is_some_and(|sends| sends >= COMMISSION_TRIES)
        {
            self.commission = None;
            self.commission_outcome = Some(Commission::Unanswered);
        }
    }

    fn wait_deadline(&self) -> Option<u64> {
        match self.phase {
            Phase::Await(Wait::Ack { deadline, .. } | Wait::Down { deadline }) => Some(deadline),
            Phase::Idle => None,
        }
    }

    /// Whether the host has completed an exchange since the last [`Self::enter`]: acknowledged
    /// a line or answered a poll.
    #[must_use]
    pub const fn exchanged(&self) -> bool {
        self.exchanges >= 1
    }

    fn note_exchange(&mut self) {
        if self.exchanges == 0 {
            self.exchanges = 1;
        }
    }

    fn ingest(&mut self, now_ms: u64, byte: u8) {
        // One LF immediately after CR is the terminator. A later LF is a foreign byte.
        if self.after_cr {
            self.after_cr = false;
            if byte == b'\n' {
                return;
            }
        }
        if byte == b'\r' {
            if !self.discard {
                self.finish_line(now_ms);
            }
            self.rx_len = 0;
            self.discard = false;
            self.after_cr = true;
            return;
        }
        // Printable ASCII only. Backspace, DEL, and any other control byte poison the
        // line through the next CR. They do not edit the buffer.
        if self.discard || !(32..=126).contains(&byte) || self.rx_len == LINE_MAX {
            self.discard = true;
            self.rx_len = 0;
            return;
        }
        if let Some(slot) = self.rx.get_mut(self.rx_len) {
            *slot = byte;
            self.rx_len = self.rx_len.saturating_add(1);
        }
    }

    fn finish_line(&mut self, now_ms: u64) {
        let parsed = line::parse(self.rx.get(..self.rx_len).unwrap_or_default());
        self.on_line(now_ms, &parsed);
    }

    fn on_line(&mut self, now_ms: u64, parsed: &Parsed) {
        match self.phase {
            Phase::Await(Wait::Down { .. }) => {
                self.phase = Phase::Idle;
                self.down_seen_ms = now_ms;
                // Behind a gap there may be another host: it starts, or it was replaced.
                if self.ready_at.is_none() || now_ms.saturating_sub(self.heard_ms) > HOST_GAP_MS {
                    self.ready_at = Some(now_ms);
                }
                self.heard_ms = now_ms;
                self.accept_down(parsed);
            }
            Phase::Await(Wait::Ack {
                kind: Ack::Net | Ack::Time,
                ..
            }) => {
                self.phase = Phase::Idle;
                self.accept_query(now_ms);
            }
            Phase::Await(Wait::Ack {
                kind: Ack::Commission,
                ..
            }) => {
                self.phase = Phase::Idle;
                let outcome = match parsed {
                    Parsed::Ok => Some(Commission::Accepted),
                    Parsed::Error => Some(Commission::Refused),
                    _ => None,
                };
                if let Some(outcome) = outcome {
                    self.commission = None;
                    self.commission_outcome = Some(outcome);
                    self.note_exchange();
                } else {
                    self.commission_unanswered();
                }
            }
            Phase::Await(Wait::Ack { kind, .. }) => {
                self.phase = Phase::Idle;
                self.accept_ack(now_ms, kind, matches!(parsed, Parsed::Ok));
            }
            Phase::Idle => {}
        }
    }

    fn accept_down(&mut self, parsed: &Parsed) {
        match *parsed {
            Parsed::DownNone => self.note_exchange(),
            Parsed::DownNet(state) => {
                self.net = Some(state);
                self.note_exchange();
            }
            Parsed::DownUpdating(percent) => {
                self.net = Some(NetState::Updating);
                self.progress.note(percent);
                self.note_exchange();
            }
            Parsed::DownGet { n, id } => {
                // Armed from the answer to a read of 91:1 on (`MIIO_EXTENSIONS.md` §2).
                if id
                    .iter()
                    .take(usize::from(n))
                    .any(|&pair| pair == (EXT_SIID, 1))
                {
                    self.armed = true;
                    self.ever_armed = true;
                }
                self.owe = Owe::Get { n, id };
                self.note_exchange();
            }
            Parsed::DownSet { n, prop, text } => {
                self.text_index = text.2;
                let (start, end) = (usize::from(text.0), usize::from(text.1));
                let bytes = self.rx.get(start..end).unwrap_or_default();
                let len = bytes.len().min(TEXT_MAX);
                self.text_complete = bytes.len() <= TEXT_MAX;
                if let (Some(dst), Some(src)) = (self.text.get_mut(..len), bytes.get(..len)) {
                    dst.copy_from_slice(src);
                }
                self.text_len = u8::try_from(len).unwrap_or(0);
                self.owe = Owe::Set {
                    n,
                    prop,
                    code: [code::UNKNOWN; BATCH],
                    settled: false,
                };
                self.note_exchange();
            }
            Parsed::DownAction { siid, aiid } => {
                self.owe = Owe::Action {
                    siid,
                    aiid,
                    code: code::UNKNOWN,
                    settled: false,
                };
                self.note_exchange();
            }
            Parsed::DownModelReq => {
                self.step = Step::Model;
                self.announce = Announce::One;
                self.note_exchange();
            }
            Parsed::DownVersionReq => {
                if self.version.is_some() {
                    self.step = Step::Version;
                    self.announce = Announce::One;
                }
                self.note_exchange();
            }
            Parsed::DownUnknown => {
                self.owe = Owe::Unknown;
                self.note_exchange();
            }
            Parsed::DownUpdateFw(worded) if !worded || self.profile().update_words => {
                self.update = UpdateFw::Requested;
                self.owe = Owe::None;
            }
            Parsed::Ok | Parsed::Error | Parsed::Other | Parsed::DownUpdateFw(_) => {}
        }
    }

    fn accept_ack(&mut self, now_ms: u64, kind: Ack, good: bool) {
        match kind {
            Ack::Restore => {
                if good {
                    self.restore_left = 0;
                    self.note_exchange();
                }
            }
            Ack::Echo | Ack::Model | Ack::BleConfig | Ack::Version => {
                if good {
                    // Each identity line advances only on its own `ok`.
                    self.step = match (self.announce, kind, self.profile.startup) {
                        (Announce::One, _, _) => Step::Ready,
                        (_, Ack::Echo, _) => Step::Model,
                        (_, Ack::Model, Startup::Legacy(_)) => Step::BleConfig,
                        (_, Ack::Model, _) | (_, Ack::BleConfig, Startup::Legacy(_))
                            if self.version.is_some() =>
                        {
                            Step::Version
                        }
                        (
                            _,
                            Ack::Model | Ack::Version,
                            Startup::VersionFirst { ble: Some(_), .. },
                        ) => Step::BleConfig,
                        _ => Step::Ready,
                    };
                    if matches!(self.step, Step::Ready) {
                        self.announce = Announce::Full;
                    }
                    self.identity_at = now_ms;
                    self.note_exchange();
                } else {
                    self.identity_at = now_ms.saturating_add(IDENTITY_RETRY_MS);
                }
            }
            Ack::Report => {
                if good {
                    self.reported = self.pending_report;
                    self.note_exchange();
                } else {
                    // Refused (`error`, or no answer): the same line would be refused again at
                    // once, so wait before the next one.
                    self.report_retry_at = now_ms.saturating_add(REPORT_RETRY_MS);
                    self.report_retry_owed = true;
                }
                self.pending_report = None;
            }
            Ack::Service91Report => {
                if good && let Some(sent) = self.service91_pending {
                    service91_merge(&mut self.service91_reported, sent);
                    self.note_exchange();
                } else {
                    self.service91_report_at = now_ms.saturating_add(REPORT_RETRY_MS);
                }
                self.service91_pending = None;
            }
            Ack::Result => {
                self.owe = Owe::None;
                if good {
                    self.note_exchange();
                }
            }
            Ack::Event => {
                if good {
                    self.pop_event();
                    self.note_exchange();
                } else if self.event_sends >= EVENT_TRIES {
                    self.pop_event();
                }
            }
            Ack::Net | Ack::Time | Ack::Commission => {}
        }
    }

    /// The answer to `net` (a network token) or `time posix` (decimal seconds; 0 is no time,
    /// v17 `0x0800C7C4`). Anything else is ignored.
    fn accept_query(&mut self, now_ms: u64) {
        let reply = self.rx.get(..self.rx_len).unwrap_or_default();
        if let Parsed::DownNet(state) = line::net_token(reply) {
            self.net = Some(state);
            self.note_exchange();
            return;
        }
        match line::decimal(reply) {
            Some(posix) if posix > 0 => {
                self.posix = Some((posix, now_ms));
                self.time_at = now_ms.saturating_add(TIME_QUERY_MS);
                self.note_exchange();
            }
            Some(_) => self.note_exchange(),
            None => {}
        }
    }

    /// `net` once after each entry, then `time posix` (the stock MCU's clock).
    fn send_query(&mut self, now_ms: u64, out: &mut [u8]) -> Option<usize> {
        if !matches!(self.step, Step::Ready) {
            return None;
        }
        if now_ms < self.time_at {
            return None;
        }
        if self.query == Query::Net {
            let n = write_line(out, |w| w.str("net"))?;
            self.query = Query::Time;
            self.arm_ack(now_ms, Ack::Net);
            self.time_at = now_ms;
            return Some(n);
        }
        let n = write_line(out, |w| w.str("time posix"))?;
        self.time_at = now_ms.saturating_add(TIME_RETRY_MS);
        self.arm_ack(now_ms, Ack::Time);
        Some(n)
    }

    fn arm(&mut self, wait: Wait) {
        self.phase = Phase::Await(wait);
    }

    fn send_owed(&mut self, now_ms: u64, view: &View, out: &mut [u8]) -> Option<usize> {
        if matches!(self.owe, Owe::None) {
            return None;
        }
        let mut writer = Writer::new(out);
        if matches!(self.owe, Owe::Unknown) {
            writer.str("error \"command error\" -5001").ok()?;
        } else {
            writer.str("result").ok()?;
        }
        match self.owe {
            Owe::Get { n, id } => write_get(&mut writer, n, &id, view, self.profile).ok()?,
            Owe::Set { n, prop, code, .. } => write_set(&mut writer, n, &prop, &code).ok()?,
            Owe::Action {
                siid, aiid, code, ..
            } => {
                writer.sp().ok()?;
                writer.u16(siid).ok()?;
                writer.sp().ok()?;
                writer.u16(aiid).ok()?;
                writer.sp().ok()?;
                writer.i32(code).ok()?;
            }
            Owe::Unknown => {}
            Owe::None => return None,
        }
        writer.cr().ok()?;
        let n = writer.len();
        self.arm(Wait::Ack {
            kind: Ack::Result,
            deadline: now_ms.saturating_add(REPLY_MS),
        });
        Some(n)
    }

    /// `restore`: the stock MCU sends it for the two-key network reset and the factory reset;
    /// the ESP32 answers `ok`. Up to [`RESTORE_TRIES`] sends until one is acknowledged.
    fn send_restore(&mut self, now_ms: u64, out: &mut [u8]) -> Option<usize> {
        if self.restore_left == 0 || !matches!(self.step, Step::Ready) {
            return None;
        }
        let n = write_line(out, |w| w.str("restore"))?;
        self.restore_left = self.restore_left.saturating_sub(1);
        self.arm_ack(now_ms, Ack::Restore);
        Some(n)
    }

    /// `event_occured <siid> <eiid>`, the stock spelling. The ESP32 answers `ok` once queued.
    fn send_event(&mut self, now_ms: u64, out: &mut [u8]) -> Option<usize> {
        if self.event_count == 0 || !matches!(self.step, Step::Ready) {
            return None;
        }
        let (siid, eiid) = self.events.first().copied()?;
        let n = write_line(out, |w| {
            w.str("event_occured ")?;
            w.u16(siid)?;
            w.sp()?;
            w.u16(eiid)
        })?;
        self.event_sends = self.event_sends.saturating_add(1);
        self.arm_ack(now_ms, Ack::Event);
        Some(n)
    }

    fn send_model(&mut self, now_ms: u64, out: &mut [u8]) -> Option<usize> {
        if !matches!(self.step, Step::Model) || now_ms < self.identity_at {
            return None;
        }
        let n = write_line(out, |w| {
            w.str("model ")?;
            w.str(self.profile.model)
        })?;
        self.arm_ack(now_ms, Ack::Model);
        Some(n)
    }

    /// `ble_config set 1182 <version>`, as the stock MCU sends it between `model` and
    /// `mcu_version`. Without digits the version field is left out.
    fn send_ble_config(&mut self, now_ms: u64, out: &mut [u8]) -> Option<usize> {
        if !matches!(self.step, Step::BleConfig) || now_ms < self.identity_at {
            return None;
        }
        let version = self.version;
        let n = write_line(out, |w| {
            w.str("ble_config set ")?;
            w.u16(match self.profile.startup {
                Startup::Legacy(id) | Startup::VersionFirst { ble: Some(id), .. } => id,
                Startup::VersionFirst { ble: None, .. } => return Err(()),
            })?;
            if let Some(digits) = version {
                w.sp()?;
                w.digits(digits)?;
            }
            Ok(())
        })?;
        self.arm_ack(now_ms, Ack::BleConfig);
        Some(n)
    }

    fn send_version(&mut self, now_ms: u64, out: &mut [u8]) -> Option<usize> {
        if !matches!(self.step, Step::Version) || now_ms < self.identity_at {
            return None;
        }
        let digits = self.version?;
        let n = write_line(out, |w| {
            w.str("mcu_version ")?;
            w.digits(digits)
        })?;
        self.arm_ack(now_ms, Ack::Version);
        Some(n)
    }

    fn send_poll(&mut self, now_ms: u64, out: &mut [u8]) -> Option<usize> {
        if !matches!(self.step, Step::Ready) || now_ms < self.next_poll {
            return None;
        }
        let n = write_line(out, |w| w.str("get_down"))?;
        self.next_poll = now_ms.saturating_add(POLL_MS);
        self.arm(Wait::Down {
            deadline: now_ms.saturating_add(REPLY_MS),
        });
        Some(n)
    }

    fn send_report(&mut self, now_ms: u64, view: &View, out: &mut [u8]) -> Option<usize> {
        if !matches!(self.step, Step::Ready) || now_ms < self.report_retry_at {
            return None;
        }
        self.report_retry_owed = false;
        // Compare only the values the peer actually acknowledged. A mapped
        // tachometer, for example, is reported even though v17 only reads it.
        let part = match self.profile.properties {
            Properties::V17 => {
                let part = view.report_part();
                if self.reported == Some(part) {
                    return None;
                }
                part
            }
            Properties::Mapped(base, extra) => {
                if let Some(previous) = &self.reported
                    && base.iter().chain(extra).all(|&(_, field)| {
                        self.profile.value(field, previous) == self.profile.value(field, view)
                    })
                {
                    return None;
                }
                *view
            }
        };
        let n = write_line(out, |w| {
            w.str("properties_changed")?;
            if !write_report(w, view, self.profile)? {
                return Err(());
            }
            Ok(())
        })?;
        self.pending_report = Some(part);
        self.arm_ack(now_ms, Ack::Report);
        Some(n)
    }

    /// `event_occured 91 1`, the panel's commissioning request, while armed: one send per
    /// second, [`COMMISSION_TRIES`] at most.
    fn send_commission(&mut self, now_ms: u64, out: &mut [u8]) -> Option<usize> {
        let sends = self.commission?;
        if !self.armed || !matches!(self.step, Step::Ready) || now_ms < self.commission_at {
            return None;
        }
        let n = write_line(out, |w| {
            w.str("event_occured ")?;
            w.u16(EXT_SIID)?;
            w.str(" 1")
        })?;
        self.commission = Some(sends.saturating_add(1));
        self.commission_at = now_ms.saturating_add(REPLY_MS);
        self.arm_ack(now_ms, Ack::Commission);
        Some(n)
    }

    /// `properties_changed` with the service 91 values that changed, on a line of its own, while
    /// armed and never closer than [`SERVICE91_REPORT_MIN_MS`].
    fn send_service91_report(&mut self, now_ms: u64, view: &View, out: &mut [u8]) -> Option<usize> {
        self.service91_report_checked = now_ms;
        if !self.armed || !matches!(self.step, Step::Ready) || now_ms < self.service91_report_at {
            return None;
        }
        let now = view.service91.report();
        let mut due = Service91Report {
            faults: now
                .faults
                .filter(|v| self.service91_reported.faults != Some(*v)),
            pm1: now.pm1.filter(|v| self.service91_reported.pm1 != Some(*v)),
            pm10: now
                .pm10
                .filter(|v| self.service91_reported.pm10 != Some(*v)),
            curve: now
                .curve
                .filter(|v| self.service91_reported.curve != Some(*v)),
        };
        if self.curve_owed {
            due.curve = now.curve;
        }
        if due == Service91Report::default() {
            self.curve_owed = false;
            return None;
        }
        // The curve goes out with its running values.
        let curve = due.curve.and(view.service91.curve);
        let n = write_line(out, |w| {
            w.str("properties_changed")?;
            for (piid, value) in [(3, due.faults), (10, due.pm1), (11, due.pm10)] {
                if let Some(value) = value {
                    w.sp()?;
                    w.u16(EXT_SIID)?;
                    w.sp()?;
                    w.u16(piid)?;
                    w.sp()?;
                    w.u16(value)?;
                }
            }
            if let Some(fields) = curve {
                w.sp()?;
                w.u16(EXT_SIID)?;
                w.str(" 30 ")?;
                write_csv(w, &fields)?;
            }
            Ok(())
        })?;
        self.curve_owed = false;
        self.service91_pending = Some(due);
        self.service91_report_at = now_ms.saturating_add(SERVICE91_REPORT_MIN_MS);
        self.arm_ack(now_ms, Ack::Service91Report);
        Some(n)
    }

    fn arm_ack(&mut self, now_ms: u64, kind: Ack) {
        self.arm(Wait::Ack {
            kind,
            deadline: now_ms.saturating_add(REPLY_MS),
        });
    }
}

/// Take the values of `sent` into `into`.
fn service91_merge(into: &mut Service91Report, sent: Service91Report) {
    if sent.faults.is_some() {
        into.faults = sent.faults;
    }
    if sent.pm1.is_some() {
        into.pm1 = sent.pm1;
    }
    if sent.pm10.is_some() {
        into.pm10 = sent.pm10;
    }
    if sent.curve.is_some() {
        into.curve = sent.curve;
    }
}

/// `"a,b,-,c"`: the fields of 91:30, `-` for an absent one.
fn write_csv(writer: &mut Writer<'_>, fields: &[Option<i32>]) -> Result<(), ()> {
    writer.byte(b'"')?;
    for (index, field) in fields.iter().enumerate() {
        if index > 0 {
            writer.byte(b',')?;
        }
        match field {
            Some(value) => writer.i32(*value)?,
            None => writer.byte(b'-')?,
        }
    }
    writer.byte(b'"')
}

fn write_line(
    out: &mut [u8],
    body: impl FnOnce(&mut Writer<'_>) -> Result<(), ()>,
) -> Option<usize> {
    let mut writer = Writer::new(out);
    body(&mut writer).ok()?;
    writer.cr().ok()?;
    Some(writer.len())
}

fn write_get(
    writer: &mut Writer<'_>,
    n: u8,
    id: &[(u16, u16); BATCH],
    view: &View,
    profile: &Profile,
) -> Result<(), ()> {
    let mut index = 0usize;
    while index < usize::from(n) {
        let (siid, piid) = *id.get(index).ok_or(())?;
        let mark = writer.len();
        let written = write_get_one(writer, siid, piid, view, profile);
        // One byte stays free for the CR. Entries that do not fit are left out; the ESP32
        // keeps its own pending status (-4004) for them, as with the stock 300-byte buffer.
        if written.is_err() || writer.room() == 0 {
            writer.rewind(mark);
            break;
        }
        index = index.saturating_add(1);
    }
    Ok(())
}

fn write_get_one(
    writer: &mut Writer<'_>,
    siid: u16,
    piid: u16,
    view: &View,
    profile: &Profile,
) -> Result<(), ()> {
    writer.sp()?;
    writer.u16(siid)?;
    writer.sp()?;
    writer.u16(piid)?;
    writer.sp()?;
    match lookup(siid, piid, view, profile) {
        Ok(spell) => {
            writer.i32(code::OK)?;
            writer.sp()?;
            write_value(writer, spell)
        }
        Err(status) => writer.i32(status),
    }
}

fn write_set(
    writer: &mut Writer<'_>,
    n: u8,
    prop: &[SetProp; BATCH],
    code: &[i32; BATCH],
) -> Result<(), ()> {
    let mut index = 0usize;
    while index < usize::from(n) {
        let item = prop.get(index).ok_or(())?;
        let status = code.get(index).copied().unwrap_or(code::UNKNOWN);
        writer.sp()?;
        writer.u16(item.siid)?;
        writer.sp()?;
        writer.u16(item.piid)?;
        writer.sp()?;
        writer.i32(status)?;
        index = index.saturating_add(1);
    }
    Ok(())
}

fn write_report(writer: &mut Writer<'_>, view: &View, profile: &Profile) -> Result<bool, ()> {
    let mut any = false;
    let mut push = |(siid, piid), value: Option<Spell>| -> Result<(), ()> {
        if let Some(spell) = value {
            writer.sp()?;
            writer.u16(siid)?;
            writer.sp()?;
            writer.u16(piid)?;
            writer.sp()?;
            write_value(writer, spell)?;
            any = true;
        }
        Ok(())
    };
    match profile.properties {
        Properties::V17 => mb3::FIELDS
            .into_iter()
            .try_for_each(|id| push(id, mb3::lookup(id.0, id.1, view).ok()))?,
        Properties::Mapped(base, extra) => base
            .iter()
            .chain(extra)
            .try_for_each(|&(key, field)| push(key, profile.value(field, view)))?,
    }
    Ok(any)
}

fn write_value(writer: &mut Writer<'_>, spell: Spell) -> Result<(), ()> {
    match spell {
        Spell::Bool(true) => writer.str("true"),
        Spell::Bool(false) => writer.str("false"),
        Spell::Num(value) => writer.u16(value),
        Spell::Deci(value) => writer.deci(value),
        Spell::Int(value) => writer.i32(value),
        Spell::Big(value) => writer.u32(value),
        Spell::Word(word) => {
            writer.byte(b'"')?;
            writer.str(word)?;
            writer.byte(b'"')
        }
        Spell::Bands(bands) => {
            writer.byte(b'"')?;
            for (index, value) in bands.into_iter().enumerate() {
                if index > 0 {
                    writer.byte(b',')?;
                }
                writer.u16(value)?;
            }
            writer.byte(b'"')
        }
        Spell::Uid(uid) => hex_list(writer, uid.iter().rev().copied()),
        Spell::UidText(uid) => {
            writer.byte(b'"')?;
            for (index, byte) in uid.into_iter().enumerate() {
                if index > 0 {
                    writer.byte(b':')?;
                }
                for digit in [byte >> 4, byte & 15] {
                    writer.byte(*b"0123456789ABCDEF".get(usize::from(digit)).ok_or(())?)?;
                }
            }
            writer.byte(b'"')
        }
        Spell::Page(page) => hex_list(writer, page.into_iter()),
        Spell::Quoted(value) => {
            writer.byte(b'"')?;
            writer.u16(value)?;
            writer.byte(b'"')
        }
        Spell::Csv(fields) => write_csv(writer, &fields),
        Spell::LastStop(last) => {
            writer.byte(b'"')?;
            writer.u16(last.cause.into())?;
            match last.note {
                Some((step, reason)) => {
                    writer.byte(b',')?;
                    writer.u16(step.into())?;
                    writer.byte(b',')?;
                    writer.u16(reason.into())?;
                }
                None => writer.str(",-,-")?,
            }
            writer.byte(b'"')
        }
        Spell::Image(len, crc) => {
            writer.byte(b'"')?;
            writer.u32(len)?;
            writer.byte(b',')?;
            hex_fixed(writer, &crc.to_be_bytes())?;
            writer.byte(b'"')
        }
        Spell::Version(major, minor, patch, build) => {
            writer.byte(b'"')?;
            writer.u16(major)?;
            writer.byte(b'.')?;
            writer.u16(minor)?;
            writer.byte(b'.')?;
            writer.u16(patch)?;
            writer.byte(b'+')?;
            hex_fixed(writer, &build.to_be_bytes())?;
            writer.byte(b'"')
        }
        Spell::Hex(bytes, len) => {
            writer.byte(b'"')?;
            hex_fixed(writer, bytes.get(..usize::from(len)).unwrap_or_default())?;
            writer.byte(b'"')
        }
        Spell::Kind(header) => {
            writer.str("\"H")?;
            hex_fixed(writer, &[header])?;
            writer.byte(b'"')
        }
        Spell::Cola(cola) => {
            writer.byte(b'"')?;
            let (first, second) = cola.split_at(16);
            for half in [first, second] {
                for &byte in half.iter().take_while(|&&b| b != 0) {
                    // Only printable text; anything else ends that half, as a NUL would.
                    if !(0x20..0x7f).contains(&byte) || byte == b'"' {
                        break;
                    }
                    writer.byte(byte)?;
                }
            }
            writer.byte(b'"')
        }
    }
}

/// Two lower-case hex digits per byte.
fn hex_fixed(writer: &mut Writer<'_>, bytes: &[u8]) -> Result<(), ()> {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    for &byte in bytes {
        writer.byte(*DIGITS.get(usize::from(byte >> 4)).ok_or(())?)?;
        writer.byte(*DIGITS.get(usize::from(byte & 0x0F)).ok_or(())?)?;
    }
    Ok(())
}

/// `"a:b:c"` in lower-case hex without leading zeros, as `%x`.
fn hex_list(writer: &mut Writer<'_>, bytes: impl Iterator<Item = u8>) -> Result<(), ()> {
    writer.byte(b'"')?;
    for (index, byte) in bytes.enumerate() {
        if index > 0 {
            writer.byte(b':')?;
        }
        writer.hex(byte)?;
    }
    writer.byte(b'"')
}

/// Service 91 is shared. Only a v17 product can access the EEPROM-backed namespace.
fn lookup(siid: u16, piid: u16, view: &View, profile: &Profile) -> Result<Spell, i32> {
    if siid == EXT_SIID && service91_listed(piid) {
        return service91_value(siid, piid, &view.service91).ok_or(code::FAILED);
    }
    match profile.properties {
        Properties::V17 => mb3::lookup(siid, piid, view),
        Properties::Mapped(..) => profile.read((siid, piid), view),
    }
}

/// A counter as MIIO carries it: the stock grammar's integers stop at `i32::MAX`, so a larger
/// value (an erased EEPROM cell reads `0xFFFF_FFFF`) is no value at all.
fn big(value: u32) -> Option<Spell> {
    (value <= i32::MAX.unsigned_abs()).then_some(Spell::Big(value))
}

/// Extension version answered at 91:1.
pub const EXTENSION_VERSION: u16 = 1;

/// Service 91 values (`MIIO_EXTENSIONS.md` §3). The write-only ids have none.
fn service91_value(siid: u16, piid: u16, ext: &Service91) -> Option<Spell> {
    if siid != EXT_SIID {
        return None;
    }
    match piid {
        1 => Some(Spell::Num(EXTENSION_VERSION)),
        2 => Some(Spell::Num(ext.caps)),
        3 => Some(Spell::Num(ext.faults)),
        4 => ext.image.map(|(len, crc)| Spell::Image(len, crc)),
        5 => {
            let (major, minor, patch, build) = ext.version;
            Some(Spell::Version(major, minor, patch, build))
        }
        6 => ext.uid.map(|uid| Spell::Hex(uid, 12)),
        7 => Some(Spell::LastStop(ext.last_stop)),
        10 => ext.pm1.map(Spell::Num),
        11 => ext.pm10.map(Spell::Num),
        12 => ext.sensor_fan.map(Spell::Num),
        13 => ext.sensor_serial.map(|words| {
            let mut bytes = [0u8; 12];
            for (dst, word) in bytes.as_chunks_mut::<2>().0.iter_mut().zip(words) {
                *dst = word.to_be_bytes();
            }
            Spell::Hex(bytes, 10)
        }),
        14 => ext.sensor_kind.map(Spell::Kind),
        30 => ext.curve.map(Spell::Csv),
        _ => None,
    }
}

/// Whether a service 91 id is in `MIIO_EXTENSIONS.md` §3.
#[must_use]
pub const fn service91_listed(piid: u16) -> bool {
    matches!(piid, 1..=7 | 10..=14 | 20 | 21 | 30..=33)
}

/// Whether a service 91 id is written (91:20, 91:21 and 91:31–91:33).
#[must_use]
pub const fn service91_writable(piid: u16) -> bool {
    matches!(piid, 20 | 21 | 31..=33)
}
