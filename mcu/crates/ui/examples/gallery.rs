//! Render the animations of the documentation with the 3H input state machine and panel.
//! From mcu/, run `cargo run -p purifier-ui --example gallery -- ../docs/images/3h`.
//! ImageMagick 7 encodes the grayscale frame stream. No device I/O is involved.
use std::io::{self, Write};
use std::path::Path;
use std::process::{Command, Stdio};

use drv_ssd1327::{Framebuffer, HEIGHT, WIDTH};
use purifier_ui::keys::{
    CODE_MS, COMBO_FACTORY_MS, COMBO_PAIR_MS, FILTER_MS, Key, POWER_MS, Panel, RESTART_MS,
    SHORT_MS, SOUND_MS,
};
use purifier_ui::{
    NetUi, Status, Ui,
    screens::{BrightnessView, Functions, ModeView, TempUnit},
    ui::BOOT_MS,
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
        cover_open: false,
        functions: Functions::default(),
        second: None,
        fault: None,
        update: None,
        brightness: BrightnessView::Bright,
        sound: true,
        matter: true,
        original: false,
    }
}

fn encode(path: &Path, frames: &[u8]) -> io::Result<()> {
    let mut command = Command::new("magick");
    command.args(["-size", &format!("{WIDTH}x{HEIGHT}"), "-depth", "8"]);
    // The 16 grays of the panel are kept as they are: no dithering, one palette for all frames.
    command.args(["-delay", "10", "gray:-", "+dither", "+remap", "-loop", "0"]);
    command.args(["-layers", "OptimizeFrame"]);
    let mut child = command.arg(path).stdin(Stdio::piped()).spawn()?;
    child
        .stdin
        .take()
        .ok_or_else(|| io::Error::other("no encoder input"))?
        .write_all(frames)?;
    if !child.wait()?.success() {
        return Err(io::Error::other("could not encode gallery image"));
    }
    // What a viewer shows must be what the firmware draws.
    let decoded = Command::new("magick")
        .arg(path)
        .args(["-coalesce", "-depth", "8", "gray:-"])
        .output()?;
    if !decoded.status.success() || decoded.stdout != frames {
        return Err(io::Error::other("the animation differs from the frames"));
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

    let mut ui = Ui::new();
    let mut frames = Vec::new();
    ui.boot(0);
    for now in (0..BOOT_MS).step_by(100) {
        frame(&mut ui, &status(), now, &mut frames);
    }
    encode(&dir.join("boot.gif"), &frames)?;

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
            original: true,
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
