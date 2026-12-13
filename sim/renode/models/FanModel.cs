// Simulation-only fan model for the AC-M6-B01 board (WP-4.1a).
// PLACEHOLDER physics: the FG/clock ratio and the spin-up delay are not measured (WP-0.4).
//
// The model follows 32- and 16-bit firmware writes (the PAC writes PSC as 16 bits) to the fan timer's CR1, CCER, PSC and ARR registers through
// system-bus watchpoints, so a clock that is enabled for less than the 1 ms pulse tick is still recorded
// as a run episode. Timestamps are virtual time in microseconds. Limits: byte writes, CCR/channel mode
// and preload/update semantics are not modelled; every 1 ms the shadow is compared with the timer's own
// registers and a difference is counted in ShadowMismatches, which the suites require to stay 0.
//
// Supervisor deadline gate (SUPERVISOR_DEADLINE.md). Renode 1.16.1 does not model timer slave modes, so the
// model applies the reference-manual rule itself: when the fan timer's SMCR selects gated mode on ITR2, the
// fan clock exists only while the deadline timer (TIM4) counts with TRGO = "enable". The model follows
// writes to that timer's CR1, CR2, EGR, CNT, PSC and ARR (prescaler buffered until an update event, a count
// write does not start a stopped timer) and computes the one-pulse expiry from them; a gate
// closing is recorded as a stop at the exact expiry time. The model's idea of "counting" is compared with
// Renode's own TIM4 CR1.CEN every 1 ms (away from the expiry instant) and counted in ShadowMismatches too.
using System;
using Antmicro.Renode.Core;
using Antmicro.Renode.Peripherals.Bus;
using Antmicro.Renode.Peripherals.CPU;
using Antmicro.Renode.Peripherals.Timers;
using Antmicro.Renode.Time;

namespace Antmicro.Renode.Peripherals.Mocks
{
    public sealed class FanModel : IDoubleWordPeripheral, IGPIOSender, IGPIOReceiver, IKnownSize
    {
        public FanModel(IMachine machine, ulong timerBase = 0x40000C00, ulong timerFrequency = 56000000, uint channel = 2,
            ulong deadlineBase = 0x40000800, ulong deadlineFrequency = 56000000)
        {
            if(channel < 1 || channel > 4)
            {
                throw new Antmicro.Renode.Exceptions.ConstructionException("channel must be 1..4");
            }
            this.machine = machine;
            this.timerBase = timerBase;
            this.timerFrequency = timerFrequency;
            this.deadlineBase = deadlineBase;
            this.deadlineFrequency = deadlineFrequency;
            channelEnableMask = 1u << (int)(4 * (channel - 1));
            FG = new GPIO();
            var bus = machine.GetSystemBus(this);
            foreach(var offset in new ulong[] { Cr1, Smcr, Ccer, Psc, Arr })
            {
                bus.AddWatchpointHook(timerBase + offset, SysbusAccessWidth.DoubleWord, Access.Write, OnTimerWrite);
                bus.AddWatchpointHook(timerBase + offset, SysbusAccessWidth.Word, Access.Write, OnTimerWrite);
            }
            foreach(var offset in new ulong[] { Cr1, Cr2, Egr, Cnt, Psc, Arr })
            {
                bus.AddWatchpointHook(deadlineBase + offset, SysbusAccessWidth.DoubleWord, Access.Write, OnDeadlineWrite);
                bus.AddWatchpointHook(deadlineBase + offset, SysbusAccessWidth.Word, Access.Write, OnDeadlineWrite);
            }
            tick = new LimitTimer(machine.ClockSource, 1000, this, "fan-model-fg", limit: 1,
                direction: Direction.Ascending, enabled: true, workMode: WorkMode.Periodic, eventEnabled: true);
            tick.LimitReached += Tick;
            Reset();
        }

        public long Size => 0x1000;
        public GPIO FG { get; }

        // Scriptable inputs.
        public bool Stalled { get; set; }
        public uint SpinUpMs { get; set; } = 100;
        public uint FgPerClockNumerator { get; set; } = 1;
        public uint FgPerClockDenominator { get; set; } = 10;

        public bool BrakeEnabled { get; set; }
        public bool BrakeActiveLow { get; set; } = true;
        public bool BrakeLevel { get; private set; }
        public bool BrakeAsserted => BrakeLevel != BrakeActiveLow;
        public ulong BrakeEdges { get; private set; }
        public ulong LastBrakeAssertVirtualUs { get; private set; }
        public ulong LastBrakeReleaseVirtualUs { get; private set; }
        public ulong BrakeOrderViolations { get; private set; }

        public void OnGPIO(int number, bool value)
        {
            if(number != 0 || value == BrakeLevel) return;
            BrakeLevel = value;
            BrakeEdges++;
            if(BrakeAsserted)
            {
                LastBrakeAssertVirtualUs = NowUs();
                if(BrakeEnabled && ClockHz != 0) BrakeOrderViolations++;
            }
            else LastBrakeReleaseVirtualUs = NowUs();
        }

        // Observations.
        public uint ClockHz { get { Sync(); return clockHz; } private set { clockHz = value; } }
        public ulong RunEpisodes { get; private set; }
        public ulong FgPulses { get; private set; }
        public ulong LastStartVirtualUs { get; private set; }
        public ulong LastStopVirtualUs { get { Sync(); return lastStopUs; } private set { lastStopUs = value; } }
        public ulong LongestRunUs { get { Sync(); return longestRunUs; } private set { longestRunUs = value; } }
        // Supervisor deadline gate. Gated: the fan timer is configured to run only on the deadline timer's TRGO.
        public bool Gated => (smcr & 0x77) == 0x25;
        // True while the deadline timer counts and exports its enable as TRGO.
        public bool GateOpen { get { Sync(); return deadlineCounting && ((deadlineCr2 >> 4) & 7) == 1; } }
        // Stops caused by the gate closing while the fan timer itself was still enabled (hardware-only stops).
        public ulong GateStops { get; private set; }
        // Last time the firmware restarted the deadline count.
        public ulong LastFeedVirtualUs { get; private set; }
        public ulong Feeds { get; private set; }
        // Count writes that found the deadline timer stopped: exactly one (the arming feed) in a correct run.
        public ulong StoppedCountWrites { get; private set; }
        // Whether the fan timer's own enable bits (CR1.CEN and the channel) are still set.
        public bool TimerEnabled => (cr1 & 1) != 0 && (ccer & channelEnableMask) != 0 && arr != 0;
        public ulong NowVirtualUs => NowUs();
        // Number of 1 ms ticks on which the watchpoint shadow differed from the timer's own registers
        // (e.g. after a byte-wide write or a timer reset the hooks do not see). Tests require 0.
        public ulong ShadowMismatches { get; private set; }
        // Which comparisons ever failed: bit 0 deadline timer counting, bits 2-5 the fan timer's CR1, CCER, PSC, ARR.
        public uint ShadowMismatchMask { get; private set; }

        // Emit FG pulses regardless of the clock state (noise injection).
        public void PulseFG(uint count)
        {
            for(var i = 0u; i < count; i++)
            {
                Pulse();
            }
        }

        public uint ReadDoubleWord(long offset) => 0;
        public void WriteDoubleWord(long offset, uint value) { }

        public void Reset()
        {
            cr1 = 0; ccer = 0; psc = 0; arr = 0;
            ClockHz = 0; RunEpisodes = 0; FgPulses = 0;
            LastStartVirtualUs = 0; LastStopVirtualUs = 0; LongestRunUs = 0;
            accumulator = 0; Stalled = false; ShadowMismatches = 0; ShadowMismatchMask = 0;
            smcr = 0; deadlineCr1 = 0; deadlineCr2 = 0; deadlinePsc = 0; deadlineArr = 0xFFFF;
            deadlinePscPending = 0; deadlineCnt = 0; StoppedCountWrites = 0;
            deadlineCounting = false; deadlineAtUs = 0; GateStops = 0; LastFeedVirtualUs = 0; Feeds = 0;
            BrakeLevel = false; BrakeEdges = 0; BrakeOrderViolations = 0;
            LastBrakeAssertVirtualUs = 0; LastBrakeReleaseVirtualUs = 0;
            FG.Unset();
        }

        private void OnTimerWrite(ICpuSupportingGdb cpu, ulong address, SysbusAccessWidth width, ulong value)
        {
            // The hook runs before the timer model stores the value, so keep shadow copies.
            var v = (uint)value;
            switch(address - timerBase)
            {
            case Cr1: cr1 = v; break;
            case Smcr: smcr = v; break;
            case Ccer: ccer = v; break;
            case Psc: psc = v & 0xFFFF; break;
            case Arr: arr = v; break;
            }
            Sync();
            Evaluate(NowUs());
        }

        private void OnDeadlineWrite(ICpuSupportingGdb cpu, ulong address, SysbusAccessWidth width, ulong value)
        {
            Sync();
            var v = (uint)value;
            var now = NowUs();
            switch(address - deadlineBase)
            {
            case Cr1:
                var wasCounting = deadlineCounting;
                deadlineCr1 = v;
                deadlineCounting = (v & 1) != 0;
                // The count resumes from where a write to the stopped counter left it (0 after an expiry).
                if(deadlineCounting && !wasCounting)
                {
                    deadlineAtUs = now + DeadlineTicksToUs(deadlineCnt > deadlineArr ? 0 : deadlineArr + 1 - deadlineCnt);
                    LastFeedVirtualUs = now;
                }
                break;
            case Cr2: deadlineCr2 = v; break;
            // The prescaler is buffered: it takes effect at the next update event (UG or expiry).
            case Psc: deadlinePscPending = v & 0xFFFF; break;
            case Arr: deadlineArr = v & 0xFFFF; break;
            case Egr:
                if((v & 1) == 0) break;
                deadlinePsc = deadlinePscPending;
                deadlineCnt = 0;
                // An update event ends a one-pulse count; otherwise the count restarts.
                if((deadlineCr1 & OnePulse) != 0) deadlineCounting = false;
                else deadlineAtUs = now + DeadlineTicksToUs(deadlineArr + 1);
                break;
            case Cnt:
                var count = v & 0xFFFF;
                if(!deadlineCounting)
                {
                    // Writing the count of a stopped timer does not start it (the first feed does this once).
                    StoppedCountWrites++;
                    deadlineCnt = count;
                    break;
                }
                Feeds++;
                LastFeedVirtualUs = now;
                deadlineAtUs = now + DeadlineTicksToUs(count > deadlineArr ? 0 : deadlineArr + 1 - count);
                break;
            }
            Evaluate(now);
        }

        private ulong DeadlineTicksToUs(ulong ticks)
        {
            return ticks * ((ulong)deadlinePsc + 1) * 1000000UL / deadlineFrequency;
        }

        // Apply a one-pulse expiry that happened since the last look, stamped at its own time.
        private void Sync()
        {
            if(!deadlineCounting || (deadlineCr1 & OnePulse) == 0) return;
            var now = NowUs();
            if(now < deadlineAtUs) return;
            deadlineCounting = false;
            deadlineCnt = 0;
            deadlinePsc = deadlinePscPending;
            var before = clockHz;
            Evaluate(deadlineAtUs);
            if(before != 0 && clockHz == 0 && TimerEnabled) GateStops++;
        }

        private void Evaluate(ulong now)
        {
            var divider = ((ulong)psc + 1) * ((ulong)arr + 1);
            var gateOpen = !Gated || (deadlineCounting && ((deadlineCr2 >> 4) & 7) == 1);
            var hz = TimerEnabled && gateOpen ? (uint)(timerFrequency / divider) : 0;
            if(hz != 0 && hz != clockHz && BrakeEnabled && BrakeAsserted) BrakeOrderViolations++;
            if(clockHz == 0 && hz != 0)
            {
                RunEpisodes++;
                LastStartVirtualUs = now;
                accumulator = 0;
            }
            if(clockHz != 0 && hz == 0)
            {
                lastStopUs = now;
                longestRunUs = Math.Max(longestRunUs, now - LastStartVirtualUs);
                accumulator = 0;
            }
            clockHz = hz;
        }

        private void Tick()
        {
            Sync();
            var bus = machine.GetSystemBus(this);
            var nowUs = NowUs();
            var nearExpiry = nowUs + 100 >= deadlineAtUs && nowUs <= deadlineAtUs + 100;
            var diverged = 0u;
            if(Gated && !nearExpiry && ((bus.ReadDoubleWord(deadlineBase + Cr1) & 1) != 0) != deadlineCounting) diverged |= 1u << 0;
            // SMCR is not compared: the timer model of the Renode 1.16.1 release does not store it (it reads back 0),
            // later builds do. The gate uses the value the firmware wrote, taken from the write hook.
            if(bus.ReadDoubleWord(timerBase + Cr1) != cr1) diverged |= 1u << 2;
            if(bus.ReadDoubleWord(timerBase + Ccer) != ccer) diverged |= 1u << 3;
            if(bus.ReadDoubleWord(timerBase + Psc) != psc) diverged |= 1u << 4;
            if(bus.ReadDoubleWord(timerBase + Arr) != arr) diverged |= 1u << 5;
            if(diverged != 0)
            {
                ShadowMismatches++;
                ShadowMismatchMask |= diverged;
            }
            if(ClockHz == 0 || Stalled || FgPerClockDenominator == 0)
            {
                return;
            }
            if(NowUs() - LastStartVirtualUs < 1000UL * SpinUpMs)
            {
                return;
            }
            accumulator += (ulong)ClockHz * FgPerClockNumerator;
            var threshold = 1000UL * FgPerClockDenominator;
            while(accumulator >= threshold)
            {
                accumulator -= threshold;
                Pulse();
            }
        }

        private void Pulse()
        {
            FG.Set();
            FG.Unset();
            FgPulses++;
        }

        private ulong NowUs()
        {
            TimeStamp stamp;
            if(!TimeDomainsManager.Instance.TryGetVirtualTimeStamp(out stamp))
            {
                stamp = machine.ElapsedVirtualTime;
            }
            return (ulong)stamp.TimeElapsed.TotalMicroseconds;
        }

        private const ulong Cr1 = 0x00, Cr2 = 0x04, Smcr = 0x08, Egr = 0x14, Ccer = 0x20, Cnt = 0x24, Psc = 0x28, Arr = 0x2C;
        private const uint OnePulse = 1u << 3;
        private readonly IMachine machine;
        private readonly ulong timerBase;
        private readonly ulong timerFrequency;
        private readonly uint channelEnableMask;
        private readonly LimitTimer tick;
        private readonly ulong deadlineBase;
        private readonly ulong deadlineFrequency;
        private uint cr1, smcr, ccer, psc, arr;
        private uint deadlineCr1, deadlineCr2, deadlinePsc, deadlinePscPending, deadlineArr, deadlineCnt;
        private bool deadlineCounting;
        private ulong deadlineAtUs, lastStopUs, longestRunUs;
        private uint clockHz;
        private ulong accumulator;
    }
}
