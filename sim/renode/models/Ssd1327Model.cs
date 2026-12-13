// Simulation-only SSD1327 OLED controller on SPI2 (PINMAP rows PB12-PB15). D/C arrives on GPIO 0
// (high = data). Keeps the 128x128 4-bit display RAM, two pixels per byte with the left pixel in
// the high nibble, and the state the suites check: on/off, contrast, remap, start line, offset,
// multiplex. Commands with parameters are parsed by their parameter count; unknown commands are
// counted and otherwise ignored.
using System;
using System.IO;
using Antmicro.Renode.Core;
using Antmicro.Renode.Peripherals.SPI;

namespace Antmicro.Renode.Peripherals.Mocks
{
    public sealed class Ssd1327Model : ISPIPeripheral, IGPIOReceiver
    {
        public Ssd1327Model() { Reset(); }

        public ulong DataBytes { get; private set; }
        public ulong CmdBytes { get; private set; }
        public ulong UnknownCommands { get; private set; }
        public bool On { get; private set; }
        public int Contrast { get; private set; }
        public int Remap { get; private set; }
        public int StartLine { get; private set; }
        public int Offset { get; private set; }
        public int Mux { get; private set; }
        public int Mode { get; private set; }
        public int ColStart => colStart;
        public int ColEnd => colEnd;
        public int RowStart => rowStart;
        public int RowEnd => rowEnd;

        public void OnGPIO(int number, bool value) { if(number == 0) { dc = value; } }

        public byte Transmit(byte b)
        {
            if(dc) { Data(b); } else { Cmd(b); }
            return 0;
        }

        public void FinishTransmission() { }

        public void Reset()
        {
            ram = new byte[128 * 64];
            colStart = 0; colEnd = 63; rowStart = 0; rowEnd = 127; col = 0; row = 0;
            pending = 0; argc = 0; argn = 0; DataBytes = 0; CmdBytes = 0; UnknownCommands = 0;
            On = false; Contrast = 0x7F; Remap = 0; StartLine = 0; Offset = 0; Mux = 127; Mode = 0xA4;
            dc = false;
        }

        // Gray level 0-15 of a pixel in the RAM, as the firmware addresses it.
        public int Gray(int x, int y)
        {
            var b = ram[(y & 127) * 64 + ((x >> 1) & 63)];
            return (x & 1) == 0 ? b >> 4 : b & 15;
        }

        // Pixels with a gray level above 0 in the 128x96 window the firmware draws in.
        public int LitPixels()
        {
            var count = 0;
            for(var y = 0; y < 96; y++) { for(var x = 0; x < 128; x++) { if(Gray(x, y) != 0) { count++; } } }
            return count;
        }

        // Header of 8 state bytes, then the RAM.
        public void Snapshot(string path)
        {
            using(var f = File.Create(path))
            {
                var hdr = new byte[] { (byte)(On ? 1 : 0), (byte)Contrast, (byte)Remap, (byte)StartLine, (byte)Offset, (byte)Mode, (byte)Mux, 0 };
                f.Write(hdr, 0, hdr.Length);
                f.Write(ram, 0, ram.Length);
            }
        }

        private void Data(byte b)
        {
            DataBytes++;
            ram[(row & 127) * 64 + (col & 63)] = b;
            if((Remap & 0x04) != 0)
            {
                row++; if(row > rowEnd) { row = rowStart; col++; if(col > colEnd) { col = colStart; } }
            }
            else
            {
                col++; if(col > colEnd) { col = colStart; row++; if(row > rowEnd) { row = rowStart; } }
            }
        }

        private void Cmd(byte b)
        {
            CmdBytes++;
            if(argc > 0) { args[argn++] = b; argc--; if(argc == 0) { Apply(); } return; }
            pending = b; argn = 0;
            switch(b)
            {
                case 0x15: case 0x75: argc = 2; break;
                case 0x81: case 0xA0: case 0xA1: case 0xA2: case 0xA8: case 0xAB: case 0xB1: case 0xB3:
                case 0xB6: case 0xBC: case 0xBE: case 0xD5: case 0xFD: argc = 1; break;
                case 0xB8: argc = 15; break;
                case 0x26: case 0x27: argc = 6; break;
                case 0xAE: On = false; break;
                case 0xAF: On = true; break;
                case 0xA4: case 0xA5: case 0xA6: case 0xA7: Mode = b; break;
                case 0xB9: case 0xE3: case 0x2E: case 0x2F: break;
                default: UnknownCommands++; break;
            }
        }

        private void Apply()
        {
            switch(pending)
            {
                case 0x15: colStart = args[0] & 63; colEnd = args[1] & 63; col = colStart; break;
                case 0x75: rowStart = args[0] & 127; rowEnd = args[1] & 127; row = rowStart; break;
                case 0x81: Contrast = args[0]; break;
                case 0xA0: Remap = args[0]; break;
                case 0xA1: StartLine = args[0]; break;
                case 0xA2: Offset = args[0]; break;
                case 0xA8: Mux = args[0]; break;
            }
        }

        private bool dc;
        private byte[] ram;
        private int colStart, colEnd, rowStart, rowEnd, col, row;
        private byte pending; private int argc; private int argn; private readonly byte[] args = new byte[16];
    }
}
