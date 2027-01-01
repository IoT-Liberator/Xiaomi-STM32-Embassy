// Adapted from IoT-Liberator/CortexSim 72932f29. See CortexSim-LICENSE and CortexSim-NOTICE.
//! Attach fitted responders before enabling the bus wires.
use super::*;
use crate::devices::{filter_tag, gas_sensor, Password};

pub(super) struct Peripherals {
    pub(super) ee: Rc<RefCell<Ee24>>,
    pub(super) rfid: Option<Rc<RefCell<Clrc663>>>,
    pub(super) sht3x: Option<Rc<RefCell<Sht3x>>>,
    pub(super) sht4x: Option<Rc<RefCell<Sht4x>>>,
    pub(super) gas: Option<Rc<RefCell<Sgp30>>>,
    pub(super) dedicated_touch: Option<Rc<RefCell<Touch>>>,
    pub(super) touch: Option<Rc<RefCell<TouchKeys>>>,
}

pub(super) fn attach(
    p: &Product,
    sys: &System,
    opts: &ProductOptions,
) -> Result<Peripherals, String> {
    use purifier_profiles::devices::{CKS05T, EEPROM, RFID, SGP30, SHT3X, SHT4X, TOUCH};
    p.parts.validate()?;
    let chip = p.chip;
    let hub = &sys.p.f4;
    // The model defaults are hypotheses only where the fitted part is unknown.
    let mut memory = Ee24::new();
    if let Some(part) = p.parts.memory(EEPROM)? {
        let capacity = part.capacity.unwrap_or(memory.memory.len());
        let page = part.page_bytes.unwrap_or(memory.page);
        if part.address_bytes != 2
            || !capacity.is_power_of_two()
            || capacity > 65536
            || !page.is_power_of_two()
            || page > capacity
        {
            return Err("unsupported serial EEPROM geometry".into());
        }
        memory.memory.resize(capacity, 0xff);
        memory.page = page;
    }
    if let Some(m) = p.eeprom_marker {
        memory
            .memory
            .get_mut(0x20..0x20 + m.len())
            .ok_or("EEPROM marker exceeds physical capacity")?
            .copy_from_slice(m);
    }
    if let Some(img) = &opts.eeprom {
        memory.load(img);
    }
    let ee = Rc::new(RefCell::new(memory));
    let has_rfid = p.parts.route(RFID)?.is_some();
    if has_rfid && p.reader_reset == NONE {
        return Err("fitted RFID reader has no reset connection".into());
    }
    let rfid =
        (opts.reader && has_rfid).then(|| Rc::new(RefCell::new(Clrc663::new(p.reader_reset))));
    if let (Some(r), true) = (&rfid, opts.filter_tag) {
        r.borrow_mut().tag = Some(filter_tag(SYNTHETIC_TAG_UID, Password::Any));
    }
    let sht3x = p.parts.route(SHT3X)?.is_some().then(|| {
        let mut sensor = Sht3x::new();
        (sensor.temp_deci_c, sensor.rh_permille) = (215, 400);
        Rc::new(RefCell::new(sensor))
    });
    let sht4x = p.parts.route(SHT4X)?.is_some().then(|| {
        let mut sensor = Sht4x::new();
        (sensor.temp_deci_c, sensor.rh_permille) = (220, 478);
        Rc::new(RefCell::new(sensor))
    });
    let gas = p
        .parts
        .route(SGP30)?
        .is_some()
        .then(|| Rc::new(RefCell::new(gas_sensor())));
    let (dedicated_touch, touch) = match p.touch_device {
        Some(TouchDevice::Dedicated { interrupt, .. }) => {
            (Some(Rc::new(RefCell::new(Touch::new(interrupt)))), None)
        }
        Some(TouchDevice::SharedReader { interrupt, .. }) => {
            (None, Some(Rc::new(RefCell::new(TouchKeys::new(interrupt)))))
        }
        None => (None, None),
    };
    {
        let mut buses = hub.i2c_devs.borrow_mut();
        let mut attach = |kind, device| p.parts.attach(&mut buses[..], kind, device);
        attach(EEPROM, ee.clone())?;
        if let Some(reader) = &rfid {
            attach(RFID, reader.clone())?;
        }
        if let Some(sensor) = &sht3x {
            attach(SHT3X, sensor.clone())?;
        }
        if let Some(sensor) = &sht4x {
            attach(SHT4X, sensor.clone())?;
        }
        if let Some(sensor) = &gas {
            attach(SGP30, sensor.clone())?;
        }
        if let Some(keys) = &touch {
            attach(CKS05T, keys.clone())?;
        }
        if let Some(controller) = &dedicated_touch {
            attach(TOUCH, controller.clone())?;
        }
    }
    // The F0 I²C model dispatches through the device list directly.
    // The other controllers additionally sample the physical bus lines.
    for (bus, scl, sda) in p.i2c_pins() {
        let direct = chip.periphs.iter().any(|dev| {
            matches!(dev.model,
                cortexsim_core::chip::Model::F0(cortexsim_core::f0::Kind::I2c {index})
                    if usize::from(index) == bus)
        });
        if !direct {
            hub.i2c_wire(sys, bus, scl, sda);
        }
    }

    Ok(Peripherals {
        ee,
        rfid,
        sht3x,
        sht4x,
        gas,
        dedicated_touch,
        touch,
    })
}
