//! One authenticated, correlated property per RPC. The radio admits at most
//! 64 new datagrams per 121 device-clock ticks across all clients. Never
//! replay a SET on timeout. A client can resume reading the retained capture.

use crate::{Result, wire};
use serde_json::{Value, json};
use std::collections::VecDeque;
use std::net::{Ipv4Addr, SocketAddrV4, UdpSocket};
use std::time::{Duration, Instant};

pub trait Properties {
    fn property(&mut self, piid: u16, value: Option<&[u8]>) -> Result<Value>;

    fn read(&mut self, piid: u16) -> Result<Vec<u8>> {
        let value = self.property(piid, None)?;
        let text = value.as_str().ok_or("expected a hex string")?;
        if text.len() > 120 {
            return Err("oversize diagnostic reply".into());
        }
        hex::decode(text).map_err(|_| "invalid hex reply".into())
    }

    fn write(&mut self, piid: u16, value: &[u8]) -> Result<()> {
        self.property(piid, Some(value)).map(|_| ())
    }
}

pub struct Lan {
    socket: UdpSocket,
    token: wire::Token,
    did: u64,
    epoch: u32,
    started: Instant,
    id: u32,
    requests: VecDeque<Instant>,
}

fn exchange(socket: &UdpSocket, request: &[u8]) -> Result<Vec<u8>> {
    socket.send(request).map_err(|_| "MIIO send failed")?;
    let mut reply = vec![0; wire::MAX_PACKET + 1];
    let len = socket.recv(&mut reply).map_err(
        |_| "no MIIO answer, operation may still be active. Check status before another command",
    )?;
    reply.truncate(len);
    Ok(reply)
}

impl Lan {
    pub fn connect(peer: SocketAddrV4, token: wire::Token) -> Result<Self> {
        let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, 0)).map_err(|_| "cannot bind UDP")?;
        socket.connect(peer).map_err(|_| "cannot select peer")?;
        // The companion waits up to 5 s for the tracked UART result.
        socket
            .set_read_timeout(Some(Duration::from_secs(6)))
            .map_err(|_| "socket timeout unavailable")?;
        let (did, epoch) = wire::hello(&exchange(&socket, &wire::HELLO)?)?;
        let id = getrandom::u32().map_err(|_| "random RPC id unavailable")? & 0x7fff_ffff;
        Ok(Self {
            socket,
            token,
            did,
            epoch,
            started: Instant::now(),
            id,
            requests: VecDeque::new(),
        })
    }

    fn stamp(&self) -> u32 {
        self.epoch
            .wrapping_add(self.started.elapsed().as_secs() as u32)
    }

    fn pace(&mut self) {
        if self.requests.len() == 64 {
            let first = self.requests.pop_front().unwrap();
            std::thread::sleep(Duration::from_secs(121).saturating_sub(first.elapsed()));
        }
    }
}

impl Properties for Lan {
    fn property(&mut self, piid: u16, value: Option<&[u8]>) -> Result<Value> {
        let mut item = json!({"siid":91,"piid":piid});
        let method = if let Some(data) = value {
            if data.len() > 48 || !matches!(piid, 43 | 45) {
                return Err("invalid diagnostic write".into());
            }
            item["value"] = hex::encode(data).into();
            "set_properties"
        } else {
            "get_properties"
        };
        self.pace();
        self.id = self.id % 0x7fff_ffff + 1;
        let request = json!({"id":self.id,"method":method,"params":[item]}).to_string();
        let packet = wire::encode(&self.token, self.did, self.stamp(), request.as_bytes())?;
        let reply = exchange(&self.socket, &packet)?;
        self.requests.push_back(Instant::now());
        let bytes = wire::decode(&self.token, self.did, self.stamp(), &reply)?;
        let msg = serde_json::from_slice(&bytes).map_err(|_| "invalid JSON reply")?;
        response(msg, self.id, self.did, piid)
    }
}

fn response(msg: Value, id: u32, did: u64, piid: u16) -> Result<Value> {
    if msg["id"] != id {
        return Err("reply belongs to another request".into());
    }
    if let Some(code) = msg["error"]["code"].as_i64() {
        return Err(format!("MIIO RPC failed ({code})"));
    }
    let item = &msg["result"][0];
    if msg["result"].as_array().map(Vec::len) != Some(1)
        || item["did"].as_str().and_then(|v| v.parse::<u64>().ok()) != Some(did)
        || item["siid"] != 91
        || item["piid"] != piid
    {
        return Err("unexpected MIIO property result".into());
    }
    match item["code"].as_i64() {
        Some(0) => Ok(item["value"].clone()),
        Some(n) => Err(format!("91:{piid} returned {n}")),
        None => Err("missing MIIO status".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_cross_request_or_cross_property_replies() {
        let msg = json!({"id":1,"result":[{"siid":91,"piid":42,"did":"2","code":0,"value":"ab"}]});
        assert_eq!(response(msg.clone(), 1, 2, 42).unwrap(), "ab");
        assert!(response(msg.clone(), 2, 2, 42).is_err());
        assert!(response(msg.clone(), 1, 3, 42).is_err());
        assert!(response(msg, 1, 2, 44).is_err());
    }
}
