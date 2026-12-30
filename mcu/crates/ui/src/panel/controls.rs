//! Apply an input on the control task before taking the next one. This keeps
//! key bursts ordered even while the transport is waiting for SPI recovery.
use super::{Input, ProductPanel, status};
use crate::keys::Effects;
use link_service::{HostLink, NetState};
use purifier_core::Controller;

impl<P: crate::PanelProfile> ProductPanel<P> {
    /// Disabling the serial receiver interrupts a sequence of repeated gestures.
    pub fn clear_gestures(&mut self) {
        self.keys.clear_gestures();
    }

    /// Resolve a timestamped input against current settings and contacts.
    /// The caller handles the application effects (tones, reset, restart
    /// and plasma) immediately. Only an accepted action changes settings.
    pub fn input(
        &mut self,
        now: u64,
        input: Input,
        ctl: &mut Controller,
        link: &mut HostLink,
        door_open: bool,
        restart_available: bool,
    ) -> Effects {
        let mut st = status(ctl.settings());
        st.door_open = door_open;
        st.fault = restart_available.then_some(1);
        st.matter = link.extended();
        st.original = link.is_original_host(now);
        if link.update_hold() || link.network() == Some(NetState::Updating) {
            st.update = Some(None);
        }
        let mut accepted = Effects::default();
        for effect in self.keys.sample(now, input, &st, &mut self.ui).iter() {
            if effect.apply(ctl).is_ok() {
                self.feedback(now, effect, link);
                accepted.push(effect);
            }
        }
        accepted
    }
}
