//! Every screen against its golden PNG in `sim/golden/ui/`, pixel for pixel. The same
//! files are the reference for the firmware frames captured in the simulation (sim/cortexsim/tests/display.rs).
//!
//! `UI_GOLDEN_UPDATE=1 cargo test -p purifier-ui --test golden` rewrites the goldens; review the
//! images before committing them.
#![allow(
    clippy::unwrap_used,
    clippy::panic,
    clippy::indexing_slicing,
    missing_docs
)]

mod binding;
#[path = "binding/gallery.rs"]
mod gallery;
mod png;
mod product;

use std::path::PathBuf;

use drv_ssd1327::{Brightness, Framebuffer, HEIGHT, WIDTH};
use external_air::{Channel, Sources};
use link_service::Snapshot;
use purifier_core::freshness::PM_STALE_MS;
use purifier_profiles::{
    Hardware,
    wire::{MB3, MB5, MEB1, Product, VB4, ZA1},
};
use purifier_ui::ring::STEPS;
use purifier_ui::screens::{BrightnessView, Functions, ModeView, TempUnit};
use purifier_ui::{
    ConfirmAction, Function, HoldAction, NetUi, Note, Overlay, Profile, SecondaryReading, Status,
    Ui, art,
};

/// Time of every scene: before the first burn-in shift, panel awake.
const T0: u64 = 20_000;

/// Text and code of the pairing scenes. All zeros: nobody can pair with them.
pub const PAYLOAD: &str = "0000-000-0000";
pub const MANUAL: &str = "00000000000";

const FOUR: Profile = Profile::new(true, &art::FOUR);
const FOUR_PRO: Profile = Profile::new(true, &art::FOUR_PRO);
const ELITE: Profile = Profile::new(true, &art::ELITE);
const SMARTMI: Profile = Profile::new(false, &art::SMARTMI);

fn base() -> Status {
    Status {
        powered: true,
        mode: ModeView::Auto,
        pm25: Some(12),
        temp: Some(22),
        temp_unit: TempUnit::Celsius,
        rh: Some(45),
        net: NetUi::Online,
        child_lock: false,
        door_open: false,
        cover_open: false,
        functions: Functions::default(),
        secondary: None,
        fault: None,
        update: None,
        brightness: BrightnessView::Bright,
        sound: true,
        matter: true,
        original: false,
        air: Default::default(),
    }
}

/// What the picture shows beside the main screen.
enum Shown {
    None,
    Overlay(Overlay),
    Qr(&'static str, &'static str, bool),
    /// A window without a code, seconds.
    Window(u32),
    /// Time since the start of the boot logo.
    Boot(u64),
    Identify,
}

struct Scene {
    name: String,
    profile: Profile,
    status: Status,
    shown: Shown,
}

#[derive(Default)]
struct Scenes(Vec<Scene>);

impl Scenes {
    fn on(&mut self, name: &str, profile: Profile, status: Status, shown: Shown) {
        self.0.push(Scene {
            name: name.into(),
            profile,
            status,
            shown,
        });
    }

    fn status(&mut self, name: &str, change: impl Fn(&mut Status)) {
        let mut s = base();
        change(&mut s);
        self.on(name, Profile::THREE_H, s, Shown::None);
    }

    fn show(&mut self, name: &str, overlay: Overlay) {
        self.on(name, Profile::THREE_H, base(), Shown::Overlay(overlay));
    }

    fn note(&mut self, name: &str, note: Note) {
        self.show(name, Overlay::Note(note));
    }

    fn hold(&mut self, name: &str, action: HoldAction, percent: u16) {
        self.show(
            name,
            Overlay::Hold {
                action,
                steps: STEPS / 100 * percent + STEPS % 100 * percent / 100,
                countdown: (action == HoldAction::FactoryReset).then_some(7),
            },
        );
    }
}

fn scenes() -> Vec<Scene> {
    let mut v = Scenes::default();
    v.on("boot", Profile::THREE_H, base(), Shown::Boot(1_000));
    v.on("boot_turning", Profile::THREE_H, base(), Shown::Boot(1_600));
    main_screens(&mut v);
    settings(&mut v);
    holds(&mut v);
    notes(&mut v);
    pairing_pages(&mut v);
    models(&mut v);
    particle_bars(&mut v);
    gallery::frames(&mut v);
    v.0
}

fn confirm(action: ConfirmAction) -> Overlay {
    Overlay::Confirm {
        action,
        steps: STEPS / 5 * 4,
    }
}

/// The main screen with every reading, mode, icon and network state.
fn main_screens(v: &mut Scenes) {
    for pm in [12, 60, 130, 300, 1200] {
        v.status(&format!("main_pm{pm}"), |s| s.pm25 = Some(pm));
    }
    v.status("main_no_reading", |s| {
        s.pm25 = None;
        s.temp = None;
        s.rh = None;
    });
    v.status("main_sleep", |s| {
        s.mode = ModeView::Sleep;
        s.pm25 = Some(8);
    });
    for level in 1..=3 {
        v.status(&format!("main_level{level}"), |s| {
            s.mode = ModeView::Level(level);
        });
    }
    v.status("main_favorite", |s| s.mode = ModeView::Favorite(9));
    v.status("main_lock", |s| s.child_lock = true);
    v.status("main_cold", |s| {
        s.temp = Some(-5);
        s.rh = Some(100);
    });
    v.status("main_fahrenheit", |s| {
        s.temp = Some(72);
        s.temp_unit = TempUnit::Fahrenheit;
    });
    v.on("main_window", Profile::THREE_H, base(), Shown::Window(895));
    v.on(
        "main_window_300",
        Profile::THREE_H,
        base(),
        Shown::Window(300),
    );
    let bare = Status {
        child_lock: true,
        temp: None,
        rh: None,
        ..base()
    };
    v.on(
        "main_window_lock_bare",
        Profile::THREE_H,
        bare,
        Shown::Window(42),
    );
    v.status("net_local", |s| s.net = NetUi::Local);
    v.status("net_unprovisioned", |s| s.net = NetUi::Unprovisioned);
    v.status("net_connecting", |s| s.net = NetUi::Connecting);
}

/// A new mode or brightness.
fn settings(v: &mut Scenes) {
    for (name, mode) in [
        ("auto", ModeView::Auto),
        ("sleep", ModeView::Sleep),
        ("level1", ModeView::Level(1)),
        ("level2", ModeView::Level(2)),
        ("level3", ModeView::Level(3)),
        ("favorite", ModeView::Favorite(5)),
    ] {
        v.show(&format!("mode_{name}"), Overlay::Mode(mode));
    }
    for (name, view) in [
        ("bright", BrightnessView::Bright),
        ("dim", BrightnessView::Dim),
        ("off", BrightnessView::Off),
    ] {
        v.show(&format!("brightness_{name}"), Overlay::Brightness(view));
    }
}

/// Held keys and the confirmation of the filter reset.
fn holds(v: &mut Scenes) {
    v.hold("hold_empty", HoldAction::PowerOff, 0);
    v.hold("hold_full", HoldAction::PowerOff, 100);
    v.hold("hold_power_on", HoldAction::PowerOn, 60);
    v.hold("hold_power_off", HoldAction::PowerOff, 60);
    v.hold("hold_sound_on", HoldAction::Sound(true), 40);
    v.hold("hold_sound_off", HoldAction::Sound(false), 40);
    v.hold("hold_matter_code", HoldAction::MatterCode, 80);
    v.hold("hold_pairing", HoldAction::Pairing { unlock: false }, 70);
    v.hold(
        "hold_unlock_pairing",
        HoldAction::Pairing { unlock: true },
        70,
    );
    v.hold(
        "hold_network_reset",
        HoldAction::NetworkReset { unlock: false },
        70,
    );
    v.hold(
        "hold_unlock_reset",
        HoldAction::NetworkReset { unlock: true },
        70,
    );
    v.hold("hold_factory_reset", HoldAction::FactoryReset, 50);
    v.hold("hold_lock", HoldAction::Lock(true), 60);
    v.hold("hold_unlock", HoldAction::Lock(false), 60);
    v.hold("hold_reset_filter", HoldAction::ResetFilter, 70);
    v.show("confirm_filter", confirm(ConfirmAction::ResetFilter));
}

/// Short notes, the filter, updates and identify.
fn notes(v: &mut Scenes) {
    v.note("note_cancelled", Note::Cancelled);
    v.note("note_sound_on", Note::Sound { on: true });
    v.note("note_sound_off", Note::Sound { on: false });
    v.note("note_child_lock", Note::ChildLock);
    v.note("note_unlocked", Note::Unlocked);
    v.note("note_no_slot", Note::NoControllerSlot);
    v.note("note_resetting", Note::Resetting);
    for percent in [100, 79, 7, 0] {
        v.note(&format!("filter_{percent}"), Note::FilterLife(percent));
    }
    v.note("filter_unknown", Note::FilterUnknown);
    v.status("update", |s| s.update = Some(Some(42)));
    v.status("update_unknown", |s| s.net = NetUi::Updating);
    v.on("identify", Profile::THREE_H, base(), Shown::Identify);
}

/// The QR code and the manual code.
fn pairing_pages(v: &mut Scenes) {
    let qr = |payload, manual, page| Shown::Qr(payload, manual, page);
    v.on(
        "qr_pairing",
        Profile::THREE_H,
        base(),
        qr(PAYLOAD, MANUAL, false),
    );
    v.on(
        "qr_code",
        Profile::THREE_H,
        base(),
        qr(PAYLOAD, MANUAL, true),
    );
    v.on(
        "qr_v2",
        Profile::THREE_H,
        base(),
        qr("0000-000-0000-000-0000-000-0000", MANUAL, false),
    );
    v.on(
        "qr_code21",
        Profile::THREE_H,
        base(),
        qr(PAYLOAD, "000000000000000000000", true),
    );
}

/// What differs between the models: function icons, the second reading and the pictures.
fn models(v: &mut Scenes) {
    for (name, profile) in [
        ("3h", Profile::THREE_H),
        ("4", FOUR),
        ("4pro", FOUR_PRO),
        ("elite", ELITE),
        ("za1", SMARTMI),
    ] {
        let (ion, plasma) = (name.starts_with('4'), name == "elite");
        let second = |high| match name {
            "4pro" | "elite" => Some(SecondaryReading::Coarse(if high { 30 } else { 8 })),
            "za1" => Some(SecondaryReading::Tvoc(if high { 350 } else { 60 })),
            _ => None,
        };
        let status = Status {
            functions: Functions {
                ionizer: ion,
                plasma,
                uv: plasma,
            },
            secondary: second(false),
            ..base()
        };
        if name != "3h" {
            v.on(&format!("{name}_main"), profile, status, Shown::None);
            let high = Status {
                pm25: Some(135),
                secondary: second(true),
                ..status
            };
            v.on(&format!("{name}_main_high"), profile, high, Shown::None);
        }
        let fault = Status {
            fault: Some(1),
            ..status
        };
        v.on(&format!("{name}_fan"), profile, fault, Shown::None);
        for (kind, picture) in [("door", profile.art.door), ("cover", profile.art.cover)] {
            let open = Status {
                door_open: kind == "door",
                cover_open: kind == "cover",
                ..status
            };
            if picture.is_some() {
                v.on(&format!("{name}_{kind}"), profile, open, Shown::None);
            }
        }
        let hold = Overlay::Hold {
            action: HoldAction::RestartFan,
            steps: 358,
            countdown: None,
        };
        let restart = [
            ("hold_restart_fan", hold),
            ("confirm_restart", confirm(ConfirmAction::RestartFan)),
        ];
        for (kind, overlay) in restart {
            let name = format!("{name}_{kind}");
            v.on(&name, profile, status, Shown::Overlay(overlay));
        }
    }
    for on in [true, false] {
        let state = if on { "on" } else { "off" };
        for (name, profile, function) in [
            ("4pro_ionizer", FOUR_PRO, Function::Ionizer),
            ("elite_plasma", ELITE, Function::Plasma),
            ("elite_uv", ELITE, Function::Uv),
        ] {
            let note = Overlay::Note(Note::Function { function, on });
            v.on(
                &format!("{name}_{state}"),
                profile,
                base(),
                Shown::Overlay(note),
            );
        }
    }
}

#[derive(Clone, Copy, Default)]
struct ParticleBar {
    coarse: Option<u16>,
    pm10: Option<u16>,
    voc_index: Option<u16>,
    particle_only_filter: bool,
}

/// UI gallery snapshots at the panel's input, after sensor decoding.
fn particle_bars(v: &mut Scenes) {
    let gas = ParticleBar {
        voc_index: Some(350),
        ..ParticleBar::default()
    };
    let gas_demand = particle_scene("bar_tvoc_auto_350", &ZA1, gas);
    for index in [39, 8] {
        let h44 = ParticleBar {
            coarse: Some(index),
            ..ParticleBar::default()
        };
        let smartmi = ParticleBar {
            coarse: Some(index),
            ..gas
        };
        let name = format!("bar_coarse_{index}");
        let plain = particle_scene(&name, &MB3, h44);
        let ionized = particle_scene(&format!("{name}_ionizer"), &VB4, h44);
        let treated = particle_scene(&format!("{name}_plasma_uv"), &MEB1, h44);
        assert_same_panel(&ionized, &particle_scene("4", &MB5, h44));
        // Before the gas index rises, COARSE 39 already drives Auto.
        // It keeps the tie. COARSE 8 yields to the higher gas demand.
        let smartmi = particle_scene("Smartmi", &ZA1, smartmi);
        assert_same_panel(if index == 39 { &plain } else { &gas_demand }, &smartmi);
        v.0.extend([plain, ionized, treated]);
    }

    v.0.extend([
        particle_scene("bar_pm25_20", &MB3, ParticleBar::default()),
        particle_scene(
            "bar_pm10_80_ionizer",
            &MB5,
            ParticleBar {
                pm10: Some(80),
                ..ParticleBar::default()
            },
        ),
        gas_demand,
        particle_scene(
            "bar_tvoc_350",
            &ZA1,
            ParticleBar {
                particle_only_filter: true,
                ..gas
            },
        ),
    ]);
}

fn assert_same_panel(reference: &Scene, other: &Scene) {
    let (a, brightness) = render(reference);
    let (b, actual) = render(other);
    assert_eq!(brightness, actual, "{} vs {}", reference.name, other.name);
    assert!(
        a.bytes() == b.bytes(),
        "{} differs from {}",
        other.name,
        reference.name
    );
}

fn particle_scene(name: &str, board: &'static Product, readings: ParticleBar) -> Scene {
    let mut panel = product::panel(board);
    let settings = product::settings();
    let (mut link, _) = product::session(board, settings);
    link.model_state.coarse = readings.coarse;
    let mut air = Sources::new();
    let at = T0 - 1000;
    air.local(Channel::Pm25, Some(20), at, PM_STALE_MS.get());
    air.local(
        Channel::Coarse,
        readings.coarse.map(i32::from),
        at,
        PM_STALE_MS.get(),
    );
    if readings.voc_index.is_some() {
        air.set_gas_filter(!readings.particle_only_filter);
        air.local_gas(Some(60), None, at);
        binding::demand(&mut air, board, at);
    }
    air.local_gas(readings.voc_index, None, T0);
    binding::demand(&mut air, board, T0);
    if readings.voc_index == Some(350) && !readings.particle_only_filter {
        let demand = air.dominant().expect("Smartmi Auto demand");
        assert_eq!((demand.rpm, demand.ceiling_rpm), (1728, 2150));
        assert_eq!(demand.from_index, readings.coarse != Some(39));
    }
    link.model_state.gas = air.index(T0);
    link.air = Some(air);
    match board.model.hardware() {
        Hardware::Mb5 | Hardware::Vb4 => link.model_state.ionizer = true,
        Hardware::Meb1 => {
            link.model_state.plasma.on = true;
            link.model_state.uv = true;
        }
        Hardware::Mb3 | Hardware::Za1 => {}
    }
    let snapshot = Snapshot {
        pm25: Some(20),
        display_pm10: readings.pm10,
        temp: Some(220),
        rh: Some(450),
        ..Snapshot::default()
    };
    Scene {
        name: name.into(),
        status: panel.status_from_link(T0, &mut link, settings, &snapshot),
        profile: panel.ui().profile(),
        shown: Shown::None,
    }
}

/// Render one scene: (frame, brightness).
fn render(scene: &Scene) -> (Framebuffer, Brightness) {
    let mut ui = Ui::with_profile(scene.profile);
    let mut fb = Framebuffer::new();
    match &scene.shown {
        Shown::None => {}
        Shown::Overlay(o) => ui.show(*o, T0),
        Shown::Qr(p, m, page) => {
            ui.show_qr(p, m, 298, T0).unwrap();
            if *page {
                ui.toggle_qr_page();
            }
        }
        Shown::Window(secs) => ui.show_window(*secs, T0),
        Shown::Boot(ms) => ui.boot(T0 - ms),
        Shown::Identify => ui.identify(10, T0),
    }
    if scene.status.air == Default::default() {
        ui.input(T0);
    }
    let f = ui.render(T0, &scene.status, &mut fb);
    (fb, f.brightness)
}

fn to_gray8(fb: &Framebuffer) -> Vec<u8> {
    let mut v = Vec::new();
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            v.push(fb.get(x, y).unwrap() * 17);
        }
    }
    v
}

fn golden_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../../sim/golden/ui")
}

#[test]
fn every_screen_matches_its_golden() {
    let update = std::env::var_os("UI_GOLDEN_UPDATE").is_some();
    let dir = golden_dir();
    let mut failures = Vec::new();
    for scene in scenes() {
        let (fb, brightness) = render(&scene);
        let name = &scene.name;
        assert_ne!(brightness, Brightness::Off, "{name}: panel dark");
        let pixels = to_gray8(&fb);
        let path = dir.join(format!("{name}.png"));
        if update {
            std::fs::create_dir_all(&dir).unwrap();
            std::fs::write(
                &path,
                png::encode(u32::from(WIDTH), u32::from(HEIGHT), &pixels),
            )
            .unwrap();
            continue;
        }
        let Ok(bytes) = std::fs::read(&path) else {
            failures.push(format!("{name}: no golden"));
            continue;
        };
        let (w, h, golden) =
            png::decode(&bytes).unwrap_or_else(|| panic!("{name}: unreadable golden"));
        assert_eq!((w, h), (u32::from(WIDTH), u32::from(HEIGHT)));
        let diff = golden.iter().zip(&pixels).filter(|(a, b)| a != b).count();
        if diff != 0 {
            failures.push(format!("{name}: {diff} pixels differ"));
        }
    }
    assert!(failures.is_empty(), "{failures:#?}");
}

#[test]
fn the_golden_set_has_no_stray_files() {
    if std::env::var_os("UI_GOLDEN_UPDATE").is_some() {
        return;
    }
    let names: Vec<String> = scenes().iter().map(|s| format!("{}.png", s.name)).collect();
    for entry in std::fs::read_dir(golden_dir()).unwrap() {
        let file = entry.unwrap().file_name().into_string().unwrap();
        assert!(names.contains(&file), "golden {file} has no scene");
    }
}

#[test]
fn png_round_trips() {
    let pixels: Vec<u8> = (0..(128 * 96)).map(|i| (i % 251) as u8).collect();
    let bytes = png::encode(128, 96, &pixels);
    assert_eq!(png::decode(&bytes), Some((128, 96, pixels)));
}
