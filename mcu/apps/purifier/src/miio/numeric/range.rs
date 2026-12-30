//! Domains come from the segment panel's wire values and write validators.
//! Querying a SET domain never attempts the write.
use super::{Appliance, Numeric, code};
use drv_pms::{CoarseIndex, Kind};
use miio_device::range::{self, Domain, Query};
use miot_session::{Frame, wire::Line};
use purifier_profiles::segmented::DIRECT_FAVORITE_RPM;

impl Appliance<Numeric> {
    #[inline(never)]
    pub(in crate::miio) fn range_reply(&self, query: Result<Query, i32>) -> Option<Frame> {
        let mut reply = Line::new();
        range::write(&mut reply, query, |query| self.domain(query)).ok()?;
        Some(reply.finish())
    }

    fn domain(&self, query: Query) -> Result<Domain, i32> {
        if !self.extension_active() {
            return Err(code::FAILED);
        }
        let indexed = self.indexed();
        let word_max = i32::from(u16::MAX);
        let (min, max) = match (query.siid, query.piid, query.op) {
            (3, 4, 0) => {
                self.io.sensors.pm.ok_or(code::FAILED)?;
                let kind = self.io.sensors.particles.kind.and_then(Kind::from_header);
                let ceiling = match kind {
                    Some(Kind::H42) => i32::from(drv_pms::REPORTED_MAX),
                    Some(Kind::H43 | Kind::H44) => word_max,
                    None => return Err(code::FAILED),
                };
                (0, ceiling)
            }
            (3, 1 | 7, 0) if indexed && self.io.board.climate.is_some() => {
                self.io.sensors.climate.ok_or(code::FAILED)?;
                if query.piid == 1 {
                    drv_sht4x::HUMIDITY_PERCENT
                } else {
                    drv_sht4x::TEMPERATURE_C
                }
            }
            (91, 10..=12 | 15, 0) if self.io.sensors.pm.is_none() => return Err(code::FAILED),
            (91, 10, 0) if self.io.sensors.particles.pm1.is_some() => (0, word_max),
            (91, 11, 0) if self.io.sensors.particles.pm10.is_some() => (0, word_max),
            (91, 12, 0) if self.io.sensors.particles.fan.is_some() => (0, word_max),
            (91, 15, 0) if self.io.sensors.coarse.is_some() => (
                CoarseIndex::from_raw(0).get().into(),
                CoarseIndex::from_raw(u16::MAX).get().into(),
            ),
            (9, 3, _) if !indexed => (*DIRECT_FAVORITE_RPM.start(), *DIRECT_FAVORITE_RPM.end()),
            (9, 11, _) if indexed => (0, self.favorite_level_max()),
            (7, 2, _) if !indexed => (0, self.brightness_max()),
            (13, 2, _) if indexed => (0, self.brightness_max()),
            (9, 4, _) if !indexed => (0, i32::MAX),
            (11, 4, _) if indexed => (0, word_max),
            (91, 21, 1) => (0, link_service::IDENTIFY_MAX_S.into()),
            _ => return Err(code::UNKNOWN),
        };
        Ok(Domain {
            min,
            max,
            step: 1,
            decimals: 0,
        })
    }
}
