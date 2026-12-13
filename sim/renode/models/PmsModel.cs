// Simulation-only particulate sensor model for the AC-M6-B01 board (WP-4.1b).
//
// Streams 32-byte active-mode frames into the MCU's sensor UART: header byte (0x42 by default), 0x4D,
// big-endian length 28, thirteen big-endian data words and a 16-bit sum over the first 30 bytes. The PM2.5
// value is data word 2 (bytes 6..7); the other words are zero. This is the public Plantower PMS frame
// layout, which is also what the stock firmware accepts (docs/rust-rewrite/DRIVER_PMS.md).
// PLACEHOLDER behaviour: the frame period and the one-byte-per-millisecond pacing (about 9600 baud) are
// not measured on the real sensor (WP-0.4). The sensor's SET/RESET lines and its command channel are not
// modelled; the model only transmits.
using System.Collections.Generic;
using Antmicro.Renode.Core;
using Antmicro.Renode.Peripherals.Bus;
using Antmicro.Renode.Peripherals.Timers;
using Antmicro.Renode.Peripherals.UART;
using Antmicro.Renode.Time;

namespace Antmicro.Renode.Peripherals.Mocks
{
    public sealed class PmsModel : IDoubleWordPeripheral, IKnownSize
    {
        public PmsModel(IMachine machine, IUART uart)
        {
            this.uart = uart;
            tick = new LimitTimer(machine.ClockSource, 1000, this, "pms-model-byte", limit: 1,
                direction: Direction.Ascending, enabled: true, workMode: WorkMode.Periodic, eventEnabled: true);
            tick.LimitReached += Tick;
            Reset();
        }

        public long Size => 0x1000;

        // Scriptable inputs.
        public uint Pm25 { get; set; }
        public bool Enabled { get; set; }
        public uint PeriodMs { get; set; }
        public byte Header { get; set; }
        // While set, every frame is sent with an inverted checksum low byte.
        public bool CorruptChecksum { get; set; }

        // Observations.
        public ulong FramesSent { get; private set; }
        public ulong BytesSent { get; private set; }

        // Queue `count` bytes that never form a frame (no header byte among them).
        public void SendGarbage(uint count)
        {
            lock(pending)
            {
                for(var i = 0u; i < count; i++)
                {
                    pending.Enqueue((byte)(0x80 | (i & 0x3F)));
                }
            }
        }

        // Queue the first `count` bytes of a valid frame (a frame cut short by a glitch).
        public void SendTruncatedFrame(uint count)
        {
            var frame = BuildFrame(false);
            lock(pending)
            {
                for(var i = 0; i < frame.Length && i < count; i++)
                {
                    pending.Enqueue(frame[i]);
                }
            }
        }

        public uint ReadDoubleWord(long offset) => 0;
        public void WriteDoubleWord(long offset, uint value) { }

        public void Reset()
        {
            lock(pending)
            {
                pending.Clear();
            }
            // Raw 86 is reported as 50 after the v17 header-0x42 correction, which maps to the same
            // placeholder speed as "no reading" (board-3h sim table), so suites that do not script the
            // sensor see one steady speed.
            Pm25 = 86;
            Enabled = true;
            PeriodMs = 1000;
            Header = 0x42;
            CorruptChecksum = false;
            FramesSent = 0;
            BytesSent = 0;
            elapsedMs = 0;
        }

        private byte[] BuildFrame(bool corrupt)
        {
            var frame = new byte[FrameLength];
            frame[0] = Header;
            frame[1] = 0x4D;
            frame[2] = 0x00;
            frame[3] = 0x1C;
            var value = Pm25 > 0xFFFF ? 0xFFFFu : Pm25;
            frame[6] = (byte)(value >> 8);
            frame[7] = (byte)value;
            var sum = 0u;
            for(var i = 0; i < FrameLength - 2; i++)
            {
                sum += frame[i];
            }
            frame[30] = (byte)(sum >> 8);
            frame[31] = (byte)(corrupt ? ~sum : sum);
            return frame;
        }

        private void Tick()
        {
            byte? next = null;
            lock(pending)
            {
                elapsedMs++;
                if(PeriodMs != 0 && elapsedMs >= PeriodMs)
                {
                    elapsedMs = 0;
                    if(Enabled)
                    {
                        foreach(var b in BuildFrame(CorruptChecksum))
                        {
                            pending.Enqueue(b);
                        }
                        FramesSent++;
                    }
                }
                if(pending.Count > 0)
                {
                    next = pending.Dequeue();
                }
            }
            if(next.HasValue)
            {
                uart.WriteChar(next.Value);
                BytesSent++;
            }
        }

        private const int FrameLength = 32;
        private readonly IUART uart;
        private readonly LimitTimer tick;
        private readonly Queue<byte> pending = new Queue<byte>();
        private uint elapsedMs;
    }
}
