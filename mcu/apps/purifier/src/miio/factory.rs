//! Factory wire transaction over the buffered UART. The OLED appliance owns
//! the controller. Numeric snapshots are temporary candidates and ACK baselines.
use crate::{
    Appliance, Numeric,
    numeric::{Configuration, Projection},
};
use link_service::Snapshot;
use miot_session::{Frame, Link, Reports};

#[derive(Clone, Copy)]
struct Factory {
    configuration: &'static Configuration,
    filter_use: Option<u32>,
    reset_requested: bool,
    refuses_power: bool,
}

impl Projection for Factory {
    const FACTORY: bool = true;

    fn configuration(&self) -> Configuration {
        *self.configuration
    }
    fn filter_seconds(&self) -> Option<u32> {
        self.filter_use
    }

    fn reset_filter(&mut self) {
        self.filter_use = Some(0);
        self.reset_requested = true;
    }

    fn refuses_power(&self) -> bool {
        self.refuses_power
    }
    fn can_reset_filter(&self) -> bool {
        self.filter_use.is_some()
    }
}

type FactoryWire = Numeric<Factory>;

/// Current interlock and filter authorization from the control pass.
pub struct Inputs {
    /// The physical contact or debounced door is open.
    pub doors_open: bool,
    /// The independent motor executor has latched a fault.
    pub motor_latched: bool,
    /// The controller currently refuses remote starts.
    pub refuses_power: bool,
    /// A readable tag has been confirmed for this closed contact epoch.
    pub current_tag_readable: bool,
}

#[cfg(factory_hal)]
static FACTORY_CONFIGURATION: Configuration = FactoryHal::configuration();

/// One timed Factory session bound to the buffered control pass.
pub struct FactoryHal {
    link: Link,
    reports: Reports<Appliance<FactoryWire>>,
    wire: FactoryWire,
    snapshot: Snapshot,
    previous_power: bool,
}

impl FactoryHal {
    #[cfg(factory_hal)]
    const fn configuration() -> Configuration {
        use purifier_profiles::{
            catalogue::{Protocol, Ui},
            numeric::Session,
        };
        let product = crate::model::MODEL.product();
        let Protocol::Numeric(Session::Factory(protocol)) = product.protocol else {
            panic!("Factory HAL requires the Factory product protocol");
        };
        let brightness_limit = match product.ui {
            Ui::Oled(_) => Some(purifier_core::BRIGHTNESS_MAX),
            _ => None,
        };
        Configuration {
            protocol,
            brightness_limit,
            speeds: product.motor,
            filter_lifetime: product.filter_lifetime,
            has_climate: product.board.climate_sensor().is_some(),
        }
    }

    /// Initialize only the compiled factory session.
    #[cfg(factory_hal)]
    pub fn for_selected_product(app: &Appliance) -> Self {
        Self::configured(app, &FACTORY_CONFIGURATION)
    }

    #[cfg(any(factory_hal, test))]
    fn configured(app: &Appliance, config: &'static Configuration) -> Self {
        let wire = Numeric::initial(
            Factory {
                configuration: config,
                filter_use: None,
                reset_requested: false,
                refuses_power: false,
            },
            1,
        );
        let unit = Appliance {
            ctl: app.ctl.clone(),
            io: wire,
        };
        Self {
            link: unit.radio_link(),
            reports: Reports::new(&unit),
            wire: unit.io,
            snapshot: Snapshot::default(),
            previous_power: app.settings().power,
        }
    }

    /// Abandon an incomplete UART record after a receive error.
    pub fn receive_error(&mut self) {
        self.link.receive_error();
    }

    /// Publish the completed control pass for the next radio visit.
    pub fn set_snapshot(&mut self, snapshot: Snapshot) {
        self.snapshot = snapshot;
    }

    /// Factory display enable is separate from brightness settings.
    pub fn display_enabled(&self) -> bool {
        self.wire.panel.display_enabled
    }

    /// Project the selected factory temperature unit to the panel.
    pub fn fahrenheit(&self) -> bool {
        self.wire.panel.temperature_unit == 2
    }

    /// Apply one command or idle step, then return the consumed prefix and the reply.
    pub fn service(
        &mut self,
        now: u64,
        app: &mut Appliance,
        inputs: Inputs,
        input: &[u8],
    ) -> (usize, Option<Frame>) {
        let mut unit = self.project(now, app, inputs);
        let mut used = 0;
        let mut frame = None;
        if input.is_empty() {
            frame = self.reports.poll(&mut self.link, now, &mut unit);
        } else {
            for &byte in input {
                used += 1;
                frame = self.reports.receive(&mut self.link, byte, now, &mut unit);
                if frame.is_some() {
                    break;
                }
            }
        }

        if core::mem::take(&mut unit.io.binding.reset_requested) {
            app.reset_filter();
        }
        if unit.io.panel.temperature_unit_requested {
            let state = &mut app.io.link.model_state;
            state.fahrenheit = unit.io.panel.temperature_unit == 2;
            state.unit_unset = false;
        }
        app.ctl = unit.ctl;
        self.previous_power = app.settings().power;
        self.wire = unit.io;
        (used, frame)
    }
    fn project(&self, now: u64, app: &Appliance, inputs: Inputs) -> Appliance<FactoryWire> {
        let snapshot = self.snapshot;
        let mut unit = Appliance {
            ctl: app.ctl.clone(),
            io: self.wire.clone(),
        };
        // The temporary radio snapshot reads the buffered preference on
        // every visit, including when a verified EEPROM restore just finished.
        let state = &app.io.link.model_state;
        unit.io.panel.temperature_unit = 1 + u8::from(state.fahrenheit);
        unit.io.panel.temperature_unit_requested = false;
        unit.io.binding.refuses_power = inputs.refuses_power || inputs.motor_latched;
        unit.advance_telemetry(now);
        unit.contact(inputs.doors_open);
        if inputs.motor_latched && !unit.motor_latched() {
            unit.stall();
        }
        unit.io.motor.stalled = inputs.motor_latched;
        unit.io.motor.backoff = snapshot.stall_backoff;
        unit.io.storage_fault = snapshot.nvm_fault;
        // Project authoritative fresh samples only. This snapshot never
        // enters Auto, the sensor driver or the motor executor.
        unit.io.sensors.pm = app
            .io
            .latest
            .filter(|sample| sample.fresh(now))
            .map(|sample| (sample.at_ms, sample.sample.pm25));
        unit.io.sensors.particles = snapshot.particles;
        unit.io.sensors.climate = snapshot.temp.zip(snapshot.rh.map(|rh| (rh / 10) as u8));
        if let Some((at, _)) = app.io.climate {
            unit.io.sensors.last_climate_ms = at;
        }
        unit.io.telemetry.rpm = snapshot.motor.map_or(0, |motor| motor.rpm);
        let use_s = app.standalone_filter_use().or_else(|| {
            if inputs.current_tag_readable && !inputs.doors_open {
                app.factory_filter_use()
            } else {
                None
            }
        });
        unit.io.binding.filter_use = use_s;
        // Power may have changed through the local keys or boot restore.
        if self.previous_power != unit.settings().power {
            unit.schedule_power_report(unit.settings().power);
        }

        unit
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use miot_session::{Properties, Value, code};
    use purifier_profiles::{
        Target,
        catalogue::Protocol,
        numeric::{Session, address},
    };

    const fn test_config(id: &str) -> Configuration {
        let product = Target::selected(id).unwrap().product();
        let Protocol::Numeric(Session::Factory(protocol)) = product.protocol else {
            panic!("test requires the factory radio contract");
        };
        Configuration {
            protocol,
            brightness_limit: Some(purifier_core::BRIGHTNESS_MAX),
            speeds: product.motor,
            filter_lifetime: product.filter_lifetime,
            has_climate: product.board.climate_sensor().is_some(),
        }
    }

    static DIRECT: Configuration = test_config("mb4");
    static INDEXED: Configuration = test_config("rmb1");
    const CLOSED: Inputs = Inputs {
        doors_open: false,
        motor_latched: false,
        refuses_power: false,
        current_tag_readable: true,
    };
    const OLD: [u8; 7] = [1; 7];
    const NEW: [u8; 7] = [2; 7];

    fn appliance() -> Appliance {
        Appliance::new(
            purifier_profiles::Model::Mb3.expect_buffered(),
            link_service::Identity::default(),
            0,
        )
    }

    fn expect_unavailable(wire: &Appliance<FactoryWire>, fields: &[(u16, u16)]) {
        for &(s, p) in fields {
            assert_eq!(wire.read_numeric(s, p), Err(code::FAILED), "{s}:{p}");
        }
    }

    #[test]
    fn idle_factory_keeps_the_restored_temperature_unit_until_an_accepted_write() {
        use purifier_profiles::storage::Preference;

        let mut app = appliance();
        let mut bridge = FactoryHal::configured(&app, &INDEXED);
        app.io.link.model_state.unit_unset = true;
        assert!(app.can_restore_preference(Preference::TemperatureUnit));
        assert!(app.apply_preference(Preference::TemperatureUnit, 2));

        bridge.link = Link::new(bridge.project(0, &app, CLOSED).identity());
        assert!(
            bridge
                .service(0, &mut app, CLOSED, b"")
                .1
                .unwrap()
                .as_bytes()
                .starts_with(b"model ")
        );
        for _ in 0..3 {
            assert!(bridge.service(0, &mut app, CLOSED, b"ok\r").1.is_some());
        }
        bridge.service(0, &mut app, CLOSED, b"offline\r");
        assert!(bridge.fahrenheit());
        assert_eq!(app.preference(Preference::TemperatureUnit), Some(2));

        let now = 200;
        assert_eq!(
            bridge
                .service(now, &mut app, CLOSED, b"")
                .1
                .unwrap()
                .as_bytes(),
            b"get_down\r"
        );
        let (_, reply) = bridge.service(now, &mut app, CLOSED, b"down set_properties 14 1 1\r");
        assert_eq!(reply.unwrap().as_bytes(), b"result 14 1 0\r");
        assert!(!bridge.fahrenheit());
        assert_eq!(app.preference(Preference::TemperatureUnit), Some(1));
        assert!(!app.can_restore_preference(Preference::TemperatureUnit));
    }

    #[test]
    fn direct_factory_never_serializes_unavailable_wear_as_elapsed_hours() {
        let mut app = appliance();
        let bridge = FactoryHal::configured(&app, &DIRECT);
        let fields = [address::FILTER_LIFE, address::FILTER_HOURS];
        expect_unavailable(&bridge.project(0, &app, CLOSED), &fields);

        app.tag_read(OLD, 3600);
        let wire = bridge.project(1, &app, CLOSED);
        assert_eq!(wire.read_numeric(4, 3), Ok(Value::Int(1)));

        app.tag_missing();
        expect_unavailable(&bridge.project(2, &app, CLOSED), &fields);
        app.tag_read(NEW, 0);
        let wire = bridge.project(3, &app, CLOSED);
        assert_eq!(wire.read_numeric(4, 3), Ok(Value::Int(0)));
        assert_eq!(wire.read_numeric(4, 1), Ok(Value::Int(100)));
    }

    #[test]
    fn indexed_factory_projects_only_the_readable_tag_in_the_closed_epoch() {
        let mut app = appliance();
        let bridge = FactoryHal::configured(&app, &INDEXED);
        let fields = [
            address::FILTER_LIFE,
            address::FILTER_HOURS,
            address::FILTER_DAYS,
        ];

        app.restore_filter_mirror(None, u32::MAX, false);
        expect_unavailable(&bridge.project(0, &app, CLOSED), &fields);
        app.restore_filter_mirror(Some(OLD), 172_800, true);
        expect_unavailable(&bridge.project(0, &app, CLOSED), &fields);

        app.restore_filter_mirror(Some(OLD), 172_800, false);
        let mut wire = bridge.project(0, &app, CLOSED);
        expect_unavailable(&wire, &fields);
        assert_eq!(wire.action(4, 1), Err(code::FAILED));

        app.tag_read(OLD, 172_800);
        let mut wire = bridge.project(1, &app, CLOSED);
        assert_eq!(wire.read_numeric(4, 3), Ok(Value::Int(2)));
        assert_eq!(wire.read_numeric(4, 4), Ok(Value::Int(289)));
        assert_eq!(wire.action(4, 1), Ok(()));

        let mut wire = bridge.project(
            2,
            &app,
            Inputs {
                current_tag_readable: false,
                ..CLOSED
            },
        );
        expect_unavailable(&wire, &fields);
        assert_eq!(wire.action(4, 1), Err(code::FAILED));

        let mut wire = bridge.project(
            3,
            &app,
            Inputs {
                doors_open: true,
                ..CLOSED
            },
        );
        expect_unavailable(&wire, &fields);
        assert_eq!(wire.action(4, 1), Err(code::FAILED));
        app.invalidate_filter_tag();
        expect_unavailable(&bridge.project(4, &app, CLOSED), &fields);

        app.tag_read(NEW, u32::MAX);
        expect_unavailable(&bridge.project(5, &app, CLOSED), &fields);
        app.tag_read(NEW, 86_400);
        let wire = bridge.project(6, &app, CLOSED);
        assert_eq!(wire.read_numeric(4, 3), Ok(Value::Int(1)));
        assert_eq!(wire.read_numeric(4, 4), Ok(Value::Int(290)));
        assert_eq!(app.filter_use(), 86_400);
    }
}
