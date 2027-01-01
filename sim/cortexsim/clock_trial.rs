//! Independent slot-board RCC fixtures. The normal suite expects 56 MHz.
//! No frequency or register value is imported from the firmware resolver.
pub struct ClockTrial {
    pub mhz: u32,
    pub pll: u32,
    pub spi: u32,
}

pub const MHZ48: ClockTrial = ClockTrial {
    mhz: 48,
    pll: 0x2441_1808,
    spi: 0x354,
};
pub const MHZ56: ClockTrial = ClockTrial {
    mhz: 56,
    pll: 0x2340_0e08,
    spi: 0x354,
};
pub const MHZ96: ClockTrial = ClockTrial {
    mhz: 96,
    pll: 0x2440_1808,
    spi: 0x35c,
};

pub fn selected() -> &'static ClockTrial {
    match std::env::var("SIM_MB3_CLOCK_MHZ").as_deref() {
        Ok("48") => &MHZ48,
        Err(std::env::VarError::NotPresent) | Ok("56") => &MHZ56,
        Ok("96") => &MHZ96,
        _ => panic!("SIM_MB3_CLOCK_MHZ must be 48, 56 or 96"),
    }
}
