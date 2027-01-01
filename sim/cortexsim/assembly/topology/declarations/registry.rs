//! Resolve assemblies from the firmware catalogue and the separate observed fixture.
//! Adding a product registers its virtual wiring automatically. Supply the
//! independent expected pinout in sim/cortexsim/wiring_reference.rs.
use super::{fixture::MB5A, resolve, Outputs, Product};
use purifier_profiles::Model;

const REGISTERED: usize = Model::ALL.len();

const fn registered(index: usize) -> &'static purifier_profiles::Product {
    Model::ALL[index].product()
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

const fn id_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

const fn assembly(id: &str) -> Product {
    let mut i = 0;
    while i < REGISTERED {
        if id_eq(ASSEMBLIES[i].id, id) {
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

pub static PRODUCTS: [&Product; REGISTERED + 1] = {
    let mut entries = [&MB5A; REGISTERED + 1];
    let mut i = 0;
    while i < REGISTERED {
        entries[i] = &ASSEMBLIES[i];
        i += 1;
    }
    entries
};
