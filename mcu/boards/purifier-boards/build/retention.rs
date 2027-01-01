//! Select only the physical persistence implementation.
use purifier_profiles::memory::Retention;

pub fn binding(retention: Retention) -> Option<&'static str> {
    match retention {
        Retention::None => None,
        Retention::StartupSram => Some(r#"retention="sram""#),
        Retention::BackupRegisters => Some(r#"retention="backup_registers""#),
    }
}
