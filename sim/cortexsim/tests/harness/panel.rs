//! Brightness encodings for OLEDs and the key layouts on transfer panels.
//! Elite reads a touch mask. The two other layouts expose switches.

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
    /// Controller contrast at bright and dim, independent of MIIO encoding.
    pub contrast: [u8; 2],
}

impl Unit {
    pub fn brightness_levels(&self) -> [&'static str; 3] {
        match &self.board {
            super::unit::Slot(_) => ["0", "1", "2"],
            super::unit::Transfer(s) => s.panel().brightness,
        }
    }

    pub fn contrasts(&self) -> [u8; 2] {
        match &self.board {
            super::unit::Slot(_) => [0x80, 0x10],
            super::unit::Transfer(s) => s.panel().contrast,
        }
    }

    pub fn lit_contrast(&self) -> Option<u8> {
        use cortexsim_purifier::product::Display;
        self.panel_lit().then(|| match &self.board {
            super::unit::Slot(s) => s.b.oled.borrow().contrast,
            super::unit::Transfer(s) => match &s.b.display {
                Display::Ssd1327(o) => o.borrow().contrast,
                Display::Ssd1320(o) => o.borrow().contrast,
                Display::Digits(_) => panic!("expected an OLED"),
            },
        })
    }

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
                contrast: [0xff, 0x40],
                manual: Some((2, 5)),
                brightness: ["2", "1", "0"],
            },
            "mb5" | "vb4" => Panel {
                mode: 2,
                rear: 4,
                pair: 3,
                pair_ms: 6600,
                contrast: [0x80, 0x10],
                manual: Some((9, 9)),
                brightness: ["2", "1", "0"],
            },
            "za1" => Panel {
                mode: 1,
                rear: 2,
                pair: 3,
                pair_ms: 6100,
                contrast: [0xff, 0x50],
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
