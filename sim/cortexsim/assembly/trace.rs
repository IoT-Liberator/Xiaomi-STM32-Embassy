// Adapted from IoT-Liberator/CortexSim 72932f29. See CortexSim-LICENSE and CortexSim-NOTICE.
/// Deterministic run fingerprint: FNV-1a over every serial byte (port,
/// cycle, value) and every pin change (cycle, port, pin, level).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Trace {
    pub hash: u64,
    pub events: u64,
}

impl Trace {
    pub(crate) fn new() -> Self {
        Trace {
            hash: 0xCBF2_9CE4_8422_2325,
            events: 0,
        }
    }
    pub(crate) fn add(&mut self, words: &[u64]) {
        for w in words {
            for b in w.to_le_bytes() {
                self.hash = (self.hash ^ b as u64).wrapping_mul(0x0000_0100_0000_01B3);
            }
        }
        self.events += 1;
    }
}

pub(crate) fn wave_words(e: &cortexsim_core::f4::WaveEvent) -> [u64; 5] {
    use cortexsim_core::f4::Wave;
    let (a, b, c) = match e.wave {
        Wave::Level(l) => (u64::from(l), 0, 0),
        Wave::Periodic {
            rise_ps,
            period_ps,
            high_ps,
        } => (rise_ps, period_ps, high_ps),
    };
    [
        0x200 | (e.port as u64) << 4 | e.pin as u64,
        e.cycle,
        a,
        b,
        c,
    ]
}
