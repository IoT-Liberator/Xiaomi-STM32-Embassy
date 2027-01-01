//! Words, numbers and units: every string has its glyphs and fits.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs
)]

mod scene;

use purifier_ui::Ui;
use purifier_ui::assets as a;
use purifier_ui::fmt::{Buf, mm_ss};
use purifier_ui::screens::ModeView;
use scene::{HOLDS, frame, st};

#[test]
fn glyph_offsets_round_trip_at_every_signed_nibble_position() {
    use purifier_ui::gfx::{Bearings, Glyph};

    assert_eq!(size_of::<Glyph>(), 8);
    for left in -8..=7 {
        for below in -8..=7 {
            let b = Bearings::new(left, below);
            assert_eq!((b.left(), b.below()), (left, below));
        }
    }
    for bad in [-9, 8] {
        assert!(std::panic::catch_unwind(|| Bearings::new(bad, 0)).is_err());
        assert!(std::panic::catch_unwind(|| Bearings::new(0, bad)).is_err());
    }
}

#[test]
fn a_font_indexes_only_its_generated_unicode_points_and_pixel_spans() {
    let font = &a::TITLE;
    assert!(font.covers("A ȘȚăâîșț…"));
    // Narrowing this input before lookup would alias the capital A.
    assert!(!font.covers("\u{10041}"));
    assert_eq!(font.measure("\u{10041}", 0), 0);
    for pair in font.glyphs.windows(2) {
        assert!(pair[0].code < pair[1].code);
        assert!(pair[0].offset <= pair[1].offset);
    }
    // A space has an advance but shares its empty span with the next glyph.
    let space = font.glyph(' ').unwrap();
    assert_eq!((space.w, space.h), (0, 0));
    assert_eq!(space.offset, font.glyph('(').unwrap().offset);
    assert!(space.adv > 0);
}

#[test]
fn every_string_drawn_has_its_glyphs() {
    for h in HOLDS {
        assert!(a::TITLE.covers(h.title()), "{}", h.title());
        assert!(a::TITLE.measure(h.title(), 0) <= 128, "{}", h.title());
    }
    assert!(a::TITLE.covers("Resetting"));
    for m in ModeView::CYCLE {
        assert!(a::NAME.covers(m.name()), "{}", m.name());
    }
    assert!(a::NAME.covers("Child lock") && a::NAME.covers("Unlocked"));
    assert!(a::LABEL.covers("PM2.5") && a::LABEL.covers("Do not unplug"));
    for label in ["PM10", "COARSE", "TVOC"] {
        assert!(a::SECOND.covers(label), "{label}");
    }
    assert!(a::CLIMATE.covers("\u{2212}0123456789"));
    assert!(a::UNIT.covers("\u{b0}C\u{b0}F%"));
    assert!(a::UPDATE.covers("0123456789%") && a::PERCENT_SIGN.covers("%"));
    for font in [
        &a::PM,
        &a::PM_SMALL,
        &a::PERCENT,
        &a::PERCENT_100,
        &a::CODE,
        &a::CODE_BIG,
        &a::CODE_21,
    ] {
        assert!(font.covers("0123456789"));
    }
    for font in [&a::TIMER, &a::CODE_TIME, &a::LABEL, &a::UNIT] {
        assert!(font.covers("0123456789:"));
    }
}

#[test]
fn times_are_written_as_m_ss_and_long_text_is_cut() {
    assert_eq!(mm_ss(300).as_str(), "5:00");
    assert_eq!(mm_ss(59).as_str(), "0:59");
    let b = Buf::<4>::format(format_args!("abcdef"));
    assert_eq!(b.as_str(), "abcd");
    let b = Buf::<3>::format(format_args!("a\u{b5}\u{b5}"));
    assert_eq!(b.as_str(), "a\u{b5}", "cut on a character boundary");
}

#[test]
fn temperature_follows_the_unit() {
    use purifier_ui::screens::TempUnit;
    for (tenths, c, f) in [
        (220, 22, 72),
        (215, 22, 71),
        (0, 0, 32),
        (-3, 0, 31),
        (-25, -3, 28),
        (-225, -23, -9),
        (-50, -5, 23),
        (-178, -18, 0),
        (-400, -40, -40),
        (1000, 100, 212),
    ] {
        assert_eq!(TempUnit::Celsius.from_tenths_c(tenths), c, "{tenths}");
        assert_eq!(TempUnit::Fahrenheit.from_tenths_c(tenths), f, "{tenths}");
    }
    for profile in scene::profiles() {
        let mut ui = Ui::with_profile(profile);
        let mut s = st();
        s.temp = Some(22);
        let celsius = frame(&mut ui, 20_000, &s);
        let mut ui = Ui::with_profile(profile);
        s.temp = Some(72);
        s.temp_unit = TempUnit::Fahrenheit;
        let fahrenheit = frame(&mut ui, 20_000, &s);
        assert_ne!(celsius.0.bytes(), fahrenheit.0.bytes());
    }
}
