// Simulation-only repair for a defect of Renode 1.16.1's STM32F4 flash controller model
// (docs/rust-rewrite/SIMULATION.md, "sector erase clears too little of sectors 4 and 5").
//
// The part's sectors are 4 x 16 KiB, 1 x 64 KiB, then 128 KiB each. In this Renode release an erase of
// sector 4 clears its first 16 KiB only and an erase of sector 5 its first 64 KiB only; sectors 0 to 3, 6
// and 7 are cleared whole (measured with a marker at both ends of every sector). An update through the
// bootloader erases the primary slot, sectors 3 to 5, so without this repair a shorter image is followed
// by the remains of a longer one.
//
// The model watches the processor's writes to FLASH_CR. On a sector erase of sector 4 or 5 with the
// controller unlocked it clears the whole sector itself; Renode's model then does its part again. The
// firmware is not changed and does not know about this model. Only the end-to-end update platform loads it.
using Antmicro.Renode.Core;
using Antmicro.Renode.Peripherals.Bus;
using Antmicro.Renode.Peripherals.CPU;

namespace Antmicro.Renode.Peripherals.Mocks
{
    public sealed class FlashEraseFix : IDoubleWordPeripheral, IKnownSize
    {
        public FlashEraseFix(IMachine machine)
        {
            this.machine = machine;
            var bus = machine.GetSystemBus(this);
            bus.AddWatchpointHook(Control, SysbusAccessWidth.DoubleWord, Access.Write, OnControlWrite);
        }

        public long Size => 0x1000;

        // Number of sector erases completed by this model.
        public ulong Repairs { get; private set; }

        public uint ReadDoubleWord(long offset) => 0;
        public void WriteDoubleWord(long offset, uint value) { }

        public void Reset()
        {
        }

        private void OnControlWrite(ICpuSupportingGdb cpu, ulong address, SysbusAccessWidth width, ulong value)
        {
            const ulong sectorErase = 1ul << 1, start = 1ul << 16, locked = 1ul << 31;
            if((value & sectorErase) == 0 || (value & start) == 0)
            {
                return;
            }
            var bus = machine.GetSystemBus(this);
            if((bus.ReadDoubleWord(Control) & locked) != 0)
            {
                return;
            }
            var sector = (value >> 3) & 0xF;
            if(sector != 4 && sector != 5)
            {
                return;
            }
            var address0 = sector == 4 ? 0x08010000ul : 0x08020000ul;
            var size = sector == 4 ? 0x10000 : 0x20000;
            var erased = new byte[size];
            for(var i = 0; i < size; i++)
            {
                erased[i] = 0xFF;
            }
            bus.WriteBytes(erased, address0);
            Repairs++;
        }

        private const ulong Control = 0x40023C10;

        private readonly IMachine machine;
    }
}
