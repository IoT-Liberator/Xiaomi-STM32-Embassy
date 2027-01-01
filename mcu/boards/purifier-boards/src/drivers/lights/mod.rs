//! Apply panel brightness levels to the PWM channels in the board schematic.

pub(crate) use super::pwm::{Word, channel};
use crate::board::wiring;
use embassy_stm32::{
    Peri,
    gpio::{AfType, Flex, OutputType, Pin, Speed},
};
use purifier_profiles::boards::indicators::LAMPS;

pub(crate) struct Light {
    _pads: wiring::IndicatorPads,
    shown: [u8; LAMPS],
}

impl Light {
    pub(crate) fn new(pins: wiring::IndicatorPins) -> Self {
        Self {
            _pads: wiring::configure_indicators(pins),
            shown: [0; LAMPS],
        }
    }

    pub(crate) fn show(&mut self, lamps: [u8; LAMPS]) {
        if self.shown != lamps {
            self.shown = lamps;
            wiring::apply_indicators(lamps);
        }
    }
}

pub(crate) fn connect(pin: Peri<'static, impl Pin>, _af: u8) -> Flex<'static> {
    let mut pin = Flex::new(pin);
    let output = AfType::output(OutputType::PushPull, Speed::Low);
    #[cfg(stm32f4)]
    pin.set_as_af_unchecked(_af, output);
    #[cfg(not(stm32f4))]
    pin.set_as_af_unchecked(output);
    pin
}

macro_rules! pad_type {
    ($pin:ident) => { embassy_stm32::gpio::Flex<'static> };
}
pub(crate) use pad_type;

macro_rules! enable_main_output {
    (TIM1, $timer:expr) => {
        $timer.bdtr().modify(|w| w.set_moe(true));
    };
    (TIM8, $timer:expr) => {
        $timer.bdtr().modify(|w| w.set_moe(true));
    };
    ($instance:ident, $timer:expr) => {};
}
pub(crate) use enable_main_output;

macro_rules! configure_channel {
    ($timer:expr, $channel:expr, inactive) => {
        $timer.ccer().modify(|w| w.set_cce($channel, false));
    };
    ($timer:expr, $channel:expr, lamp $lamp:literal) => {
        $timer.ccr($channel).write(|w| w.put(0));
        crate::drivers::lights::channel!($timer, $channel, modify);
    };
}
pub(crate) use configure_channel;

macro_rules! apply_channel {
    ($timer:expr, $channel:expr, $full:expr, $lamps:expr, inactive) => {};
    ($timer:expr, $channel:expr, $full:expr, $lamps:expr, lamp $lamp:literal) => {
        $timer.ccr($channel).write(|w| {
            w.put($full * u32::from($lamps[$lamp].min(100)) / 100);
        });
    };
}
pub(crate) use apply_channel;

macro_rules! bind_indicators {
    ($($timer:ident [$($role:ident : $pin:ident => $channel:literal, $state:ident $($lamp:literal)?;)+])+) => {
        pub(crate) type IndicatorPins = ($(
            (Peri<'static, peripherals::$timer>, $(Peri<'static, peripherals::$pin>,)+),
        )+);
        pub(crate) type IndicatorPads = ($(
            ($(crate::drivers::lights::pad_type!($pin),)+),
        )+);

        pub(crate) fn configure_indicators(pins: IndicatorPins) -> IndicatorPads {
            use crate::drivers::lights;
            use crate::drivers::lights::Word;
            use purifier_profiles::boards::indicators::instance;
            use embassy_stm32::rcc;
            #[allow(non_snake_case)]
            let ($(($timer, $($role,)+),)+) = pins;
            ($({
                const BANK: purifier_profiles::boards::indicators::Timer = crate::board::RESOURCES
                    .indicators.timer(instance(stringify!($timer))).expect("resolved indicator PWM bank");
                critical_section::with(rcc::enable_with_cs::<peripherals::$timer>);
                let _owned_timer = $timer;
                let timer = pac::$timer;
                timer.cr1().write(|_| {});
                timer.dier().write(|_| {});
                timer.psc().write_value(BANK.period.prescaler);
                timer.arr().write(|w| w.put(BANK.period.steps - 1));
                $(lights::configure_channel!(timer, $channel - 1, $state $($lamp)?);)+
                lights::enable_main_output!($timer, timer);
                timer.egr().write(|w| w.set_ug(true));
                timer.cr1().modify(|w| w.set_cen(true));
                // Program every channel dark before connecting any pad.
                ($(lights::connect($role, const { BANK.af($channel) }),)+)
            },)+)
        }

        pub(crate) fn apply_indicators(lamps: [u8; purifier_profiles::boards::indicators::LAMPS]) {
            use crate::drivers::lights;
            use crate::drivers::lights::Word;
            use purifier_profiles::boards::indicators::instance;
            $({
                const BANK: purifier_profiles::boards::indicators::Timer = crate::board::RESOURCES
                    .indicators.timer(instance(stringify!($timer))).expect("resolved indicator PWM bank");
                const FULL: u32 = BANK.duty.full_scale(BANK.period.steps);
                $(lights::apply_channel!(pac::$timer, $channel - 1, FULL, lamps, $state $($lamp)?);)+
            })+
        }
    };
}
pub(crate) use bind_indicators;
