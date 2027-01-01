//! Boot and persistence for preferences and filter wear.
//!
//! The declared format selects the storage worker. The image reader in
//! eeprom.rs verifies settings and settings.rs merges untouched fields.
//! A layout with a tag mirror restores and checkpoints the reconciled
//! account through filter_mirror.rs. The reader itself lives in tag_task.rs.
//!
//! sparse.rs applies the same sparse Records codec that also drives
//! runtime/cooperative/settings.rs. It exchanges individual I²C transfers
//! with a shared-bus task while control retains ownership of live settings.
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};

#[cfg(not(sparse_storage))]
mod eeprom;
#[cfg(not(sparse_storage))]
mod filter_mirror;
#[cfg(not(sparse_storage))]
mod settings;
#[cfg(sparse_storage)]
mod sparse;
pub(crate) mod tag_task;

#[cfg(not(sparse_storage))]
use settings::Settings as Backend;
#[cfg(sparse_storage)]
use sparse::Settings as Backend;

use crate::runtime::shared_bus::SharedBus;
use embassy_executor::Spawner;
use purifier::Appliance;

/// Use the actual memory at the routed address even on a shared bus.
#[cfg(sparse_storage)]
const fn eeprom_geometry() -> drv_ee24::SerialMemory {
    let board = crate::MODEL.product().board;
    let route = board
        .i2c_route(purifier_profiles::devices::EEPROM)
        .expect("EEPROM bus");
    board
        .buses
        .i2c_port(route.instance)
        .memory_at(route.address)
        .expect("EEPROM addressing")
}

/// Bind the logical read window to the identified device and its actual bus.
const fn eeprom(window: usize) -> drv_ee24::Ee24 {
    let board = crate::MODEL.product().board;
    let route = board
        .i2c_route(purifier_profiles::devices::EEPROM)
        .expect("one EEPROM must be declared on the board");
    drv_ee24::Ee24::on_bus(
        board.buses.i2c_port(route.instance),
        route.address,
        window,
        purifier_boards::BUS_TIMEOUT_MS * 1000,
    )
    .expect("EEPROM address, window or read time incompatible with this installation")
}

/// Release the tag reader after settings have finished their startup reads.
static BUS_READY: Signal<CriticalSectionRawMutex, ()> = Signal::new();

/// Persistence participates in a control pass at the same points for
/// either format. The backend decides which records it can checkpoint.
pub(crate) struct Settings {
    backend: Backend,
    resolved: bool,
}

impl Settings {
    pub(crate) async fn start(
        spawner: Spawner,
        bus: &'static SharedBus,
        app: &mut Appliance,
    ) -> Self {
        Self {
            backend: Backend::start(spawner, bus, app).await,
            resolved: false,
        }
    }

    pub(crate) fn advance(&mut self, _now_ms: u64, app: &mut Appliance) {
        #[cfg(not(sparse_storage))]
        if !self.resolved && self.backend.restore_ready(app) {
            filter_mirror::restore(app);
            self.resolved = true;
        }
        #[cfg(sparse_storage)]
        {
            self.backend.step(_now_ms, app);
            self.resolved = self.backend.startup_resolved();
        }
    }

    pub(crate) fn startup_resolved(&self) -> bool {
        self.resolved
    }

    pub(crate) fn checkpoint_preferences(&mut self, _app: &mut Appliance) {
        // Sparse preferences are already checkpointed by Records::step.
        #[cfg(not(sparse_storage))]
        if self.resolved {
            self.backend.observe(_app);
        }
    }

    pub(crate) fn checkpoint_filter(&mut self, _app: &mut Appliance) {
        // The sparse format provides no UID-bound mirror or statistics.
        #[cfg(not(sparse_storage))]
        filter_mirror::observe(_app);
    }

    #[cfg(sgp30)]
    pub(crate) fn gas(&self) -> product_inputs::Gas {
        #[cfg(not(sparse_storage))]
        {
            self.backend.gas()
        }
        #[cfg(sparse_storage)]
        {
            product_inputs::Gas::default()
        }
    }

    /// The sensor's live history is always available to the gas service.
    /// Only a layout with a history record can save it across a reset.
    #[cfg(sgp30)]
    pub(crate) fn note_gas(&mut self, _history: [u8; 24]) {
        #[cfg(not(sparse_storage))]
        self.backend.note_gas(_history);
    }
}

/// Record a new climate bus outage when the installed settings map has a
/// persistent counter for it. An unreadable or foreign image stays untouched.
pub(crate) fn record_climate_outage() {
    #[cfg(not(sparse_storage))]
    eeprom::add_usage_counter(purifier_storage::layout::UsageCounter::ClimateBusOutages, 1);
}

#[cfg(not(sparse_storage))]
/// Keep the decoded settings as the writeback baseline. After a contact
/// stop, restore a copy with power off, even if the last write was interrupted.
fn restorable(mut settings: purifier_core::Settings) -> purifier_core::Settings {
    if purifier_boards::retained_state::power_cancelled() {
        settings.power = false;
    }
    settings
}

/// NTAG page holding weighted seconds of filter use.
const USE_PAGE: u8 = 8;
/// First of four pages containing manufacturer, product, date and serial.
const INFO_PAGE: u8 = 4;
