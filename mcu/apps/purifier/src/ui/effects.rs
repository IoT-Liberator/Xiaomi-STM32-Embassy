//! Apply the independent touch panel's effects on the control task.
//! The mailbox carries the resulting state back to the display and indicators.
//! In `publish_panel`, 3H uses the same `live_status` as the other OLED
//! boards. See `mcu/crates/ui/src/panel/product.rs` for particle channels.
use purifier::Appliance;

pub(crate) fn consume(
    app: &mut Appliance,
    mut effect_woke_with: Option<purifier_ui::keys::Effect>,
) {
    let hold = app.link().update_hold();
    if app.link_mut().take_update_silence() {
        crate::ui::buzzer::request(crate::ui::buzzer::BeepRequest::Silence);
    }
    match app.link_mut().take_commissioning() {
        Some(link_service::CommissioningAnswer::Accepted) => {
            defmt::info!("panel: host opens a commissioning window");
        }
        // No controller slot left, or another window or reset pending (MIIO_EXTENSIONS.md §6).
        Some(link_service::CommissioningAnswer::Refused) => {
            crate::ui::panel::note(purifier_ui::Note::NoControllerSlot);
        }
        Some(link_service::CommissioningAnswer::Unanswered) => {
            defmt::warn!("panel: commissioning request not answered");
        }
        None => {}
    }
    // The gestures run in the panel task.
    while let Some(effect) = effect_woke_with
        .take()
        .or_else(|| crate::ui::panel::PANEL_EFFECTS.try_receive().ok())
    {
        // The panel ignores keys during an update; an effect queued before it is dropped.
        if !hold {
            let (ctl, link) = app.controls();
            apply_panel(effect, ctl, link);
        }
    }
}

/// Apply one panel gesture (`purifier_ui::keys`). The settings a factory reset restores and a filter
/// reset reach the EEPROM through `storage/eeprom.rs` like any other change.
fn apply_panel(
    effect: purifier_ui::keys::Effect,
    ctl: &mut purifier_core::Controller,
    link: &mut link_service::HostLink,
) {
    use purifier_core::{Request, panel};
    use purifier_ui::keys::Effect;
    let chirp = ctl.settings().buzzer;
    match effect {
        Effect::RestartFan => crate::motor::request_fault_clear(),
        Effect::Chirp | Effect::Beep => {
            if chirp {
                crate::ui::buzzer::request(crate::ui::buzzer::BeepRequest::Chirp);
            }
        }
        Effect::NextMode => apply_requests(ctl, panel::next_mode_for(ctl).requests()),
        Effect::LockedTouch => link.report_locked_touch(),
        Effect::NextBrightness => {
            apply_requests(ctl, panel::next_brightness(ctl.settings()).requests());
        }
        Effect::SetPower(on) => apply_requests(ctl, [Request::SetPower(on)].into_iter()),
        Effect::SetSound(on) => apply_requests(ctl, [Request::SetBuzzer(on)].into_iter()),
        Effect::MatterCode | Effect::Pairing { .. } => {
            if matches!(effect, Effect::Pairing { unlock: true }) {
                apply_requests(ctl, [Request::SetChildLock(false)].into_iter());
            }
            if !link.request_commissioning() {
                defmt::warn!("panel: pairing request not sent (host without the extension)");
            }
        }
        Effect::NetworkReset { unlock } => {
            if unlock {
                apply_requests(ctl, [Request::SetChildLock(false)].into_iter());
            }
            // Our ESP32 takes it for a factory reset, and it may not have asked for 91:1 yet.
            if link.is_original_host(embassy_time::Instant::now().as_millis()) {
                link.request_restore();
            } else {
                defmt::warn!("panel: network reset not sent (host not known yet)");
            }
        }
        Effect::Unlock => apply_requests(ctl, [Request::SetChildLock(false)].into_iter()),
        Effect::FactoryReset => {
            let d = purifier_boards::boot_settings();
            apply_requests(
                ctl,
                [
                    Request::SetChildLock(d.child_lock),
                    Request::SetMode(d.mode),
                    Request::SetFanLevel(d.fan_level),
                    Request::SetFavoriteLevel(d.favorite_level),
                    Request::SetBuzzer(d.buzzer),
                    Request::SetBrightness(d.brightness),
                    Request::SetPower(d.power),
                ]
                .into_iter(),
            );
            link.request_restore();
            // The settings above are written to the EEPROM as any change is.
            defmt::info!("panel: factory reset");
        }
        Effect::ResetFilter => {
            crate::storage::filter::reset();
        }
    }
}

/// Control-side state for the 3H display mailbox.
pub(crate) struct Presentation {
    pub(crate) was_powered: bool,
    sources: purifier_ui::panel::Presentation,
}

impl Presentation {
    pub(crate) fn new(was_powered: bool) -> Self {
        Self {
            was_powered,
            sources: Default::default(),
        }
    }
}

/// Keep presentation side effects out of the decision that sets motor demand.
pub(crate) fn publish_panel(
    link: &mut link_service::HostLink,
    settings: purifier_core::Settings,
    snap: &link_service::Snapshot,
    presentation: &mut Presentation,
    now_ms: u64,
    hold: bool,
) {
    if let Some(request) = link.take_qr() {
        crate::ui::panel::qr(request);
    }
    if let Some(seconds) = link.take_identify() {
        // A request to be found beeps even with the buzzer off; not during an update.
        if seconds > 0 && !hold {
            crate::ui::buzzer::request(crate::ui::buzzer::BeepRequest::Chirp);
        }
        crate::ui::panel::identify(seconds);
    }
    if settings.power && !presentation.was_powered {
        // Stock shows the filter life when the purifier is switched on.
        if let Some(life) = snap.filter {
            crate::ui::panel::note(purifier_ui::Note::FilterLife(life.life_pct));
        }
    }
    presentation.was_powered = settings.power;
    // MIIO 15:12, kept in the EEPROM: 1 shows Fahrenheit.
    let temp_unit = if link.eeprom_values().is_some_and(|s| s.temp_unit == 1) {
        purifier_ui::screens::TempUnit::Fahrenheit
    } else {
        purifier_ui::screens::TempUnit::Celsius
    };
    let mut shown = purifier_ui::panel::live_status(settings, snap, link, temp_unit);
    shown.original = link.is_original_host(now_ms);
    if let Some(sources) = &mut link.air {
        presentation.sources.project(now_ms, sources, &mut shown);
    }
    crate::ui::panel::publish(shown);
}

fn apply_requests(
    ctl: &mut purifier_core::Controller,
    requests: impl Iterator<Item = purifier_core::Request>,
) {
    for request in requests {
        if ctl.apply(request).is_err() {
            defmt::warn!("panel: request out of range");
        }
    }
}
