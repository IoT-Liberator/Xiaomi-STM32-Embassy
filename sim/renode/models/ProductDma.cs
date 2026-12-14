// Simulation-only DMA1 channel 5 for the Smartmi SPI2 display.
// A completed byte stream goes through SPI2 DR, preserving the board's CS and
// D/C signals. Duration is modeled in SPI bit periods. Individual bus cycles,
// arbitration, half-transfer interrupts and other channels are not modeled.
using Antmicro.Renode.Core;
using Antmicro.Renode.Peripherals.Bus;
using Antmicro.Renode.Peripherals.CPU;
using Antmicro.Renode.Peripherals.Timers;
using Antmicro.Renode.Time;

namespace Antmicro.Renode.Peripherals.Mocks
{
    public sealed class ProductDma : IDoubleWordPeripheral, IGPIOSender, IKnownSize
    {
        public ProductDma(IMachine machine)
        {
            this.machine = machine;
            IRQ = new GPIO();
            completion = new LimitTimer(machine.ClockSource, 937500, this, "spi2-tx", limit: 1,
                direction: Direction.Ascending, enabled: false, workMode: WorkMode.OneShot, eventEnabled: true);
            completion.LimitReached += Complete;

            // Embassy arms DMA while SPI is disabled, then enables TXDMAEN
            // and finally SPE. Track writes since the SPI model may not retain
            // the DMA enable bit on readback.
            var bus = machine.GetSystemBus(this);
            foreach(var width in new[] { SysbusAccessWidth.DoubleWord, SysbusAccessWidth.Word })
            {
                bus.AddWatchpointHook(SpiCr1, width, Access.Write, OnSpiControl);
                bus.AddWatchpointHook(SpiCr2, width, Access.Write, OnSpiControl);
            }
            Reset();
        }

        public long Size => 0x400;
        public GPIO IRQ { get; }
        public ulong Transfers { get; private set; }
        public ulong Bytes { get; private set; }
        public ulong FullFrames { get; private set; }
        public ulong Errors { get; private set; }
        public uint LastCount { get; private set; }

        public void Reset()
        {
            completion.Enabled = false;
            spiEnabled = txDmaEnabled = false;
            control = remaining = peripheral = memory = flags = LastCount = 0;
            Transfers = Bytes = FullFrames = Errors = 0;
            IRQ.Unset();
        }

        public uint ReadDoubleWord(long offset)
        {
            switch(offset)
            {
            case Isr: return flags == 0 ? 0u : flags | Global;
            case Ccr5: return control;
            case Cndtr5: return remaining;
            case Cpar5: return peripheral;
            case Cmar5: return memory;
            default: return 0;
            }
        }

        public void WriteDoubleWord(long offset, uint value)
        {
            switch(offset)
            {
            case Ifcr:
                flags = (value & Global) != 0 ? 0 : flags & ~value;
                UpdateIrq();
                break;
            case Ccr5:
                control = value;
                UpdateIrq();
                Schedule();
                break;
            case Cndtr5: remaining = value & 0xFFFF; break;
            case Cpar5: peripheral = value; break;
            case Cmar5: memory = value; break;
            }
        }

        private void OnSpiControl(ICpuSupportingGdb cpu, ulong address, SysbusAccessWidth width, ulong value)
        {
            if(address == SpiCr1) spiEnabled = (value & (1u << 6)) != 0;
            if(address == SpiCr2) txDmaEnabled = (value & (1u << 1)) != 0;
            Schedule();
        }

        private void Schedule()
        {
            if((control & Enable) == 0 || !spiEnabled || !txDmaEnabled)
            {
                completion.Enabled = false;
                return;
            }
            if(remaining == 0 || completion.Enabled) return;
            // Only memory-to-peripheral byte transfers to the fixed SPI2 DR
            // are supported. An unsupported request cannot count as success.
            if(peripheral != SpiData || (control & TransferModeMask) != MemoryToPeripheral)
            {
                control &= ~Enable;
                flags |= Error;
                Errors++;
                UpdateIrq();
                return;
            }
            completion.Value = 0;
            completion.Limit = 8UL * remaining;
            completion.Enabled = true;
        }

        private void Complete()
        {
            var bus = machine.GetSystemBus(this);
            var source = (ulong)memory;
            LastCount = remaining;
            while(remaining != 0)
            {
                bus.WriteByte(SpiData, bus.ReadByte(source));
                if((control & MemoryIncrement) != 0) source++;
                remaining--;
            }
            Transfers++;
            Bytes += LastCount;
            if(LastCount == 6144) FullFrames++;
            // On F1 the software clears EN. Embassy accounts for completion in
            // its channel interrupt and acknowledges TCIF5 with a write to IFCR.
            flags |= TransferComplete;
            UpdateIrq();
        }

        private void UpdateIrq()
        {
            IRQ.Set(((flags & TransferComplete) != 0 && (control & CompleteInterrupt) != 0)
                || ((flags & Error) != 0 && (control & ErrorInterrupt) != 0));
        }

        private const long Isr = 0x00, Ifcr = 0x04, Ccr5 = 0x58, Cndtr5 = 0x5C, Cpar5 = 0x60, Cmar5 = 0x64;
        private const uint SpiCr1 = 0x40003800, SpiCr2 = 0x40003804, SpiData = 0x4000380C;
        private const uint Global = 1u << 16, TransferComplete = 1u << 17, Error = 1u << 19;
        private const uint Enable = 1, CompleteInterrupt = 2, ErrorInterrupt = 8;
        private const uint MemoryToPeripheral = 1u << 4, MemoryIncrement = 1u << 7;
        // MEM2MEM, MSIZE, PSIZE, PINC, CIRC and DIR.
        private const uint TransferModeMask = 0x4F70;
        private readonly IMachine machine;
        private readonly LimitTimer completion;
        private bool spiEnabled, txDmaEnabled;
        private uint control, remaining, peripheral, memory, flags;
    }
}
