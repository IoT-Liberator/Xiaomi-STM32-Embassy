//! Serial memory and service budgets. The bindings decide how bytes move,
//! the protocol decides when a complete command may take effect.
//! See docs/architecture/radio-buffers.md for observed load and limits.
use crate::{
    Product,
    boards::Routing,
    catalogue::Protocol,
    devices::{GESTURES, PARTICLES, RADIO},
    numeric::Session,
};
use appliance::Execution;
pub use bus_config::transport::Transport;
use bus_config::transport::{Frame, Receive, Transmit, TransportResolver};

/// Deadline for one buffered host write. No change to the peer's ACK timeout.
pub const HOST_WRITE_MS: u64 = 60;
/// Backoff after a radio read error or a failed queued write.
pub const HOST_ERROR_MS: u64 = 10;
/// Completion deadline for a particle UART command.
pub use drv_pms::WRITE_MS as PARTICLE_WRITE_MS;
/// On a polled key bank, check the optional serial input before each scan.
pub const SCAN_MS: u64 = 5;
/// Timestamped queue shared between key edges, samples and gesture bytes.
pub const INPUT_SLOTS: usize = 32;

// A stalled consumer can back up the event queue. Allow for both writes
// in sequence, independent of the nominal control wake.
const PARTICLE_GAP_MS: u32 = (HOST_WRITE_MS + PARTICLE_WRITE_MS) as u32;

/// A single declaration supplies both the HAL arrays and host inspection.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Ports {
    /// Companion protocol.
    pub radio: Transport,
    /// Continuous measurements and request/answer traffic.
    pub particles: Transport,
    /// Optional serial input, including its silent duplex transmit pad.
    pub gestures: Option<Transport>,
    /// Nominal wake target on the buffered controller. Register I/O visits every pass.
    pub control_wake_ms: u64,
}

// Numeric sessions reuse the receive line to stream replies through TXE.
// The poll/ACK endpoint only stages the printable bytes on receive.
const fn radio(receive: Receive, transmit: Transmit, staging: usize) -> Transport {
    TransportResolver {
        port: RADIO,
        frame: Frame {
            payload: miio_device::LINE_MAX,
            wire: miio_device::LINE_BYTES,
            staging,
        },
        receive,
        transmit,
    }
    .resolve()
}

/// The polled reader services two DMA halves in the validated startup SRAM budget.
/// Offer one byte per pass. A stalled transmitter retains its cursor.
pub const DMA_RADIO: Transport = radio(
    Receive::Dma { half: 16 },
    Transmit::Incremental(miio_device::LINE_BYTES),
    miio_device::LINE_BYTES,
);

const fn particles(buffered: bool) -> Transport {
    // The PM parser and Cubic answer parser can both have an incomplete frame.
    // Diagnostic capture stores the byte stream independently of either parser.
    let frame = Frame {
        payload: drv_pms::cubic::MAX_DATA,
        wire: drv_pms::cubic::MAX_FRAME,
        staging: drv_pms::FRAME_LEN + drv_pms::cubic::MAX_FRAME,
    };
    let (receive, transmit) = if buffered {
        // The channel payload budget excludes timestamps and event discriminants.
        (
            Receive::Stream {
                gap_ms: PARTICLE_GAP_MS,
                chunk: drv_pms::FRAME_LEN,
                queued_bytes: 512,
            },
            Transmit::Queued(particle_diagnostics::MAX_TX),
        )
    } else {
        // No diagnostic TX on this adapter. Identity reads are shorter than Wake.
        (
            Receive::Register,
            Transmit::Incremental(drv_pms::cubic::WAKE.len()),
        )
    };
    TransportResolver {
        port: PARTICLES,
        frame,
        receive,
        transmit,
    }
    .resolve()
}

const GESTURE_INPUT: Transport = TransportResolver {
    port: GESTURES,
    // product_inputs::Gestures retains only an ID and a parser position.
    frame: Frame {
        payload: 1,
        wire: 5,
        staging: 0,
    },
    receive: Receive::Stream {
        gap_ms: (HOST_WRITE_MS + SCAN_MS) as u32,
        chunk: 1,
        queued_bytes: 0, // shared INPUT_SLOTS, no separate UART event queue
    },
    transmit: Transmit::Silent,
}
.resolve();

impl Product {
    /// Buffered handles support either schedule. A cooperative pass by itself
    /// does not imply DMA, a smaller frame or a different sensor dialogue.
    pub const fn transport(&self) -> Ports {
        let buffered = matches!(self.board.routing, Routing::Hal(..));
        let radio = if buffered {
            // Every buffered link owns the MIIO decoder. Factory also
            // holds a numeric line while MIIO parses delegated notice ACKs.
            let staging = miio_device::LINE_MAX
                + match self.protocol {
                    Protocol::Numeric(Session::Factory(_)) => miio_device::LINE_BYTES,
                    _ => 0,
                };
            radio(
                Receive::Burst {
                    frames: miio_device::RESPONSE_BURST,
                    chunk: 128,
                },
                Transmit::Whole(miio_device::LINE_BYTES),
                staging,
            )
        } else {
            DMA_RADIO
        };
        let gestures = match self.board.hal_routes() {
            Some(routes) if self.board.has_gesture_uart(routes.gestures) => Some(GESTURE_INPUT),
            _ => None,
        };
        Ports {
            radio,
            particles: particles(buffered),
            gestures,
            control_wake_ms: match (buffered, self.execution) {
                (true, Execution::AsyncTasks) => 5,
                (true, Execution::Cooperative) => 1,
                (false, _) => 0,
            },
        }
    }
}

const _: () = {
    assert!(particle_diagnostics::REQUEST_BYTES * 2 <= miio_device::TEXT_MAX);
    assert!(particles(true).tx_us <= PARTICLE_WRITE_MS * 1_000);
    assert!(particles(false).tx_us <= PARTICLE_WRITE_MS * 1_000);
};
