//! Project the source register onto one OLED frame. The control task retains
//! only the order of the pages and which producer determined fan demand.
//! The display task never borrows the register or writes to radio telemetry.
//!
//! Service 91 writes queue a page request in `Sources::pending_show`.
//! Both `apps/purifier/src/ui/effects.rs::publish_panel` (3H mailbox) and
//! `ProductPanel::status_from_link` in product.rs call [`Presentation::project_link`].
//! In ../ui.rs, `Ui::input` cancels on an ordinary key and `Ui::maintain`
//! dismisses the page for a higher priority screen. Drawing lives in
//! ../screens/sources.rs. Page clocks belong here.

use crate::screens::{BarKind, BarView, BrightnessView, ModeView};
use crate::{SecondaryReading, Status};
use external_air::{CAPACITY, Channel, LOCAL, NAME_BYTES, Show, Sources};

pub(crate) const PAGE_MS: u64 = 3_000;
const SINGLE_MS: u64 = 5_000;
const ROWS: usize = 3;
const POLLUTANTS: [Channel; 4] = [Channel::Pm25, Channel::Tvoc, Channel::Pm10, Channel::Pm1];
const DETAILS: [Channel; 6] = [
    Channel::Pm25,
    Channel::Pm10,
    Channel::Pm1,
    Channel::Tvoc,
    Channel::Temperature,
    Channel::Humidity,
];

/// Device identity is independent of the displayed UTF-8 name.
#[derive(Clone, Copy, Default, PartialEq, Eq, Debug)]
pub(crate) struct Name([u8; NAME_BYTES]);

impl Name {
    fn of(sources: &Sources, id: u16) -> Self {
        let mut name = Self::default();
        let label = sources
            .name(id)
            .filter(|s| !s.trim().is_empty())
            .unwrap_or("Sensor");
        if let Some(bytes) = name.0.get_mut(..label.len()) {
            bytes.copy_from_slice(label.as_bytes());
        }
        name
    }

    pub(crate) fn text(&self) -> &str {
        core::str::from_utf8(&self.0)
            .unwrap_or("")
            .trim_end_matches('\0')
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Row {
    pub name: Name,
    pub value: Option<i32>,
    pub max: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Page {
    Comparison {
        channel: Channel,
        rows: [Row; ROWS],
        page: u8,
        count: u8,
    },
    Details {
        name: Name,
        rows: [Option<(Channel, Option<i32>)>; 6],
        age_s: Option<u32>,
    },
}

/// A display-only snapshot. An empty view uses the original local UI.
#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct SourceView {
    pub(crate) bound: bool,
    pub(crate) caption: Name,
    pub(crate) changed: Option<u64>,
    pub(crate) bar: Option<BarView>,
    pub(crate) page: Option<Page>,
    pub(crate) started: u64,
    pub(crate) until: u64,
}

/// Presentation state owned by the control task on every OLED board.
#[derive(Default)]
pub struct Presentation {
    generation: u32,
    changed: Option<u64>,
    show: Option<Show>,
    started: u64,
    ids: [u16; CAPACITY + 1],
    count: usize,
    channels: u8,
}

impl Presentation {
    /// Apply the pending request only after the panel knows the local
    /// status, including the cover switch and display restrictions.
    pub fn project_link(
        &mut self,
        now: u64,
        link: &mut link_service::HostLink,
        status: &mut Status,
    ) {
        if let Some(sources) = &mut link.air {
            self.project(now, sources, status);
        }
    }

    /// Project the current policy and consume a single display request.
    /// No call here touches the wake timer, gestures or buzzer.
    pub fn project(&mut self, now: u64, sources: &mut Sources, status: &mut Status) {
        status.air = SourceView::default();
        let request = sources.pending_show.take();
        if !status.powered
            || status.mode != ModeView::Auto
            || status.brightness == BrightnessView::Off
            || status.update.is_some()
            || status.door_open
            || status.cover_open
            || status.fault.is_some()
        {
            self.generation = 0;
            self.changed = None;
            self.show = None;
            return;
        }
        let mut view = SourceView::default();
        let demand = sources.dominant_at(now).filter(|d| d.id != LOCAL);
        if sources.enabled() {
            // The local radio may retain a reading after acquisition expiry.
            // Cooperative digits must always come from a live source.
            status.pm25 = sources
                .effective(Channel::Pm25, now)
                .and_then(|pm| u16::try_from(pm.value).ok());
        }
        let id = demand.map_or(LOCAL, |d| d.id);
        let generation = sources.generation(id).unwrap_or_default();
        if generation != self.generation {
            self.generation = generation;
            self.changed = Some(now);
        }
        if let Some(at) = self.changed.filter(|&t| now.saturating_sub(t) < PAGE_MS) {
            view.changed = Some(at);
            view.caption = Name::of(sources, id);
        }

        if let Some(driver) = demand {
            view.bound = true;
            let number = sources.reading(id, driver.channel, now).value as u16;
            status.secondary = match driver.channel {
                Channel::Coarse => Some(SecondaryReading::Coarse(number)),
                Channel::Pm10 => Some(SecondaryReading::Pm10(number)),
                // Optional policies have no calibrated gas or PM1 panel scale.
                // Show quarters of the admitted demand, never a gas index from ppb.
                Channel::Tvoc | Channel::Pm1 => {
                    let ceiling = u32::from(driver.ceiling_rpm.max(1));
                    let lit = (u32::from(driver.rpm) * 4).div_ceil(ceiling).clamp(1, 4) as u8;
                    view.bar = Some(BarView {
                        kind: if driver.channel == Channel::Tvoc {
                            BarKind::Tvoc
                        } else {
                            BarKind::Pm1
                        },
                        lit,
                    });
                    None
                }
                _ => None,
            };
        }
        if status.child_lock {
            self.show = None;
            self.changed = None;
            view.changed = None;
        } else {
            if let Some(request) = request {
                self.begin(now, sources, request);
            }
            if self.show.is_some() {
                view.started = self.started;
                view.page = self.page(now, sources, &mut view.until);
                if view.page.is_none() {
                    self.show = None;
                }
            }
        }
        status.air = view;
    }
    fn begin(&mut self, now: u64, sources: &Sources, request: Show) {
        self.started = now;
        self.show = match request {
            Show::Cancel => None,
            other => Some(other),
        };
        // Freeze the order for one pass. Removing a source or resetting the
        // session cancels the command. Values and ages remain live.
        self.count = 0;
        self.channels = 0;
        for id in core::iter::once(LOCAL).chain((0..CAPACITY).filter_map(|i| sources.slot(i))) {
            if let Some(row) = self.ids.get_mut(self.count) {
                *row = id;
                self.count += 1;
            }
            for channel in POLLUTANTS {
                if sources.reading(id, channel, now).valid().is_some() {
                    self.channels |= channel.mask();
                }
            }
        }
    }

    fn page(&self, now: u64, sources: &Sources, until: &mut u64) -> Option<Page> {
        let command = self.show?;
        let duration = if matches!(command, Show::One(_)) {
            SINGLE_MS
        } else {
            PAGE_MS
        };
        let page = now.saturating_sub(self.started) / duration;
        *until = self
            .started
            .saturating_add(page.saturating_add(1).saturating_mul(duration));
        let page = usize::try_from(page).ok()?;
        let ids = self.ids.get(..self.count)?;
        let id = match command {
            Show::One(id) if page == 0 => id,
            Show::Details => *ids.get(page)?,
            Show::All => {
                let count = self.count.div_ceil(ROWS).max(1);
                let channel = POLLUTANTS
                    .into_iter()
                    .filter(|c| self.channels & c.mask() != 0)
                    .nth(page / count)?;
                let position = page % count;
                let maximum = ids
                    .iter()
                    .filter_map(|&id| sources.reading(id, channel, now).valid())
                    .max();
                let mut rows = [Row::default(); ROWS];
                for (row, &id) in rows.iter_mut().zip(ids.iter().skip(position * ROWS)) {
                    row.name = Name::of(sources, id);
                    row.value = sources.reading(id, channel, now).valid();
                    row.max = row.value.is_some() && row.value == maximum;
                }
                return Some(Page::Comparison {
                    channel,
                    rows,
                    page: position as u8 + 1,
                    count: count as u8,
                });
            }
            _ => return None,
        };
        let mask = sources.capabilities(id)?;
        let mut rows = [None; 6];
        let mut oldest = None;
        for (row, channel) in rows
            .iter_mut()
            .zip(DETAILS.into_iter().filter(|c| mask & c.mask() != 0))
        {
            let reading = sources.reading(id, channel, now);
            *row = Some((channel, reading.valid()));
            if reading.valid().is_some() {
                oldest = oldest.max(Some(reading.age_ms / 1000));
            }
        }
        Some(Page::Details {
            name: Name::of(sources, id),
            rows,
            age_s: oldest,
        })
    }
}
