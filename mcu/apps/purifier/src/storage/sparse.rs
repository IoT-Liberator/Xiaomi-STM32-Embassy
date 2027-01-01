//! Sparse EEPROM on the shared bus. The control task owns Records and
//! applies restorations and checkpoints directly to the live appliance.
//! The I²C task only executes and acknowledges one transfer at a time.
use super::BUS_READY;
use crate::runtime::shared_bus::SharedBus;
use core::task::Poll;
use embassy_executor::Spawner;
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use embassy_time::Timer;
use purifier::Appliance;
use purifier_profiles::catalogue::Storage;
use purifier_storage::sparse::{MAX_RECORD_BYTES, Port, Preference, Records, addressed_end};

const ADDRESS: u8 = crate::MODEL
    .product()
    .board
    .i2c_address(purifier_profiles::devices::EEPROM)
    .expect("one EEPROM must be declared on the board");

const LAYOUT: purifier_profiles::storage::SparseLayout = match crate::MODEL.product().storage {
    Storage::Sparse(layout) => layout,
    Storage::Records(_) => panic!("sparse adapter requires a sparse layout"),
};
const EEPROM: drv_ee24::Ee24 = match drv_ee24::Ee24::new(
    ADDRESS,
    addressed_end(LAYOUT).next_multiple_of(drv_ee24::CHUNK),
) {
    Some(device) => device,
    None => panic!("invalid sparse EEPROM address window"),
};

type Bytes = [u8; MAX_RECORD_BYTES];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Request {
    Read {
        offset: u16,
        len: usize,
    },
    Program {
        offset: u16,
        len: usize,
        data: Bytes,
    },
}

struct Completion {
    request: Request,
    result: Option<Bytes>,
}

static REQUEST: Signal<CriticalSectionRawMutex, Request> = Signal::new();
static COMPLETION: Signal<CriticalSectionRawMutex, Completion> = Signal::new();

pub(crate) struct Settings {
    records: Records,
    pending: Option<Request>,
    last_sample: Option<u64>,
}

impl Settings {
    pub(crate) async fn start(
        spawner: Spawner,
        bus: &'static SharedBus,
        _app: &mut Appliance,
    ) -> Self {
        spawner.spawn(transfer(bus).expect("sparse settings transport"));
        Self {
            records: Records::new(LAYOUT),
            pending: None,
            last_sample: None,
        }
    }

    pub(crate) fn step(&mut self, now: u64, app: &mut Appliance) {
        if self.records.tracking() {
            if self.last_sample == Some(now) {
                return;
            }
            self.last_sample = Some(now);
        }
        let was_resolved = self.startup_resolved();
        self.records.step(&mut Owner {
            pending: &mut self.pending,
            app,
        });
        if self.records.faulted() {
            app.storage_failed();
        }
        if !was_resolved && self.startup_resolved() {
            app.restore(None);
            BUS_READY.signal(());
        }
    }

    pub(crate) fn startup_resolved(&self) -> bool {
        self.records.startup_resolved()
    }
}

struct Owner<'a> {
    pending: &'a mut Option<Request>,
    app: &'a mut Appliance,
}

impl Owner<'_> {
    fn transfer(&mut self, request: Request) -> Poll<Option<Bytes>> {
        match *self.pending {
            None => {
                *self.pending = Some(request);
                REQUEST.signal(request);
                Poll::Pending
            }
            Some(in_flight) => {
                let Some(completion) = COMPLETION.try_take() else {
                    return Poll::Pending;
                };
                *self.pending = None;
                if in_flight != request || completion.request != request {
                    defmt::error!("nv: sparse transfer completion mismatch");
                    return Poll::Ready(None);
                }
                Poll::Ready(completion.result)
            }
        }
    }
}

impl Port for Owner<'_> {
    fn read(&mut self, offset: u16, bytes: &mut [u8]) -> Poll<bool> {
        self.transfer(Request::Read {
            offset,
            len: bytes.len(),
        })
        .map(|result| {
            let Some(data) = result else { return false };
            bytes.copy_from_slice(&data[..bytes.len()]);
            true
        })
    }

    fn program(&mut self, offset: u16, bytes: &[u8]) -> Poll<bool> {
        let mut data = Bytes::default();
        data[..bytes.len()].copy_from_slice(bytes);
        self.transfer(Request::Program {
            offset,
            len: bytes.len(),
            data,
        })
        .map(|result| result.is_some())
    }

    fn restore_filter(&mut self, seconds: u32) {
        self.app.restore_filter(seconds);
    }

    fn filter_checkpoint(&mut self, saved: u32) -> Option<u32> {
        self.app.filter_checkpoint(saved)
    }

    fn can_restore(&self, preference: Preference) -> bool {
        self.app.can_restore_preference(preference)
    }

    fn restore(&mut self, preference: Preference, value: u16) -> bool {
        self.app.apply_preference(preference, value)
    }

    fn requested(&self, preference: Preference) -> Option<u16> {
        self.app.preference(preference)
    }
}

#[embassy_executor::task]
async fn transfer(shared: &'static SharedBus) {
    let mut bus = purifier_sensors::bus::Shared(shared);
    loop {
        let request = REQUEST.wait().await;
        purifier_boards::retained_state::note_step(purifier_core::boot::step::STORAGE);
        let mut result = Bytes::default();
        let ok = match request {
            Request::Read { offset, len } => EEPROM
                .read(&mut bus, usize::from(offset), &mut result[..len])
                .await
                .is_ok(),
            Request::Program { offset, len, data } => {
                let ok = EEPROM
                    .write_page(&mut bus, usize::from(offset), &data[..len])
                    .await
                    .is_ok();
                if ok {
                    // The EEPROM programs after STOP. Other clients can
                    // use the bus during the write cycle.
                    Timer::after_millis(6).await;
                }
                ok
            }
        };
        COMPLETION.signal(Completion {
            request,
            result: ok.then_some(result),
        });
        crate::status::wake();
    }
}
