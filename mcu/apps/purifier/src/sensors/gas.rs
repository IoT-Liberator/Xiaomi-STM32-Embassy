//! Optional SGP30 on the climate bus. The climate worker owns both commands.
//! Raw ethanol feeds the relative index, never the concentration channel.
//! runtime/control.rs drains TVOC into Sources::local_gas. With or without
//! a radio, crates/external-air/src/gas.rs maps the two readings to fan
//! requests (index_request and ppb_request) for Sources::apply in control.rs.
use crate::runtime::shared_bus::SharedBus;
use embassy_sync::{blocking_mutex::raw::CriticalSectionRawMutex, signal::Signal};
use embassy_time::{Instant, Timer};
use embedded_hal_async::i2c::I2c;
use product_inputs::{Gas, Reading, gas};
use purifier_sensors::bus::Shared;

/// One acquisition cycle, stamped before the conversions so a slow bus
/// cannot extend the lifetime of either measurement.
pub struct Measurements {
    pub at_ms: u64,
    pub index: Option<u16>,
    pub ppb: Option<u16>,
    pub history: [u8; 24],
}

const _: () = {
    use purifier_profiles::devices::{GAS_PROBE, SGP30};

    let board = crate::MODEL.product().board;
    let address = match (board.i2c_address(SGP30), board.i2c_address(GAS_PROBE)) {
        (Some(address), None) | (None, Some(address)) => address,
        _ => panic!("declare one SGP30 or optional gas probe on the climate bus"),
    };
    assert!(
        address == gas::ADDRESS,
        "the SGP30 probe requires its fixed I2C address"
    );
};

pub static TVOC: Signal<CriticalSectionRawMutex, Measurements> = Signal::new();

enum State {
    Probe,
    Active { features: u16, iaq: gas::Iaq },
    Absent,
}

// An expected gas sensor can return after a silent start. On an optional
// port we probe once and require an unambiguous product code before startup.
const OPTIONAL: bool = matches!(
    crate::MODEL.hardware().gas_port(),
    Some(purifier_profiles::sensors::GasPort::Optional)
);

pub struct GasSensor {
    history: Gas,
    state: State,
}

impl GasSensor {
    pub const fn new(history: Gas) -> Self {
        Self {
            history,
            state: State::Probe,
        }
    }

    /// Keep a one-second command period while measuring. An unpopulated
    /// optional port keeps the original climate-only schedule.
    pub fn active(&self) -> bool {
        matches!(self.state, State::Active { .. })
    }

    pub async fn step(&mut self, bus: &'static SharedBus, climate: Option<Reading>) {
        let mut bus = Shared(bus);
        let (features, iaq) = match &mut self.state {
            State::Absent => return,
            State::Probe => {
                self.state = match identify(&mut bus).await {
                    Some(features) => State::Active {
                        features,
                        iaq: gas::Iaq::started(Instant::now().as_millis()),
                    },
                    None if OPTIONAL => State::Absent,
                    None => State::Probe,
                };
                return;
            }
            State::Active { features, iaq } => (*features, iaq),
        };

        let at_ms = Instant::now().as_millis();
        let native = if let Some(wait) = gas::iaq_delay_ms(features) {
            measure(&mut bus, gas::MEASURE_IAQ, wait)
                .await
                .and_then(|frame| iaq.ppb(&frame, at_ms).ok())
        } else {
            None
        };
        let climate = climate.filter(|_| gas::supports_compensation(features));
        let raw = measure(&mut bus, gas::MEASURE_RAW, gas::raw_delay_ms(features))
            .await
            .and_then(|frame| self.history.sample(&frame, climate).ok());
        if let Some(command) = raw.and_then(|sample| sample.compensate) {
            let _ = bus.write(gas::ADDRESS, &command).await;
        }
        // A valid startup reply is evidence that the gas IC still answers.
        // Losing just one command must not interrupt the other channel.
        if raw.is_none() && native.is_none() {
            self.state = State::Probe;
        }
        TVOC.signal(Measurements {
            at_ms,
            index: raw.map(|sample| sample.voc_index),
            ppb: native.flatten(),
            history: self.history.state(),
        });
    }
}

/// Release the bus during conversions so panel keys remain responsive.
async fn measure<const N: usize>(
    bus: &mut impl I2c,
    command: [u8; 2],
    wait_ms: u64,
) -> Option<[u8; N]> {
    bus.write(gas::ADDRESS, &command).await.ok()?;
    Timer::after_millis(wait_ms).await;
    let mut frame = [0; N];
    bus.read(gas::ADDRESS, &mut frame).await.ok()?;
    Some(frame)
}

async fn identify(bus: &mut impl I2c) -> Option<u16> {
    let serial = measure(bus, gas::SERIAL, 10).await?;
    let features = measure(bus, gas::FEATURES, 10).await?;
    let features = gas::identify(&serial, &features).ok()?;
    if OPTIONAL && features >> 8 != 0 {
        return None;
    }
    bus.write(gas::ADDRESS, &gas::START).await.ok()?;
    Timer::after_millis(10).await;
    Some(features)
}
