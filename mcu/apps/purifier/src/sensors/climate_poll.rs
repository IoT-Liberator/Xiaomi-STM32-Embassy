//! Climate and gas readings on the sensor bus.
use crate::MODEL;
use embassy_time::Timer;
use embedded_hal_async::i2c::I2c;
use product_inputs::gas;
use purifier_boards::Ports;
pub(crate) async fn climate(ports: &mut Ports) -> Option<product_inputs::Reading> {
    let (cmd, delay) = product_inputs::climate_request(MODEL);
    let mut buf = [0; 6];
    ports.climate().write(0x44, cmd).await.ok()?;
    if delay > 0 {
        Timer::after_millis(delay.into()).await;
    }
    ports.climate().read(0x44, &mut buf).await.ok()?;
    product_inputs::climate(MODEL, &buf).ok()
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
