// Minimal register handshakes and synthetic sensor data for the non-3H ELFs.
// Timer rates are explicit in the platform files. The RCC model does not
// configure clocks or CPU speed on behalf of the application.
using System;
using System.Collections.Generic;
using Antmicro.Renode.Core;
using Antmicro.Renode.Peripherals.Bus;
using Antmicro.Renode.Peripherals.I2C;
using Antmicro.Renode.Peripherals.SPI;

namespace Antmicro.Renode.Peripherals.Mocks
{
    public sealed class ProductClocks : IDoubleWordPeripheral, IKnownSize
    {
        public ProductClocks(bool power = false) { this.power = power; Reset(); }
        public long Size => 0x400;
        public void Reset() { Array.Clear(regs, 0, regs.Length); if(!power) regs[0] = 3; }
        public uint ReadDoubleWord(long offset) { return regs[offset / 4]; }
        public void WriteDoubleWord(long offset, uint value)
        {
            if(power && offset == 0) regs[1] = value & 0x30000;
            if(!power && offset == 0) value = (value & ~0x02020002u) | ((value & 0x01010001) << 1);
            if(!power && offset == 4) value = (value & ~12u) | ((value & 3) << 2);
            regs[offset / 4] = value;
        }
        private readonly uint[] regs = new uint[256];
        private readonly bool power;
    }

    // One instance per bus address. Each command selects an entire readable response.
    public sealed class ProductSensor : II2CPeripheral
    {
        public int Reads { get; private set; }
        public int Measurements { get; private set; }
        public int Compensations { get; private set; }
        public int Keys { get; set; }
        public void Reset() { pending.Clear(); reply = new byte[1]; Reads = Measurements = Compensations = Keys = 0; }
        public void Write(byte[] data) { pending.AddRange(data); }
        public void FinishTransmission() { Command(); }
        public byte[] Read(int count = 1) { Command(); Reads++; return reply; }
        private void Command()
        {
            // STM32F4_I2C can accumulate writes up to the next read.
            // START and SET_ABSOLUTE_HUMIDITY carry no response.
            while(pending.Count >= 2 && pending[0] == 0x20)
            {
                if(pending[1] == 0x03) pending.RemoveRange(0, 2);
                else if(pending[1] == 0x61 && pending.Count >= 5)
                {
                    Compensations++; pending.RemoveRange(0, 5);
                }
                else break;
            }
            if(pending.Count == 0) return;
            var cmd = pending.Count == 1 ? pending[0] : (pending[0] << 8) | pending[1];
            switch(cmd)
            {
            case 0xFD: Measurements++; reply = Words(25091, 28232); break;
            case 0x22: reply = new byte[] { (byte)Keys }; break;
            case 0x3682: reply = Words(1, 2, 3); break;
            case 0x202F: reply = Words(32); break;
            case 0x2050: reply = Words(12345, 19500 - 100 * (Measurements++ % 12)); break;
            default: reply = new byte[] { 0 }; break;
            }
            pending.Clear();
        }
        private static byte[] Words(params int[] data)
        {
            var bytes = new List<byte>();
            foreach(var value in data)
            {
                byte crc = 255;
                foreach(var b in new byte[] { (byte)(value >> 8), (byte)value })
                {
                    bytes.Add(b); crc ^= b;
                    for(var bit = 0; bit < 8; bit++) crc = (byte)((crc << 1) ^ ((crc & 128) == 0 ? 0 : 0x31));
                }
                bytes.Add(crc);
            }
            return bytes.ToArray();
        }
        private byte[] reply = new byte[1];
        private readonly List<byte> pending = new List<byte>();
    }

    public sealed class ProductDisplay : ISPIPeripheral, IGPIOReceiver
    {
        public int DataBytes { get; private set; }
        public int Commands { get; private set; }
        public string Prefix { get; private set; } = "";
        public void Reset() { dc = false; DataBytes = Commands = 0; Prefix = ""; }
        public void OnGPIO(int pin, bool value) { dc = value; }
        public byte Transmit(byte b)
        {
            if(dc) DataBytes++;
            else { if(Commands < 96) Prefix += b.ToString("X2"); Commands++; }
            return 0;
        }
        public void FinishTransmission() {}
        private bool dc;
    }
}
