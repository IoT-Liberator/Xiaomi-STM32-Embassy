//! Flash inputs. Keep the synthetic vectors and reference CRC independent
//! of the application packer. All offsets are physical flash addresses.
use cortexsim_purifier::elf::Elf;
use std::{
    env, fs,
    path::{Path, PathBuf},
    sync::OnceLock,
};
pub const BASE: u32 = 0x0800_0000;
pub const SIZE: usize = 512 * 1024;
pub const FLAG: u32 = BASE + 0x8000;
pub const PRIMARY: u32 = BASE + 0xc000;
pub const VECTOR: u32 = PRIMARY + 0x200;
pub const SECONDARY: u32 = BASE + 0x40000;
pub const RAM: u32 = 0x2000_0000;
pub const ENTRY: u32 = VECTOR + 8;
pub const OFFER: &[u8] = b"down update_fw\r";
pub fn word(data: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(data[offset..offset + 4].try_into().unwrap())
}
pub fn put(data: &mut [u8], offset: usize, value: u32) {
    data[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}
pub fn crc(data: &[u8]) -> u32 {
    let mut value = 0;
    for byte in data {
        value ^= u32::from(*byte);
        for _ in 0..8 {
            value = if value & 1 != 0 {
                (value >> 1) ^ 0xedb88320
            } else {
                value >> 1
            };
        }
    }
    value
}
pub fn seal(data: &mut [u8]) {
    put(data, 0, crc(&data[8..]));
    put(data, 4, data.len() as u32);
}
pub fn app(marker: u8, length: usize) -> Vec<u8> {
    let mut data = vec![marker; length];
    put(&mut data, 0x200, RAM + 0x20000);
    put(&mut data, 0x204, ENTRY | 1);
    data[0x208..0x20a].copy_from_slice(&0xe7feu16.to_le_bytes());
    seal(&mut data);
    data
}
pub fn primary_slot() -> Vec<u8> {
    app(0x11, 0x2000)
}
pub fn staging_slot() -> Vec<u8> {
    app(0x22, 0x3000)
}
pub fn update_slot() -> Vec<u8> {
    app(0x44, 0x3000)
}
pub fn corrupt(mut data: Vec<u8>) -> Vec<u8> {
    data[0x400] ^= 0xff;
    data
}
pub fn flash(boot: &[u8], flag: u8, primary: &[u8], secondary: &[u8]) -> Vec<u8> {
    assert_eq!(boot.len(), 0x8000);
    assert!(primary.len() <= (SECONDARY - PRIMARY) as usize);
    let mut data = vec![0xff; SIZE];
    data[..boot.len()].copy_from_slice(boot);
    data[0x8000] = flag;
    for (a, bytes) in [(PRIMARY, primary), (SECONDARY, secondary)] {
        let start = (a - BASE) as usize;
        data[start..start + bytes.len()].copy_from_slice(bytes);
    }
    data
}
pub fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}
pub fn input(key: &str, default: &str) -> PathBuf {
    env::var_os(key)
        .filter(|v| !v.is_empty())
        .map_or_else(|| root().join(default), PathBuf::from)
}
pub fn packed() -> Vec<u8> {
    fs::read(input(
        "AP3H_PACKED_IMAGE",
        "mcu/target/pack/mb3.bin",
    ))
    .expect("build the packed slot with cargo xtask pack --board mb3")
}
/// The local flash image of a 3H that `AP3H_STOCK_FLASH` names.
pub fn capture() -> &'static [u8] {
    static DATA: OnceLock<Vec<u8>> = OnceLock::new();
    DATA.get_or_init(|| {
        let path = env::var_os("AP3H_STOCK_FLASH")
            .filter(|v| !v.is_empty())
            .expect("this test needs a local 3H flash image: name it in AP3H_STOCK_FLASH");
        let bytes = fs::read(path).expect("cannot read the file in AP3H_STOCK_FLASH");
        assert_eq!(bytes.len(), SIZE, "AP3H_STOCK_FLASH is not a 512 KiB image");
        bytes
    })
}
pub fn stock() -> &'static [u8] {
    &capture()[..0x8000]
}
fn flat(name: &str, base: u32, size: usize) -> Vec<u8> {
    let dir = input(
        "AP3H_STANDIN_DIR",
        "sim/standin/target/thumbv7em-none-eabihf/release",
    );
    let bytes = fs::read(dir.join(name)).expect("build sim/standin in release mode");
    let elf = Elf::parse(&bytes).unwrap();
    let mut out = vec![0xff; size];
    let mut end = 0;
    for segment in elf.segments {
        let start = segment.paddr.checked_sub(base).unwrap() as usize;
        let limit = start + segment.data.len();
        out[start..limit].copy_from_slice(&segment.data);
        end = end.max(limit);
    }
    assert!(end > 0);
    out.truncate(end);
    out
}
pub fn standin() -> &'static [u8] {
    static BOOT: OnceLock<Vec<u8>> = OnceLock::new();
    BOOT.get_or_init(|| {
        let mut bytes = flat("boot-standin", BASE, 0x8000);
        bytes.resize(0x8000, 0xff);
        bytes
    })
}
pub fn standin_slot() -> Vec<u8> {
    let mut bytes = vec![0xff; 0x200];
    bytes.extend(flat("stock-app-standin", VECTOR, 0x33e00));
    bytes.resize(bytes.len().max(0x1001).next_multiple_of(4), 0xff);
    seal(&mut bytes);
    bytes
}
