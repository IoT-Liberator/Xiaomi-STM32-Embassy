//! Resolve the application's memory from the processor banks, loader and
//! peripheral reservations. The loader chooses image placement. Startup
//! selects its SRAM bank and the runtime vector extent. The linker,
//! ELF auditor and packer consume the same resolved addresses.
use crate::{
    Target,
    boot::{Entry, Loader},
};
pub use processors::memory::Region;
use processors::{Processor, VectorRelocation, memory::Bank};

const WORD: u32 = core::mem::size_of::<u32>() as u32;

/// Storage required outside the linker's ordinary data and stack sections.
/// The vector reservation itself follows the processor's relocation method.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct Reservations {
    radio_rx: u32,
    motor_latch: u32,
}

impl Reservations {
    /// No SRAM outside ordinary linker sections, aside from processor vector needs.
    pub const NONE: Self = Self {
        radio_rx: 0,
        motor_latch: 0,
    };

    /// The radio UART owns its circular DMA buffer.
    pub const fn with_radio_dma(self) -> Self {
        Self {
            radio_rx: stm32f0_wiring::RADIO_DMA_BYTES,
            ..self
        }
    }

    /// Motor safety owns a single warm-reset latch word.
    pub const fn with_motor_latch(self) -> Self {
        Self {
            motor_latch: WORD,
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
        let copy = match cpu.vectors {
            VectorRelocation::SramRemap { base } => {
                assert!(
                    base == ram.start,
                    "startup SRAM must begin at the remapped vectors"
                );
                vectors
            }
            VectorRelocation::Vtor => 0,
        };
        let mut stack_bank = ram;
        let vector_ram = stack_bank.reserve_low(copy);
        let radio_rx = stack_bank.reserve_low(required.radio_rx);
        let motor_latch = stack_bank.reserve_low(required.motor_latch);
        assert!(
            motor_latch.start.is_multiple_of(WORD),
            "unaligned motor latch"
        );
        let retained = stack_bank.reserve_high(loader.call_record_bytes());
        assert!(
            retained.start.is_multiple_of(8),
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
        MemoryLayout::resolve(
            self.processor(),
            self.loader(),
            self.product().board.reservations,
        )
    }
}
