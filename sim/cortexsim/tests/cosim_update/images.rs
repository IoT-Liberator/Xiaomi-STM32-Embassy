use object::read::elf::ProgramHeader;
use std::ffi::OsString;
use std::path::{Path, PathBuf};

pub const FLASH: u32 = 0x0800_0000;
const FLASH_SIZE: usize = 0x8_0000;
pub const BOOT_SIZE: usize = 0x8000;
pub const FLAG: u32 = 0x0800_8000;
pub const PRIMARY: u32 = 0x0800_c000;
pub const PRIMARY_SIZE: usize = 0x3_4000;
pub const SECONDARY: u32 = 0x0804_0000;
pub const SECONDARY_SIZE: usize = 0x4_0000;
const VECTOR_OFFSET: usize = 0x200;
pub const APP_VECTORS: u32 = PRIMARY + VECTOR_OFFSET as u32;

const SLOT: slot_image::Layout = slot_image::Layout {
    slot_base: PRIMARY,
    vector_offset: VECTOR_OFFSET as u32,
    max_len: PRIMARY_SIZE as u32,
    ram: 0x2000_0000..0x2004_0000,
};

const INPUTS: [&str; 5] = [
    "CORTEXSIM_COSIM",
    "PEMU_E2E_STANDIN_DIR",
    "PEMU_E2E_APP_SLOT",
    "PEMU_E2E_APP_KEY",
    "PEMU_E2E_HOST",
];

#[derive(Clone, Copy, Debug)]
pub enum Image {
    Standin,
    Candidate,
}

impl Image {
    pub fn offer(self) -> &'static str {
        match self {
            Self::Standin => "stock",
            Self::Candidate => "app",
        }
    }
}

pub struct Inputs {
    pub server: PathBuf,
    pub host: PathBuf,
    pub package: PathBuf,
    pub public_point: String,
    pub boot: Vec<u8>,
    pub standin: Vec<u8>,
    pub candidate: Vec<u8>,
}

impl Inputs {
    pub fn read() -> Self {
        let missing: Vec<_> = INPUTS
            .into_iter()
            .filter(|name| std::env::var_os(name).is_none_or(|value| value.is_empty()))
            .collect();
        assert!(
            missing.is_empty(),
            "cannot run co-simulation; missing input: {}",
            missing.join(", ")
        );
        let get = |name| std::env::var_os(name).expect("preflight checked all inputs");
        let standin_dir = PathBuf::from(get(INPUTS[1]));
        let boot = flat(&standin_dir.join("boot-standin"), FLASH, BOOT_SIZE).0;
        let (body, end) = flat(
            &standin_dir.join("stock-app-standin"),
            APP_VECTORS,
            PRIMARY_SIZE - VECTOR_OFFSET,
        );
        let length = (VECTOR_OFFSET + end)
            .max(slot_image::MIN_LEN as usize)
            .next_multiple_of(4);
        let mut standin = vec![0xff; VECTOR_OFFSET];
        standin.extend_from_slice(&body[..length - VECTOR_OFFSET]);
        slot_image::seal(&mut standin, &SLOT).expect("invalid generated stand-in slot");

        let package = PathBuf::from(get(INPUTS[2]));
        let candidate = native_slot(read_file(&package));
        assert!(candidate != standin, "the two applications must differ");
        let public_point = public_point(get(INPUTS[3]));
        Self {
            server: get(INPUTS[0]).into(),
            host: get(INPUTS[4]).into(),
            package,
            public_point,
            boot,
            standin,
            candidate,
        }
    }

    pub fn slot(&self, image: Image) -> &[u8] {
        match image {
            Image::Standin => &self.standin,
            Image::Candidate => &self.candidate,
        }
    }

    pub fn flash(&self, image: Image) -> Vec<u8> {
        let mut flash = vec![0xff; FLASH_SIZE];
        flash[..BOOT_SIZE].copy_from_slice(&self.boot);
        flash[(FLAG - FLASH) as usize] = 0;
        let offset = (PRIMARY - FLASH) as usize;
        let slot = self.slot(image);
        flash[offset..offset + slot.len()].copy_from_slice(slot);
        flash
    }
}

fn public_point(input: OsString) -> String {
    let path = Path::new(&input);
    let point = if path.is_file() {
        String::from_utf8(read_file(path)).expect("public point file must be text")
    } else {
        input.into_string().expect("public point must be text")
    };
    let point = point.trim();
    assert!(
        point.len() == 130
            && point.starts_with("04")
            && point.bytes().all(|b| b.is_ascii_hexdigit()),
        "PEMU_E2E_APP_KEY must specify a 65-byte uncompressed public point"
    );
    point.to_ascii_lowercase()
}

fn read_file(path: &Path) -> Vec<u8> {
    std::fs::read(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()))
}

fn flat(path: &Path, base: u32, capacity: usize) -> (Vec<u8>, usize) {
    use object::Endianness;
    let data = read_file(path);
    let elf = object::read::elf::ElfFile32::<Endianness>::parse(data.as_slice())
        .expect("stand-in must be ELF32");
    let endian = elf.endian();
    let mut image = vec![0xff; capacity];
    let mut end = 0;
    for segment in elf.elf_program_headers() {
        if segment.p_type(endian) != object::elf::PT_LOAD || segment.p_filesz(endian) == 0 {
            continue;
        }
        let offset = segment
            .p_paddr(endian)
            .checked_sub(base)
            .expect("stand-in load segment begins below its flash region")
            as usize;
        let bytes = segment
            .data(endian, data.as_slice())
            .expect("invalid ELF segment data");
        let next = offset + bytes.len();
        let dst = image
            .get_mut(offset..next)
            .expect("stand-in load segment ends outside its flash region");
        dst.copy_from_slice(bytes);
        end = end.max(next);
    }
    assert!(end > 0, "stand-in contains no loadable program");
    (image, end)
}

fn native_slot(package: Vec<u8>) -> Vec<u8> {
    assert!(package.len() > VECTOR_OFFSET, "signed package is truncated");
    let header = slot_image::header(&package).expect("missing signed package header");
    assert_eq!(header.len as usize, package.len(), "signed package length");
    assert_ne!(header.crc, 0, "zero disables CRC verification");
    assert_eq!(
        header.crc,
        slot_image::crc(&package[8..]),
        "signed package CRC"
    );
    assert_eq!(
        &package[8..12],
        b"MSIG",
        "expected an MSIG development package"
    );
    assert_eq!(package[14], 1, "signed package is for another product");
    // Predict the installed bytes for the oracle. The radio authenticates
    // the original signed file; the test does not send its unwrapped payload.
    let native = match u16::from_le_bytes(package[12..14].try_into().unwrap()) {
        1 => package,
        2 => package[VECTOR_OFFSET..].to_vec(),
        _ => panic!("unsupported MSIG format"),
    };
    slot_image::verify(&native, &SLOT).expect("invalid candidate native slot");
    native
}
