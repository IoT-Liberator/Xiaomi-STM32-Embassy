//! Wiring and host expectations for the transfer panels. The Elite reads
//! a touch mask. The two other layouts expose separate switches.

use super::{
    sim::TransferSim,
    unit::{MiioLink, Unit},
};

#[derive(Clone, Copy)]
pub struct Panel {
    pub mode: u8,
    pub rear: u8,
    pub pair: u8,
    pub pair_ms: u64,
    pub manual: Option<(u32, u32)>,
    pub brightness: [&'static str; 3],
}

impl Unit {
    pub fn panel(&self) -> Panel {
        Panel::for_id(self.id)
    }

    pub fn press_mask(&mut self, mask: u8) {
        self.transfer_sim().press_mask(mask);
    }

    pub fn press_and_release(&mut self, mask: u8, ms: u64) {
        self.transfer_sim().press_and_release(mask, ms);
    }
}

impl Panel {
    fn for_id(id: &str) -> Self {
        match id {
            "meb1" => Panel {
                mode: 2,
                rear: 8,
                pair: 6,
                pair_ms: 9900,
                manual: Some((2, 5)),
                brightness: ["2", "1", "0"],
            },
            "mb5" | "vb4" => Panel {
                mode: 2,
                rear: 4,
                pair: 3,
                pair_ms: 6600,
                manual: Some((9, 9)),
                brightness: ["2", "1", "0"],
            },
            "za1" => Panel {
                mode: 1,
                rear: 2,
                pair: 3,
                pair_ms: 6100,
                manual: None,
                brightness: ["0", "1", "2"],
            },
            _ => panic!("the slot uses individual edges"),
        }
    }
}

impl TransferSim {
    pub fn panel(&self) -> Panel {
        Panel::for_id(self.id)
    }

    pub fn press_mask(&mut self, mask: u8) {
        let board = &mut self.b;
        if board.touch.is_some() {
            board.set_touch(mask);
        } else {
            for index in 0..board.keys.len() {
                board.set_key(index, mask & (1 << index) != 0);
            }
        }
    }

    pub fn press_and_release(&mut self, mask: u8, ms: u64) {
        self.press_mask(mask);
        self.run(ms);
        self.press_mask(0);
    }
}
