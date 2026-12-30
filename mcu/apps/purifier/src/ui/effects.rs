//! Device effects of a gesture. The common UI service has already applied
//! settings and link requests. The motor supervisor still checks interlocks.
use crate::motor;
use purifier::Appliance;
use purifier_ui::Effect;

pub(super) fn apply(app: &mut Appliance, effect: Effect, was_on: bool) {
    match effect {
        Effect::RestartFan => motor::request_fault_clear(),
        Effect::SetPower(true) if !was_on => motor::local_power_on(),
        Effect::Chirp | Effect::Beep => app.key_pressed(),
        Effect::FactoryReset => app.factory_reset(),
        Effect::ResetFilter => app.reset_filter(),
        Effect::Plasma => app.toggle_plasma(),
        _ => {}
    }
}
