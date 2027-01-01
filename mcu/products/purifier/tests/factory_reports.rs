//! Factory radio reports across network interruptions and delayed sensor readings.
#![allow(clippy::arithmetic_side_effects, clippy::expect_used)]

use miio_device::{Device, DeviceState, LINE_MAX, NetState, PEER_LOST_MS, REPLY_MS, profile::Tag};
use purifier_profiles::Model;
use purifier_profiles::wire::Product;
const MB3: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Mb3.expect_buffered());
const MEB1: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Meb1.expect_buffered());
const VB4: purifier_profiles::wire::Product =
    *purifier_profiles::wire::product(Model::Vb4.expect_buffered());

const FILTER_TAG: Tag = Tag {
    uid: [1, 2, 3, 4, 5, 6, 7],
    pages: Some(*b"0000123400000000"),
};

struct Radio {
    device: Device,
    now: u64,
    online: bool,
    network_change: bool,
    connected: bool,
}

impl Radio {
    fn new(product: &'static Product, online: bool) -> Self {
        Self {
            device: Device::with_profile(0, *b"0100", &product.wire),
            now: 0,
            online,
            network_change: false,
            connected: true,
        }
    }

    fn set_online(&mut self, online: bool) {
        self.online = online;
        self.network_change = true;
    }

    fn advance(&mut self, view: &DeviceState, elapsed_ms: u64) -> Reports {
        let mut reports = Reports::default();
        let mut out = [0; LINE_MAX + 1];
        for _ in 0..elapsed_ms {
            self.now += 1;
            loop {
                let len = self.device.poll_tx(self.now, view, &mut out);
                if len == 0 {
                    break;
                }
                let line =
                    std::str::from_utf8(out.get(..len).expect("output length")).expect("MIIO text");
                if let Some(fields) = line.strip_prefix("properties_changed ") {
                    reports.0.push(fields.trim_end_matches('\r').to_owned());
                }
                if !self.connected {
                    break;
                }
                let reply: &[u8] = match line {
                    "get_down\r" if self.network_change => {
                        self.network_change = false;
                        if self.online {
                            b"down MIIO_net_change cloud\r"
                        } else {
                            b"down MIIO_net_change offline\r"
                        }
                    }
                    "get_down\r" => b"down none\r",
                    "net\r" if self.online => b"cloud\r",
                    "net\r" => b"offline\r",
                    "mac\r" => b"020000000001\r",
                    "country_code\r" => b"EU\r",
                    "time posix\r" => b"1700000000\r",
                    _ => b"ok\r",
                };
                self.device.push(self.now, reply);
            }
        }
        reports
    }
}

#[derive(Debug, Default)]
struct Reports(Vec<String>);

impl Reports {
    fn values<'a>(&'a self, service: &'a str, property: &'a str) -> impl Iterator<Item = &'a str> {
        self.0.iter().flat_map(move |report| {
            let mut fields = report.split_ascii_whitespace();
            std::iter::from_fn(move || Some((fields.next()?, fields.next()?, fields.next()?)))
                .filter_map(move |(s, p, value)| (s == service && p == property).then_some(value))
        })
    }
}

fn assert_elite_lock_resync(replace_radio: bool) {
    let mut state = DeviceState::default();
    let mut radio = Radio::new(&MEB1, true);
    radio.advance(&state, 1000);
    assert_eq!(radio.device.network(), Some(NetState::Cloud));

    radio.set_online(false);
    radio.advance(&state, 1000);
    assert_eq!(radio.device.network(), Some(NetState::Offline));
    state.child_lock = true;
    let offline = radio.advance(&state, 1000);
    assert!(offline.values("8", "1").next().is_none(), "{offline:?}");

    if replace_radio {
        radio.connected = false;
        radio.advance(&state, PEER_LOST_MS + REPLY_MS);
        assert_eq!(radio.device.network(), None);
        radio.connected = true;
        let offline = radio.advance(&state, 2 * REPLY_MS);
        assert_eq!(radio.device.network(), Some(NetState::Offline));
        assert!(offline.values("8", "1").next().is_none(), "{offline:?}");
    }

    radio.set_online(true);
    let resumed = radio.advance(&state, 2000);
    assert_eq!(radio.device.network(), Some(NetState::Cloud));
    assert!(
        resumed.values("8", "1").any(|value| value == "true"),
        "{resumed:?}"
    );
}

#[test]
fn elite_resyncs_lock_changed_offline_after_cloud_returns() {
    assert_elite_lock_resync(false);
}

#[test]
fn elite_resyncs_lock_changed_offline_after_radio_replacement() {
    assert_elite_lock_resync(true);
}

#[test]
fn four_pro_reports_first_filter_values_that_arrive_after_scheduled_frames() {
    let mut state = DeviceState::default();
    let mut radio = Radio::new(&VB4, false);
    let boot = radio.advance(&state, 8000);
    assert!(boot.values("12", "1").next().is_none(), "{boot:?}");
    assert!(boot.values("12", "3").next().is_none(), "{boot:?}");

    state.model_state.tag = Some(FILTER_TAG);
    let tag = radio.advance(&state, 1800);
    let uid = tag.values("12", "1").any(|v| v == "\"7:6:5:4:3:2:1\"");
    let product = tag.values("12", "3").any(|v| v == "\"1234\"");

    state.power = true;
    let before_wear = radio.advance(&state, 5000);
    assert!(
        before_wear.values("4", "1").next().is_none(),
        "{before_wear:?}"
    );
    assert!(
        before_wear.values("4", "4").next().is_none(),
        "{before_wear:?}"
    );

    state.filter_life = Some(83);
    state.model_state.filter_days = Some(79);
    let wear = radio.advance(&state, 1800);
    let life = wear.values("4", "1").any(|v| v == "83");
    let days = wear.values("4", "4").any(|v| v == "79");
    assert!(
        uid && product && life && days,
        "uid={uid} product={product} life={life} days={days}: {tag:?} {wear:?}"
    );
}

#[test]
fn three_h_reports_the_first_pm_after_the_sensor_warmup_window() {
    let mut state = DeviceState::default();
    let mut radio = Radio::new(&MB3, false);
    radio.advance(&state, 5000);
    state.power = true;
    let warmup = radio.advance(&state, 14_000);
    assert!(warmup.values("3", "6").next().is_none(), "{warmup:?}");

    state.pm25 = Some(74);
    let report = radio.advance(&state, 1800);
    assert!(
        report.values("3", "6").any(|value| value == "74"),
        "{report:?}"
    );
}

#[test]
fn four_pro_warm_restart_refreshes_speed_band_without_repeating_tag() {
    let mut state = DeviceState::default();
    state.model_state.tag = Some(FILTER_TAG);
    state.model_state.coarse = Some(74);
    state.model_state.speed_band = Some(2);
    let mut radio = Radio::new(&VB4, false);
    radio.advance(&state, 8000);
    state.power = true;
    let first = radio.advance(&state, 5500);
    assert!(
        first.values("2", "5").any(|value| value == "2"),
        "{first:?}"
    );

    state.power = false;
    let stopped = radio.advance(&state, 1800);
    assert!(
        stopped.values("2", "1").any(|value| value == "false"),
        "{stopped:?}"
    );
    state.power = true;
    let restarted = radio.advance(&state, 1800);
    assert!(
        restarted.values("2", "1").any(|value| value == "true"),
        "{restarted:?}"
    );
    assert!(
        restarted.values("2", "5").any(|value| value == "2"),
        "{restarted:?}"
    );
    assert!(
        restarted.values("12", "1").next().is_none(),
        "{restarted:?}"
    );
    assert!(
        restarted.values("12", "3").next().is_none(),
        "{restarted:?}"
    );
}
