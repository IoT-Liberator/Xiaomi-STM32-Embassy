//! Project registered firmware products into the protocol-1 board list.
use super::{fixture::MB5A, resolve, Outputs, Product, Target};
use purifier_profiles::BufferedModel;

const BUFFERED: usize = BufferedModel::ALL.len();
const REGISTERED: usize = BUFFERED + Target::POLLED.len();

const fn registered(index: usize) -> &'static purifier_profiles::Product {
    if index < BUFFERED {
        BufferedModel::ALL[index].product()
    } else {
        Target::POLLED[index - BUFFERED].product()
    }
}

static OUTPUTS: [Outputs; REGISTERED] = {
    let mut entries = [const { Outputs::new(registered(0)) }; REGISTERED];
    let mut i = 1;
    while i < REGISTERED {
        entries[i] = Outputs::new(registered(i));
        i += 1;
    }
    entries
};

static ASSEMBLIES: [Product; REGISTERED] = {
    let mut entries = [resolve(registered(0), &OUTPUTS[0]); REGISTERED];
    let mut i = 1;
    while i < REGISTERED {
        entries[i] = resolve(registered(i), &OUTPUTS[i]);
        i += 1;
    }
    entries
};

const fn name_order(a: &str, b: &str) -> i8 {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    let mut i = 0;
    while i < a.len() && i < b.len() {
        if a[i] != b[i] {
            return if a[i] < b[i] { -1 } else { 1 };
        }
        i += 1;
    }
    if a.len() < b.len() {
        -1
    } else if a.len() > b.len() {
        1
    } else {
        0
    }
}

const fn assembly(id: &str) -> Product {
    let mut i = 0;
    while i < REGISTERED {
        if name_order(ASSEMBLIES[i].id, id) == 0 {
            return ASSEMBLIES[i];
        }
        i += 1;
    }
    panic!("missing registered virtual board alias")
}

// Names kept for fixture source compatibility. They do not register boards.
pub static MB3: Product = assembly("mb3");
pub static MEB1: Product = assembly("meb1");
pub static MB5: Product = assembly("mb5");
pub static VB4: Product = assembly("vb4");
pub static ZA1: Product = assembly("za1");
pub static MB4: Product = assembly("mb4");
pub static MB4A: Product = assembly("mb4a");
pub static RMB1: Product = assembly("rmb1");

// Protocol 1 originally introduced Elite just after 3H. Preserve
// those first two positions; subsequent entries are alphabetical.
const fn protocol_rank(id: &str) -> u8 {
    match id.as_bytes() {
        b"mb3" => 0,
        b"meb1" => 1,
        _ => 2,
    }
}

const fn precedes(a: &str, b: &str) -> bool {
    let (a_rank, b_rank) = (protocol_rank(a), protocol_rank(b));
    a_rank < b_rank || (a_rank == b_rank && name_order(a, b) < 0)
}

pub static PRODUCTS: [&Product; REGISTERED + 1] = {
    let mut entries = [&MB5A; REGISTERED + 1];
    let mut i = 0;
    while i < REGISTERED {
        entries[i] = &ASSEMBLIES[i];
        i += 1;
    }
    // Keep protocol-1 enumeration stable without a separate ordering list.
    let mut i = 1;
    while i < entries.len() {
        let candidate = entries[i];
        let mut j = i;
        while j > 0 && precedes(candidate.id, entries[j - 1].id) {
            entries[j] = entries[j - 1];
            j -= 1;
        }
        entries[j] = candidate;
        i += 1;
    }
    entries
};
