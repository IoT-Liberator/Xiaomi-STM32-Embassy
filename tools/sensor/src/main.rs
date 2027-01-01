//! Inspect one purifier's particle UART with the authenticated MIIO LAN service.
//! `service.rs` checks the active-operation capability at 91:40 before SET.
//! The current bridge advertises passive capture and keeps that capability
//! clear. The MCU receives requests at
//! `mcu/crates/link-service/src/host_link/write_service91.rs` with radio origin.
//! The monitor arbitrates access to the UART owned by
//! `mcu/apps/purifier/src/sensors/particles.rs`.
//! See `docs/protocols/service-91/particle-diagnostics.md` for authorization, replay limits,
//! companion manual priority, examples and JSONL export.

mod capture;
mod lan;
mod service;
mod wire;

use std::io::{IsTerminal, Read};
use std::net::{Ipv4Addr, SocketAddrV4};
use std::process::ExitCode;
use zeroize::Zeroizing;

type Result<T> = std::result::Result<T, String>;

const USAGE: &str = "MIIO_ADDR=<IPv4[:port]> sensor <command> < protected-token-file
  status | frame | stats
  capture --duration 10s | read <id> | abort <id>
  query --hex <bytes> --timeout 1500ms | recover | identify | wake | resync | pulse
  SETs including capture and page selection trigger companion manual priority.
  Active operations require a separate local grant, absent on current radios.";

#[derive(Debug, PartialEq, Eq)]
enum Command {
    Status,
    Frame,
    Stats,
    Read(u32),
    Abort(u32),
    Start {
        op: u8,
        window: u16,
        payload: Vec<u8>,
    },
}

fn duration(text: &str) -> Result<u16> {
    let (number, factor) = if let Some(ms) = text.strip_suffix("ms") {
        (ms, 1)
    } else {
        (text.strip_suffix('s').ok_or("include ms or s")?, 1000)
    };
    number
        .parse::<u16>()
        .ok()
        .and_then(|n| n.checked_mul(factor))
        .filter(|n| (1..=60000).contains(n))
        .ok_or_else(|| "window must be 1ms to 60s".into())
}

fn parse(args: &[&str]) -> Result<Command> {
    let (op, window, payload) = match args {
        ["status"] => return Ok(Command::Status),
        ["frame"] => return Ok(Command::Frame),
        ["stats"] => return Ok(Command::Stats),
        [command @ ("read" | "abort"), id] => {
            let id = id
                .parse::<u32>()
                .ok()
                .filter(|v| *v > 0)
                .ok_or("invalid operation id")?;
            return Ok(if *command == "read" {
                Command::Read(id)
            } else {
                Command::Abort(id)
            });
        }
        ["capture", "--duration", time] => (0, duration(time)?, vec![]),
        ["query", "--hex", text, "--timeout", time] if (2..=82).contains(&text.len()) => (
            1,
            duration(time)?,
            hex::decode(text).map_err(|_| "invalid command hex")?,
        ),
        ["wake"] => (2, 0, vec![]),
        ["identify"] => (3, 0, vec![]),
        ["resync"] => (4, 0, vec![]),
        ["pulse"] => (5, 0, vec![]),
        ["recover"] => (6, 0, vec![]),
        _ => return Err(USAGE.into()),
    };
    Ok(Command::Start {
        op,
        window,
        payload,
    })
}

fn credentials() -> Result<wire::Token> {
    if std::io::stdin().is_terminal() {
        return Err("supply the LAN token through protected stdin".into());
    }
    let mut input = Zeroizing::new(Vec::with_capacity(35));
    std::io::stdin()
        .take(35)
        .read_to_end(&mut input)
        .map_err(|_| "cannot read stdin")?;
    let mut token = wire::Token::default();
    let raw = input
        .strip_suffix(b"\r\n")
        .or_else(|| input.strip_suffix(b"\n"))
        .unwrap_or(&input);
    hex::decode_to_slice(raw, token.as_mut_slice())
        .map_err(|_| "expected 32 hex digits on stdin")?;
    Ok(token)
}

fn run() -> Result<()> {
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.is_empty() || args == ["--help"] {
        println!("{USAGE}");
        return Ok(());
    }
    let command = parse(&args.iter().map(String::as_str).collect::<Vec<_>>())?;
    let addr = std::env::var("MIIO_ADDR").map_err(|_| "set MIIO_ADDR to one IPv4 address")?;
    let peer = addr
        .parse::<SocketAddrV4>()
        .or_else(|_| {
            addr.parse::<Ipv4Addr>()
                .map(|ip| SocketAddrV4::new(ip, 54321))
        })
        .map_err(|_| "expected IPv4[:port]")?;
    if peer.ip().is_unspecified() || peer.ip().is_multicast() || peer.ip().is_broadcast() {
        return Err("choose one unicast peer".into());
    }
    let mut lan = lan::Lan::connect(peer, credentials()?)?;
    service::execute(&mut lan, command)
}

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("{message}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bounded_windows_and_raw_bytes() {
        assert_eq!(duration("60s").unwrap(), 60000);
        for bad in ["0s", "1", "61s", "60001ms", "65536s"] {
            assert!(duration(bad).is_err());
        }
        for text in ["11011ED0", "11020B07DB", "11020B01E1", "434DE400010175"] {
            assert!(parse(&["query", "--hex", text, "--timeout", "1500ms"]).is_ok());
        }
        for text in ["", "a", "abx", &"ab".repeat(42)] {
            assert!(parse(&["query", "--hex", text, "--timeout", "1s"]).is_err());
        }
    }
}
