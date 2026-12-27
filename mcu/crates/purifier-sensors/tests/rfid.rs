//! Synthetic NTAG operations without pin, timer or tag dependencies.
use drv_clrc663::{Error, Reader, crc_a};
use embassy_futures::block_on;
use embedded_hal_async::i2c::{ErrorKind, ErrorType, I2c, Operation};
use purifier_sensors::rfid::{Update, WriteStatus, scan};

struct Bus;
impl ErrorType for Bus {
    type Error = ErrorKind;
}
impl I2c for Bus {
    async fn transaction(&mut self, _: u8, _: &mut [Operation<'_>]) -> Result<(), ErrorKind> {
        unreachable!()
    }
}

#[derive(Default)]
struct Fake {
    absent: bool,
    off: bool,
    writes: usize,
    readback: u32,
}
type Failure = Error<ErrorKind>;
impl Reader<Bus> for Fake {
    async fn begin(&mut self, _: &mut Bus) -> Result<(), Failure> {
        if self.absent {
            Err(Error::Bus(ErrorKind::Other))
        } else {
            Ok(())
        }
    }
    async fn idle(&mut self, _: &mut Bus) -> Result<(), Failure> {
        self.off = true;
        Ok(())
    }
    async fn exchange(
        &mut self,
        _: &mut Bus,
        tx: &[u8],
        _: u8,
        rx: &mut [u8],
    ) -> Result<usize, Failure> {
        match tx {
            [0x26] => rx.copy_from_slice(&[0x44, 0]),
            [0x93, 0x20] => rx.copy_from_slice(&[0x88, 1, 2, 3, 0x88]),
            [0x95, 0x20] => rx.copy_from_slice(&[4, 5, 6, 7, 0]),
            [sel, 0x70, ..] => {
                let sak = if *sel == 0x93 { 4 } else { 0 };
                let [a, b] = crc_a(&[sak]);
                rx.copy_from_slice(&[sak, a, b]);
            }
            [0x30, 8, ..] => {
                let (data, crc) = rx.split_at_mut(16);
                data[..4].copy_from_slice(&self.readback.to_le_bytes());
                crc.copy_from_slice(&crc_a(data));
            }
            _ => unreachable!(),
        }
        Ok(rx.len())
    }
    async fn write_reply(&mut self, _: &mut Bus, tx: &[u8]) -> Result<u8, Failure> {
        assert_eq!(&tx[..6], &[0xa2, 8, 2, 0, 0, 0]);
        self.writes += 1;
        Ok(drv_clrc663::ntag::ACK)
    }
}

#[test]
fn without_a_reader_the_field_is_still_switched_off() {
    let mut fake = Fake {
        absent: true,
        ..Fake::default()
    };
    let result = block_on(scan(
        &mut fake,
        &mut Bus,
        async |_, _, _| unreachable!(),
        None,
    ));
    assert!(matches!(result, Err(Error::Bus(_))));
    assert!(fake.off);
    assert_eq!(fake.writes, 0);
}

#[test]
fn use_is_written_only_to_the_tag_it_was_read_from_and_read_back() {
    let a = [1, 2, 3, 4, 5, 6, 7];
    for (uid, original, readback, status, writes, after) in [
        ([9; 7], Some(1), 2, WriteStatus::Unchanged, 0, Some(1)),
        (a, None, 2, WriteStatus::Unchanged, 0, None),
        (a, Some(2), 2, WriteStatus::Unchanged, 0, Some(2)),
        (a, Some(1), 1, WriteStatus::Failed, 1, Some(1)),
        (
            a,
            Some(1),
            2,
            WriteStatus::Confirmed {
                stored: 1,
                value: 2,
            },
            1,
            Some(2),
        ),
    ] {
        let mut fake = Fake {
            readback,
            ..Fake::default()
        };
        let update = Some(Update {
            uid,
            page: 8,
            value: 2,
        });
        let (tag, outcome) = block_on(scan(
            &mut fake,
            &mut Bus,
            async |_, _, _| (None, original),
            update,
        ))
        .unwrap();
        assert_eq!(tag.uid, a);
        assert_eq!(outcome, status);
        assert_eq!(tag.use_s, after);
        assert!(fake.off);
        assert_eq!(fake.writes, writes);
    }
}
