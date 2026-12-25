//! The main loop of the 3H: the parts of the others around its own appliance.
use crate::{health, model, ms, note, storage::Probe};
use app_purifier::three::{Three, nv};
use display_core::{Brightness, Framebuffer, Interface, Panel, Window};
use drv_ee24::Ee24;
use drv_sht3x::Sht3x;
use drv_ssd1327::Ssd1327;
use embassy_time::Timer;
use embedded_hal_async::i2c::I2c;
use link_service::{Identity, LINE_OUT};
use panel_service::{KeyInput, Screen};
use purifier_core::button::Press;
use purifier_ports::{Oled, Ports};
use ui_3h::{Edge, Ui, input::Key};

const EEPROM: Ee24 = match Ee24::new(eeprom_3h::I2C_ADDRESS, eeprom_3h::SIZE) {
    Some(device) => device,
    None => panic!("EEPROM"),
};

/// Tries to read the memory, and the pause between two.
const LOADS: u8 = 3;
const RETRY_MS: u64 = 100;
/// Chunks of the memory in one pass, about 2 ms each.
const CHUNKS: usize = 4;
/// Time between two pictures, and while a gesture is under way.
const FRAME_MS: u64 = 100;
const GESTURE_MS: u64 = 50;

/// The memory at the start is read in pieces, so that the host has its answers meanwhile.
struct Load {
    image: [u8; nv::LEN],
    /// Next chunk, and whether this is the second time.
    at: usize,
    again: bool,
    tries: u8,
    due: u64,
}

impl Load {
    const fn new() -> Self {
        Self {
            image: [0; nv::LEN],
            at: 0,
            again: false,
            tries: 0,
            due: 0,
        }
    }

    /// Go on. True: it is over, and the image is the memory's or there is none.
    async fn pass(&mut self, ports: &mut Ports, now: u64) -> bool {
        if now < self.due {
            return false;
        }
        for _ in 0..CHUNKS {
            let Some(address) = nv::chunk(self.at) else {
                if self.again {
                    return true;
                }
                (self.at, self.again) = (0, true);
                return false;
            };
            let mut bytes = [0; nv::CHUNK];
            let read = EEPROM
                .read(ports.storage(), address.into(), &mut bytes)
                .await;
            let place = &mut self.image[self.at..self.at + nv::CHUNK];
            if read.is_err() || self.again && *place != bytes {
                self.tries += 1;
                (self.at, self.again) = (0, false);
                self.due = now.saturating_add(RETRY_MS);
                return self.tries >= LOADS;
            }
            place.copy_from_slice(&bytes);
            self.at += nv::CHUNK;
        }
        false
    }

    fn image(&self) -> Option<&[u8; nv::LEN]> {
        (self.tries < LOADS).then_some(&self.image)
    }
}

/// One word goes out, and is read back after the time that the memory needs for it.
#[derive(Default)]
struct Save(Option<(usize, u16, u64)>);

impl Save {
    async fn pass(&mut self, ports: &mut Ports, app: &mut Three, now: u64) {
        if let Some((index, address, due)) = self.0 {
            let mut word = [0; 4];
            if now >= due
                && EEPROM
                    .read(ports.storage(), address.into(), &mut word)
                    .await
                    .is_ok()
            {
                app.words.confirm(index, u32::from_le_bytes(word));
                self.0 = None;
            }
        } else if let Some((index, address, value)) = app.words.due() {
            // Even a reported failure can leave some bytes programmed. What is there
            // decides.
            let _ = EEPROM
                .write_page(ports.storage(), address.into(), &value.to_le_bytes())
                .await;
            self.0 = Some((index, address, ms().saturating_add(6)));
        }
    }
}

/// Touch key and button on the back.
struct Keys {
    touch: KeyInput<Key>,
    back: KeyInput<Key>,
    /// The touch controller signalled, or the key is held: when to read it.
    read: Option<u64>,
    first: bool,
}

impl Keys {
    async fn pass(&mut self, ports: &mut Ports, now: u64) -> [Option<Edge<Key>>; 2] {
        let mask = ports.buttons();
        let (back, press) = self.back.sample(now, mask & 2 != 0);
        match press {
            Some(Press::Short) => defmt::info!("button: short"),
            Some(Press::Long) => defmt::info!("button: long"),
            None => {}
        }
        if mask & 1 != 0 {
            self.read = Some(self.read.map_or(now, |at| at.min(now)));
        }
        let mut edges = [back, None];
        if self.first || self.read.is_some_and(|at| now >= at) {
            self.first = false;
            let mut status = [0];
            let answer = ports
                .touch()
                .write_read(
                    board_3h::TOUCH_ADDR,
                    &[board_3h::TOUCH_STATUS_REG],
                    &mut status,
                )
                .await;
            let down = answer.is_ok() && status[0] & 1 != 0;
            // An absent controller must not keep its bus busy through a floating line.
            self.read = match answer {
                Err(_) => (mask & 1 != 0).then(|| now.saturating_add(1000)),
                Ok(()) => down.then_some(now.saturating_add(board_3h::TOUCH_POLL_MS)),
            };
            let (edge, press) = self.touch.sample(now, down);
            match press {
                Some(Press::Short) => defmt::info!("touch: short"),
                Some(Press::Long) => defmt::info!("touch: long"),
                None => {}
            }
            edges[1] = edge;
        }
        edges
    }
}

/// The panel for one transfer. The brightness is kept beside it.
struct Display<'a> {
    oled: &'a mut Oled,
    brightness: &'a mut Option<Brightness>,
}

impl Panel for Display<'_> {
    type Error = <Oled as Interface>::Error;
    async fn initialize(&mut self, _: &mut Framebuffer) -> Result<(), Self::Error> {
        *self.brightness = None;
        Ssd1327::new(&mut *self.oled).init().await
    }
    async fn flush_window(&mut self, frame: &Framebuffer, area: Window) -> Result<(), Self::Error> {
        Ssd1327::new(&mut *self.oled)
            .flush_window(frame, area)
            .await
    }
    async fn set_brightness(&mut self, level: Brightness) -> Result<(), Self::Error> {
        if *self.brightness != Some(level) {
            *self.brightness = None;
            Ssd1327::new(&mut *self.oled).set_brightness(level).await?;
            *self.brightness = Some(level);
        }
        Ok(())
    }
}

pub(super) async fn run(mut ports: Ports, identity: Identity, cause: u8) -> ! {
    let mut app = Three::new(identity, ms(), purifier_ports::start::was_latched());
    app.link.set_reboot_cause(cause);
    let mut load = Some(Load::new());
    let mut save = Save::default();
    let mut reader = Probe::new();
    let mut climate = Sht3x::default();
    let mut climate_failing = false;
    let mut keys = Keys {
        touch: KeyInput::new(Key::Touch, board_3h::TOUCH),
        back: KeyInput::new(Key::Back, board_3h::BUTTON),
        read: None,
        first: true,
    };
    ports.oled_reset(true);
    Timer::after_millis(board_3h::OLED_RESET_MS).await;
    ports.oled_reset(false);
    Timer::after_millis(board_3h::OLED_RESET_WAIT_MS).await;
    let mut screen = Screen::new(Ui::new());
    screen.ui.boot(ms());
    let mut brightness = None;
    let mut tx = [0; LINE_OUT];
    let mut next_climate = 0;
    let mut next_frame = 0;
    let mut health = health::Health::new();
    loop {
        let now = ms();
        health.pass(now, app.link.host_acknowledged());
        note::step(note::INPUT);
        // Drain a bounded chunk from each buffer even on a permanently busy link.
        for _ in 0..128 {
            let Some(b) = ports.uart_read() else { break };
            app.receive(now, &[b]);
        }
        for _ in 0..64 {
            let Some(b) = ports.pm_read() else { break };
            app.particle_byte(now, b);
        }
        note::step(note::KEYS);
        let edges = keys.pass(&mut ports, now).await;
        note::step(note::CONTROL);
        let decision = app.step(now, ports.interlocks(), ports.pulses());
        ports.drive(decision.speed);
        purifier_ports::start::note_latch(app.latched());
        ports.sensor(decision.outputs.sensor);
        ports.lights(decision.outputs.lights);
        if let Some(bytes) = decision.outputs.ask {
            ports.pm_write(&bytes);
        }
        if let Some(tone) = decision.outputs.tone {
            ports.tone(tone.notes(app_purifier::voice(model())));
        }
        if app.link.handover_due(now) {
            purifier_ports::loader::enter();
        }
        note::step(note::DISPLAY);
        let pressed = edges.iter().any(Option::is_some);
        if pressed || now >= next_frame {
            let status = app.panel(
                now,
                &decision.snapshot,
                edges.into_iter().flatten(),
                &mut screen.ui,
            );
            let mut display = Display {
                oled: &mut ports.oled,
                brightness: &mut brightness,
            };
            let _ = screen
                .tick(&mut display, Some(&status), || now, 1000, |_, _, _| {})
                .await;
            next_frame = ms().saturating_add(if app.busy() { GESTURE_MS } else { FRAME_MS });
        }
        ports.step_done();
        note::step(note::HOST);
        let settings = app.ctl.settings();
        if let Some(line) = app.link.poll_tx(ms(), settings, decision.snapshot, &mut tx) {
            ports.uart_write(line);
        }
        ports.step_done();
        note::step(note::STORAGE);
        if let Some(loading) = &mut load {
            if loading.pass(&mut ports, now).await {
                app.restore(loading.image());
                load = None;
            }
        } else if !reader.pass(&mut ports, &mut app, now).await {
            save.pass(&mut ports, &mut app, now).await;
        }
        ports.step_done();
        note::step(note::CLIMATE);
        if now >= next_climate {
            let step = climate.step(ports.storage()).await;
            // From the end of a step: the sensor measures once in this time and does not
            // answer a moment too early.
            next_climate = ms().saturating_add(board_3h::TH_POLL_MS.into());
            match step {
                Ok(Some(reading)) => {
                    climate_failing = false;
                    app.climate(ms(), reading);
                }
                Ok(None) => {}
                Err(drv_sht3x::Error::Bus(_)) => {
                    // Counted once until it works again: an absent sensor does not wear
                    // the memory.
                    if !core::mem::replace(&mut climate_failing, true) {
                        app.bus_failed();
                    }
                }
                Err(_) => {}
            }
        }
        ports.step_done();
        note::step(note::IDLE);
        Timer::after_millis(5).await;
    }
}
