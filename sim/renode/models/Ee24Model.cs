// Simulation-only settings EEPROM model for the AC-M6-B01 board.
// Public 24C64 behaviour only. No NACK or write-cycle timing is modelled.
using System;
using System.Collections.Generic;
using Antmicro.Renode.Peripherals.I2C;

namespace Antmicro.Renode.Peripherals.Mocks
{
    public sealed class Ee24Model : II2CPeripheral
    {
        public Ee24Model(bool separateReadAddress = false)
        {
            this.separateReadAddress = separateReadAddress;
            Reset();
        }
        private readonly bool separateReadAddress;
        public ulong Reads { get; private set; }
        // Reading the counter first takes in a written transfer the master has not yet ended.
        public ulong DataWrites { get { Commit(); return dataWrites; } }
        public long GlitchOnRead { get; set; }
        public bool Noisy { get; set; }
        public uint Digest
        {
            get
            {
                unchecked
                {
                    uint h = 0x811C9DC5;
                    foreach(var b in memory) { h ^= b; h *= 0x01000193; }
                    return h;
                }
            }
        }
        public void Blank() { for(var i = 0; i < memory.Length; i++) { memory[i] = 0xFF; } }
        public void Poke(int address, byte value) { memory[address] = value; }
        public byte Peek(int address) { return memory[address]; }
        public void Write(byte[] data) { pending.AddRange(data); }
        public void FinishTransmission() { Commit(); }
        public byte[] Read(int count = 1)
        {
            // The product app uses addressed reads only. If the I2C model
            // omitted STOP after a write, the last two bytes belong to the
            // following random read. Preserve the 3H transfer model by default.
            if(separateReadAddress && pending.Count > 2)
            {
                var address = pending.GetRange(pending.Count - 2, 2);
                pending.RemoveRange(pending.Count - 2, 2);
                Commit();
                pending.AddRange(address);
            }
            Commit();
            Reads++;
            var result = new byte[Math.Max(count, 64)];
            for(var i = 0; i < result.Length; i++) { result[i] = memory[(pointer + i) & 8191]; }
            if(GlitchOnRead > 0 && --GlitchOnRead == 0) { result[0] ^= 0xFF; }
            if(Noisy) { result[0] ^= (byte)((Reads % 255) + 1); }
            // The master consumes an unknown number of bytes, so the pointer is not advanced.
            return result;
        }
        public void Reset()
        {
            Blank();
            var marker = System.Text.Encoding.ASCII.GetBytes("smartmi_air_ma4");
            Array.Copy(marker, 0, memory, 0x20, marker.Length);
            memory[0x2F] = 0;
            pending.Clear(); pointer = 0; Reads = 0; dataWrites = 0; GlitchOnRead = 0; Noisy = false;
        }
        // The pinned master may omit the end marker before the next transfer. Commit at
        // both transmission end and read; retain a single incomplete address byte.
        private void Commit()
        {
            if(pending.Count < 2) { return; }
            pointer = ((pending[0] << 8) | pending[1]) & 8191;
            for(var i = 2; i < pending.Count; i++)
            {
                memory[pointer] = pending[i]; dataWrites++;
                pointer = (pointer & ~31) | ((pointer + 1) & 31);
            }
            pending.Clear();
        }
        private readonly byte[] memory = new byte[8192];
        private readonly List<byte> pending = new List<byte>();
        private int pointer;
        private ulong dataWrites;
    }
}
