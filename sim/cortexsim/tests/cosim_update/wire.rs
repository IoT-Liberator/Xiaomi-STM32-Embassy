use super::peer::Peer;
use serde_json::{json, Value};
pub fn hex(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(out, "{byte:02x}").unwrap();
    }
    out
}

pub fn bytes(hex: &str) -> Vec<u8> {
    assert!(
        hex.is_ascii() && hex.len().is_multiple_of(2),
        "invalid hex framing"
    );
    (0..hex.len())
        .step_by(2)
        .map(|index| u8::from_str_radix(&hex[index..index + 2], 16).expect("invalid hex byte"))
        .collect()
}

const UART: u64 = 1;

pub struct Cosim {
    peer: Peer,
    request: u64,
    wire: Vec<(u64, u8)>,
    pub halted: bool,
    pub trapped: bool,
}

impl Cosim {
    pub fn open(peer: Peer, flash: &[u8], flash_base: u32) -> Self {
        let mut link = Self {
            peer,
            request: 0,
            wire: Vec::new(),
            halted: false,
            trapped: false,
        };
        let hello = link.call("hello", json!({}));
        assert_eq!(hello["protocol"], 1, "unsupported server protocol");
        let boards = hello["boards"].as_array().expect("server board registry");
        // R names the product mb3. The current pin still advertises 3h.
        let board = ["mb3", "3h"]
            .into_iter()
            .find(|name| boards.iter().any(|entry| entry["name"] == *name))
            .expect("server has neither the canonical mb3 nor legacy 3h selector");
        let opened = link.call(
            "open",
            json!({
                "board": board,
                "image": [{"hex": hex(flash), "at": flash_base}],
                "rx_fifo": [UART],
            }),
        );
        assert_eq!(opened["link_uart"], UART, "wrong application UART");
        eprintln!("CortexSim stdio protocol 1, selector {board}");
        link
    }

    fn call(&mut self, op: &str, mut fields: Value) -> Value {
        self.request += 1;
        fields["id"] = self.request.into();
        fields["op"] = op.into();
        let reply: Value = serde_json::from_str(&self.peer.ask(&fields.to_string()))
            .unwrap_or_else(|_| panic!("invalid JSON response for {op}"));
        assert_eq!(reply["id"], self.request, "response ID for {op}");
        assert_eq!(
            reply["ok"], true,
            "server rejected {op}: {}",
            reply["error"]["kind"]
        );
        if let Some(uart) = reply.get("uart") {
            self.halted = reply["halted"].as_bool().expect("missing halt status");
            self.trapped |= !reply["traps"]
                .as_array()
                .expect("missing trap list")
                .is_empty();
            if let Some(data) = uart.get("1") {
                let sent = bytes(data["hex"].as_str().expect("missing UART bytes"));
                let stamps = data["ns"].as_array().expect("missing UART timestamps");
                assert_eq!(
                    sent.len(),
                    stamps.len(),
                    "timestamp count differs from bytes"
                );
                self.wire.extend(
                    stamps
                        .iter()
                        .map(|ns| ns.as_u64().expect("invalid UART timestamp"))
                        .zip(sent),
                );
            }
        }
        reply
    }

    pub fn run(&mut self, ms: u64) {
        self.call("run", json!({"ms": ms}));
    }

    pub fn send(&mut self, content: &str) {
        self.call("send", json!({"uart": UART, "hex": content}));
    }

    pub fn take_stamped(&mut self) -> Vec<(u64, u8)> {
        std::mem::take(&mut self.wire)
    }

    pub fn read(&mut self, addr: u32, length: usize) -> Vec<u8> {
        let reply = self.call("read", json!({"addr": addr, "len": length}));
        let result = bytes(reply["hex"].as_str().expect("missing memory read bytes"));
        assert_eq!(result.len(), length, "short memory read at {addr:#x}");
        result
    }

    pub fn register(&mut self, addr: u32) -> u64 {
        self.call("reg_read", json!({"addr": addr, "size": 4}))["value"]
            .as_u64()
            .expect("missing register value")
    }

    pub fn trap(&mut self, addr: u32) {
        self.call("trap", json!({"addr": addr, "len": 1}));
    }

    pub fn power_cut(&mut self) {
        self.call("power_cut", json!({}));
    }

    pub fn close(&mut self) {
        self.call("quit", json!({}));
        self.peer.close();
    }
}
