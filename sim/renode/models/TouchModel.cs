// Simulation-only touch controller model for the AC-M6-B01 board: I2C address 0x10, status
// register 0x15 with bit 0 set while the key is touched. Raises its interrupt output on every
// state change, as a rising pulse.
using Antmicro.Renode.Core;
using Antmicro.Renode.Peripherals.I2C;

namespace Antmicro.Renode.Peripherals.Mocks
{
    public sealed class TouchModel : II2CPeripheral, IGPIOSender
    {
        public TouchModel() { IRQ = new GPIO(); Reset(); }
        public GPIO IRQ { get; }
        public ulong StatusReads { get; private set; }
        public bool Touched
        {
            get => touched;
            set
            {
                if(value == touched) { return; }
                touched = value;
                IRQ.Set(true);
                IRQ.Set(false);
            }
        }
        public void Write(byte[] data) { if(data.Length > 0) { register = data[0]; } }
        public byte[] Read(int count = 1)
        {
            var r = new byte[count < 1 ? 1 : count];
            if(register == 0x15)
            {
                StatusReads++;
                r[0] = (byte)(touched ? 1 : 0);
            }
            return r;
        }
        public void FinishTransmission() { }
        public void Reset() { register = 0; touched = false; StatusReads = 0; IRQ.Unset(); }
        private byte register;
        private bool touched;
    }
}
