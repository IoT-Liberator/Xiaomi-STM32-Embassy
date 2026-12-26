//! Climate and gas readings on the sensor bus.
use crate::MODEL;
use embassy_time::Timer;
use embedded_hal_async::i2c::I2c;
use product_inputs::gas;
use purifier_boards::Ports;

/// Smartmi shares the 3H periodic driver. Keep its state between polls so
/// a failed start or a lost measurement mode can be recovered on the bus.
pub(crate) struct Climate {
    periodic: Option<drv_sht3x::Sht3x>,
}

impl Climate {
    pub(crate) async fn start(ports: &mut Ports) -> Self {
        let mut periodic = product_inputs::climate_start(MODEL).map(|_| drv_sht3x::Sht3x::new());
        if let Some(sensor) = &mut periodic {
            let _ = sensor.step(ports.climate()).await;
        }
        Self { periodic }
    }

    pub(crate) async fn sample(&mut self, ports: &mut Ports) -> Option<product_inputs::Reading> {
        if let Some(sensor) = &mut self.periodic {
            return sensor.step(ports.climate()).await.ok().flatten();
        }
        // Single-shot SHT4x devices need a delay between the request and its read.
        let (cmd, delay) = product_inputs::climate_request(MODEL);
        let mut buf = [0; 6];
        ports.climate().write(0x44, cmd).await.ok()?;
        Timer::after_millis(delay.into()).await;
        ports.climate().read(0x44, &mut buf).await.ok()?;
        product_inputs::climate(MODEL, &buf).ok()
    }
}

pub(crate) async fn init_gas(ports: &mut Ports) -> Option<bool> {
    let mut serial = [0; 9];
    let mut features = [0; 3];
    for (cmd, len) in gas::STARTUP {
        ports.climate().write(gas::ADDRESS, &cmd).await.ok()?;
        Timer::after_millis(10).await;
        match len {
            9 => ports.climate().read(gas::ADDRESS, &mut serial).await.ok()?,
            3 => ports
                .climate()
                .read(gas::ADDRESS, &mut features)
                .await
                .ok()?,
            _ => {}
        }
    }
    Some(gas::supports_compensation(
        gas::identify(&serial, &features).ok()?,
    ))
}

pub(crate) async fn gas_read(
    ports: &mut Ports,
    state: &mut product_inputs::Gas,
    reading: Option<product_inputs::Reading>,
) -> Option<u16> {
    ports
        .climate()
        .write(gas::ADDRESS, &gas::MEASURE)
        .await
        .ok()?;
    Timer::after_millis(gas::DELAY_MS.into()).await;
    let mut frame = [0; 6];
    ports.climate().read(gas::ADDRESS, &mut frame).await.ok()?;
    let result = state.sample(&frame, reading).ok()?;
    if let Some(cmd) = result.compensate {
        let _ = ports.climate().write(gas::ADDRESS, &cmd).await;
    }
    Some(result.tvoc)
}
