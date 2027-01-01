//! Complete host UART exchanges against an in-memory property handler.

use smartmi_link::{Dialect, Frame, Link, Properties, Protocol, Startup, UartTx, Value, code};

// Model-only fixtures. Production declarations run in the application and ARM tests.
const fn fixture(model: &'static str, dialect: Dialect) -> Protocol {
    Protocol {
        model,
        dialect,
        ble_product: 0,
        revisions: &[],
        startup: Startup::ModelFirst,
        identity_requests: true,
    }
}
const CA4: &Protocol = &fixture("zhimi.humidifier.ca4", Dialect::Numeric);
const ZA3: &Protocol = &fixture("zhimi.fan.za3", Dialect::Legacy);
const ZA4: &Protocol = &fixture("zhimi.fan.za4", Dialect::Legacy);
const ZA5: &Protocol = &fixture("zhimi.fan.za5", Dialect::Numeric);

#[derive(Clone)]
struct Appliance {
    model: &'static Protocol,
    power: bool,
}

impl Appliance {
    fn new(model: &'static Protocol) -> Self {
        Self {
            model,
            power: false,
        }
    }
}

impl Properties for Appliance {
    fn protocol(&self) -> &'static Protocol {
        self.model
    }

    fn numeric_mask(&self, siid: u16, piid: u16) -> u8 {
        if (siid, piid) == (2, 1) { 0x20 } else { 0x80 }
    }

    fn legacy_mask(&self, _: &str) -> u8 {
        0x08
    }

    fn read_numeric(&self, siid: u16, piid: u16) -> Result<Value, i32> {
        match (siid, piid) {
            (2, 1) => Ok(Value::Bool(self.power)),
            (3, 7) => Ok(Value::DecimalTenths(-3)),
            _ => Err(code::NOT_FOUND),
        }
    }

    fn write_numeric(&mut self, siid: u16, piid: u16, value: Value) -> Result<(), i32> {
        match (siid, piid, value) {
            (2, 1, Value::Bool(power)) => {
                self.power = power;
                Ok(())
            }
            (2, 1, _) => Err(code::BAD_VALUE),
            (2, 8, Value::Bool(_)) => Ok(()),
            _ => Err(code::UNKNOWN),
        }
    }

    fn read_legacy(&self, name: &str) -> Result<Value, i32> {
        match name {
            "power" => Ok(Value::Text(if self.power { "on" } else { "off" })),
            "speed_level" => Ok(Value::Int(49)),
            _ => Err(code::NOT_FOUND),
        }
    }

    fn write_legacy(&mut self, name: &str, value: Value) -> Result<(), i32> {
        match (name, value) {
            ("power", Value::Text("on" | "off")) => {
                self.power = value == Value::Text("on");
                Ok(())
            }
            ("power", _) => Err(code::BAD_VALUE),
            ("angle", _) if !self.power => Err(code::POWER_OFF),
            _ => Err(code::UNKNOWN),
        }
    }
}

fn receive(link: &mut Link, now_ms: u64, properties: &mut Appliance, line: &[u8]) -> Option<Frame> {
    let (terminator, body) = line.split_last().unwrap();
    for &byte in body {
        assert!(link.receive(byte, now_ms, properties).is_none());
    }
    link.receive(*terminator, now_ms, properties)
}

fn assert_frame(frame: Option<Frame>, expected: &[u8]) {
    assert_eq!(frame.unwrap().as_bytes(), expected);
}

fn connect(model: &'static Protocol, identity: &[u8], properties: &mut Appliance) -> Link {
    let mut link = Link::new(model);
    assert_frame(link.poll(0), identity);
    assert!(receive(&mut link, 1, properties, b"ok\r").is_none());
    assert!(link.poll(200).is_none());
    assert_frame(link.poll(201), b"get_down\r");
    link
}

#[test]
fn numeric_batches_set_and_read_back_in_order() {
    for (model, identity) in [
        (CA4, &b"model zhimi.humidifier.ca4\r"[..]),
        (ZA5, &b"model zhimi.fan.za5\r"[..]),
    ] {
        let mut appliance = Appliance::new(model);
        let mut link = connect(model, identity, &mut appliance);
        assert_frame(
            receive(
                &mut link,
                202,
                &mut appliance,
                b"down set_properties 2 1 true 2 1 4 2 2 3\r",
            ),
            b"result 2 1 0 2 1 -4005 2 2 -4003\r",
        );
        assert!(receive(&mut link, 203, &mut appliance, b"ok\r").is_none());
        assert_frame(link.poll(403), b"get_down\r");
        assert_frame(
            receive(
                &mut link,
                404,
                &mut appliance,
                b"down get_properties 2 1 3 7 9 2\r",
            ),
            b"result 2 1 0 true 3 7 0 -0.3 9 2 -4001\r",
        );
    }
}

#[test]
fn legacy_requires_quoted_keywords_and_preserves_read_order() {
    for (model, identity) in [
        (ZA3, &b"model zhimi.fan.za3\r"[..]),
        (ZA4, &b"model zhimi.fan.za4\r"[..]),
    ] {
        let mut appliance = Appliance::new(model);
        let mut link = connect(model, identity, &mut appliance);
        for (now, command, response) in [
            (
                202,
                &b"down set_angle 999\r"[..],
                &b"error \"device_poweroff\" -6011\r"[..],
            ),
            (
                403,
                &b"down set_power on\r"[..],
                &b"error \"invalid arg\" -5001\r"[..],
            ),
            (
                604,
                &b"down set_power \"on\"\r"[..],
                &b"result \"ok\"\r"[..],
            ),
            (
                805,
                &b"down get_prop \"power\",\"speed_level\",\"battery\"\r"[..],
                &b"result \"on\",49,\"null\"\r"[..],
            ),
            (
                1006,
                &b"down get_prop \"power\" \"speed_level\"\r"[..],
                &b"result \"on\"\r"[..],
            ),
        ] {
            assert_frame(receive(&mut link, now, &mut appliance, command), response);
            assert!(receive(&mut link, now + 1, &mut appliance, b"ok\r").is_none());
            assert_frame(link.poll(now + 201), b"get_down\r");
        }
        assert!(appliance.power);
    }
}

#[test]
fn dialect_mismatch_and_all_update_verbs_leave_the_session_live() {
    for model in [CA4, ZA3, ZA4, ZA5] {
        let mut appliance = Appliance::new(model);
        let identity = format!("model {}\r", model.model);
        let mut link = connect(model, identity.as_bytes(), &mut appliance);
        let (other, error) = match model.dialect {
            Dialect::Numeric => (
                &b"down set_power \"on\"\r"[..],
                &b"error \"command error\" -5001\r"[..],
            ),
            Dialect::Legacy => (
                &b"down set_properties 2 1 true\r"[..],
                &b"error \"method not found\" -5000\r"[..],
            ),
        };
        for (index, command) in [
            other,
            b"down update_fw\r",
            b"down update_fw auto\r",
            b"down update_fw force\r",
            b"down action 2 1\r",
            b"down MIIO_net_change cloud\r",
        ]
        .into_iter()
        .enumerate()
        {
            let now = 202 + 201 * index as u64;
            assert_frame(receive(&mut link, now, &mut appliance, command), error);
            assert!(receive(&mut link, now + 1, &mut appliance, b"ok\r").is_none());
            assert_frame(link.poll(now + 201), b"get_down\r");
            assert!(!appliance.power);
        }
    }
}

#[test]
fn malformed_batches_and_unsolicited_or_expired_commands_never_apply() {
    let mut appliance = Appliance::new(CA4);
    let mut link = Link::new(CA4);
    let valid = b"down set_properties 2 1 true\r";
    assert!(receive(&mut link, 0, &mut appliance, valid).is_none());
    assert_frame(link.poll(0), b"model zhimi.humidifier.ca4\r");
    assert!(receive(&mut link, 1, &mut appliance, valid).is_none());
    assert!(receive(&mut link, 1, &mut appliance, b"ok\r").is_none());
    assert_frame(link.poll(201), b"get_down\r");
    assert!(receive(&mut link, 1201, &mut appliance, valid).is_none());
    assert_frame(link.poll(1201), b"get_down\r");
    assert_frame(
        receive(
            &mut link,
            1202,
            &mut appliance,
            b"down set_properties 2 1 true 2\r",
        ),
        b"error \"command error\" -5001\r",
    );
    assert!(receive(&mut link, 1203, &mut appliance, valid).is_none());
    assert!(!appliance.power);
}

#[test]
fn overlong_or_binary_input_is_discarded_until_the_next_terminator() {
    let mut appliance = Appliance::new(CA4);
    let mut link = connect(CA4, b"model zhimi.humidifier.ca4\r", &mut appliance);
    for command in [vec![b' '; 512], vec![0]] {
        for byte in command {
            assert!(link.receive(byte, 202, &mut appliance).is_none());
        }
        assert!(
            receive(
                &mut link,
                202,
                &mut appliance,
                b"down set_properties 2 1 true\r"
            )
            .is_none()
        );
    }
    assert!(!appliance.power);
    assert_frame(
        receive(
            &mut link,
            203,
            &mut appliance,
            b"\ndown set_properties 2 1 true\r",
        ),
        b"result 2 1 0\r",
    );
    assert!(appliance.power);
}

#[test]
fn the_hal_adapter_receives_one_complete_frame() {
    struct Port(Vec<u8>);
    impl UartTx for Port {
        type Error = core::convert::Infallible;

        fn write_frame(&mut self, bytes: &[u8]) -> Result<(), Self::Error> {
            self.0.extend_from_slice(bytes);
            Ok(())
        }
    }

    let mut link = Link::new(ZA3);
    let mut port = Port(Vec::new());
    link.poll(0).unwrap().send(&mut port).unwrap();
    assert_eq!(port.0, b"model zhimi.fan.za3\r");
}

#[test]
fn a_partial_expired_reply_cannot_turn_its_suffix_into_a_new_command() {
    let mut appliance = Appliance::new(CA4);
    let mut link = connect(CA4, b"model zhimi.humidifier.ca4\r", &mut appliance);
    for &byte in b"down malformed " {
        assert!(link.receive(byte, 202, &mut appliance).is_none());
    }
    assert_frame(link.poll(1201), b"get_down\r");
    let set = b"down set_properties 2 1 true\r";
    assert!(receive(&mut link, 1202, &mut appliance, set).is_none());
    assert!(!appliance.power);
    assert_frame(
        receive(&mut link, 1203, &mut appliance, set),
        b"result 2 1 0\r",
    );
    assert!(appliance.power);
}

#[test]
fn an_acknowledgement_must_begin_after_the_current_announcement() {
    for retry in [false, true] {
        let mut link = Link::new(ZA3);
        let mut appliance = Appliance::new(ZA3);
        if retry {
            assert_frame(link.poll(0), b"model zhimi.fan.za3\r");
        }
        assert!(link.receive(b'o', 999, &mut appliance).is_none());
        assert_frame(link.poll(1000), b"model zhimi.fan.za3\r");
        assert!(receive(&mut link, 1001, &mut appliance, b"k\r").is_none());
        assert!(link.poll(1201).is_none());
        assert!(receive(&mut link, 1202, &mut appliance, b"ok\r").is_none());
        assert_frame(link.poll(1402), b"get_down\r");
    }
}

#[test]
fn a_large_batch_includes_the_last_off_or_applies_nothing() {
    for count in [27, 28] {
        let mut unit = Appliance::new(CA4);
        let mut link = connect(CA4, b"model zhimi.humidifier.ca4\r", &mut unit);
        let request = format!(
            "down set_properties 2 1 true{} 2 1 false\r",
            " 65535 65535 0".repeat(count)
        );
        let reply = receive(&mut link, 202, &mut unit, request.as_bytes());
        if count == 27 {
            let expected = format!("result 2 1 0{} 2 1 0\r", " 65535 65535 -4003".repeat(count));
            assert_eq!(expected.len(), 505);
            assert_frame(reply, expected.as_bytes());
        } else {
            assert_frame(reply, b"error \"command error\" -5001\r");
        }
        assert!(!unit.power);
    }
}

#[test]
fn an_overflowing_read_never_returns_a_misleading_prefix() {
    let mut unit = Appliance::new(ZA5);
    let mut numeric = connect(ZA5, b"model zhimi.fan.za5\r", &mut unit);
    let get = format!("down get_properties{}\r", " 65535 65535".repeat(32));
    assert_frame(
        receive(&mut numeric, 202, &mut unit, get.as_bytes()),
        b"error \"command error\" -5001\r",
    );
    let mut unit = Appliance::new(ZA4);
    let mut legacy = connect(ZA4, b"model zhimi.fan.za4\r", &mut unit);
    let get = format!("down get_prop {}\r", vec!["\"x\""; 80].join(","));
    assert_frame(
        receive(&mut legacy, 202, &mut unit, get.as_bytes()),
        b"error \"invalid arg\" -5001\r",
    );
}

#[test]
fn the_announced_identity_owns_the_exchange_even_within_one_dialect() {
    for (model, other, command, response) in [
        (
            CA4,
            ZA5,
            &b"down set_properties 2 1 true\r"[..],
            &b"result 2 1 0\r"[..],
        ),
        (ZA3, ZA4, b"down set_power \"on\"\r", b"result \"ok\"\r"),
    ] {
        let mut owner = Appliance::new(model);
        let mut unrelated = Appliance::new(other);
        let mut link = connect(
            model,
            format!("model {}\r", model.model).as_bytes(),
            &mut owner,
        );
        assert!(receive(&mut link, 202, &mut unrelated, command).is_none());
        assert!(!unrelated.power);
        assert_frame(receive(&mut link, 203, &mut owner, command), response);
        assert!(owner.power);
    }
}

#[test]
fn persistence_metadata_tracks_only_accepted_writes_and_complete_batches() {
    let overflow = format!(
        "down set_properties 2 1 true{}\r",
        " 65535 65535 0".repeat(28)
    );
    for (model, command, expected) in [
        (CA4, "down get_properties 2 1\r", None),
        (CA4, "down set_properties 2 1 false\r", Some(0x20)),
        (CA4, "down set_properties 9 2 1 2 1 true\r", Some(0x20)),
        (
            CA4,
            "down set_properties 2 1 true 2 8 false 2 1 4\r",
            Some(0xa0),
        ),
        (CA4, "down set_properties 2 1 1\r", None),
        (CA4, overflow.as_str(), None),
        (ZA4, "down set_power \"off\"\r", Some(0x08)),
        (ZA4, "down set_power true\r", None),
        (ZA4, "down get_prop \"power\"\r", None),
    ] {
        let mut unit = Appliance::new(model);
        let mut link = connect(
            model,
            format!("model {}\r", model.model).as_bytes(),
            &mut unit,
        );
        let response = receive(&mut link, 202, &mut unit, command.as_bytes()).unwrap();
        assert_eq!(response.accepted_set(), expected.is_some(), "{command}");
        assert_eq!(response.field_mask(), expected.unwrap_or(0), "{command}");
    }
}
