//! Resolve the application's memory from the processor banks, loader and
//! peripheral reservations. The loader chooses image placement. Startup
//! selects its SRAM bank and the runtime vector extent. The linker,
//! ELF auditor and packer consume the same resolved addresses.
use crate::{
    Target,
    boot::{Entry, Loader},
};
pub use processors::memory::Region;
use processors::{PeripheralMap, Processor, VectorRelocation, memory::Bank};

const WORD: u32 = core::mem::size_of::<u32>() as u32;

/// SRAM placement requested by a component.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum SramBank {
    Startup,
    At(u32),
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
struct LowReservation {
    bank: SramBank,
    bytes: u32,
    alignment: u32,
}

impl LowReservation {
    const fn startup(bytes: u32, alignment: u32) -> Self {
        Self {
            bank: SramBank::Startup,
            bytes,
            alignment,
        }
    }

    const fn base(self, cpu: &Processor) -> u32 {
        match self.bank {
            SramBank::Startup => cpu.startup_sram_base,
            SramBank::At(base) => base,
        }
    }

    const fn place(self, bank: &mut Region) -> Region {
        if self.bytes != 0 {
            let aligned = bank.start.next_multiple_of(self.alignment);
            bank.reserve_low(aligned - bank.start);
        }
        bank.reserve_low(self.bytes)
    }
}

/// Backing store for buffered startup diagnostics and motor history.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Retention {
    /// No buffered boot history. A polled motor can reserve its own latch.
    None,
    /// Four words above the application stack, including the attempt count.
    StartupSram,
    /// The processor backup data registers.
    BackupRegisters,
}

impl Retention {
    const SRAM_BYTES: u32 = 4 * WORD;
}

/// Storage owned by the radio and motor outside ordinary linker sections.
/// Startup and the loader supply their own reservations independently.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Reservations {
    radio_rx: Option<LowReservation>,
    motor_latch: Option<LowReservation>,
    retention: Retention,
}

impl Reservations {
    /// Neither the radio nor the motor requires a reservation.
    pub const NONE: Self = Self {
        radio_rx: None,
        motor_latch: None,
        retention: Retention::None,
    };

    /// Select storage independently of the loader entry and image contract.
    pub const fn with_retention(self, retention: Retention) -> Self {
        Self { retention, ..self }
    }

    /// Runtime boot-history storage selected by the board.
    pub const fn retention(self) -> Retention {
        self.retention
    }

    /// The radio UART owns its circular DMA buffer.
    pub const fn with_radio_dma(self) -> Self {
        Self {
            radio_rx: Some(Self::radio_dma()),
            ..self
        }
    }

    /// The same DMA buffer in a separate SRAM bank reachable by the UART DMA.
    pub const fn with_radio_dma_in(self, base: u32) -> Self {
        Self {
            radio_rx: Some(LowReservation {
                bank: SramBank::At(base),
                ..Self::radio_dma()
            }),
            ..self
        }
    }

    const fn radio_dma() -> LowReservation {
        LowReservation::startup(crate::transport::DMA_RADIO.rx as u32, WORD)
    }

    /// Motor safety owns a single warm-reset latch word in startup SRAM.
    pub const fn with_motor_latch(self) -> Self {
        Self {
            motor_latch: Some(LowReservation::startup(WORD, WORD)),
            ..self
        }
    }
}

/// Resolved byte extents. Empty regions reserve no storage.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct MemoryLayout {
    /// Installed storage, including any native header.
    pub application: Region,
    /// All program bytes to pack, including any early vectors and padding.
    pub program: Region,
    /// Optional startup-only vector table, rounded to VTOR alignment.
    pub early: Region,
    /// Word-aligned linker FLASH, beginning with the runtime vector table.
    pub runtime: Region,
    /// Physical or modelled SRAM bank used for startup.
    pub ram: Region,
    /// Vector copy at the bottom of the bank when the CPU remaps SRAM.
    pub vector_ram: Region,
    /// Receive ring owned by the radio DMA controller.
    pub radio_rx: Region,
    /// Warm reset motor fault record.
    pub motor_latch: Region,
    /// Available for ordinary sections and stack, excluding every reservation.
    pub stack_bank: Region,
    /// Boot history excluded from the top of linker RAM.
    pub retained: Region,
}

impl MemoryLayout {
    /// Validate the loader's partitions and reserve the startup and DMA
    /// storage before any linker sections are placed.
    pub const fn resolve(cpu: &Processor, loader: &Loader, required: Reservations) -> Self {
        let image = loader.image(cpu.memory);
        let program = image.program;
        let vectors = cpu.vector_bytes();
        let vector_alignment = vectors.next_power_of_two();
        assert!(
            program.start.is_multiple_of(vector_alignment),
            "misaligned application vectors"
        );
        let early_bytes = if matches!(loader.handoff(), Some((Entry::Call, _))) {
            assert!(
                matches!(cpu.vectors, VectorRelocation::Vtor),
                "call entry requires VTOR"
            );
            vector_alignment
        } else {
            0
        };
        let early = Region::new(program.start, early_bytes);
        assert!(
            program.len >= early.len + vectors,
            "application cannot hold the required vectors"
        );
        let runtime = Region::new(early.end(), (program.len - early.len) & !3);

        let ram = Bank::sram_at(cpu.memory, cpu.startup_sram_base);
        let mut stack_bank = ram;
        let vector_ram = match cpu.vectors {
            VectorRelocation::SramRemap { base } => {
                assert!(
                    base == ram.start,
                    "startup SRAM must begin at the remapped vectors"
                );
                LowReservation::startup(vectors, WORD).place(&mut stack_bank)
            }
            VectorRelocation::Vtor => Region::new(stack_bank.start, 0),
        };
        let radio_rx = match required.radio_rx {
            Some(request) if request.base(cpu) != ram.start => {
                let mut bank = Bank::sram_at(cpu.memory, request.base(cpu));
                assert!(!bank.overlaps(ram), "radio SRAM bank overlaps startup SRAM");
                request.place(&mut bank)
            }
            Some(request) => request.place(&mut stack_bank),
            None => Region::new(stack_bank.start, 0),
        };
        let motor_latch = match required.motor_latch {
            Some(request) => request.place(&mut stack_bank),
            None => Region::new(stack_bank.start, 0),
        };
        let call_record = loader.call_record();
        assert!(
            !matches!(required.retention, Retention::BackupRegisters)
                || matches!(
                    cpu.hal,
                    PeripheralMap::Stm32f103rc
                        | PeripheralMap::Stm32f103re
                        | PeripheralMap::Stm32f412re
                ),
            "this processor has no supported backup-register history adapter"
        );
        let abi_bytes = match &call_record {
            Some(record) => record.bytes,
            None => 0,
        };
        let history_bytes = match required.retention {
            Retention::StartupSram => Retention::SRAM_BYTES,
            Retention::BackupRegisters | Retention::None => 0,
        };
        // SRAM history and the called ABI share the first attempt word. Even
        // with backup history the loader still owns its full reservation.
        let retained = stack_bank.reserve_high(if abi_bytes > history_bytes {
            abi_bytes
        } else {
            history_bytes
        });
        let stack_alignment = match call_record {
            Some(record) => record.stack_alignment,
            None => 8,
        };
        assert!(
            retained.start.is_multiple_of(stack_alignment),
            "unaligned initial stack pointer"
        );
        assert!(stack_bank.len > 0, "SRAM reservations leave no stack");
        Self {
            application: image.installed,
            program,
            early,
            runtime,
            ram,
            vector_ram,
            radio_rx,
            motor_latch,
            stack_bank,
            retained,
        }
    }

    /// Native slot bounds. The installed-image verifier accepts any legal
    /// loader stack address. The ELF audit checks the narrower linked bank.
    pub const fn slot(self) -> slot_image::Layout {
        assert!(
            self.program.start > self.application.start,
            "image has no installed slot header"
        );
        slot_image::Layout {
            slot_base: self.application.start,
            vector_offset: self.program.start - self.application.start,
            max_len: self.application.len,
            ram: self.ram.start..self.ram.end(),
        }
    }
}

impl Target {
    /// Processor fitted or modelled on the selected board.
    pub const fn processor(self) -> &'static Processor {
        self.product().board.processor
    }

    /// Layout used by all consumers of this product.
    pub const fn memory(self) -> MemoryLayout {
        self.product().memory_layout()
    }
}

impl crate::Product {
    /// Resolve loader partitions and the board's startup and DMA reservations.
    pub const fn memory_layout(&self) -> MemoryLayout {
        let layout =
            MemoryLayout::resolve(self.board.processor, self.loader, self.board.reservations);
        assert!(
            layout.radio_rx.len == 0
                || layout
                    .ram
                    .contains(layout.radio_rx.start, layout.radio_rx.len),
            "purifier startup requires radio DMA in startup SRAM"
        );
        layout
    }
}
