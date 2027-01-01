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

macro_rules! bind_indicators {
    ($($timer:ident [$($role:ident : $pin:ident => $channel:literal;)+])+) => {
        pub(crate) type IndicatorPins = ($(
            (Peri<'static, peripherals::$timer>, $(Peri<'static, peripherals::$pin>,)+),
        )+);
        pub(crate) type IndicatorPads = ($(
            ($(crate::drivers::lights::pad_type!($pin),)+),
        )+);

        pub(crate) fn configure_indicators(pins: IndicatorPins) -> IndicatorPads {
            use crate::drivers::lights;
            use crate::drivers::lights::Word;
            use processors::resources::timer_instance;
            use embassy_stm32::rcc;
            #[allow(non_snake_case)]
            let ($(($timer, $($role,)+),)+) = pins;
            ($({
                const BANK: purifier_profiles::boards::indicators::Timer = crate::board::RESOURCES
                    .indicators.timer(timer_instance(stringify!($timer))).expect("resolved indicator PWM bank");
                // All channels in a bank share one exclusive timer. Discard
                // inherited mode, preload and interrupt state once per bank.
                rcc::enable_and_reset::<peripherals::$timer>();
                let _owned_timer = $timer;
                let timer = pac::$timer;
                timer.psc().write_value(BANK.period.prescaler);
                timer.arr().write(|w| w.put(BANK.period.steps - 1));
                $(
                    if const { purifier_profiles::boards::indicators::lamp(stringify!($role)).is_some() } {
                        timer.ccr($channel - 1).write(|w| w.put(0));
                        lights::channel!(timer, $channel - 1);
                    } else {
                        timer.ccer().modify(|w| w.set_cce($channel - 1, false));
                    }
                )+
                lights::enable_main_output!($timer, timer);
                timer.egr().write(|w| w.set_ug(true));
                timer.cr1().modify(|w| w.set_cen(true));
                // Program every channel dark before connecting any pad.
                ($(lights::connect($role, const { BANK.af($channel) }),)+)
            },)+)
        }

        pub(crate) fn apply_indicators(lamps: [u8; purifier_profiles::boards::indicators::LAMPS]) {
            use crate::drivers::lights::Word;
            use processors::resources::timer_instance;
            $({
                const BANK: purifier_profiles::boards::indicators::Timer = crate::board::RESOURCES
                    .indicators.timer(timer_instance(stringify!($timer))).expect("resolved indicator PWM bank");
                const FULL: u32 = BANK.duty.full_scale(BANK.period.steps);
                $(
                    if let Some(slot) = const { purifier_profiles::boards::indicators::lamp(stringify!($role)) } {
                        pac::$timer.ccr($channel - 1).write(|w| {
                            w.put(FULL * u32::from(lamps[slot].min(100)) / 100);
                        });
                    }
                )+
            })+
        }
    };
}
pub(crate) use bind_indicators;
