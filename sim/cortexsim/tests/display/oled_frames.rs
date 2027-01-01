//! OLED comparisons against sim/golden/ui. The window indicator is shared by
//! all models. The 3H also saves its SSD1327 frames as PNG for review.

use crate::harness;
use crate::harness::{
    image::slot_with_host,
    sim::{MiioLink, Sim},
    unit::Unit,
};

/// A golden screen of the 3H.
fn golden(name: &str) -> Vec<u8> {
    let (size, px) = harness::golden(name);
    assert_eq!(size, (128, 96), "golden {name}: size");
    px
}

/// Where frames are written for review (scratch, outside the repository).
fn frame_dir() -> std::path::PathBuf {
    let d = std::env::var("SIM_FRAME_DIR")
        .map(Into::into)
        .unwrap_or_else(|_| std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("frames"));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn frame(s: &Sim) -> Vec<u8> {
    s.b.oled().borrow().ram_frame(96)
}

fn save(s: &Sim, name: &str) -> Vec<u8> {
    let f = frame(s);
    let png = firmware_scenarios::devices::ssd1327::png_gray8(128, 96, &f);
    let path = frame_dir().join(format!("display-{name}.png"));
    std::fs::write(&path, png).unwrap();
    eprintln!("frame {name}: {}", path.display());
    f
}

fn should_match_golden(f: &[u8], name: &str) {
    let g = golden(name);
    let diff = f.iter().zip(&g).filter(|(a, b)| a != b).count();
    assert_eq!(diff, 0, "frame differs from golden {name} in {diff} pixels");
}

fn region(f: &[u8], x0: usize, y0: usize, x1: usize, y1: usize) -> Vec<u8> {
    (y0..=y1)
        .flat_map(|y| (x0..=x1).map(move |x| f[y * 128 + x]))
        .collect()
}

fn region_should_match_golden(f: &[u8], name: &str, r: (usize, usize, usize, usize)) {
    let g = golden(name);
    let (a, b) = (
        region(f, r.0, r.1, r.2, r.3),
        region(&g, r.0, r.1, r.2, r.3),
    );
    let diff = a.iter().zip(&b).filter(|(a, b)| a != b).count();
    assert_eq!(
        diff, 0,
        "region {r:?} differs from golden {name} in {diff} pixels"
    );
}

fn wait_for_oled(s: &mut Sim, on: bool, contrast: u8, failure: &str) {
    for _ in 0..50 {
        s.run(20);
        let o = s.b.oled().borrow();
        if o.on == on && (!on || o.contrast == contrast) {
            return;
        }
    }
    let o = s.b.oled().borrow();
    panic!("{failure} (on {}, contrast {:#x})", o.on, o.contrast);
}

pub fn panel_starts_like_stock_and_shows_the_boot_screen() {
    let mut s = slot_with_host();
    s.run(300);
    assert!(s.pin_out(2, 6), "reset not released");
    // A snapshot can land inside animation DMA. The bus must still be
    // deselected promptly at the next idle boundary.
    for _ in 0..10 {
        if s.pin_out(1, 12) {
            break;
        }
        s.run(1);
    }
    assert!(s.pin_out(1, 12), "display chip select remained asserted");
    {
        let o = s.b.oled().borrow();
        assert!(o.on, "panel not switched on");
        assert_eq!(o.contrast, 0x80, "bright contrast differs from stock");
        for (name, v, want) in [
            ("Remap", o.remap, 0x42),
            ("StartLine", o.start_line, 0),
            ("Offset", o.offset, 0x60),
            ("Mux", o.mux, 0x5F),
            ("ColStart", o.col_start, 0),
            ("ColEnd", o.col_end, 63),
            ("RowStart", o.row_start, 0),
            ("RowEnd", o.row_end, 95),
        ] {
            assert_eq!(v, want, "{name} is {v:#x}");
        }
        assert_eq!(o.unknown_commands, 0);
        assert!(
            o.data_bytes >= 2 * 6144,
            "the logo does not brighten ({} bytes sent)",
            o.data_bytes
        );
        assert_eq!(o.ignored_bytes, 0, "bytes clocked with CS high or in reset");
    }
    // The logo needs a second to brighten; then only its ring moves.
    s.run(1200);
    let boot = save(&s, "boot");
    for r in [(0, 0, 27, 95), (75, 0, 127, 95), (0, 58, 127, 95)] {
        region_should_match_golden(&boot, "boot", r);
    }
    s.run(300);
    assert_ne!(boot, frame(&s), "the ring of the boot logo stands still");
    s.run(2000);
    let main = save(&s, "main");
    assert_ne!(boot, main, "the two frames are the same");
    let lit = main.iter().filter(|&&p| p != 0).count();
    assert!(lit > 200, "main screen almost empty ({lit} lit pixels)");
    // The panel's own view (offset 0x60, 96 rows, remap 0x42) of the
    // boot frame, for review.
    let panel = s.b.oled().borrow().panel_frame();
    std::fs::write(
        frame_dir().join("display-main-panel.png"),
        firmware_scenarios::devices::ssd1327::png_gray8(128, panel.len() / 128, &panel),
    )
    .unwrap();
}

/// Brightness commands act on the main screen. The 3400 ms boot animation
/// always uses full brightness, even if the host has already changed it.
fn main_screen() -> Sim {
    let mut s = slot_with_host();
    s.establish();
    s.run(3800_u64.saturating_sub(s.now_ms()));
    wait_for_oled(&mut s, true, 0x80, "main screen did not light");
    s
}

fn wait_for_contrast(s: &mut Unit, expected: Option<u8>, failure: &str) {
    for _ in 0..50 {
        s.run(20);
        if s.lit_contrast() == expected {
            return;
        }
    }
    assert_eq!(s.lit_contrast(), expected, "{failure}");
}

pub fn the_boot_logo_stays_bright_and_then_applies_the_requested_dark_setting() {
    let mut s = Unit::startup();
    s.establish();
    // The host poll interval varies. Request power and dark together so
    // both settings arrive while the logo is still active.
    s.run(2000_u64.saturating_sub(s.now_ms()));
    let (a, b) = s.ids().power;
    let (c, d) = s.ids().light;
    let dark = s.brightness_levels()[2];
    let request = format!("down set_properties {a} {b} true {c} {d} {dark}");
    assert_eq!(s.ask(&request), format!("result {a} {b} 0 {c} {d} 0"));
    assert!(s.now_ms() < 3400, "late command at {} ms", s.now_ms());
    s.run(3400 - s.now_ms());
    assert_eq!(
        s.lit_contrast(),
        Some(s.contrasts()[0]),
        "the logo went dark"
    );
    wait_for_contrast(&mut s, None, "the main screen ignored the dark setting");
}

pub fn panel_follows_brightness_and_power() {
    let mut s = Unit::new(Default::default());
    s.on();
    let [bright, dim, off] = s.brightness_levels();
    let [high, low] = s.contrasts();
    let ids = s.ids();
    let (light, level) = ids.light;
    wait_for_contrast(&mut s, Some(high), "main screen did not light");
    s.change(light, level, dim);
    wait_for_contrast(&mut s, Some(low), "dim not applied");
    s.change(light, level, off);
    wait_for_contrast(&mut s, None, "brightness off left the panel on");
    s.change(light, level, bright);
    wait_for_contrast(&mut s, Some(high), "bright not restored");
    s.change(ids.power.0, ids.power.1, "false");
    wait_for_contrast(&mut s, None, "panel stayed on with the purifier off");
    s.change(ids.power.0, ids.power.1, "true");
    wait_for_contrast(&mut s, Some(high), "panel not back on with power");
}

pub fn a_touch_leaves_the_panel_dark_while_powered_off() {
    let mut s = main_screen();
    s.change(2, 2, "false");
    wait_for_oled(&mut s, false, 0, "panel stayed on with the purifier off");
    s.touch(true);
    s.run(200);
    s.touch(false);
    for _ in 0..25 {
        s.run(20);
        assert!(
            !s.b.oled().borrow().on,
            "a touch lit the panel with the purifier off"
        );
    }
}

pub fn pairing_code_is_drawn_and_hidden() {
    let mut s = main_screen();
    s.change(6, 1, "2");
    wait_for_oled(&mut s, false, 0, "brightness 0 left the panel on");
    s.change(91, 20, "\"298,00000000000,0000-000-0000\"");
    wait_for_oled(&mut s, true, 0x80, "pairing code not shown bright");
    let qr = save(&s, "qr");
    should_match_golden(&qr, "qr_pairing");
    s.change(91, 20, "\"\"");
    wait_for_oled(
        &mut s,
        false,
        0,
        "panel stayed on after the code was hidden",
    );
}

pub fn a_window_without_a_code_marks_the_main_screen() {
    check_window(0x44);
    check_window(0x43);
}

fn check_window(header: u8) {
    use harness::unit::{Setup, Unit};
    let mut u = Unit::new(Setup {
        sensor: Some(header),
        ..Setup::default()
    });
    u.on();
    if u.id == "mb3" {
        let s = &mut u.board;
        wait_for_oled(s, true, 0x80, "not bright at start");
    }
    let caps: u32 = u.get(91, 2).parse().unwrap();
    assert_ne!(caps & 32, 0, "capability bit 32 (window indicator) missing");
    let picture = |u: &Unit, name| {
        if u.id == "mb3" {
            save(&u.board, &format!("h{header:02x}-{name}"))
        } else {
            u.frame()
        }
    };
    // The timer replaces a blank area or a secondary label, depending on the model.
    let (r, mark) = ((90, 0, 127, 15), (84, 73, 103, 95));
    let before = picture(&u, "plain");
    let ordinary = region(&before, r.0, r.1, r.2, r.3);
    let gas_present = u.board.b.gas.is_some();
    if header == 0x43 && !gas_present {
        assert!(ordinary.iter().all(|&p| p == 0), "a timer without a window");
    } else {
        assert!(ordinary.iter().any(|&p| p != 0), "secondary label missing");
    }
    u.change(91, 20, r#""300""#);
    u.run(300);
    let marked = picture(&u, "window");
    assert_ne!(region(&marked, r.0, r.1, r.2, r.3), ordinary);
    region_should_match_golden(&marked, "main_window_300", r);
    region_should_match_golden(&marked, "main_window_300", mark);
    assert!(u.panel_lit(), "panel went off with the mark");
    u.change(91, 20, r#""""#);
    u.run(300);
    let after = picture(&u, "hidden");
    assert_eq!(region(&after, r.0, r.1, r.2, r.3), ordinary, "timer stayed");
}

/// A valid TVOC reading owns the secondary bar ahead of PM10. Exercise
/// the particle-only fallback with this optional device silent from boot.
fn particles_only(header: u8) -> Unit {
    let u = Unit::silent(harness::unit::Setup {
        sensor: Some(header),
        ..Default::default()
    });
    if let Some(gas) = &u.board.b.gas {
        gas.borrow_mut().silent = true;
    }
    u
}

/// With unchanged PM2.5 the bar follows H42 PM10. H43 drops the secondary
/// label, and silence clears the fine-particle bar too.
pub fn the_bar_tracks_fresh_pm10_and_falls_back_to_pm25() {
    let mut unit = particles_only(0x42);
    {
        let board = &mut unit.board.b;
        let mut particles = board.pms.borrow_mut();
        particles.pm25 = 30;
        particles.pm10 = 10;
    };
    unit.run(3500);
    unit.on();

    let label = |frame: &[u8]| region(frame, 90, 0, 127, 15);
    let bar = |frame: &[u8]| region(frame, 110, 23, 122, 63);
    let top = |frame: &[u8]| frame[26 * 128 + 116];
    let bottom = |frame: &[u8]| frame[59 * 128 + 116];
    let low = unit.frame();
    assert!(
        label(&low).iter().any(|&pixel| pixel > 0),
        "PM10 label missing"
    );
    assert!(bottom(&low) > top(&low), "low PM10 lit the full bar");

    unit.board.b.pms.borrow_mut().pm10 = 200;
    unit.run(2500);
    let high = unit.frame();
    assert_eq!(label(&high), label(&low), "PM10 value changed the label");
    assert_eq!(
        region(&high, 0, 19, 100, 67),
        region(&low, 0, 19, 100, 67),
        "PM10 changed the PM2.5 reading"
    );
    assert_eq!(top(&high), bottom(&high), "high PM10 did not fill the bar");
    assert!(top(&high) > top(&low));

    unit.board.b.pms.borrow_mut().header = 0x43;
    // This simulated H43 stops on its first Cubic request and ignores E4.
    // Wait beyond both the wake grace and the last pre-request sample.
    unit.run(9500);
    let after_dialogue = unit.frame();
    if unit.particle_recovery_ms().is_none() {
        // A supply enable alone cannot recover the sensor. No cached bar.
        assert!(bar(&after_dialogue).iter().all(|&pixel| pixel == 0));
    } else {
        assert_eq!(bar(&after_dialogue), bar(&low), "GPIO recovery failed");
    }

    // A real frame on the simulated UART is the condition for testing the
    // fine-particle fallback, including passive resumption after silence.
    unit.board.b.pms.borrow_mut().enabled = false;
    unit.send_particle_frame();
    unit.run(350);
    let fine = unit.frame();
    assert!(
        label(&fine).iter().all(|&pixel| pixel == 0),
        "H43 left the PM10 label"
    );
    assert_eq!(
        bar(&fine),
        bar(&low),
        "fine PM2.5 did not restore the short bar"
    );

    unit.run(4000);
    assert_eq!(bar(&unit.frame()), bar(&low), "fresh bar expired early");
    unit.run(2300);
    assert!(
        bar(&unit.frame()).iter().all(|&pixel| pixel == 0),
        "the panel kept a stale bar"
    );
}

/// A new valid frame replaces the secondary display value. The H44 index
/// has its own label and scale. H43 returns the display to the fine reading.
pub fn the_bar_distinguishes_the_coarse_index_from_pm10() {
    let mut u = particles_only(0x44);
    u.board.b.pms.borrow_mut().period_ms = 0;
    u.run(3500);
    u.on();

    let page = |u: &mut Unit, header, index| {
        {
            let b = &mut u.board.b;
            let mut sensor = b.pms.borrow_mut();
            (sensor.header, sensor.pm25, sensor.pm10, sensor.words[0]) = (header, 12, 10, index);
        };
        u.send_particle_frame();
        u.run(300);
        let frame = u.frame();
        (
            region(&frame, 90, 0, 127, 15),
            frame[26 * 128 + 116],
            frame[59 * 128 + 116],
        )
    };

    let (pm10, top, bottom) = page(&mut u, 0x42, 0);
    assert!(pm10.iter().any(|&pixel| pixel > 0), "PM10 label missing");
    assert!(bottom > top);
    let (coarse, top, bottom) = page(&mut u, 0x44, 80);
    assert!(
        coarse.iter().any(|&pixel| pixel > 0),
        "coarse label missing after the first H44 frame"
    );
    assert_ne!(coarse, pm10, "a coarse index was presented as PM10");
    assert!(
        top > 0 && top == bottom,
        "the high index did not fill the bar"
    );
    let (fallback, top, bottom) = page(&mut u, 0x43, 0);
    assert!(
        fallback.iter().all(|&pixel| pixel == 0),
        "the old coarse label survived the sensor change"
    );
    assert!(bottom > top);
}

/// Read the same PM2.5 with a working gas sensor. A coarse index takes
/// the label from TVOC while PM10 alone does not. Restoring H43 hands it
/// back to the same gas channel, with no fabricated PM10 or coarse value.
pub fn coarse_precedes_tvoc_and_loss_of_coarse_restores_tvoc() {
    let mut u = Unit::silent(Default::default());
    let gas = harness::gas::Gas::attach(&mut u, 0x0010);
    u.transfer().pms.borrow_mut().period_ms = 0;
    u.run(3500);
    u.on();
    assert!(gas.borrow().device.measurements > 0);
    let label = |u: &mut Unit, header| {
        {
            let mut sensor = u.transfer().pms.borrow_mut();
            (
                sensor.header,
                sensor.pm25,
                sensor.pm10,
                sensor.words[0],
                sensor.words[9],
            ) = (header, 12, 80, 60, 0);
        }
        u.send_particle_frame();
        u.run(300);
        region(&u.frame(), 90, 0, 127, 15)
    };
    let tvoc = label(&mut u, 0x42);
    assert!(tvoc.iter().any(|&p| p != 0));
    assert_eq!(u.get(91, 11), "80");
    let coarse = label(&mut u, 0x44);
    assert!(coarse.iter().any(|&p| p != 0));
    assert_ne!(coarse, tvoc);
    assert_eq!(u.get(91, 15), "60");
    assert_eq!(label(&mut u, 0x43), tvoc);
    assert_eq!(u.get(91, 11), "-4004");
    assert_eq!(u.get(91, 15), "-4004");
}

fn lit_panel() -> Unit {
    let mut s = Unit::new(Default::default());
    s.on();
    assert!(s.panel_lit());
    s
}

fn turn_display_off(s: &mut Unit) {
    let (service, field) = s.ids().light;
    s.change(service, field, s.brightness_levels()[2]);
    wait_for_contrast(s, None, "brightness off left the panel on");
}

pub fn identify_beeps_once_and_blinks_the_dark_panel() {
    let mut s = lit_panel();
    let buzzer = s.board.b.buzzer.clone();
    assert!(!buzzer.borrow().toggling(), "power-on tone still active");
    let before_dim = s.board.b.now_ps();
    turn_display_off(&mut s);
    let caps: u32 = s.get(91, 2).parse().unwrap();
    assert_ne!(caps & 64, 0, "capability bit 64 (identify) missing");
    let (service, field) = s.ids().sound;
    s.change(service, field, "false");

    // Muting prevents new key tones. It does not silence a chime already
    // struck for brightness, whose carrier can still be active on the Elite.
    let chime = s.board.b.chime.clone();
    let expected_us = if chime.is_some() {
        997_000..=1_003_000
    } else {
        98_000..=102_000
    };
    for _ in (0..*expected_us.end()).step_by(20_000) {
        if !buzzer.borrow().toggling() {
            break;
        }
        s.run(20);
    }
    let start = s.board.b.now_ps();
    let duration_us = buzzer.borrow().toggling_ps(before_dim, start) / 1_000_000;
    assert!(
        expected_us.contains(&duration_us),
        "brightness acknowledgement lasted {duration_us} µs"
    );
    assert!(
        !buzzer.borrow().toggling(),
        "tone already active before Identify"
    );
    assert!(!s.panel_lit(), "panel relit before Identify");

    let first = buzzer.borrow().history.len();
    let strikes = chime.as_ref().map_or(0, |c| c.borrow().notes.len());
    s.change(91, 21, "3");
    let (mut beep, mut panel) = (vec![], vec![]);
    for _ in 0..60 {
        s.run(20);
        beep.push(s.board.b.buzzer.borrow().toggling());
        panel.push(s.panel_lit());
    }
    let beeped = beep.iter().filter(|&&b| b).count();
    // A struck chime leaves the carrier on for one second while its
    // envelope decays. A piezo receives a single 100 ms pulse.
    let samples = if let Some(chime) = chime {
        assert_eq!(chime.borrow().notes.len(), strikes + 1);
        48..=51
    } else {
        2..=12
    };
    assert!(
        samples.contains(&beeped),
        "identify chirp lasted {beeped} samples"
    );
    assert_eq!(beep.split(|&on| !on).filter(|p| !p.is_empty()).count(), 1);

    let changes = panel.windows(2).filter(|w| w[0] != w[1]).count();
    assert!(changes >= 2, "panel did not blink ({panel:?})");
    assert!(panel.contains(&true), "identify left the panel dark");
    s.run(2000);
    wait_for_contrast(&mut s, None, "identify did not end");
    let end = s.board.b.now_ps();
    let duration_us = buzzer.borrow().toggling_ps(start, end) / 1_000_000;
    assert!(
        expected_us.contains(&duration_us),
        "Identify acknowledgement lasted {duration_us} µs"
    );
    // Count complete PWM intervals too, including any between 20 ms samples
    // or after the sampled window but before Identify ends.
    let bursts = buzzer.borrow().history[first..]
        .split(|(_, wave)| !(0.01..0.99).contains(&wave.duty()))
        .filter(|interval| !interval.is_empty())
        .count();
    assert_eq!(bursts, 1, "expected one uninterrupted Identify tone");
    assert!(!buzzer.borrow().toggling(), "Identify left a tone running");
    let start = s.board.b.now_ps();
    s.change(91, 21, "60");
    s.run(300);
    s.change(91, 21, "0");
    wait_for_contrast(&mut s, None, "identify 0 did not stop");
    s.run(1200);
    let end = s.board.b.now_ps();
    let duration_us = buzzer.borrow().toggling_ps(start, end) / 1_000_000;
    assert!(
        expected_us.contains(&duration_us),
        "repeated Identify acknowledgement lasted {duration_us} µs"
    );
    assert!(!s.panel_lit(), "panel lit after identify 0");
    assert_eq!(s.set(91, 21, "601"), -4005, "601 s accepted");
}

pub fn a_malformed_pairing_code_is_refused() {
    let mut s = lit_panel();
    turn_display_off(&mut s);
    for bad in [
        "\"300,34970112332\"",
        "\"x,34970112332,MT:Y.K9042C00KA0648G00\"",
        "\"300,1234,MT:Y.K9042C00KA0648G00\"",
    ] {
        assert_eq!(
            s.set(91, 20, bad),
            -4005,
            "{bad} not refused as out of range"
        );
    }
    s.run(300);
    assert!(!s.panel_lit(), "a refused code lit the panel");
}
