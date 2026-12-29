//! Private service 91 observations. The MCU enforces session ordering.
//! The companion checks binding ownership before sending an internal verb.
//! For 91:59, the display request is consumed once by Presentation::project_link
//! in mcu/crates/ui/src/panel/sources.rs. No UART command draws a frame.
//! The wire contract and shared vectors live in docs/EXTERNAL_AIR.md.
use super::HostLink;
use external_air::{Channel, Error, Observation, Show, Sources, Value};
use miio_device::code;

const PROFILE: [u8; 7] = [1, 8, 24, 48, 60, 63, 1];

#[derive(Default)]
pub(super) struct Session {
    open: bool,
    epoch: u32,
    transaction: u32,
    last: Option<(u16, usize, [u8; 48])>,
    slot: u8,
    channel: u8,
    rejected: u32,
    last_error: i32,
}

impl HostLink {
    /// Drop remote contributions immediately and keep the epoch to reject replay.
    pub fn close_air_session(&mut self) {
        if self.air_session.open {
            self.air_session.open = false;
            self.air_session.last = None;
            if let Some(air) = self.air.as_mut() {
                air.clear_external();
            }
        }
    }

    pub(super) fn write_air(&mut self, piid: u16) -> i32 {
        if !self.miio.air_request() || !self.extended() || self.update_hold() {
            return code::FAILED;
        }
        let Some(air) = self.air.as_mut() else {
            return code::FAILED;
        };
        let mut bytes = [0; 48];
        let result = if !miio_device::service91_writable(piid) {
            Err(code::NOT_WRITABLE)
        } else {
            self.miio
                .service91_hex_write(&mut bytes)
                .ok_or(code::BAD_VALUE)
                .and_then(|n| {
                    self.air_session
                        .apply(air, self.received_ms, piid, bytes, n)
                })
        };
        if let Err(status) = result {
            self.air_session.rejected = self.air_session.rejected.saturating_add(1);
            self.air_session.last_error = status;
            return status;
        }
        code::OK
    }

    pub(super) fn reply_air(&mut self, now: u64, piid: u16) {
        if !self.extended() || self.update_hold() {
            return;
        }
        let Some(air) = &self.air else { return };
        let mut reply = [0; 60];
        if let Some(data) = self.air_session.read(air, now, piid, &mut reply) {
            self.miio.set_hex_reply(data);
        }
    }
}

fn channel(index: u8) -> Option<Channel> {
    if index == 6 {
        Some(Channel::Coarse)
    } else {
        Channel::INPUTS.get(usize::from(index)).copied()
    }
}

fn status(error: Error) -> i32 {
    match error {
        Error::Stale | Error::Duplicate => code::STALE,
        Error::Capacity | Error::Id => code::FAILED,
        _ => code::BAD_VALUE,
    }
}

/// Each field consumes its entire width or rejects the packet.
fn take<const N: usize>(bytes: &mut &[u8]) -> Result<[u8; N], i32> {
    let Some((head, tail)) = bytes.split_first_chunk::<N>() else {
        return Err(code::BAD_VALUE);
    };
    *bytes = tail;
    Ok(*head)
}

fn observation(mut bytes: &[u8]) -> Result<Observation, i32> {
    let id = u16::from_le_bytes(take(&mut bytes)?);
    let seq = u16::from_le_bytes(take(&mut bytes)?);
    let age_ms = u32::from_le_bytes(take(&mut bytes)?);
    let remaining_ms = u32::from_le_bytes(take(&mut bytes)?);
    let [valid, null, invalid] = take(&mut bytes)?;
    let mask = valid | null | invalid;
    if mask == 0 || mask > 63 || valid & null != 0 || valid & invalid != 0 || null & invalid != 0 {
        return Err(code::BAD_VALUE);
    }
    let mut values = [None; 6];
    for (field, ch) in values.iter_mut().zip(Channel::INPUTS) {
        let bit = ch.mask();
        *field = if valid & bit != 0 {
            let raw = take(&mut bytes)?;
            let n = if ch == Channel::Temperature {
                i32::from(i16::from_le_bytes(raw))
            } else {
                i32::from(u16::from_le_bytes(raw))
            };
            Some(Value::Valid(n))
        } else if null & bit != 0 {
            Some(Value::Null)
        } else if invalid & bit != 0 {
            Some(Value::Invalid)
        } else {
            None
        };
    }
    if !bytes.is_empty() {
        return Err(code::BAD_VALUE);
    }
    Ok(Observation {
        id,
        seq,
        age_ms,
        remaining_ms,
        values,
    })
}

impl Session {
    fn apply(
        &mut self,
        air: &mut Sources,
        now: u64,
        piid: u16,
        packet: [u8; 48],
        len: usize,
    ) -> Result<(), i32> {
        let mut body = packet.get(..len).ok_or(code::BAD_VALUE)?;
        let epoch = u32::from_le_bytes(take(&mut body)?);
        let txn = u32::from_le_bytes(take(&mut body)?);
        if epoch == 0 || txn == 0 {
            return Err(code::BAD_VALUE);
        }
        if self.epoch == epoch && self.transaction == txn {
            return if self.last == Some((piid, len, packet)) {
                Ok(())
            } else {
                Err(code::STALE)
            };
        }
        if piid == 53 && body == [0] {
            if epoch <= self.epoch || txn != 1 {
                return Err(code::STALE);
            }
            air.clear_external();
            *self = Self {
                open: true,
                epoch,
                ..Self::default()
            };
        } else {
            if !self.open {
                return Err(code::FAILED);
            }
            if epoch != self.epoch || txn <= self.transaction {
                return Err(code::STALE);
            }
            self.command(air, now, piid, body)?;
        }
        self.transaction = txn;
        self.last = Some((piid, len, packet));
        Ok(())
    }

    fn command(
        &mut self,
        air: &mut Sources,
        now: u64,
        piid: u16,
        mut body: &[u8],
    ) -> Result<(), i32> {
        match piid {
            51 => {
                let id = u16::from_le_bytes(take(&mut body)?);
                let [caps] = take(&mut body)?;
                let name = core::str::from_utf8(body).map_err(|_| code::BAD_VALUE)?;
                air.register(id, name, caps).map_err(status)?;
            }
            52 => air.observe(now, observation(body)?).map_err(status)?,
            53 => match *body {
                [1, a, b] => {
                    if !air.remove(u16::from_le_bytes([a, b])) {
                        return Err(code::FAILED);
                    }
                }
                [2] => air.clear_external(),
                [3, slot @ 0..=8, ch @ 0..=6] => {
                    self.slot = slot;
                    self.channel = ch;
                }
                [4] => {
                    self.open = false;
                    air.clear_external();
                }
                _ => return Err(code::BAD_VALUE),
            },
            57 => match *body {
                [b @ 0..=1] => air.set_enabled(b == 1),
                [2, b @ 0..=1] => air.set_gas_filter(b == 1),
                _ => return Err(code::BAD_VALUE),
            },
            59 => {
                air.pending_show = Some(match *body {
                    [0] => Show::Cancel,
                    [1] => Show::All,
                    [2] => Show::Details,
                    [3, a, b] => {
                        let id = u16::from_le_bytes([a, b]);
                        if air.generation(id).is_none() {
                            return Err(code::FAILED);
                        }
                        Show::One(id)
                    }
                    _ => return Err(code::BAD_VALUE),
                })
            }
            _ => return Err(code::NOT_WRITABLE),
        }
        Ok(())
    }

    fn read<'a>(
        &self,
        air: &Sources,
        now: u64,
        piid: u16,
        out: &'a mut [u8; 60],
    ) -> Option<&'a [u8]> {
        if piid == 50 {
            return Some(&PROFILE);
        }
        if !self.open && piid != 58 {
            return None;
        }
        let mut reply = Reply { data: out, used: 0 };
        reply.append(&self.epoch.to_le_bytes())?;
        reply.append(&self.transaction.to_le_bytes())?;
        let ch = channel(self.channel)?;
        match piid {
            54 => {
                let id = match self.slot {
                    0 => 0,
                    n => air.slot(usize::from(n.saturating_sub(1)))?,
                };
                let reading = air.reading(id, ch, now);
                reply.append(&[self.slot, self.channel])?;
                reply.append(&id.to_le_bytes())?;
                reply.append(&[air.capabilities(id)?, reading.state as u8])?;
                reply.append(&reading.seq.to_le_bytes())?;
                reply.append(&reading.value.to_le_bytes())?;
                reply.append(&reading.age_ms.to_le_bytes())?;
                reply.append(&reading.remaining_ms.to_le_bytes())?;
                reply.append(air.name(id)?.as_bytes())?;
            }
            55 if Channel::POLLUTANTS.contains(&ch) => {
                let winner = air.effective(ch, now);
                reply.append(&[self.channel, u8::from(winner.is_some())])?;
                reply.append(&winner.map_or(0, |w| w.id).to_le_bytes())?;
                reply.append(&winner.map_or(0, |w| w.value).to_le_bytes())?;
            }
            56 => {
                let demand = air.dominant_at(now);
                reply.append(&[u8::from(demand.is_some())])?;
                reply.append(&demand.map_or(0, |d| d.id).to_le_bytes())?;
                reply.append(&[demand.map_or(0, |d| d.channel as u8)])?;
                reply.append(&demand.map_or(0, |d| d.rpm).to_le_bytes())?;
            }
            58 => {
                reply.append(&[
                    u8::from(self.open),
                    u8::from(air.enabled()),
                    self.slot,
                    self.channel,
                ])?;
                reply.append(&self.rejected.to_le_bytes())?;
                reply.append(&self.last_error.to_le_bytes())?;
            }
            _ => return None,
        }
        reply.data.get(..reply.used)
    }
}

/// No partial pages. Missing space fails the entire read.
struct Reply<'a> {
    data: &'a mut [u8; 60],
    used: usize,
}
impl Reply<'_> {
    fn append(&mut self, bytes: &[u8]) -> Option<()> {
        let end = self.used.checked_add(bytes.len())?;
        self.data.get_mut(self.used..end)?.copy_from_slice(bytes);
        self.used = end;
        Some(())
    }
}
