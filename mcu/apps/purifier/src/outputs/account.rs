use crate::filter::CHECKPOINT_SECONDS;
use purifier_core::profile::SpeedProfile;
/// What the 4, 4 Pro and Smartmi count in their EEPROM every five minutes switched
/// on. The words of a new memory read as -1, and the originals count on from there.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Stats {
    /// Cleaned air in m³.
    pub volume: u32,
    /// Sum of the PM2.5 samples, and their number.
    pub pm25_sum: u32,
    /// See `pm25_sum`.
    pub samples: u32,
    /// Seconds switched on. Only the Smartmi stores them.
    pub running_s: u32,
}

impl Stats {
    /// Mean of the samples, 0 without any.
    #[must_use]
    pub const fn mean(self) -> u32 {
        match self.pm25_sum.checked_div(self.samples) {
            Some(mean) => mean,
            None => 0,
        }
    }
}

/// Counts the seconds between two entries.
#[derive(Default)]
pub(crate) struct Account {
    pub(crate) stats: Option<Stats>,
    seconds: u16,
}

impl Account {
    /// Seconds switched on, with those that are not stored yet.
    pub(crate) fn running_s(&self) -> Option<u32> {
        self.stats
            .map(|s| s.running_s.wrapping_add(self.seconds.into()))
    }

    /// A second switched on.
    pub(crate) fn second(&mut self, profile: &SpeedProfile, rpm: u16, pm25: Option<u16>) {
        self.seconds = self.seconds.saturating_add(1);
        if u32::from(self.seconds) < CHECKPOINT_SECONDS {
            return;
        }
        self.seconds = 0;
        if let Some(stats) = &mut self.stats {
            stats.running_s = stats.running_s.wrapping_add(CHECKPOINT_SECONDS);
            let volume = profile.volume_at(CHECKPOINT_SECONDS, rpm);
            stats.volume = stats.volume.wrapping_add(volume);
            stats.pm25_sum = stats.pm25_sum.wrapping_add(pm25.unwrap_or(0).into());
            stats.samples = stats.samples.wrapping_add(1);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn the_account_counts_on_from_an_empty_memory() {
        let mut a = Account {
            stats: Some(Stats {
                volume: u32::MAX,
                pm25_sum: u32::MAX,
                samples: u32::MAX,
                running_s: 100,
            }),
            seconds: 0,
        };
        for _ in 0..300 {
            a.second(&purifier_profiles::VB4, 1650, Some(12));
        }
        let first = a.stats.unwrap();
        assert_eq!((first.volume, first.pm25_sum, first.samples), (40, 11, 0));
        assert_eq!(first.mean(), 0);
        for _ in 0..300 {
            a.second(&purifier_profiles::VB4, 860, Some(200));
        }
        let second = a.stats.unwrap();
        assert_eq!((second.volume, second.mean()), (61, 211));
        a.second(&purifier_profiles::VB4, 860, None);
        assert_eq!((second.running_s, a.running_s()), (700, Some(701)));
    }
}
