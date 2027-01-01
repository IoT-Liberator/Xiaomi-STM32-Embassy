//! Device effects of a gesture. The common UI service has already applied
//! settings and link requests. The motor supervisor still checks interlocks.
//! For the actual setting change, follow ProductPanel::input in
//! crates/ui/src/panel/product.rs to Effect::apply in
//! crates/purifier-core/src/panel/effect.rs and Controller::apply in controller.rs.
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
