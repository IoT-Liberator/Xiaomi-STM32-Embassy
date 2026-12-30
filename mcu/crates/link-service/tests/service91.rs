//! Service 91 through [`HostLink`]. See `docs/MIIO_EXTENSIONS.md` for the
//! installed version, pairing code, curve writes, fault mask and capabilities.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::indexing_slicing,
    clippy::arithmetic_side_effects
)]
use link_service::{
    CurveOutput, FwVersion, HostLink, Identity, LINE_OUT, Particles, QrRequest, Snapshot,
    curve_state,
};
use miio_device::POLL_MS;
use purifier_core::{Controller, Mode, Settings};

const CODE: &str = "MT:Y.K9042C00KA0648G00";

/// The fixture supplies the MSIG bytes read from flash on 3H. The production
/// startup passes the same decoded fields to `FwVersion::running`.
/// `Rig::ask` waits for `get_down`, feeds the CR-terminated GET through
/// `HostLink::on_bytes`, then pulls the reply through `HostLink::poll_tx`.
/// That exercises `line::parse`, `Device`'s pending GET and the formatting of
/// the 91:5 version chosen from the `Service91` property state.
#[test]
fn get_version_uses_the_slot_before_the_workspace_and_build() {
    const GET: &str = "down get_properties 91 5";
    let mut header = [0; slot_image::SIGNED_HEADER_LEN];
    let length = 8192_u32.to_le_bytes();
    header[4..8].copy_from_slice(&length);
    header[8..12].copy_from_slice(b"MSIG");
    header[12..16].copy_from_slice(&[1, 0, 1, 1]); // Format, kind and algorithm.
    header[16..22].copy_from_slice(&[2, 0, 3, 0, 4, 0]); // 2.3.4
    header[24..28].copy_from_slice(&0xabcd_u32.to_le_bytes());
    header[28..32].copy_from_slice(&length);
    let ask = |bytes: &[u8]| {
        let version = FwVersion::running(slot_image::signed_version(bytes));
        Rig::with_version(true, version).ask(GET)
    };
    assert_eq!(ask(&header), "result 91 5 0 \"2.3.4+0000abcd\"\r");

    // A block for a different length cannot name the installed application.
    header[28] = 1;
    let build = u32::from_str_radix(option_env!("FIRMWARE_BUILD").unwrap_or(""), 16).unwrap_or(0);
    let version = env!("CARGO_PKG_VERSION");
    let expected = format!("result 91 5 0 \"{version}+{build:08x}\"\r");
    assert_eq!(ask(&header), expected);
    assert_eq!(ask(&[]), expected);
}

fn controller(active: bool) -> Controller {
    let settings = Settings {
        power: true,
        mode: Mode::Auto,
        fan_level: 1,
        favorite_level: 0,
        child_lock: false,
        buzzer: true,
        brightness: 2,
    };
    if active {
        Controller::for_profile(settings, &purifier_profiles::ZA1).unwrap()
    } else {
        Controller::new(settings, None)
    }
}

struct Rig {
    link: HostLink,
    ctl: Controller,
    now: u64,
    snap: Snapshot,
}

impl Rig {
    fn new(active: bool) -> Self {
        Self::with_version(
            active,
            FwVersion {
                major: 0,
                minor: 1,
                patch: 0,
                build: 0,
            },
        )
    }

    fn with_version(active: bool, fw: FwVersion) -> Self {
        let mut rig = Self {
            link: HostLink::new(
                Identity {
                    fw,
                    image: Some((1000, 0xdead_beef)),
                    uid: None,
                    last_stop: None,
                },
                0,
                purifier_profiles::Model::Mb3,
            ),
            ctl: controller(active),
            now: 0,
            snap: Snapshot::default(),
        };
        // Identity lines, then the probe.
        for _ in 0..3 {
            let line = rig.pull();
            assert!(!line.is_empty());
            rig.feed("ok");
        }
        assert_eq!(rig.ask("down get_properties 91 1"), "result 91 1 0 1\r");
        assert!(rig.link.extended());
        rig
    }

    fn snapshot(&self) -> Snapshot {
        Snapshot {
            curve: self
                .snap
                .curve
                .or_else(|| Some(curve_state(&self.ctl, CurveOutput::default()))),
            ..self.snap
        }
    }

    fn pull(&mut self) -> String {
        let mut out = [0u8; LINE_OUT];
        let snap = self.snapshot();
        let line = self
            .link
            .poll_tx(self.now, self.ctl.settings(), snap, &mut out)
            .unwrap_or_default()
            .to_vec();
        String::from_utf8(line).unwrap()
    }

    fn feed(&mut self, line: &str) {
        self.link
            .on_bytes(self.now, format!("{line}\r").as_bytes(), &mut self.ctl);
    }

    /// Wait for the next poll (acknowledging anything else), answer it with `down`, and return
    /// the result line.
    fn ask(&mut self, down: &str) -> String {
        loop {
            self.now += POLL_MS;
            let line = self.pull();
            if line == "get_down\r" {
                break;
            }
            if !line.is_empty() {
                self.feed("ok");
            }
        }
        self.feed(down);
        let result = self.pull();
        self.feed("ok");
        result
    }

    fn set(&mut self, piid: u16, value: &str) -> String {
        self.ask(&format!("down set_properties 91 {piid} \"{value}\""))
    }
}

#[test]
fn a_pairing_code_is_checked_shown_hidden_and_never_readable() {
    let mut rig = Rig::new(true);
    let manual = "34970112332";
    assert_eq!(
        rig.set(20, &format!("600,{manual},{CODE}")),
        "result 91 20 0\r"
    );
    match rig.link.take_qr() {
        Some(QrRequest::Show(show)) => {
            assert_eq!(show.timeout_s, 600);
            assert_eq!(show.manual(), manual);
            assert_eq!(show.payload(), CODE);
        }
        other => panic!("expected a code, got {other:?}"),
    }
    assert_eq!(rig.set(20, ""), "result 91 20 0\r");
    assert_eq!(rig.link.take_qr(), Some(QrRequest::Hide));
    for bad in [
        format!("0,{manual},{CODE}"),
        format!("901,{manual},{CODE}"),
        format!("600,1234,{CODE}"),
        format!("600,{manual}"),
        format!("x,{manual},{CODE}"),
        format!("600,{manual},{}", "M".repeat(65)),
    ] {
        assert_eq!(rig.set(20, &bad), "result 91 20 -4005\r", "{bad}");
    }
    assert_eq!(rig.link.take_qr(), None);
    assert_eq!(
        rig.ask("down set_properties 91 20 5"),
        "result 91 20 -4005\r",
        "not a string"
    );
    // The code is never readable.
    assert_eq!(rig.ask("down get_properties 91 20"), "result 91 20 -4004\r");
}

#[test]
fn a_timeout_alone_marks_a_window_without_a_code() {
    let mut rig = Rig::new(true);
    assert_eq!(rig.set(20, "180"), "result 91 20 0\r");
    assert_eq!(rig.link.take_qr(), Some(QrRequest::Window(180)));
    for bad in ["0", "901", "x", "180,"] {
        assert_eq!(rig.set(20, bad), "result 91 20 -4005\r", "{bad}");
    }
    assert_eq!(rig.link.take_qr(), None);
    assert_eq!(rig.set(20, ""), "result 91 20 0\r");
    assert_eq!(rig.link.take_qr(), Some(QrRequest::Hide));
    rig.set(20, "900");
    assert_eq!(rig.link.take_qr(), Some(QrRequest::Window(900)));
    for _ in 0..40 {
        rig.now += 100;
        let _ = rig.pull();
    }
    assert_eq!(rig.link.take_qr(), Some(QrRequest::Hide));
}

#[test]
fn a_lost_host_hides_the_code() {
    let mut rig = Rig::new(true);
    rig.set(20, &format!("600,34970112332,{CODE}"));
    assert!(matches!(rig.link.take_qr(), Some(QrRequest::Show(_))));
    // No more answers.
    for _ in 0..40 {
        rig.now += 100;
        let _ = rig.pull();
    }
    assert!(!rig.link.extended());
    assert_eq!(rig.link.take_qr(), Some(QrRequest::Hide));
    assert_eq!(
        rig.link.take_identify(),
        Some(0),
        "identify stops with the host"
    );
}

#[test]
fn identify_takes_whole_seconds_up_to_600() {
    let mut rig = Rig::new(true);
    assert_eq!(rig.link.take_identify(), None);
    assert_eq!(rig.ask("down set_properties 91 21 30"), "result 91 21 0\r");
    assert_eq!(rig.link.take_identify(), Some(30));
    assert_eq!(rig.link.take_identify(), None, "taken once");
    assert_eq!(rig.ask("down set_properties 91 21 0"), "result 91 21 0\r");
    assert_eq!(rig.link.take_identify(), Some(0));
    assert_eq!(rig.ask("down set_properties 91 21 600"), "result 91 21 0\r");
    assert_eq!(rig.link.take_identify(), Some(600));
    for bad in ["601", "-1", "\"30\"", "true"] {
        assert_eq!(
            rig.ask(&format!("down set_properties 91 21 {bad}")),
            "result 91 21 -4005\r",
            "{bad}"
        );
    }
    assert_eq!(
        rig.link.take_identify(),
        None,
        "refused values change nothing"
    );
    assert_eq!(
        rig.ask("down get_properties 91 21"),
        "result 91 21 -4004\r",
        "write only"
    );
}

#[test]
fn curve_writes_reach_the_controller_and_stale_ones_are_refused() {
    let mut rig = Rig::new(true);
    assert_eq!(rig.set(31, "0,3,120,5,4"), "result 91 31 0\r");
    assert_eq!(rig.ctl.curve(purifier_core::CurveSet::Auto).rev, 3);
    // The accepted write owes a report of 91:30.
    let mut seen = false;
    for _ in 0..20 {
        rig.now += 50;
        let line = rig.pull();
        if line.starts_with("properties_changed 91 ") && line.contains(" 91 30 ") {
            assert!(line.contains(",3,120,5,4,"), "{line}");
            seen = true;
            rig.feed("ok");
            break;
        }
        if line == "get_down\r" {
            rig.feed("down none");
        } else if !line.is_empty() {
            rig.feed("ok");
        }
    }
    assert!(seen, "91:30 report missing");
    for (bad, code) in [
        ("0,0,120,5,4", -4005),
        ("2,4,120,5,4", -4005),
        ("0,4,120,5", -4005),
        ("0,4,abc,5,4", -4005),
        ("0,4,120,200,4", -4005),
    ] {
        assert_eq!(rig.set(31, bad), format!("result 91 31 {code}\r"), "{bad}");
    }
    // Set mode if: a stale generation is -4006, the current one is taken.
    let generation = rig.ctl.mode_gen();
    assert_eq!(
        rig.set(32, &format!("0,{},0,3,0", generation.wrapping_add(1))),
        "result 91 32 -4006\r"
    );
    assert_eq!(
        rig.set(32, &format!("0,{generation},0,3,0")),
        "result 91 32 0\r"
    );
    // Power and mode writes over 2:2 and 2:5 move the generation.
    rig.ask("down set_properties 2 5 1");
    assert_eq!(rig.ctl.mode_gen(), generation.wrapping_add(1));
    let generation = rig.ctl.mode_gen();
    assert_eq!(
        rig.set(33, &format!("{generation},0,-")),
        "result 91 33 0\r"
    );
    assert!(!rig.ctl.settings().power);
    assert_eq!(
        rig.set(33, &format!("{generation},1,-")),
        "result 91 33 -4006\r",
        "the accepted write moved the generation"
    );
    let generation = rig.ctl.mode_gen();
    assert_eq!(
        rig.set(33, &format!("{generation},-,-")),
        "result 91 33 -4005\r",
        "nothing to set"
    );
    assert_eq!(
        rig.set(33, &format!("{generation},2,-")),
        "result 91 33 -4005\r"
    );
}

#[test]
fn calibrated_curve_reports_boot_parameters_without_a_write() {
    let mut rig = Rig::new(true);
    let response = rig.ask("down get_properties 91 30");
    assert!(
        response.contains(",1,0,100,0,5,0,100,0,0,-,0,0"),
        "{response}"
    );
}

#[test]
fn v17_converts_only_the_two_speed_fields_when_serializing_a_curve() {
    // The test radio uses the v17 dialect with an unrelated motor calibration.
    let mut rig = Rig::new(true);
    rig.snap.curve = Some(curve_state(
        &rig.ctl,
        CurveOutput {
            pm25_avg_x10: Some(150),
            curve_target: 851,
            ramp_cmd: 403,
        },
    ));
    for _ in 0..2 {
        let reply = rig.ask("down get_properties 91 30");
        assert!(reply.ends_with(",150,212,100\"\r"), "{reply}");
        assert_eq!(
            rig.snap.curve.unwrap().record.running,
            (Some(150), 851, 403)
        );
    }
}

#[test]
fn without_an_active_curve_the_curve_writes_are_unknown() {
    let mut rig = Rig::new(false);
    assert_eq!(rig.set(31, "0,3,120,5,4"), "result 91 31 -4003\r");
    assert_eq!(rig.set(32, "1,0,1,0,0"), "result 91 32 -4003\r");
    let line = rig.ask("down get_properties 91 2");
    assert_eq!(line, "result 91 2 0 609\r");
}

#[test]
fn read_only_and_unknown_ids_are_refused_with_the_original_codes() {
    let mut rig = Rig::new(true);
    assert_eq!(rig.ask("down set_properties 91 3 1"), "result 91 3 -4002\r");
    assert_eq!(rig.ask("down set_properties 91 8 1"), "result 91 8 -4003\r");
    assert_eq!(rig.ask("down get_properties 91 8"), "result 91 8 -4001\r");
    assert_eq!(
        rig.ask("down get_properties 91 4"),
        "result 91 4 0 \"1000,deadbeef\"\r"
    );
}

#[test]
fn faults_and_particles_reach_service_91() {
    let mut rig = Rig::new(true);
    rig.snap.latched = true;
    rig.snap.th_fault = true;
    rig.snap.particles = Particles {
        kind: Some(0x42),
        pm1: Some(4),
        pm10: Some(20),
        fan: Some(620),
        serial: None,
    };
    assert_eq!(
        rig.ask("down get_properties 91 2 91 3 91 10 91 11 91 12 91 13 91 14"),
        "result 91 2 0 623 91 3 0 10 91 10 0 4 91 11 0 20 91 12 0 620 91 13 -4004 91 14 0 \"H42\"\r"
    );
}

#[test]
fn a_commissioning_request_from_the_panel_goes_out_as_an_event() {
    let mut rig = Rig::new(true);
    assert!(rig.link.request_commissioning());
    rig.now += 1;
    assert_eq!(rig.pull(), "event_occured 91 1\r");
    rig.feed("error");
    assert_eq!(
        rig.link.take_commissioning(),
        Some(link_service::CommissioningAnswer::Refused)
    );
}

#[test]
fn an_extended_host_gets_pm25_above_600() {
    let mut rig = Rig::new(true);
    rig.snap.pm25 = Some(900);
    assert_eq!(rig.ask("down get_properties 3 6"), "result 3 6 0 900\r");
    rig.snap.pm25 = Some(1200);
    assert_eq!(rig.ask("down get_properties 3 6"), "result 3 6 0 1000\r");
}

#[test]
fn only_fresh_local_gas_is_exported_with_explicit_provenance() {
    let mut r = Rig::new(true);
    let get = "down get_properties 91 16 91 17";
    let missing = "result 91 16 -4004 91 17 -4004\r";
    assert_eq!(r.ask(get), missing);
    r.link.air = Some(external_air::Sources::new());
    r.link
        .air
        .as_mut()
        .unwrap()
        .local_gas(Some(350), Some(0), r.now);
    assert_eq!(r.ask(get), "result 91 16 0 0 91 17 -4004\r");
    r.link
        .air
        .as_mut()
        .unwrap()
        .local_gas(Some(350), None, r.now);
    assert_eq!(r.ask(get), "result 91 16 -4004 91 17 0 1500\r");
    r.now += 5000;
    assert_eq!(r.ask(get), missing);
}

#[test]
fn auto_policy_is_versioned_independently_of_the_air_transport() {
    let mut r = Rig::new(true);
    let get = "down get_properties 91 60";
    assert_eq!(r.ask(get), "result 91 60 -4004\r");
    r.link.air = Some(external_air::Sources::new());
    assert_eq!(r.ask(get), "result 91 60 0 2\r");
}

#[test]
fn companion_range_queries_track_the_active_sensor_without_writing() {
    let mut rig = Rig::new(true);
    let query = "down range_get 91 62 3 6 0";
    let settings = rig.ctl.settings();
    assert_eq!(rig.ask(query), "result 91 62 -4004\r");
    for (header, maximum) in [(0x42, 999), (0x43, 1000), (0x44, 600)] {
        rig.snap.particles.kind = Some(header);
        rig.snap.pm25 = Some(maximum);
        let reply = format!("result 91 62 0 \"1,3,6,0,0,{maximum},1,0\"\r");
        assert_eq!(rig.ask(query), reply);
        assert_eq!(
            rig.ask("down range_get 91 62 3 6 1"),
            "result 91 62 -4003\r"
        );
        assert_eq!(
            rig.ask("down get_properties 3 6"),
            format!("result 3 6 0 {maximum}\r")
        );
        assert_eq!(rig.ask(query), reply);
    }
    assert_eq!(rig.ctl.settings(), settings);
}
