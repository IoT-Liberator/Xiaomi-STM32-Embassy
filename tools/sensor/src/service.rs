//! Version and capability negotiation and fixed-size diagnostic properties.
//! The client refuses active operations before SET without a temporary grant.
//! The MCU independently checks the origin, even for an authenticated peer.

use crate::{Command, Result, capture, lan::Properties};
use serde_json::{Value, json};

pub fn word(data: &[u8], at: usize) -> u32 {
    // All callers have already matched the complete property or record length.
    u32::from_le_bytes(data[at..at + 4].try_into().unwrap())
}

fn read<const N: usize>(peer: &mut impl Properties, piid: u16) -> Result<[u8; N]> {
    peer.read(piid)?
        .try_into()
        .map_err(|_| format!("unexpected 91:{piid} length"))
}

struct Capabilities {
    flags: u8,
    last: u32,
    ring: u16,
}

impl Capabilities {
    fn negotiate(peer: &mut impl Properties) -> Result<Self> {
        if peer.property(1, None)? != 1
            || peer.property(2, None)?.as_u64().unwrap_or_default() & 128 == 0
        {
            return Err("particle diagnostic extension unavailable".into());
        }
        let bytes = read::<10>(peer, 40)?;
        if bytes[0] != 1 || bytes[1] & 1 == 0 || bytes[2..4] != [41, 46] {
            return Err("unsupported particle diagnostic contract".into());
        }
        Ok(Self {
            flags: bytes[1],
            last: word(&bytes, 6),
            ring: u16::from_le_bytes([bytes[4], bytes[5]]),
        })
    }

    fn require_access(&self, op: u8) -> Result<()> {
        if op != 0 && self.flags & 2 == 0 {
            return Err("no trusted local grant. No active command sent".into());
        }
        if op == 5 && self.flags & 4 == 0 {
            return Err("no qualified recovery pulse".into());
        }
        Ok(())
    }
}

pub struct Status {
    pub id: u32,
    pub phase: u8,
    pub op: u8,
    flags: u8,
    pub first: u32,
    pub end: u32,
    pub lost: u32,
    pub remaining: u32,
}

const PHASES: [&str; 8] = [
    "idle",
    "pending",
    "receiving",
    "complete",
    "timeout",
    "overflow",
    "failed",
    "recovering",
];

impl Status {
    pub fn get(peer: &mut impl Properties, id: u32) -> Result<Self> {
        let data = read::<23>(peer, 41)?;
        if word(&data, 0) != id || data[4] > 7 || data[5] > 6 || word(&data, 7) > word(&data, 11) {
            return Err("stale or invalid operation status".into());
        }
        Ok(Self {
            id,
            phase: data[4],
            op: data[5],
            flags: data[6],
            first: word(&data, 7),
            end: word(&data, 11),
            lost: word(&data, 15),
            remaining: word(&data, 19),
        })
    }

    pub fn json(&self) -> Value {
        json!({"id":self.id,"state":PHASES[usize::from(self.phase)],"operation":self.op,
            "tx_completed":self.flags & 1 != 0, "rx_observed":self.flags & 2 != 0,
            "stream_confirmed":self.flags & 4 != 0,"first":self.first,"total":self.end,
            "lost":self.lost,"remaining_ms":self.remaining})
    }
}

fn frame(peer: &mut impl Properties) -> Result<Value> {
    let bytes = read::<41>(peer, 42)?;
    match bytes[0] {
        0 => Ok(json!({"valid":false})),
        1 => Ok(json!({"valid":true,"sequence":word(&bytes,1),
            "at_ms":word(&bytes,5),"hex":hex::encode(&bytes[9..])})),
        _ => Err("invalid frame status".into()),
    }
}

fn stats(peer: &mut impl Properties) -> Result<Value> {
    let bytes = read::<41>(peer, 46)?;
    let state = [
        "listening",
        "identifying",
        "waking",
        "recovering",
        "streaming",
        "silent",
        "sleeping",
        "suspended",
    ]
    .get(bytes[40] as usize)
    .ok_or("unknown sensor state")?;
    let age = word(&bytes, 28);
    Ok(
        json!({"valid":word(&bytes,0),"checksum":word(&bytes,4),"length":word(&bytes,8),
        "resync":word(&bytes,12),"uart_errors":word(&bytes,16),"capture_lost":word(&bytes,20),
        "overflow":word(&bytes,24),"age_ms":(age!=u32::MAX).then_some(age),
        "rx_lost":word(&bytes,32),"tx_failed":word(&bytes,36),"sensor":state}),
    )
}

pub fn execute(peer: &mut impl Properties, command: Command) -> Result<()> {
    let caps = Capabilities::negotiate(peer)?;
    let id = caps.last;
    let value = match command {
        Command::Frame => frame(peer)?,
        Command::Stats => stats(peer)?,
        Command::Status => json!({"version":1,"local_grant":caps.flags & 2 != 0,
            "recovery_pulse":caps.flags & 4 != 0, "ring":caps.ring,
            "status":Status::get(peer,id)?.json()}),
        Command::Read(requested) | Command::Abort(requested) => {
            if requested != id {
                return Err("capture no longer current".into());
            }
            let status = Status::get(peer, id)?;
            caps.require_access(status.op)?;
            warn_manual();
            if command == Command::Abort(id) {
                capture::select(peer, id, 1, 0)?;
                json!({"id":id,"abort_requested":true})
            } else {
                return capture::export(peer, status);
            }
        }
        Command::Start {
            op,
            window,
            payload,
        } => {
            caps.require_access(op)?;
            let id = id.checked_add(1).ok_or("operation ids exhausted")?;
            let mut request = id.to_le_bytes().to_vec();
            request.push(op);
            request.extend(window.to_le_bytes());
            request.extend(payload);
            warn_manual();
            eprintln!("requesting operation {id}");
            peer.write(43, &request)?;
            let status = Status::get(peer, id)?;
            if status.op != op {
                return Err("operation changed".into());
            }
            return capture::export(peer, status);
        }
    };
    println!("{value}");
    Ok(())
}

fn warn_manual() {
    eprintln!("The current ESP32 applies 30 minutes of manual priority after every admitted SET.");
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Denied;
    impl Properties for Denied {
        fn property(&mut self, piid: u16, value: Option<&[u8]>) -> Result<Value> {
            assert!(
                value.is_none(),
                "must not attempt any SET without the separate grant"
            );
            Ok(match piid {
                1 => json!(1),
                2 => json!(128),
                40 => json!("0105292e001000000000"),
                _ => panic!("unexpected property"),
            })
        }
    }

    #[test]
    fn a_successful_probe_never_unlocks_an_active_command() {
        for op in 1..=6 {
            let command = Command::Start {
                op,
                window: 0,
                payload: vec![],
            };
            assert!(execute(&mut Denied, command).unwrap_err().contains("grant"));
        }
    }
}
