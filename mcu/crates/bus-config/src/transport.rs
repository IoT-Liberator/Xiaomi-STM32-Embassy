//! Static 8N1 transport budgets. A codec owns framing and validation.
//! Neither packet contents nor the response/ACK state machine enter this calculation.
use crate::UartDevice;

/// Bounds supplied by the receiver's codec, in bytes.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Frame {
    /// Largest decoded payload.
    pub payload: usize,
    /// Largest encoded frame, including framing, expansion and trailers.
    pub wire: usize,
    /// Payload arrays held by the decoder. A streaming decoder can use none.
    pub staging: usize,
}

/// What may arrive before the reader drains the port.
#[derive(Clone, Copy, Debug)]
pub enum Receive {
    /// The peer waits after a bounded burst. Read at most one chunk per pass.
    Burst {
        /// Maximum number of frames sent without a reply.
        frames: usize,
        /// Working memory for each read.
        chunk: usize,
    },
    /// Continuous input. The gap is a provisioning target, never a measured upper bound.
    Stream {
        /// Target interval with the reader unavailable and UART interrupts running.
        gap_ms: u32,
        /// Largest byte batch delivered together.
        chunk: usize,
        /// Payload budget for queued batches. Zero for direct delivery.
        queued_bytes: usize,
    },
    /// Circular DMA with independent half-transfer and complete flags.
    Dma {
        /// Bytes in one service window.
        half: u32,
    },
    /// Read the data register directly.
    Register,
}

/// The largest *encoded* operation offered to the transmitter.
#[derive(Clone, Copy, Debug)]
pub enum Transmit {
    /// One contiguous write to a buffered port.
    Whole(usize),
    /// A separate UART worker accepts one command at a time.
    Queued(usize),
    /// Advance the source cursor only when the hardware takes a byte.
    Incremental(usize),
    /// The buffered duplex HAL requires nonempty TX storage even on a silent link.
    Silent,
}

/// Static allocations and line time. Queues count entries, including short reads.
/// Byte counts exclude task state, metadata, alignment and the hardware registers.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Transport {
    /// Inbound codec.
    pub frame: Frame,
    /// Bytes in the receive ring.
    pub rx: usize,
    /// When continuous, the nominal gap and arrivals covered before rounding.
    pub stream: Option<(u32, usize)>,
    /// Bytes in the send ring.
    pub tx: usize,
    /// Maximum bytes consumed by one read.
    pub read_chunk: usize,
    /// Number of queued input batches.
    pub receive_slots: usize,
    /// Number of queued output packets.
    pub send_slots: usize,
    /// Largest encoded TX operation, also for an unbuffered writer.
    pub write_bytes: usize,
    /// Time on the wire for the largest write at nominal baud, rounded up.
    pub tx_us: u64,
}

/// Resolve a codec's requirements against a serial adapter at compile time.
pub struct TransportResolver {
    /// The physical peer's wire rate.
    pub port: UartDevice,
    /// Inbound limits from the decoder.
    pub frame: Frame,
    /// Arrival pattern and servicing strategy.
    pub receive: Receive,
    /// Maximum outbound operation and write strategy.
    pub transmit: Transmit,
}

impl TransportResolver {
    /// RX and TX are independent. Streaming never reserves a whole frame by default.
    pub const fn resolve(&self) -> Transport {
        const BITS: u64 = 10; // start + eight data bits + stop
        let baud = self.port.baud as u64;
        assert!(baud != 0, "serial transport requires nonzero baud");
        let (rx, stream, read_chunk, receive_slots) = match self.receive {
            Receive::Burst { frames, chunk } => (self.frame.wire * frames, None, chunk, 0),
            Receive::Stream {
                gap_ms,
                chunk,
                queued_bytes,
            } => {
                let bytes = (baud * gap_ms as u64).div_ceil(BITS * 1_000);
                // Round arrivals up for arbitrary frame phase. Keep the
                // continuous receiver's allocation in power-of-two blocks.
                assert!(
                    bytes <= usize::MAX as u64,
                    "RX service gap exceeds address space"
                );
                let bytes = bytes as usize;
                (
                    bytes.next_power_of_two(),
                    Some((gap_ms, bytes)),
                    chunk,
                    queued_bytes / chunk,
                )
            }
            Receive::Dma { half } => (half as usize * 2, None, 1, 0),
            Receive::Register => (0, None, 1, 0),
        };
        let (tx, write, send_slots) = match self.transmit {
            Transmit::Whole(n) => (n, n, 0),
            Transmit::Queued(n) => (n, n, 1),
            Transmit::Incremental(n) => (0, n, 0),
            Transmit::Silent => (1, 0, 0),
        };
        Transport {
            frame: self.frame,
            rx,
            stream,
            tx,
            read_chunk,
            receive_slots,
            send_slots,
            write_bytes: write,
            tx_us: (write as u64 * BITS * 1_000_000).div_ceil(baud),
        }
    }
}
