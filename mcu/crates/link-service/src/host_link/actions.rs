//! The actions of the host that change a setting: power, mode and fan level. Each model has them at
//! addresses of its own.

use miio_device::code;
use miio_device::profile::Profile;
use purifier_core::{Controller, Request, panel};

/// Actions and properties have independent namespaces, even at the same address.
pub(super) fn action_code(profile: &Profile, ctl: &mut Controller, id: (u16, u16)) -> i32 {
    let settings = ctl.settings();
    let [power, mode, level, _] = profile.actions;
    let applied = if Some(id) == power {
        ctl.apply(Request::SetPower(!settings.power)).is_ok()
    } else if Some(id) == mode {
        panel::next_mode_for(ctl)
            .requests()
            .all(|request| ctl.apply(request).is_ok())
    } else if Some(id) == level {
        let next = if settings.fan_level >= 3 {
            1
        } else {
            settings.fan_level.saturating_add(1)
        };
        ctl.apply(Request::SetFanLevel(next)).is_ok()
    } else {
        return code::UNKNOWN;
    };
    if applied { code::OK } else { code::FAILED }
}
