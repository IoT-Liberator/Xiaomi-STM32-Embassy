//! OLED comparisons against sim/golden/ui. The window indicator is shared by
//! all models. The 3H also saves its SSD1327 frames as PNG for review.

use crate::harness;
use crate::harness::{image::slot_with_host, sim::{MiioLink, SlotSim}};

/// A golden screen of the 3H.
fn golden(name: &str) -> Vec<u8> {
    let (size, px) = harness::golden(name);
    assert_eq!(size, (128, 96), "golden {name}: size");
    px
}

/// Where frames are written for review (scratch, outside the repository).
fn frame_dir() -> std::path::PathBuf {
    let d = std::env::var("SIM_FRAME_DIR").map(Into::into).unwrap_or_else(|_| std::path::Path::new(env!("CARGO_TARGET_TMPDIR")).join("frames"));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn frame(s: &SlotSim) -> Vec<u8> {
    s.b.oled.borrow().ram_frame(96)
}

fn save(s: &SlotSim, name: &str) -> Vec<u8> {
    let f = frame(s);
    let png = cortexsim_purifier::devices::ssd1327::png_gray8(128, 96, &f);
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
    (y0..=y1).flat_map(|y| (x0..=x1).map(move |x| f[y * 128 + x])).collect()
}

fn region_should_match_golden(f: &[u8], name: &str, r: (usize, usize, usize, usize)) {
    let g = golden(name);
    let (a, b) = (region(f, r.0, r.1, r.2, r.3), region(&g, r.0, r.1, r.2, r.3));
    let diff = a.iter().zip(&b).filter(|(a, b)| a != b).count();
    assert_eq!(diff, 0, "region {r:?} differs from golden {name} in {diff} pixels");
}

fn wait_for_oled(s: &mut SlotSim, on: bool, contrast: u8, failure: &str) {
    for _ in 0..50 {
        s.run(20);
        let o = s.b.oled.borrow();
        if o.on == on && (!on || o.contrast == contrast) {
            return;
        }
    }
    let o = s.b.oled.borrow();
    panic!("{failure} (on {}, contrast {:#x})", o.on, o.contrast);
}

fn set_ok(s: &mut SlotSim, siid: u32, piid: u32, v: &str) {
    assert_eq!(s.set(siid, piid, v), 0, "{siid}:{piid} {v} refused");
}

pub fn panel_starts_like_stock_and_shows_the_boot_screen() {
    let mut s = slot_with_host();
    s.run(300);
    assert!(s.pin_out(2, 6), "reset not released");
    {
        let o = s.b.oled.borrow();
        assert!(o.on, "panel not switched on");
        assert_eq!(o.contrast, 0x80, "bright contrast differs from stock");
        for (name, v, want) in [
            ("Remap", o.remap, 0x42),
            ("StartLine", o.start_line, 0),
            ("Offset", o.offset, 0x60),
            ("Mux", o.mux, 0x5F),
            ("ColStart", o.col_start, 0),
            ("ColEnd", o.col_end, 63),
        ] {
            assert_eq!(v, want, "{name} is {v:#x}");
        }
        assert_eq!(o.unknown_commands, 0);
        assert!(o.data_bytes >= 2 * 6144, "the logo does not brighten ({} bytes sent)", o.data_bytes);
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
    let panel = s.b.oled.borrow().panel_frame();
    std::fs::write(frame_dir().join("display-main-panel.png"), cortexsim_purifier::devices::ssd1327::png_gray8(128, panel.len() / 128, &panel)).unwrap();
}

/// Brightness commands act on the main screen. The 3400 ms boot animation
/// always uses full brightness, even if the host has already changed it.
fn main_screen() -> SlotSim {
    let mut s = slot_with_host();
    s.establish();
    s.run(3800_u64.saturating_sub(s.now_ms()));
    wait_for_oled(&mut s, true, 0x80, "main screen did not light");
    s
}

pub fn the_boot_logo_stays_bright_and_then_applies_the_requested_dark_setting() {
    let mut s = slot_with_host();
    s.establish();
    s.run(2000);
    set_ok(&mut s, 6, 1, "2");
    assert!(s.now_ms() < 3400);
    s.run(3400 - s.now_ms());
    assert!(s.b.oled.borrow().on, "the logo went dark");
    assert_eq!(s.b.oled.borrow().contrast, 0x80);
    wait_for_oled(&mut s, false, 0, "the main screen ignored the dark setting");
}

pub fn panel_follows_brightness_and_power() {
    let mut s = main_screen();
    set_ok(&mut s, 6, 1, "1");
    wait_for_oled(&mut s, true, 0x10, "dim not applied");
    set_ok(&mut s, 6, 1, "2");
    wait_for_oled(&mut s, false, 0, "brightness off left the panel on");
    set_ok(&mut s, 6, 1, "0");
    wait_for_oled(&mut s, true, 0x80, "bright not restored");
    set_ok(&mut s, 2, 2, "false");
    wait_for_oled(&mut s, false, 0, "panel stayed on with the purifier off");
    set_ok(&mut s, 2, 2, "true");
    wait_for_oled(&mut s, true, 0x80, "panel not back on with power");
}

pub fn a_touch_leaves_the_panel_dark_while_powered_off() {
    let mut s = main_screen();
    set_ok(&mut s, 2, 2, "false");
    wait_for_oled(&mut s, false, 0, "panel stayed on with the purifier off");
    s.touch(true);
    s.run(200);
    s.touch(false);
    for _ in 0..25 {
        s.run(20);
        assert!(!s.b.oled.borrow().on, "a touch lit the panel with the purifier off");
    }
}

pub fn pairing_code_is_drawn_and_hidden() {
    let mut s = main_screen();
    set_ok(&mut s, 6, 1, "2");
    wait_for_oled(&mut s, false, 0, "brightness 0 left the panel on");
    set_ok(&mut s, 91, 20, "\"298,00000000000,0000-000-0000\"");
    wait_for_oled(&mut s, true, 0x80, "pairing code not shown bright");
    let qr = save(&s, "qr");
    should_match_golden(&qr, "qr_pairing");
    set_ok(&mut s, 91, 20, "\"\"");
    wait_for_oled(&mut s, false, 0, "panel stayed on after the code was hidden");
}

pub fn a_window_without_a_code_marks_the_main_screen() {
    use harness::unit::{Slot, Transfer, Unit};
    let mut u = Unit::new(Default::default());
    u.on();
    if let Slot(s) = &mut u.board {
        wait_for_oled(s, true, 0x80, "not bright at start");
    }
    let caps: u32 = u.get(91, 2).parse().unwrap();
    assert_ne!(caps & 32, 0, "capability bit 32 (window indicator) missing");
    let picture = |u: &Unit, name| match &u.board {
        Slot(s) => save(s, name),
        Transfer(_) => u.frame(),
    };
    // The timer replaces a blank area, PM10 or TVOC, depending on the model.
    let (r, mark) = ((90, 0, 127, 15), (84, 73, 103, 95));
    let before = picture(&u, "plain");
    let ordinary = region(&before, r.0, r.1, r.2, r.3);
    if u.id == "mb3" {
        assert!(ordinary.iter().all(|&p| p == 0), "a timer without a window");
    }
    u.change(91, 20, r#""300""#);
    u.run(300);
    let marked = picture(&u, "window");
    region_should_match_golden(&marked, "main_window_300", r);
    region_should_match_golden(&marked, "main_window_300", mark);
    assert!(u.panel_lit(), "panel went off with the mark");
    u.change(91, 20, r#""""#);
    u.run(300);
    let after = picture(&u, "hidden");
    assert_eq!(region(&after, r.0, r.1, r.2, r.3), ordinary, "timer stayed");
}

pub fn identify_beeps_once_and_blinks_the_dark_panel() {
    let mut s = slot_with_host();
    s.establish();
    s.run(2000);
    let caps: u32 = s.get(91, 2).parse().unwrap();
    assert_ne!(caps & 64, 0, "capability bit 64 (identify) missing");
    set_ok(&mut s, 5, 1, "false");
    set_ok(&mut s, 6, 1, "2");
    wait_for_oled(&mut s, false, 0, "brightness off left the panel on");
    set_ok(&mut s, 91, 21, "3");
    let (mut beep, mut panel) = (vec![], vec![]);
    for _ in 0..60 {
        s.run(20);
        beep.push(s.buzzer_sounding());
        panel.push(s.b.oled.borrow().on);
    }
    let beeped = beep.iter().filter(|&&b| b).count();
    assert!((2..=12).contains(&beeped), "identify chirp missing or too long ({beeped} samples)");
    let changes = panel.windows(2).filter(|w| w[0] != w[1]).count();
    assert!(changes >= 2, "panel did not blink ({panel:?})");
    assert!(panel.contains(&true), "identify left the panel dark");
    s.run(2000);
    wait_for_oled(&mut s, false, 0, "identify did not end");
    set_ok(&mut s, 91, 21, "60");
    s.run(300);
    set_ok(&mut s, 91, 21, "0");
    wait_for_oled(&mut s, false, 0, "identify 0 did not stop");
    s.run(1200);
    assert!(!s.b.oled.borrow().on, "panel lit after identify 0");
    assert_eq!(s.set(91, 21, "601"), -4005, "601 s accepted");
}

pub fn a_malformed_pairing_code_is_refused() {
    let mut s = main_screen();
    set_ok(&mut s, 6, 1, "2");
    wait_for_oled(&mut s, false, 0, "brightness off left the panel on");
    for bad in ["\"300,34970112332\"", "\"x,34970112332,MT:Y.K9042C00KA0648G00\"", "\"300,1234,MT:Y.K9042C00KA0648G00\""] {
        assert_eq!(s.set(91, 20, bad), -4005, "{bad} not refused as out of range");
    }
    s.run(300);
    assert!(!s.b.oled.borrow().on, "a refused code lit the panel");
}
