// Simulation-only test aid: stops the processor at its first write to one address.
//
// The end-to-end update suite cuts the MCU's power in the middle of the bootloader's copy from the staging
// slot to the primary slot. In this Renode release a flash operation takes no time, so the whole copy is over
// within about a millisecond of virtual time and cannot be caught by stepping the clock. `Arm <address>`
// makes the processor halt when it writes a byte there; the test then looks at the flash and cuts the power.
// Not a device on the board. The firmware is not changed and does not know about this model.
using Antmicro.Renode.Core;
using Antmicro.Renode.Peripherals.Bus;
using Antmicro.Renode.Peripherals.CPU;

namespace Antmicro.Renode.Peripherals.Mocks
{
    public sealed class WriteTrap : IDoubleWordPeripheral, IKnownSize
    {
        public WriteTrap(IMachine machine)
        {
            this.machine = machine;
        }

        public long Size => 0x1000;

        // Number of times the processor was stopped.
        public ulong Hits { get; private set; }

        // One shot: the first byte write to `address` halts the processor.
        public void Arm(ulong address)
        {
            // A reset of the machine drops the watch on a memory address in this Renode release (a trap armed
            // before the reset never fired), so it is set again at every call.
            machine.GetSystemBus(this).AddWatchpointHook(address, SysbusAccessWidth.Byte, Access.Write, OnWrite);
            armed = true;
        }

        public uint ReadDoubleWord(long offset) => 0;
        public void WriteDoubleWord(long offset, uint value) { }

        public void Reset()
        {
        }

        private void OnWrite(ICpuSupportingGdb cpu, ulong address, SysbusAccessWidth width, ulong value)
        {
            if(!armed)
            {
                return;
            }
            armed = false;
            Hits++;
            cpu.IsHalted = true;
        }

        private readonly IMachine machine;
        private bool armed;
    }
}
