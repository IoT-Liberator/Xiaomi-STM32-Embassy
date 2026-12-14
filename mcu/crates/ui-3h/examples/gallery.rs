//! Render documentation examples with the 3H input state machine and panel.
//! From mcu/, run `cargo run -p ui-3h --example gallery -- ../docs/images/3h`.
//! ImageMagick 7 encodes the grayscale frame stream. No device I/O is involved.
use std::io::{self, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use drv_ssd1327::{Framebuffer, HEIGHT, WIDTH};
use ui_3h::{
    NetUi, Note, Overlay, Status, Ui,
    input::{
        CODE_MS, COMBO_FACTORY_MS, COMBO_PAIR_MS, FILTER_MS, Key, POWER_MS, Panel, RESTART_MS,
        SHORT_MS, SOUND_MS,
    },
    screens::{BrightnessView, ModeView, TempUnit},
};

fn status() -> Status {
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
        fault: None,
        update: None,
        brightness: BrightnessView::Bright,
        sound: true,
        matter: true,
    }
}

fn encode(path: &Path, frames: &[u8]) -> io::Result<()> {
    let mut command = Command::new("magick");
    command.args(["-size", &format!("{WIDTH}x{HEIGHT}"), "-depth", "8"]);
    if path.extension().is_some_and(|ext| ext == "gif") {
        command.args([
            "-delay", "10", "gray:-", "-loop", "0", "-layers", "Optimize",
        ]);
    } else {
        command.args(["gray:-", "-strip"]);
    }
    let mut child = command.arg(path).stdin(Stdio::piped()).spawn()?;
    child
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("no encoder input"))?
        .write_all(frames)?;
    if !child.wait()?.success() {
        return Err(io::Error::other("could not encode gallery image"));
    }
    Ok(())
}

fn frame(ui: &mut Ui, st: &Status, now: u64, out: &mut Vec<u8>) {
    let mut fb = Framebuffer::new();
    ui.render(now, st, &mut fb);
    for y in 0..HEIGHT {
        for x in 0..WIDTH {
            out.push(fb.get(x, y).unwrap_or_default() * 17);
        }
    }
}

fn hold(path: &Path, st: Status, keys: &[Key], first: u64, last: u64) -> io::Result<()> {
    let mut ui = Ui::new();
    let mut panel = Panel::new();
    let mut frames = Vec::new();
    for &key in keys {
        panel.key(key, true, 0, &st, &mut ui);
    }
    // Record a held gesture. Discard effects so that even a full countdown
    // can never request a reset or change any settings outside the example.
    for now in (0..=last).step_by(100) {
        panel.tick(now, &st, &mut ui);
        if now >= first {
            frame(&mut ui, &st, now, &mut frames);
        }
    }
    encode(path, &frames)
}

fn main() -> io::Result<()> {
    let dir = std::env::args_os()
        .nth(1)
        .ok_or_else(|| io::Error::other("supply the output directory"))?;
    let dir = Path::new(&dir);
    std::fs::create_dir_all(dir)?;

    for level in 1..=3 {
        let mode = ModeView::Level(level);
        let mut ui = Ui::new();
        let mut pixels = Vec::new();
        let st = Status { mode, ..status() };
        ui.input(0);
        if level != 2 {
            // Level 2 already has a reference frame in the golden test.
            frame(&mut ui, &st, 0, &mut pixels);
            encode(&dir.join(format!("level-{level}.png")), &pixels)?;
            pixels.clear();
        }
        ui.show(Overlay::ModeList(mode), 0);
        frame(&mut ui, &st, 0, &mut pixels);
        encode(&dir.join(format!("select-level-{level}.png")), &pixels)?;
    }
    for percent in [7, 0] {
        let mut ui = Ui::new();
        let mut pixels = Vec::new();
        ui.show(Overlay::Note(Note::FilterLife(percent)), 0);
        frame(&mut ui, &status(), 0, &mut pixels);
        encode(&dir.join(format!("filter-{percent}.png")), &pixels)?;
    }

    // Deliberately encode plain text, never an onboarding payload.
    let mut ui = Ui::new();
    ui.show_qr("0000 0000 000", "00000000000", 300, 0)
        .map_err(|_| io::Error::other("invalid demonstration code"))?;
    for name in ["pairing.png", "manual.png"] {
        let mut pixels = Vec::new();
        frame(&mut ui, &status(), 0, &mut pixels);
        encode(&dir.join(name), &pixels)?;
        ui.toggle_qr_page();
    }

    use Key::{Back, Touch};
    let both = &[Touch, Back];
    hold(
        &dir.join("factory-reset.gif"),
        status(),
        both,
        0,
        COMBO_FACTORY_MS + 900,
    )?;
    hold(
        &dir.join("network-reset.gif"),
        Status {
            matter: false,
            ..status()
        },
        both,
        0,
        COMBO_PAIR_MS - 100,
    )?;
    hold(
        &dir.join("power.gif"),
        status(),
        &[Touch],
        SHORT_MS,
        POWER_MS + 500,
    )?;
    hold(
        &dir.join("sound.gif"),
        status(),
        &[Back],
        SHORT_MS,
        SOUND_MS + 500,
    )?;
    hold(
        &dir.join("matter-code.gif"),
        status(),
        &[Back],
        SHORT_MS,
        CODE_MS + 900,
    )?;
    hold(
        &dir.join("filter-reset.gif"),
        Status {
            door_open: true,
            ..status()
        },
        &[Back],
        SHORT_MS,
        FILTER_MS + 500,
    )?;
    hold(
        &dir.join("fan-restart.gif"),
        Status {
            fault: Some(1),
            ..status()
        },
        &[Touch],
        SHORT_MS,
        RESTART_MS + 500,
    )
}
