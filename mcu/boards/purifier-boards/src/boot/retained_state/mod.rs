//! State that survives a warm reset. A halted fan stays latched across
//! a restart. A contact stop takes precedence over an older EEPROM setting.
//! Both records also hold the attempt count and the last stop reason.
//!
//! The 3H reserves the top of SRAM (ram.rs). A loader that uses that RAM
//! requires the backup domain instead (backup_registers.rs). The motor task
//! in apps/purifier/src/motor.rs restores the latch before it can drive.
//! For the local acknowledgement see crates/purifier-runtime/src/motor.rs.
//! On Cortex-M0, apps/purifier/segments.x reserves a separate latch word
//! after the DMA buffer. See apps/purifier/src/runtime/segments/boot.rs.
#[cfg(not(feature = "backup-registers"))]
#[allow(unsafe_code)]
mod ram;
#[cfg(not(feature = "backup-registers"))]
pub use ram::*;

#[cfg(feature = "backup-registers")]
#[allow(unsafe_code)]
mod backup_registers;
#[cfg(feature = "backup-registers")]
pub use backup_registers::*;
