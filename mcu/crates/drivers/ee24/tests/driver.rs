//! Host tests for the driver: reads, the verified load and the page write.
use drv_ee24::*;
use embassy_futures::block_on;
use embedded_hal_async::i2c::{ErrorKind, ErrorType, I2c, Operation};
use proptest::prelude::*;

#[derive(Debug, PartialEq, Eq)]
enum Op {
    Write(Vec<u8>),
    Read(usize),
}
struct Bus {
    mem: Vec<u8>,
    ops: Vec<Vec<Op>>,
    failures: Vec<usize>,
    flip: Option<(usize, usize)>,
}
impl Bus {
    fn new() -> Self {
        Self {
            mem: (0..8192).map(|n| (n % 251) as u8).collect(),
            ops: vec![],
            failures: vec![],
            flip: None,
        }
    }
}
impl ErrorType for Bus {
    type Error = ErrorKind;
}
impl I2c for Bus {
    async fn transaction(
        &mut self,
        address: u8,
        ops: &mut [Operation<'_>],
    ) -> Result<(), Self::Error> {
        assert_eq!(address, 0x50);
        let record = ops
            .iter()
            .map(|op| match op {
                Operation::Write(b) => Op::Write(b.to_vec()),
                Operation::Read(b) => Op::Read(b.len()),
            })
            .collect();
        self.ops.push(record);
        let n = self.ops.len();
        if self.failures.contains(&n) {
            return Err(ErrorKind::Other);
        }
        match ops {
            [Operation::Write(a), Operation::Read(out)] => {
                let start = usize::from(u16::from_be_bytes([a[0], a[1]]));
                out.copy_from_slice(&self.mem[start..start + out.len()]);
                if let Some((t, pos)) = self.flip
                    && t == n
                {
                    out[pos] ^= 1;
                }
            }
            [Operation::Write(frame)] if frame.len() >= 2 => {
                let start = usize::from(u16::from_be_bytes([frame[0], frame[1]]));
                let data = &frame[2..];
                // A real device wraps inside the page; the driver must never ask for that.
                assert!(data.len() <= PAGE && start / PAGE == (start + data.len() - 1) / PAGE);
                self.mem[start..start + data.len()].copy_from_slice(data);
            }
            _ => panic!("unexpected transaction"),
        }
        Ok(())
    }
}
fn dev() -> Ee24 {
    Ee24::new(0x50, GEOMETRY, 8192).unwrap()
}
fn assert_only_reads(b: &Bus, original: &[u8]) {
    assert_eq!(b.mem, original);
    for ops in &b.ops {
        assert!(matches!(ops.as_slice(), [Op::Write(a), Op::Read(_)] if a.len() == 2));
    }
}
#[test]
fn a_read_sends_the_address_high_byte_first() {
    let mut b = Bus::new();
    let mut out = [0; 3];
    assert_eq!(block_on(dev().read(&mut b, 0x1234, &mut out)), Ok(()));
    assert_eq!(b.ops, vec![vec![Op::Write(vec![0x12, 0x34]), Op::Read(3)]]);
}
#[test]
fn a_read_beyond_the_end_is_refused_without_traffic() {
    let mut b = Bus::new();
    let mut out = [0; 3];
    assert_eq!(block_on(dev().read(&mut b, 8192, &mut [])), Ok(()));
    assert_eq!(
        block_on(dev().read(&mut b, 8192, &mut out)),
        Err(Error::Range)
    );
    assert!(b.ops.is_empty());
}
#[test]
fn only_whole_chunks_up_to_64_kib_are_a_read_window() {
    assert!(Ee24::new(0x50, GEOMETRY, 0).is_none());
    assert!(Ee24::new(0x50, GEOMETRY, 65537).is_none());
    assert!(Ee24::new(0x50, GEOMETRY, 17).is_none());
    assert!(Ee24::new(0x50, GEOMETRY, 65536).is_some());
}
#[test]
fn a_load_needs_a_buffer_of_the_whole_size() {
    let mut b = Bus::new();
    assert_eq!(
        block_on(dev().load_verified(&mut b, &mut [0; 1])),
        Err(LoadError::Length)
    );
    assert!(b.ops.is_empty());
}
#[test]
fn the_digest_matches_known_values() {
    assert_eq!(digest(b""), 0x811c9dc5);
    assert_eq!(digest(b"a"), 0xe40c292c);
    assert_eq!(digest(b"foobar"), 0xbf9cf968);
}
#[test]
fn a_chunk_is_read_three_times_before_a_load_fails() {
    for failures in [vec![2], vec![2, 3], vec![2, 3, 4]] {
        let mut b = Bus::new();
        let original = b.mem.clone();
        b.failures = failures.clone();
        let mut image = vec![0; 8192];
        let result = block_on(dev().load_verified(&mut b, &mut image));
        if failures.len() == 3 {
            assert_eq!(
                result,
                Err(LoadError::Bus {
                    offset: 16,
                    error: ErrorKind::Other
                })
            );
            assert_eq!(b.ops.len(), 4);
        } else {
            assert_eq!(result, Ok(()));
            assert_eq!(image, original);
        }
        assert_only_reads(&b, &original);
    }
}
#[test]
fn a_load_reads_twice_in_order_and_reports_the_first_difference() {
    let mut b = Bus::new();
    let original = b.mem.clone();
    let mut image = vec![0; 8192];
    assert_eq!(block_on(dev().load_verified(&mut b, &mut image)), Ok(()));
    assert_eq!(image, original);
    assert_eq!(b.ops.len(), 1024);
    for (i, op) in b.ops.iter().enumerate() {
        let addr = ((i % 512) * 16) as u16;
        assert_eq!(
            *op,
            vec![Op::Write(addr.to_be_bytes().to_vec()), Op::Read(16)]
        );
    }
    assert_only_reads(&b, &original);
    for transaction in [4, 516] {
        let mut b = Bus::new();
        let original = b.mem.clone();
        b.flip = Some((transaction, 7));
        assert_eq!(
            block_on(dev().load_verified(&mut b, &mut image)),
            Err(LoadError::Mismatch { offset: 55 })
        );
        assert_only_reads(&b, &original);
    }
}
proptest! {
    #[test]
    fn any_range_reads_what_the_memory_holds(start in 0usize..8192, len in 0usize..8193) {
        let len = len.min(8192 - start);
        let mut b = Bus::new();
        let mut out = vec![0; len];
        prop_assert_eq!(block_on(dev().read(&mut b, start, &mut out)), Ok(()));
        prop_assert_eq!(out, b.mem[start..start + len].to_vec());
    }
}

#[test]
fn a_page_write_is_one_transaction() {
    let mut b = Bus::new();
    let mut expect = b.mem.clone();
    assert_eq!(
        block_on(dev().write_page(&mut b, 0x244, &[1, 2, 3, 4])),
        Ok(())
    );
    expect[0x244..0x248].copy_from_slice(&[1, 2, 3, 4]);
    assert_eq!(b.mem, expect);
    assert_eq!(b.ops, vec![vec![Op::Write(vec![0x02, 0x44, 1, 2, 3, 4])]]);
}

#[test]
fn a_page_write_across_a_page_or_the_end_is_refused() {
    let mut b = Bus::new();
    let original = b.mem.clone();
    let d = dev();
    assert_eq!(
        block_on(d.write_page(&mut b, 0x25E, &[0; 4])),
        Err(Error::Range)
    );
    assert_eq!(
        block_on(d.write_page(&mut b, 0x240, &[0; 33])),
        Err(Error::Range)
    );
    assert_eq!(
        block_on(d.write_page(&mut b, 8190, &[0; 4])),
        Err(Error::Range)
    );
    assert_eq!(
        block_on(d.write_page(&mut b, 8192, &[0; 1])),
        Err(Error::Range)
    );
    assert_eq!(block_on(d.write_page(&mut b, 0x100, &[])), Ok(()));
    assert_only_reads(&b, &original);
    assert!(b.ops.is_empty());
}

proptest! {
    #[test]
    fn a_page_write_succeeds_exactly_when_it_fits_one_page(start in 0usize..8192, len in 1usize..=32) {
        let mut b = Bus::new();
        let data: Vec<u8> = (0..len).map(|n| n as u8 ^ 0x5A).collect();
        let fits = start + len <= 8192 && start / PAGE == (start + len - 1) / PAGE;
        let r = block_on(dev().write_page(&mut b, start, &data));
        if fits {
            prop_assert_eq!(r, Ok(()));
            prop_assert_eq!(&b.mem[start..start + len], &data[..]);
        } else {
            prop_assert_eq!(r, Err(Error::Range));
            prop_assert!(b.ops.is_empty());
        }
    }
}

const GEOMETRY: drv_ee24::SerialMemory = drv_ee24::SerialMemory {
    address_bytes: 2,
    capacity: None,
    page_bytes: Some(32),
};

#[test]
fn the_window_and_the_physical_geometry_are_independent() {
    let part = SerialMemory {
        capacity: Some(8192),
        page_bytes: Some(16),
        ..GEOMETRY
    };
    assert!(Ee24::new(0x50, part, 8192 + CHUNK).is_none());
    assert!(
        Ee24::new(
            0x50,
            SerialMemory {
                address_bytes: 1,
                ..part
            },
            64
        )
        .is_none()
    );
    assert!(
        Ee24::new(
            0x50,
            SerialMemory {
                page_bytes: Some(0),
                ..part
            },
            64
        )
        .is_none()
    );
    let device = Ee24::new(0x50, part, 368).unwrap();
    let mut bus = Bus::new();
    assert_eq!(
        block_on(device.write_page(&mut bus, 13, &[0; 4])),
        Err(Error::Range)
    );
    assert_eq!(
        block_on(device.read(&mut bus, 368, &mut [0])),
        Err(Error::Range)
    );
    assert!(bus.ops.is_empty());
    assert_eq!(block_on(device.write_page(&mut bus, 13, &[0; 3])), Ok(()));
    assert_eq!(block_on(device.write_page(&mut bus, 16, &[0])), Ok(()));
}

#[test]
fn random_read_budget_includes_acknowledgements_and_both_slave_addresses() {
    use bus_config::{I2cBus, I2cDevice, I2cRole};
    const DEVICES: &[I2cDevice] = &[I2cDevice {
        role: I2cRole::new("memory"),
        name: "test",
        address: 0x50,
        memory: Some(GEOMETRY),
        max_hz: 400_000,
    }];
    assert_eq!(read_time_us(100_000), 1800);
    assert_eq!(read_time_us(400_000), 450);
    let bus = I2cBus::standard(1, DEVICES);
    assert!(Ee24::on_bus(bus, 0x50, 64, 5000).is_some());
    assert!(Ee24::on_bus(bus, 0x50, 64, 1800).is_none());
    assert!(Ee24::on_bus(bus, 0x51, 64, 5000).is_none());
}
