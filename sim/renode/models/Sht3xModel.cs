// Simulation-only temperature/humidity sensor model for the AC-M6-B01 board.
// Public SHT3x command and frame behaviour only. Scripted readings are placeholders.
// No NACK: II2CPeripheral cannot refuse a transfer, so absence reads as undriven 0xFF bytes.
// Measurement timing and commands other than periodic start and fetch are not modelled.
using System;
using System.Collections.Generic;
using Antmicro.Renode.Peripherals.I2C;

namespace Antmicro.Renode.Peripherals.Mocks
{
    public sealed class Sht3xModel : II2CPeripheral
    {
        public Sht3xModel() { Reset(); }
        public int TemperatureDeciC { get; set; }
        public uint HumidityPermille { get; set; }
        public bool CorruptCrc { get; set; }
        public bool Silent { get; set; }
        public bool Periodic { get; private set; }
        public ulong StartCommands { get; private set; }
        public ulong Fetches { get; private set; }
        public ulong FramesRead { get; private set; }
        public ulong UnknownCommands { get; private set; }

        public void Write(byte[] data) { pending.AddRange(data); }
        public void FinishTransmission() { Command(); }
        public void LoseMode() { Periodic = false; }
        public byte[] Read(int count = 1)
        {
            Command();
            var result = new byte[Math.Max(count, 6)];
            for(var i = 0; i < result.Length; i++) { result[i] = 0xFF; }
            if(Periodic && !Silent && armed)
            {
                var t = Encode((long)TemperatureDeciC + 450, 1750);
                var rh = Encode(HumidityPermille, 1000);
                result[0] = (byte)(t >> 8); result[1] = (byte)t;
                result[2] = Crc(result[0], result[1]);
                result[3] = (byte)(rh >> 8); result[4] = (byte)rh;
                result[5] = Crc(result[3], result[4]);
                if(CorruptCrc) { result[2] ^= 0xFF; result[5] ^= 0xFF; }
                FramesRead++;
            }
            armed = false;
            return result;
        }
        public void Reset()
        {
            pending.Clear(); armed = false; Periodic = false; Silent = false; CorruptCrc = false;
            TemperatureDeciC = 215; HumidityPermille = 400;
            StartCommands = Fetches = FramesRead = UnknownCommands = 0;
        }
        // The pinned simulator's master hands over each written transfer without a reliable end
        // marker before the next one, so everything written since the last read is taken as a
        // sequence of two-byte commands.
        private void Command()
        {
            for(var i = 0; i + 1 < pending.Count; i += 2)
            {
                if(pending[i] == 0x21 && pending[i + 1] == 0x26) { Periodic = true; StartCommands++; }
                else if(pending[i] == 0xE0 && pending[i + 1] == 0x00) { armed = true; Fetches++; }
                else { UnknownCommands++; }
            }
            if(pending.Count % 2 != 0) { UnknownCommands++; }
            pending.Clear();
        }
        private static ushort Encode(long value, long scale)
        {
            if(value <= 0) { return 0; }
            return (ushort)Math.Min(65534L, (value * 65535 + scale - 1) / scale);
        }
        private static byte Crc(byte a, byte b)
        {
            var crc = 0xFF;
            foreach(var value in new byte[] { a, b })
            {
                crc ^= value;
                for(var i = 0; i < 8; i++) { crc = ((crc & 0x80) != 0 ? (crc << 1) ^ 0x31 : crc << 1) & 0xFF; }
            }
            return (byte)crc;
        }
        private readonly List<byte> pending = new List<byte>();
        private bool armed;
    }
}
