//! Host tests for the driver: reads, the verified load and the page write.
use drv_ee24::*;
use embedded_hal_async::i2c::{ErrorKind, ErrorType, I2c, Operation};
use proptest::prelude::*;
use std::{
    future::Future,
    task::{Context, Poll, Waker},
};
fn block_on<F: Future>(f: F) -> F::Output {
    let mut f = std::pin::pin!(f);
    let mut cx = Context::from_waker(Waker::noop());
    loop {
        if let Poll::Ready(v) = f.as_mut().poll(&mut cx) {
            return v;
        }
    }
}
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
    Ee24::new(0x50, 8192).unwrap()
}
fn proof(b: &Bus, original: &[u8]) {
    assert_eq!(b.mem, original);
    for ops in &b.ops {
        assert!(matches!(ops.as_slice(), [Op::Write(a), Op::Read(_)] if a.len() == 2));
    }
}
#[test]
fn read_and_bounds() {
    let mut b = Bus::new();
    let mut out = [0; 3];
    assert_eq!(block_on(dev().read(&mut b, 0x1234, &mut out)), Ok(()));
    assert_eq!(b.ops, vec![vec![Op::Write(vec![0x12, 0x34]), Op::Read(3)]]);
    b.ops.clear();
    assert_eq!(block_on(dev().read(&mut b, 8192, &mut [])), Ok(()));
    assert_eq!(
        block_on(dev().read(&mut b, 8192, &mut out)),
        Err(Error::Range)
    );
    assert!(b.ops.is_empty());
}
#[test]
fn length_and_digest() {
    assert!(Ee24::new(0x50, 0).is_none());
    assert!(Ee24::new(0x50, 65537).is_none());
    assert!(Ee24::new(0x50, 17).is_none());
    assert!(Ee24::new(0x50, 65536).is_some());
    assert_eq!(dev().capacity(), 8192);
    let mut b = Bus::new();
    assert_eq!(
        block_on(dev().load_verified(&mut b, &mut [0; 1])),
        Err(LoadError::Length)
    );
    assert!(b.ops.is_empty());
    assert_eq!(digest(b""), 0x811c9dc5);
    assert_eq!(digest(b"a"), 0xe40c292c);
    assert_eq!(digest(b"foobar"), 0xbf9cf968);
}
#[test]
fn retries_and_proof() {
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
        proof(&b, &original);
    }
}
#[cfg(not(feature = "mutant-no-verify"))]
#[test]
fn verification_and_order() {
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
    proof(&b, &original);
    for transaction in [4, 516] {
        let mut b = Bus::new();
        let original = b.mem.clone();
        b.flip = Some((transaction, 7));
        assert_eq!(
            block_on(dev().load_verified(&mut b, &mut image)),
            Err(LoadError::Mismatch { offset: 55 })
        );
        proof(&b, &original);
    }
}
proptest! { #[test] fn random_read(start in 0usize..8192, len in 0usize..8193) { let len = len.min(8192-start); let mut b = Bus::new(); let mut out = vec![0;len]; prop_assert_eq!(block_on(dev().read(&mut b, start, &mut out)), Ok(())); prop_assert_eq!(out, b.mem[start..start+len].to_vec()); } }

#[test]
fn page_write_lands_in_one_transaction() {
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
fn page_write_refuses_a_page_crossing_and_the_end() {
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
    proof(&b, &original);
    assert!(b.ops.is_empty());
}

proptest! {
    #[test]
    fn page_write_any_fit(start in 0usize..8192, len in 1usize..=32) {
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
