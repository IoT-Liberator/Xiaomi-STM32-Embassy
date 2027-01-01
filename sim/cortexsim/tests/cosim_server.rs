// Adapted from IoT-Liberator/CortexSim 72932f29. See CortexSim-LICENSE.
//! Product assertions over the public stdio interface. No real device or private images.
#[path = "protocol/peer.rs"]
mod peer;
use peer::Peer;
use serde_json::{json, Value};
use std::io::Write;
use std::process::{Command, Stdio};

fn server() -> std::ffi::OsString {
    std::env::var_os("CORTEXSIM_COSIM")
        .unwrap_or_else(|| env!("CARGO_BIN_EXE_ambassador-cosim").into())
}

/// The companion reads the sidecar before starting stdio. Exercise each
/// advertised constructor, not just the two boards in the OTA scenarios.
/// Independent expected wiring is in assembly/topology/tests.rs.
#[test]
fn the_sidecar_describes_the_server_and_every_board_opens() {
    let output = Command::new(env!("CARGO_BIN_EXE_ambassador-cosim"))
        .arg("--boards")
        .output()
        .unwrap();
    assert!(output.status.success());
    let index: Value = serde_json::from_slice(&output.stdout).unwrap();
    assert_eq!(index["version"], 1);
    let list = index["boards"].as_array().unwrap();
    let mut peer = Peer::spawn(
        &mut Command::new(env!("CARGO_BIN_EXE_ambassador-cosim")),
        "built assembly server",
    );
    let hello: Value = serde_json::from_str(&peer.ask(r#"{"op":"hello"}"#)).unwrap();
    assert_eq!(hello["protocol"], 1);
    let boards = hello["boards"].as_array().unwrap();
    assert_eq!(boards.len(), list.len());
    for (board, meta) in boards.iter().zip(list) {
        assert_eq!(board["name"], meta["name"]);
        let vectors = meta["app_vectors"].as_u64().unwrap();
        assert_eq!(board["app_vectors"], format!("0x{vectors:08x}"));
        let mut code = 0x20001000_u32.to_le_bytes().to_vec();
        code.extend_from_slice(&((vectors + 9) as u32).to_le_bytes());
        // The image starts at its application vectors. With no loader
        // and no after_reset override, a software reset must halt there.
        code.extend_from_slice(&[1, 0x48, 2, 0x49, 1, 0x60, 0xfe, 0xe7]); // ldr, ldr, str, b .
        code.extend_from_slice(&0xe000_ed0c_u32.to_le_bytes()); // AIRCR
        code.extend_from_slice(&0x05fa_0004_u32.to_le_bytes()); // SYSRESETREQ
        let image = code.iter().map(|b| format!("{b:02x}")).collect::<String>();
        let cmd = json!({"op":"open","board":meta["name"],"image":[{"hex":image,"at":vectors}]});
        let opened: Value = serde_json::from_str(&peer.ask(&cmd.to_string())).unwrap();
        assert_eq!(opened["ok"], true, "{opened}");
        assert_eq!(opened["link_uart"], meta["link_uart"]);
        let ports = opened["uarts"].as_array().unwrap();
        assert!(
            ports
                .windows(2)
                .all(|p| p[0].as_u64().unwrap() < p[1].as_u64().unwrap()),
            "protocol 1 lists UARTs in port order: {meta} {ports:?}"
        );
        assert!(ports.contains(&meta["pm_uart"]));
        let run: Value = serde_json::from_str(&peer.ask(r#"{"op":"run","ms":1}"#)).unwrap();
        assert_eq!(run["ok"], true);
        assert_eq!(run["now_ns"], 1_000_000);
        assert_eq!(run["halted"], true, "{meta} {run}");
        assert_eq!(run["resets"].as_array().unwrap().len(), 1, "{meta} {run}");
    }
    peer.close();
}

struct Session {
    peer: Peer,
    board: &'static str,
}

impl Session {
    fn open(product: &'static str, images: Value) -> (Self, Value) {
        let path = server();
        let mut s = Self {
            peer: Peer::spawn(&mut Command::new(path), "assembly server"),
            board: product,
        };
        let hello = s.request(json!({"op":"hello"}));
        s.board = peer::board_name(&hello, product);
        let opened = s.request(json!({"op":"open","board":s.board,"image":images}));
        (s, opened)
    }

    fn result(&mut self, command: Value) -> Value {
        serde_json::from_str(&self.peer.ask(&command.to_string()))
            .expect("one JSON response per command")
    }
    fn request(&mut self, command: Value) -> Value {
        let reply = self.result(command);
        assert_eq!(reply["ok"], true, "{:?}", reply["error"]["kind"]);
        reply
    }
    fn rejected(&mut self, command: Value) {
        let reply = self.result(command);
        assert_eq!(reply["ok"], false);
        assert_eq!(reply["error"]["kind"], "request");
    }
    fn set(&mut self, name: &str, value: i64) {
        self.request(json!({"op":"set","name":name,"value":value}));
    }
    fn values(&mut self) -> Value {
        self.request(json!({"op":"get"}))["values"].take()
    }
    fn probe() -> (Self, Value) {
        let file =
            std::env::var("CORTEXSIM_COSIM_PROBE").expect("path to CortexSim's UART probe ELF");
        Self::open("mb3", json!([{"elf":file}]))
    }
}

#[test]
fn filter_presence_controls_the_counter_and_preserves_its_contents() {
    let (mut s, board) = Session::open(
        "vb4",
        json!([{"hex":"0010002009800008fee7fee7","at":"0x08008000"}]),
    );
    let names = board["inputs"].as_array().unwrap();
    assert!(names.contains(&json!("filter_tag")) && names.contains(&json!("filter_used_s")));
    s.rejected(json!({"op":"set","name":"filter_used_s","value":7}));
    let outputs = s.values();
    assert!(outputs.get("filter_used_s").is_none());
    assert_eq!(outputs["ionizer"], 0);
    s.set("filter_tag", 1);
    s.set("filter_used_s", 3600);
    assert_eq!(s.values()["filter_used_s"], 3600);
    s.set("filter_tag", 0);
    assert!(s.values().get("filter_used_s").is_none());
    s.set("filter_tag", 1);
    assert_eq!(s.values()["filter_used_s"], 3600);
    s.peer.close();
}

#[test]
fn eeprom_survives_power_loss_and_has_the_observed_geometry() {
    let image = json!([{"at":"0x08000000","hex":"0010002009000008fee7fee7"}]);
    let (mut s, _) = Session::open("mb3", image.clone());
    let read = |s: &mut Session, addr: u32, len: u32| {
        s.request(json!({"op":"eeprom_read","addr":addr,"len":len}))["hex"].take()
    };
    assert_eq!(read(&mut s, 32, 16), "736d6172746d695f6169725f6d613400");
    s.request(json!({"op":"eeprom_write","addr":8190,"hex":"0102"}));
    s.request(json!({"op":"power_cut"}));
    assert_eq!(read(&mut s, 8189, 3), "ff0102");
    s.request(json!({"op":"eeprom_blank"}));
    assert_eq!(read(&mut s, 0, 8192), "ff".repeat(8192));
    assert_eq!(s.request(json!({"op":"eeprom_counts"}))["data_writes"], 0);
    s.rejected(json!({"op":"eeprom_read","addr":8192,"len":1}));
    s.rejected(json!({"op":"eeprom_write","addr":8191,"hex":"6162"}));
    s.request(json!({"op":"open","board":s.board,"image":image,"eeprom":"00".repeat(8192)}));
    assert_eq!(read(&mut s, 7, 1), "00");
    s.rejected(json!({"op":"open","board":s.board,"image":image,"eeprom":"73686f7274"}));
    s.peer.close();
}

#[test]
fn contact_edges_reach_the_running_probe() {
    let (mut s, board) = Session::probe();
    let ask = |s: &mut Session| {
        s.request(json!({"op":"send","uart":1,"hex":"44"}));
        s.request(json!({"op":"run","ms":2}))["uart"]["1"]["hex"].take()
    };
    assert_eq!(ask(&mut s), "4330");
    s.set("door_open", 1);
    assert_eq!(ask(&mut s), "31");
    s.set("door_open", 0);
    assert_eq!(ask(&mut s), "30");
    for key in board["inputs"].as_array().unwrap() {
        s.set(key.as_str().unwrap(), 1);
    }
    for (name, value) in [("door_open", 2), ("temperature_deci_c", 100000), ("lid", 1)] {
        s.rejected(json!({"op":"set","name":name,"value":value}));
    }
    assert_eq!(s.values()["fan_rpm"], 0);
    s.peer.close();
}

#[test]
fn requests_are_deterministic_across_power_loss() {
    let run = || {
        let (mut s, open) = Session::probe();
        let mut replies = vec![open];
        for cmd in [
            json!({"op":"run","ms":1}),
            json!({"op":"send","uart":1,"hex":"614c46"}),
            json!({"op":"run","ms":20}),
            json!({"op":"power_cut"}),
            json!({"op":"send","uart":1,"hex":"5250","at_ns":25000000}),
            json!({"op":"run","ms":10}),
            json!({"op":"read","addr":"0x08010000","len":64}),
            json!({"op":"get"}),
            json!({"op":"status"}),
        ] {
            replies.push(s.request(cmd));
        }
        assert_eq!(replies[1]["now_ns"], 1000000);
        assert_eq!(replies[1]["uart"]["1"]["hex"], "43");
        assert_eq!(replies[1]["uart"]["1"]["ns"].as_array().unwrap().len(), 1);
        s.peer.close();
        replies
    };
    assert_eq!(run(), run());
}

/// The whole conversation: every line sent at once, the replies, and
/// whether the server ended well.
fn talk(lines: &[&str]) -> (Vec<String>, bool) {
    let mut p = Command::new(server())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .expect("the server");
    let mut input = p.stdin.take().unwrap();
    let text = lines.join("\n") + "\n";
    let w = std::thread::spawn(move || input.write_all(text.as_bytes()));
    let out = p.wait_with_output().unwrap();
    // The server may have ended (`quit`) before the last line.
    let _ = w.join().unwrap();
    (
        String::from_utf8(out.stdout)
            .unwrap()
            .lines()
            .map(String::from)
            .collect(),
        out.status.success(),
    )
}

#[test]
fn a_line_that_is_no_request_gets_an_error_and_the_next_one_an_answer() {
    let (r, ok) = talk(&[
        "nonsense",
        "[1]",
        r#"{"id":4}"#,
        r#"{"id":5,"op":"fly"}"#,
        r#"{"id":"six","op":"run","ms":1}"#,
        r#"{"id":7,"op":"open","board":"vb4","image":[],"imagee":1}"#,
        "",
        r#"{"id":8,"op":"hello"}"#,
    ]);
    assert!(ok, "the end of the input is a normal end");
    assert_eq!(r.len(), 7, "one reply per request: {r:#?}");
    for (reply, start) in r.iter().zip([
        r#"{"ok":false,"error":{"kind":"request","message":"not JSON"#,
        r#"{"ok":false,"error":{"kind":"request""#,
        r#"{"id":4,"ok":false,"error":{"kind":"request","message":"field \"op\" is missing"#,
        r#"{"id":5,"ok":false,"error":{"kind":"request","message":"unknown op"#,
        r#"{"id":"six","ok":false,"error":{"kind":"state","message":"no board is open"#,
        r#"{"id":7,"ok":false,"error":{"kind":"request","message":"unknown field \"imagee"#,
        r#"{"id":8,"ok":true,"protocol":1,"#,
    ]) {
        assert!(
            reply.starts_with(start),
            "{reply}\nshould start with\n{start}"
        );
    }
}
