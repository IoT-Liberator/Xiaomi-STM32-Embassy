//! Complete host UART exchanges against an in-memory property handler.

use smartmi_link::{Frame, Link, Model, Properties, UartTx, Value, code};

#[derive(Default)]
struct Appliance {
    power: bool,
}

impl Properties for Appliance {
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

fn connect(model: Model, identity: &[u8], properties: &mut Appliance) -> Link {
    let mut link = Link::new(model);
    assert_frame(link.poll(0), identity);
    assert!(receive(&mut link, 1, properties, b"ok\r").is_none());
    assert!(link.poll(200).is_none());
    assert_frame(link.poll(201), b"get_down\r");
    link
}

#[test]
fn numeric_batches_set_and_read_back_in_order() {
    let mut appliance = Appliance::default();
    for (model, identity) in [
        (Model::Ca4, &b"model zhimi.humidifier.ca4\r"[..]),
        (Model::Za5, &b"model zhimi.fan.za5\r"[..]),
    ] {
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
        (Model::Za3, &b"model zhimi.fan.za3\r"[..]),
        (Model::Za4, &b"model zhimi.fan.za4\r"[..]),
    ] {
        let mut appliance = Appliance::default();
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
    for model in [Model::Ca4, Model::Za3, Model::Za4, Model::Za5] {
        let mut appliance = Appliance::default();
        let identity = format!("model {}\r", model.id());
        let mut link = connect(model, identity.as_bytes(), &mut appliance);
        let (other, error) = match model {
            Model::Ca4 | Model::Za5 => (
                &b"down set_power \"on\"\r"[..],
                &b"error \"command error\" -5001\r"[..],
            ),
            Model::Za3 | Model::Za4 => (
                &b"down set_properties 2 1 true\r"[..],
                &b"error \"method not found\" -5000\r"[..],
            ),
        };
        for (index, command) in [
            other,
            b"down update_fw\r",
            b"down update_fw auto\r",
            b"down update_fw force\r",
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
    let mut appliance = Appliance::default();
    let mut link = Link::new(Model::Ca4);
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
    let mut appliance = Appliance::default();
    let mut link = connect(Model::Ca4, b"model zhimi.humidifier.ca4\r", &mut appliance);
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

    let mut link = Link::new(Model::Za3);
    let mut port = Port(Vec::new());
    link.poll(0).unwrap().send(&mut port).unwrap();
    assert_eq!(port.0, b"model zhimi.fan.za3\r");
}

#[test]
fn a_partial_expired_reply_cannot_turn_its_suffix_into_a_new_command() {
    let mut appliance = Appliance::default();
    let mut link = connect(Model::Ca4, b"model zhimi.humidifier.ca4\r", &mut appliance);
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
