//! Factory notifications follow power, sensor readiness and cloud attachment.
//! Sample live values at transmission. Only an ACK advances a sent burst.
mod packets;
use super::{Device, SentLine};
use crate::profile::{Address, Field, ModelProperty, Profile, ReportStyle};
use crate::text::write_line;
use crate::wire_value::WireValue;
use crate::{DeviceState, NetState};
use packets::{Burst, Group};

#[derive(Default)]
struct Sequence {
    origin: u64,
    remaining: Burst,
}
impl Sequence {
    fn start(&mut self, origin: u64, remaining: Burst) {
        *self = Self { origin, remaining };
    }

    fn due(&self) -> u64 {
        self.remaining
            .first()
            .map_or(u64::MAX, |(d, _)| self.origin.saturating_add(u64::from(*d)))
    }

    fn advance(&mut self) {
        if let Some((_, rest)) = self.remaining.split_first() {
            self.remaining = rest;
        }
    }
}
#[derive(Clone, Copy)]
enum Source {
    Boot,
    Network,
    Power,
    Sensor,
    Change(u32),
}

#[derive(Default, PartialEq, Eq)]
enum Cloud {
    #[default]
    Initial,
    Online,
    Returning,
}

#[derive(Default)]
pub(super) struct Reports {
    boot: Sequence,
    network: Sequence,
    power: Sequence,
    sensor: Sequence,
    pending: Option<Source>,
    changes: u32,
    // Fields omitted from a scheduled packet because the sensor or RFID
    // reader had no value. Publish them on the first successful read.
    missing: u32,
    filter_current: bool,
    cloud: Cloud,
    warmed: bool,
    next_frame: u64,
}

impl Reports {
    pub(super) fn disconnect(&mut self) {
        *self = Self {
            cloud: if self.cloud == Cloud::Initial {
                Cloud::Initial
            } else {
                Cloud::Returning
            },
            ..Self::default()
        };
    }

    fn bit(index: usize) -> u32 {
        u32::try_from(index)
            .ok()
            .and_then(|i| 1u32.checked_shl(i))
            .unwrap_or_default()
    }

    fn track_availability(&mut self, profile: &Profile, key: Address, present: bool) {
        if let Some(i) = profile.reports().position(|&(id, _)| id == key) {
            if present {
                self.missing &= !Self::bit(i);
            } else {
                self.missing |= Self::bit(i);
            }
        }
    }

    // After the first filter notification, reserve both remaining slots.
    // The last gap is 120 ms, longer than the 100 ms minimum packet spacing.
    fn finishing_filter_identity(&self, style: ReportStyle) -> bool {
        style == ReportStyle::FilterDetails && matches!(self.network.remaining.len(), 1 | 2)
    }

    pub(super) fn deadline(&self, style: ReportStyle) -> u64 {
        if self.finishing_filter_identity(style) {
            return self.network.due().max(self.next_frame);
        }
        if self.changes != 0 {
            return self.next_frame;
        }
        self.boot
            .due()
            .min(self.network.due())
            .min(self.power.due())
            .min(self.sensor.due())
            .max(self.next_frame)
    }

    pub(super) fn acknowledge(&mut self) {
        match self.pending.take() {
            Some(Source::Boot) => self.boot.advance(),
            Some(Source::Network) => self.network.advance(),
            Some(Source::Power) => self.power.advance(),
            Some(Source::Sensor) => self.sensor.advance(),
            Some(Source::Change(bit)) => self.changes &= !bit,
            None => (),
        }
    }

    fn next(&self, now: u64, profile: &Profile) -> Option<(Source, Packet)> {
        if now < self.next_frame {
            return None;
        }
        // The three filter identity packets form an ordered burst. Never
        // interleave them with a fan refresh that asks for the same fields.
        if self.finishing_filter_identity(profile.reporting) {
            if now < self.network.due() {
                return None;
            }
            return Some((
                Source::Network,
                Packet::Group(self.network.remaining.first()?.1),
            ));
        }
        let (source, seq) = [
            (Source::Power, &self.power),
            (Source::Network, &self.network),
            (Source::Boot, &self.boot),
            (Source::Sensor, &self.sensor),
        ]
        .into_iter()
        .min_by_key(|(_, seq)| seq.due())?;
        if seq.due() <= now {
            return Some((source, Packet::Group(seq.remaining.first()?.1)));
        }
        if self.changes == 0 {
            return None;
        }
        let index = self.changes.trailing_zeros();
        let &(key, _) = profile.reports().nth(index as usize)?;
        Some((
            Source::Change(1u32.checked_shl(index)?),
            Packet::Single(key),
        ))
    }

    fn fan(&mut self, style: ReportStyle, now: u64, on: bool, door: bool) {
        let mut frames = packets::power(style, on, !self.filter_current);
        if on {
            self.filter_current = true;
        }
        if !on && door {
            self.filter_current = false;
            self.next_frame = now;
            frames = match style {
                ReportStyle::PowerMode => &[(0, &[(2, 2)]), (100, &[(2, 5)])],
                _ => &[(0, &[(2, 1)])],
            };
        }
        self.power.start(now, frames);
        self.sensor = Sequence::default();
        if on && !self.warmed {
            self.sensor.start(now, packets::warmup(style));
        }
    }

    fn observe(&mut self, profile: &Profile, now: u64, previous: &DeviceState, view: &DeviceState) {
        let style = profile.reporting;
        if view.door_open {
            self.filter_current = false;
        }
        if style != ReportStyle::BoundChanges && previous.power != view.power {
            self.fan(style, now, view.power, view.door_open);
        }
        for (index, &(_, field)) in profile.reports().enumerate() {
            let value = profile.value(field, view);
            if field.needs_probe_for_report()
                || value.is_none()
                || profile.value(field, previous) == value
            {
                continue;
            }
            let bit = Self::bit(index);
            if style == ReportStyle::BoundChanges
                || self.missing & bit != 0
                || self.delta_due(style, field, now, previous, view)
            {
                self.changes |= bit;
            }
        }
    }

    fn delta_due(
        &self,
        style: ReportStyle,
        field: Field,
        now: u64,
        old: &DeviceState,
        view: &DeviceState,
    ) -> bool {
        use Field::ModelSpecific as Extra;
        use ModelProperty::{Band, Gas, Index, SpeedBand, TagProduct, TagUid};
        match field {
            Field::Power | Extra(Gas) => false,
            Field::Pm25 | Extra(Band | Index) => self.warmed,
            Extra(SpeedBand) => self.warmed && old.power == view.power,
            Field::Humidity | Field::Temperature if style == ReportStyle::Gas => {
                now.saturating_sub(self.network.origin) >= 12_000
            }
            Field::FilterLife | Field::FilterHours | Extra(ModelProperty::FilterDays) => {
                old.filter_life.is_some() && view.filter_life.is_some()
            }
            Extra(TagUid | TagProduct) | Field::Stored((14, 1)) => {
                old.model_state.tag.is_some() || old.v17.tag_uid.is_some()
            }
            Field::Favorite | Field::Stored((15, 12)) if style == ReportStyle::PowerMode => {
                self.boot.remaining.is_empty()
            }
            Field::Humidity | Field::Temperature => {
                old.humidity.is_some() && old.temp_deci.is_some()
            }
            _ => true,
        }
    }
}

enum Packet {
    Group(Group),
    Single(Address),
}

impl Device {
    pub(super) fn send_factory(
        &mut self,
        now: u64,
        view: &DeviceState,
        out: &mut [u8],
    ) -> Option<usize> {
        let style = self.profile.reporting;
        let reports = &mut self.factory;
        if let Some(previous) = &self.reported {
            reports.observe(self.profile, now, previous, view);
            if previous.power
                && !view.power
                && self.events.first().copied() == self.profile.door_opened_event
                && self.event_count > 0
            {
                reports.fan(style, now, false, true);
            }
        } else {
            reports.boot.start(self.started_ms, packets::boot(style));
            if view.power {
                reports.fan(style, now, true, false);
            }
        }
        // The reader is briefly unavailable during filter access. Remember
        // the last tag through this gap so re-reading the same UID is silent,
        // but a replacement can still publish its identity.
        let mut observed = *view;
        if let Some(previous) = &self.reported {
            observed.model_state.tag = view.model_state.tag.or(previous.model_state.tag);
            observed.v17.tag_uid = view.v17.tag_uid.or(previous.v17.tag_uid);
        }
        self.reported = Some(observed);
        let online = self.net == Some(NetState::Cloud);
        if online && reports.cloud != Cloud::Online {
            if reports.cloud == Cloud::Returning {
                reports.network.start(now, packets::reconnect(style));
            } else {
                reports
                    .network
                    .start(self.started_ms, packets::online(style));
            }
            reports.cloud = Cloud::Online;
        } else if !online && reports.cloud == Cloud::Online {
            reports.network = Sequence::default();
            reports.cloud = Cloud::Initial;
        }
        loop {
            let (source, packet) = reports.next(now, self.profile)?;
            let single;
            let fields = match packet {
                Packet::Group(keys) => keys,
                Packet::Single(key) => {
                    single = [key];
                    &single
                }
            };
            let mut available = false;
            let n = write_line(out, |writer| {
                writer.str("properties_changed")?;
                for &key in fields {
                    let value = factory_value(self.profile, view, key);
                    reports.track_availability(self.profile, key, value.is_some());
                    let Some(value) = value else {
                        continue;
                    };
                    available = true;
                    super::send::write_property(writer, key, value)?;
                }
                Ok(())
            })?;
            reports.pending = Some(source);
            if matches!(source, Source::Sensor | Source::Power)
                && fields.iter().any(|key| matches!(key, (3, 4 | 6 | 8)))
            {
                reports.warmed = true;
            }
            if style == ReportStyle::Gas && fields.contains(&(3, 6)) {
                reports.warmed = true;
            }
            if !available {
                reports.acknowledge();
                continue;
            }
            // Space detailed filter notifications by one observed 100 ms slot.
            if style == ReportStyle::FilterDetails {
                reports.next_frame = now.saturating_add(100);
            }
            self.arm_ack(now, SentLine::Report);
            return Some(n);
        }
    }
}

fn factory_value(profile: &Profile, view: &DeviceState, key: Address) -> Option<WireValue> {
    match key {
        // Leave an unavailable serial empty. Never put erased EEPROM bytes on UART.
        (1, 5) => Some(WireValue::Word("")),
        (11 | 13, 1) => Some(
            profile
                .value(profile.field(key)?, view)
                .unwrap_or(WireValue::Int(-1)),
        ),
        _ => profile.value(profile.field(key)?, view),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filter_identity_keeps_its_last_slot_when_a_power_refresh_is_already_due() {
        let profile = Profile {
            reporting: ReportStyle::FilterDetails,
            ..crate::fixtures::V17_FIXTURE
        };
        let mut reports = Reports::default();
        reports.network.start(0, packets::online(profile.reporting));
        reports.network.advance(); // Cloud snapshot.
        reports.network.advance(); // Filter life.
        reports.network.advance(); // Filter product.
        reports.fan(profile.reporting, 8000, true, false);
        reports.power.advance(); // Power was already reported.
        reports.next_frame = 8420;
        assert_eq!(reports.deadline(profile.reporting), 8440);
        for now in 8420..8440 {
            assert!(reports.next(now, &profile).is_none());
        }
        assert!(matches!(
            reports.next(8440, &profile),
            Some((Source::Network, Packet::Group([(9, 12)])))
        ));
        reports.pending = Some(Source::Network);
        reports.acknowledge();
        assert!(matches!(
            reports.next(8540, &profile),
            Some((Source::Power, Packet::Group([(12, 3)])))
        ));
    }
}
