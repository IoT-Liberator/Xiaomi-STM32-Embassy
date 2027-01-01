//! Arbitration for one awake pass, independent of the UART or executor.
//! Both `BufferedPass` in `mcu/apps/purifier/src/runtime/control.rs` and
//! `PolledPass` in `mcu/apps/purifier/src/runtime/cooperative/mod.rs` supply
//! operations. `run` defines their shared order.

/// A visit must not block on a peripheral. Waiting for the next event,
/// writing the host reply and servicing the watchdog belong to the adapter.
pub trait Adapter {
    /// Effects to hand back to the transport after the drive decision.
    type Output;
    /// Controller::untouched in purifier-core/src/controller.rs owns the
    /// precedence rule. Under apps/purifier/src, storage/settings.rs merges an
    /// image and runtime/cooperative/settings.rs reads records incrementally.
    /// The latter applies the verified preferences together in one restore
    /// pass. Both respect ownership per field when updating the baseline.
    fn restore(&mut self);
    /// Return a mask of open contacts and latched edges.
    fn contacts(&mut self) -> u8;
    /// Apply completed host commands with current interlocks.
    fn host(&mut self, open: u8);
    /// Consume acquired observations once, preserving acquisition times.
    fn sensors(&mut self);
    /// Apply local input after host commands, subject to interlocks and update hold.
    fn operator(&mut self, open: u8);
    /// Advance the shared demand and publish through the motor supervisor.
    fn apply(&mut self, open: u8) -> Self::Output;
}

/// The local operator sees the effect of this pass's host command. An opening
/// observed at either contact check remains in the interlock mask passed to
/// the operator and output adapters. The second sample does not roll back a
/// host command already processed. The motor owner enforces the final
/// physical interlock.
#[inline(always)]
pub fn run<A: Adapter>(port: &mut A) -> A::Output {
    port.restore();
    let mut open = port.contacts();
    port.host(open);
    port.sensors();
    open |= port.contacts();
    port.operator(open);
    port.apply(open)
}
