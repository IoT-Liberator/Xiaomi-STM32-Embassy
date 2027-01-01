//! Domains come from the segment panel's wire values and write validators.
//! Querying a SET domain never attempts the write.
use super::{Appliance, Numeric, code};
use crate::numeric::Projection;
use drv_pms::Kind;
use miio_device::range::{self, Domain, Query};
use miot_session::{Frame, wire::Line};
use purifier_profiles::numeric::{DIRECT_FAVORITE_RPM, address};

impl<B: Projection> Appliance<Numeric<B>> {
    #[inline(never)]
    pub(in crate::miio) fn range_reply(&self, query: Result<Query, i32>) -> Option<Frame> {
        let mut reply = Line::new();
        range::write(&mut reply, query, |query| self.domain(query)).ok()?;
        Some(reply.finish())
    }

    fn domain(&self, query: Query) -> Result<Domain, i32> {
        super::access::range_access(self.extension_active(), self.facilities().base_mask())?;
        self.factory_oem_domain(query)
    }

    pub(in crate::miio) fn factory_oem_domain(&self, query: Query) -> Result<Domain, i32> {
        if !self.has_display() && super::display_property((query.siid, query.piid)) {
            return Err(code::UNKNOWN);
        }
        let indexed = self.indexed();
        let word_max = i32::from(u16::MAX);
        let (min, max) = match ((query.siid, query.piid), query.op) {
            (address::PM25, 0) => {
                self.io.sensors.pm.ok_or(code::FAILED)?;
                let kind = self.io.sensors.particles.kind.and_then(Kind::from_header);
                let ceiling = match kind {
                    Some(Kind::H42) => i32::from(drv_pms::REPORTED_MAX),
                    Some(Kind::H43 | Kind::H44) => word_max,
                    None => return Err(code::FAILED),
                };
                (0, ceiling)
            }
            (address::HUMIDITY | address::TEMPERATURE, 0) if indexed => {
                let temperature_c = self.io.temperature_c().ok_or(code::UNKNOWN)?;
                self.io.sensors.climate.ok_or(code::FAILED)?;
                if (query.siid, query.piid) == address::HUMIDITY {
                    drv_sht4x::HUMIDITY_PERCENT
                } else {
                    temperature_c
                }
            }
            ((miio_device::EXTENSION_SERVICE, _), _) => {
                return miio_device::profile::ranges::service91_range(query, self.particle_words());
            }
            (address::FAVORITE_RPM, _) if !indexed => {
                (*DIRECT_FAVORITE_RPM.start(), *DIRECT_FAVORITE_RPM.end())
            }
            (address::FAVORITE_LEVEL, _) if indexed => (0, self.favorite_level_max()),
            (address::DIRECT_BRIGHTNESS, _) if !indexed => (0, self.brightness_max()),
            (address::INDEXED_BRIGHTNESS, _) if indexed => (0, self.brightness_max()),
            (address::DIRECT_COUNTDOWN, _) if !indexed => (0, i32::MAX),
            (address::INDEXED_COUNTDOWN, _) if indexed => (0, word_max),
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
