// Simulation-only repair for a defect of Renode 1.16.1's STM32 timer model (docs/rust-rewrite/SIMULATION.md).
//
// The model never reports a compare match for the value 0. The HAL's time driver programs the low 16 bits of
// the next alarm time into channel 2 of its timer, so about one alarm in 65 536 asks for exactly that value; in
// this Renode release it then never fires, no later alarm is programmed, and every thread-mode timer of the
// firmware stops for the rest of the run. Hardware matches 0 like any other value.
//
// Once per millisecond of virtual time this model looks at the time-driver timer: if the channel's interrupt
// is enabled and its compare register holds 0, it writes 1 instead. The alarm then fires at the next match,
// at most one counter period late, which is the lateness the suites already allow for (SIMULATION.md).
// The firmware is not changed and does not know about this model.
using Antmicro.Renode.Core;
using Antmicro.Renode.Peripherals.Bus;
using Antmicro.Renode.Peripherals.Timers;
using Antmicro.Renode.Time;

namespace Antmicro.Renode.Peripherals.Mocks
{
    public sealed class CompareZeroFix : IDoubleWordPeripheral, IKnownSize
    {
        public CompareZeroFix(IMachine machine, ulong timerBase = 0x40000000, uint channel = 2)
        {
            if(channel < 1 || channel > 4)
            {
                throw new Antmicro.Renode.Exceptions.ConstructionException("channel must be 1..4");
            }
            this.machine = machine;
            this.timerBase = timerBase;
            compareOffset = 0x34 + 4 * (ulong)(channel - 1);
            enableMask = 1u << (int)channel;
            tick = new LimitTimer(machine.ClockSource, 1000, this, "compare-zero-fix", limit: 1,
                direction: Direction.Ascending, enabled: true, workMode: WorkMode.Periodic, eventEnabled: true);
            tick.LimitReached += Tick;
        }

        public long Size => 0x1000;

        // Number of times a compare value of 0 was replaced by 1.
        public ulong Repairs { get; private set; }
        // Set to false to observe the unrepaired model.
        public bool Enabled { get; set; } = true;

        public uint ReadDoubleWord(long offset) => 0;
        public void WriteDoubleWord(long offset, uint value) { }

        public void Reset()
        {
            Repairs = 0;
        }

        private void Tick()
        {
            if(!Enabled)
            {
                return;
            }
            var bus = machine.GetSystemBus(this);
            var interruptEnable = bus.ReadDoubleWord(timerBase + InterruptEnable);
            if((interruptEnable & enableMask) == 0)
            {
                return;
            }
            if((bus.ReadDoubleWord(timerBase + compareOffset) & 0xFFFF) == 0)
            {
                bus.WriteDoubleWord(timerBase + compareOffset, 1);
                Repairs++;
            }
        }

        private const ulong InterruptEnable = 0x0C;

        private readonly IMachine machine;
        private readonly ulong timerBase;
        private readonly ulong compareOffset;
        private readonly uint enableMask;
        private readonly LimitTimer tick;
    }
}
