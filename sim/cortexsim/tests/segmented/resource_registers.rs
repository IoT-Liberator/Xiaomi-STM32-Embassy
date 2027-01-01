//! Register observations of the three cooperative applications. See
//! startup/resource_registers.rs for the native transfer and simulator
//! baseline. Values are independent of the resource plan and HAL adapter.
use super::{boot, power_on};

const TIM3: u32 = 0x4000_0400;
const TIM6: u32 = 0x4000_1000;
const TIM14: u32 = 0x4000_2000;

/// A software deadline and watchdog supervise the polled drive. The
/// motor and buzzer exchange timers between 3C and 4 Lite. Radio RX
/// exchanges DMA lanes while keeping the same dedicated SRAM ring.
fn cooperative_registers(id: &str) {
    let mut board = boot(id);
    power_on(&mut board);
    let sys = &board.mcu.sys;
    let read = |address| sys.p.probe_read(sys, address, 4);

    let (motor, buzzer, drive_gpio, tone_gpio, dma, receiver) = if id == "rmb1" {
        (TIM14, TIM3, (0, 4, 4), (1, 1), 0x4002_0058, 0x4000_4424)
    } else {
        (TIM3, TIM14, (1, 0, 1), (0, 7), 0x4002_0030, 0x4001_3824)
    };
    let drive_channel = if id == "rmb1" { 0x1 } else { 0x100 };
    let (port, pin, alternate) = drive_gpio;
    let gpio = 0x4800_0000 + port * 0x400;
    assert_eq!(read(gpio) >> (pin * 2) & 3, 2, "{id} motor pad AF mode");
    let mux = gpio + 0x20 + (pin / 8) * 4;
    assert_eq!(
        read(mux) >> ((pin % 8) * 4) & 15,
        alternate,
        "{id} motor AF"
    );
    let (port, pin) = tone_gpio;
    let gpio = 0x4800_0000 + port * 0x400;
    assert_eq!(
        read(gpio) >> (pin * 2) & 3,
        1,
        "{id} idle buzzer is a GPIO output"
    );
    assert_eq!(
        read(gpio + 0x14) >> pin & 1,
        0,
        "{id} idle buzzer is held low"
    );
    assert_eq!(read(motor) & 1, 1, "{id} motor timer enabled");
    assert_eq!(read(motor + 0x08) & 0x77, 0, "{id} motor has no timer gate");
    assert_eq!(
        read(motor + 0x20) & 0x3333,
        drive_channel,
        "{id} motor drive channel"
    );
    assert_eq!(read(motor + 0x28), 47, "{id} motor PSC at 48 MHz");
    assert_eq!(
        read(buzzer + 0x20) & 0x1111,
        0,
        "{id} idle buzzer channel disabled"
    );
    assert_eq!(read(buzzer + 0x28), 47, "{id} buzzer PSC at 48 MHz");

    assert_eq!(read(TIM6) & 1, 1, "{id} millisecond timebase running");
    assert_eq!(read(TIM6 + 0x28), 47_999, "{id} millisecond PSC at 48 MHz");
    assert_eq!(read(TIM6 + 0x2c), 65_535, "{id} free-running reload");
    assert_eq!(read(0xe000_e100), 0, "{id} external IRQs masked");
    assert_eq!(
        read(0xe000_e010) & 7,
        7,
        "{id} SysTick exception from core clock"
    );
    assert_eq!(read(0xe000_e014), 959_999, "{id} 20 ms SysTick reload");
    assert_eq!(read(0x4000_3004) & 7, 0, "{id} IWDG divide by 4");
    assert_eq!(
        read(0x4000_3008) & 0xfff,
        1999,
        "{id} nominal 200 ms IWDG reload"
    );

    if id != "rmb1" {
        assert_eq!(
            read(0x4001_0000) & (1 << 10),
            0,
            "{id} USART1 RX default DMA route"
        );
    }
    assert_eq!(read(dma) & 0x0000_7fff, 0xa1, "{id} circular DMA radio RX");
    assert_eq!(read(dma + 8), receiver, "{id} DMA source is the radio RDR");
    assert_eq!(
        read(dma + 12),
        0x2000_00c0,
        "{id} DMA destination is the radio RX ring"
    );
}

profile_tests!(cooperative_registers);
