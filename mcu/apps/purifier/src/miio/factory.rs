//! Factory wire transaction over the buffered UART. The OLED appliance owns
//! the controller. Numeric snapshots are temporary candidates and ACK baselines.
use crate::{
    Appliance, Numeric,
    numeric::{Configuration, Projection},
};
use link_service::{FactoryProperties, Snapshot};
use miio_device::{PropertyWrite, WireValue, WrittenValue, range};
use miot_session::{Frame, Link, Properties, Reports, Value, code, session::Endpoint};
use purifier_core::filter::Lifetime;

#[derive(Clone, Copy)]
struct Factory {
    configuration: &'static Configuration,
    filter: Option<(u32, Lifetime)>,
    reset_requested: bool,
    refuses_power: bool,
}

impl Projection for Factory {
    const FACTORY: bool = true;

    fn configuration(&self) -> Configuration {
        let mut config = *self.configuration;
        if let Some((_, lifetime)) = self.filter {
            config.filter_lifetime = lifetime;
        }
        config
    }
    fn filter_seconds(&self) -> Option<u32> {
        self.filter.map(|(seconds, _)| seconds)
    }

    fn reset_filter(&mut self) {
        if let Some((seconds, _)) = &mut self.filter {
            *seconds = 0;
            self.reset_requested = true;
        }
    }

    fn refuses_power(&self) -> bool {
        self.refuses_power
    }
    fn can_reset_filter(&self) -> bool {
        self.filter.is_some()
    }
}

type FactoryWire = Numeric<Factory>;

impl FactoryProperties for Appliance<FactoryWire> {
    fn controller(&mut self) -> &mut purifier_core::Controller {
        &mut self.ctl
    }

    fn read(&self, siid: u16, piid: u16) -> Result<WireValue, i32> {
        match self.read_numeric(siid, piid)? {
            Value::Bool(v) => Ok(WireValue::Bool(v)),
            Value::Int(v) => Ok(WireValue::Int(v)),
            Value::DecimalTenths(v) => Ok(WireValue::Deci(v)),
            Value::Text(v) => Ok(WireValue::Word(v)),
            Value::Identity(v) => Ok(WireValue::Identity(v)),
            Value::Curve(v, _) => Ok(WireValue::Csv(v.fields())),
            Value::Unsupported => Err(code::UNKNOWN),
        }
    }

    fn write(&mut self, item: PropertyWrite, text: Option<&[u8]>) -> i32 {
        let value = match item.value {
            WrittenValue::Bool(v) => Value::Bool(v),
            WrittenValue::Int(v) => Value::Int(v),
            WrittenValue::Text | WrittenValue::Unsupported => Value::Unsupported,
        };
        let result = if let Some(text) = text {
            self.write_text(item.siid, item.piid, text)
        } else {
            self.write_numeric(item.siid, item.piid, value)
        };
        result.err().unwrap_or(code::OK)
    }

    fn domain(&self, query: range::Query) -> Result<range::Domain, i32> {
        self.factory_oem_domain(query)
    }
}

/// Current interlock and filter authorization from the control pass.
#[derive(Clone, Copy)]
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
            temperature_c: product.factory_temperature_c(),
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
                filter: None,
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
    pub fn receive_error(&mut self, app: &mut Appliance) {
        self.link.receive_error();
        app.io.link.receive_error();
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

    // A closing CR or report slot may cross a sensor deadline since the
    // preceding control pass. Withdraw only stale measurements. Retain the
    // sensor identity and use the same fault policy as the control loop.
    fn age_snapshot(&mut self, now: u64, app: &mut Appliance) {
        let (pm_silent, th_silent) = app
            .io
            .buffered
            .sensor_silence(purifier_core::Instant::from_millis(now));
        if pm_silent {
            self.snapshot.particles = self.snapshot.particles.stale();
            app.io.link.model_state.coarse = None;
        }
        if th_silent {
            self.snapshot.temp = None;
            self.snapshot.rh = None;
        }
        self.snapshot.pm_fault = app.io.sensor.fault(pm_silent, now);
        self.snapshot.th_fault = th_silent;
    }

    /// Apply one command or idle step, then return the consumed prefix and the reply.
    pub fn service(
        &mut self,
        now: u64,
        app: &mut Appliance,
        inputs: Inputs,
        input: &[u8],
    ) -> (usize, Option<Frame>) {
        self.age_snapshot(now, app);
        let mut unit = self.project(now, app, inputs);
        let link = &mut app.io.link;
        link.observe_interlocks(inputs.doors_open, inputs.motor_latched);
        link.observe_filter_tag(inputs.doors_open, inputs.current_tag_readable);
        link.factory_peer(now, false);
        let snapshot = self.snapshot;
        let mut used = 0;
        let mut frame = None;
        if input.is_empty() {
            frame = self.reports.poll(&mut self.link, now, &mut unit);
            if frame.is_none() && link.extended() {
                frame = self.link.offer_delegated(now, || {
                    Frame::write_bounded(|out| {
                        link.factory_notice(now, unit.settings(), snapshot, out)
                    })
                });
            }
        } else {
            for &byte in input {
                used += 1;
                if self.link.awaiting_delegated(now) {
                    link.factory_notice_input(now, core::slice::from_ref(&byte));
                }
                let polling = self.link.awaiting_downlink(now);
                frame = self.reports.receive_with(
                    &mut self.link,
                    byte,
                    now,
                    &mut unit,
                    |id, unit, line, command| {
                        Frame::write_bounded(|out| {
                            link.factory_extension(
                                now,
                                line.as_bytes(),
                                unit.settings(),
                                snapshot,
                                unit,
                                out,
                            )
                        })
                        .or_else(|| id.respond(unit, line, command))
                    },
                );
                if polling && !self.link.awaiting_downlink(now) {
                    link.factory_peer(now, true);
                }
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
        unit.io.sensors.climate = snapshot
            .temp
            .zip(snapshot.rh)
            .map(|(temp, rh)| purifier_profiles::numeric::factory_climate(temp, rh));
        if let Some((at, _)) = app.io.climate {
            unit.io.sensors.last_climate_ms = at;
        }
        unit.io.telemetry.rpm = snapshot.motor.map_or(0, |motor| motor.rpm);
        // The tag account may have restored a lifetime from EEPROM after
        // UART startup. Capture that rating with its authorized counter.
        unit.io.binding.filter = if let Some(seconds) = app.standalone_filter_use() {
            Some((seconds, self.wire.binding.configuration.filter_lifetime))
        } else if inputs.current_tag_readable && !inputs.doors_open {
            app.factory_filter_use()
        } else {
            None
        };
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
            temperature_c: product.factory_temperature_c(),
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

    // Match runtime/control.rs and runtime/radio/timed.rs. Radio dispatch
    // precedes acquisition and control. Only finish publishes the new snapshot.
    fn pass(bridge: &mut FactoryHal, app: &mut Appliance, now: u64, input: &[u8]) -> Option<Frame> {
        let (used, frame) = bridge.service(now, app, CLOSED, input);
        assert_eq!(used, input.len());
        bridge.set_snapshot(app.control(now, 0, Default::default()).snapshot);
        frame
    }

    fn armed(reading: drv_pms::Reading) -> (FactoryHal, Appliance) {
        let mut app = appliance();
        let mut bridge = FactoryHal::configured(&app, &INDEXED);
        bridge.link = Link::new(bridge.project(0, &app, CLOSED).identity());
        app.restore(None);
        app.particle_batch(0, &drv_pms::encode(reading));
        app.climate(
            0,
            product_inputs::Reading {
                temp_decic: 235,
                rh_permille: 478,
            },
        );
        bridge.set_snapshot(app.control(0, 0, Default::default()).snapshot);
        pass(&mut bridge, &mut app, 4500, b"");
        for _ in 0..3 {
            pass(&mut bridge, &mut app, 4500, b"ok\r");
        }
        pass(&mut bridge, &mut app, 4500, b"offline\r");
        let poll = pass(&mut bridge, &mut app, 4700, b"").unwrap();
        assert_eq!(poll.as_bytes(), b"get_down\r");
        let probe = pass(&mut bridge, &mut app, 4700, b"down get_properties 91 1\r").unwrap();
        assert_eq!(probe.as_bytes(), b"result 91 1 0 1\r");
        (bridge, app)
    }

    fn at_expiry(reading: drv_pms::Reading, command: &[u8], now: u64) -> Frame {
        let (mut bridge, mut app) = armed(reading);
        pass(&mut bridge, &mut app, 4700, b"ok\r");
        let poll = pass(&mut bridge, &mut app, 4900, b"").unwrap();
        assert_eq!(poll.as_bytes(), b"get_down\r");
        assert!(pass(&mut bridge, &mut app, 4998, command).is_none());
        pass(&mut bridge, &mut app, now, b"\r").unwrap()
    }

    #[test]
    fn delegated_notice_ages_the_last_sample_before_control_runs() {
        for (now, prefix) in [
            (4999, "properties_changed 91 3 0 91 10 0 91 11 0 91 30 "),
            (5000, "properties_changed 91 3 12 91 30 "),
        ] {
            let (mut bridge, mut app) = armed(drv_pms::Reading::new(drv_pms::Kind::H42, 0));
            pass(&mut bridge, &mut app, 4998, b"ok\r");
            let notice = pass(&mut bridge, &mut app, now, b"").unwrap();
            let text = core::str::from_utf8(notice.as_bytes()).unwrap();
            assert!(text.starts_with(prefix), "{now} ms: {text}");
        }
    }

    #[test]
    fn closing_cr_ages_the_previous_control_pass_before_a_mixed_get() {
        let command = b"down get_properties 3 4 91 2 91 10 91 11 91 12 91 14 3 7 3 1 91 3";
        let sample = drv_pms::Reading::new(drv_pms::Kind::H42, 0);
        assert_eq!(
            at_expiry(sample, command, 4999).as_bytes(),
            b"result 3 4 0 0 91 2 0 4079 91 10 0 0 91 11 0 0 91 12 0 0 91 14 0 \"H42\" 3 7 0 23 3 1 0 47 91 3 0 0\r"
        );
        for now in [5000, 5001] {
            assert_eq!(
                at_expiry(sample, command, now).as_bytes(),
                b"result 3 4 -4004 91 2 0 4067 91 10 -4004 91 11 -4004 91 12 -4004 91 14 0 \"H42\" 3 7 -4004 3 1 -4004 91 3 0 12\r"
            );
        }
    }

    #[test]
    fn refreshing_one_sensor_does_not_extend_the_other_at_dispatch() {
        let sample = drv_pms::Reading::new(drv_pms::Kind::H42, 0);
        for (renew_pm, expected) in [
            (true, "result 91 11 0 0 3 7 -4004 91 3 0 8\r"),
            (false, "result 91 11 -4004 3 7 0 21 91 3 0 4\r"),
        ] {
            let (mut bridge, mut app) = armed(sample);
            pass(&mut bridge, &mut app, 4700, b"ok\r");
            if renew_pm {
                app.particle_batch(4800, &drv_pms::encode(sample));
            } else {
                app.climate(
                    4800,
                    product_inputs::Reading {
                        temp_decic: 215,
                        rh_permille: 530,
                    },
                );
            }
            let poll = pass(&mut bridge, &mut app, 4900, b"").unwrap();
            assert_eq!(poll.as_bytes(), b"get_down\r");
            let reply = pass(
                &mut bridge,
                &mut app,
                5000,
                b"down get_properties 91 11 3 7 91 3\r",
            )
            .unwrap();
            assert_eq!(reply.as_bytes(), expected.as_bytes());
        }
    }

    #[test]
    fn closing_cr_expires_coarse_and_the_delegated_domains() {
        let mut words = [0; 13];
        words[..4].copy_from_slice(&[0, 20, 80, 8]);
        let sample = drv_pms::Reading::from_words(drv_pms::Kind::H44, words);
        for (command, fresh, expired) in [
            (
                "down get_properties 91 15",
                "result 91 15 0 8\r",
                "result 91 15 -4004\r",
            ),
            (
                "down range_get 91 62 91 11 0",
                "result 91 62 0 \"1,91,11,0,0,65535,1,0\"\r",
                "result 91 62 -4004\r",
            ),
            (
                "down range_get 91 62 3 7 0",
                "result 91 62 0 \"1,3,7,0,-45,129,1,0\"\r",
                "result 91 62 -4004\r",
            ),
        ] {
            for (now, expected) in [(4999, fresh), (5000, expired), (5001, expired)] {
                assert_eq!(
                    at_expiry(sample, command.as_bytes(), now).as_bytes(),
                    expected.as_bytes(),
                    "{command} at {now}"
                );
            }
        }
    }

    #[test]
    fn indexed_factory_projects_whole_climate_units_with_the_advertised_precision() {
        let mut app = appliance();
        let mut bridge = FactoryHal::configured(&app, &INDEXED);
        for (now, temp, rh, degrees, percent) in [
            (0, 235, 478, 23, 47),
            (1, -158, 999, -15, 99),
            (2, -9, 0, 0, 0),
        ] {
            app.climate(
                now,
                product_inputs::Reading {
                    temp_decic: temp,
                    rh_permille: rh,
                },
            );
            let snapshot = app.control(now, 0, Default::default()).snapshot;
            assert_eq!(snapshot.temp.zip(snapshot.rh), Some((temp, rh)));
            bridge.set_snapshot(snapshot);
            let wire = bridge.project(now, &app, CLOSED);
            for (piid, value, min, max) in [(7, degrees, -45, 129), (1, percent, 0, 100)] {
                assert_eq!(wire.read_numeric(3, piid), Ok(Value::Int(value)));
                assert_eq!(wire.report_value(3, piid), Ok(Value::Int(value)));
                assert_eq!(
                    wire.domain(range::Query {
                        siid: 3,
                        piid,
                        op: 0
                    }),
                    Ok(range::Domain {
                        min,
                        max,
                        step: 1,
                        decimals: 0
                    })
                );
            }
        }
        bridge.set_snapshot(app.control(5002, 0, Default::default()).snapshot);
        let expired = bridge.project(5002, &app, CLOSED);
        expect_unavailable(&expired, &[address::TEMPERATURE, address::HUMIDITY]);
        for piid in [1, 7] {
            assert_eq!(
                expired.domain(range::Query {
                    siid: 3,
                    piid,
                    op: 0
                }),
                Err(code::FAILED)
            );
        }
    }

    #[test]
    fn indexed_factory_counts_days_from_the_buffered_products_filter_rating() {
        let mut app = appliance();
        let bridge = FactoryHal::configured(&app, &INDEXED);
        app.tag_read(OLD, 3500 * 3600);
        let wire = bridge.project(0, &app, CLOSED);
        assert_eq!(wire.read_numeric(4, 1), Ok(Value::Int(0)));
        assert_eq!(wire.read_numeric(4, 3), Ok(Value::Int(145)));
        assert_eq!(wire.read_numeric(4, 4), Ok(Value::Int(0)));

        app.set_filter_max(6000);
        let wire = bridge.project(1, &app, CLOSED);
        assert_eq!(wire.read_numeric(4, 1), Ok(Value::Int(41)));
        assert_eq!(wire.read_numeric(4, 3), Ok(Value::Int(145)));
        assert_eq!(wire.read_numeric(4, 4), Ok(Value::Int(105)));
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
    fn buffered_factory_arms_service_91_only_after_a_solicited_probe() {
        let mut app = appliance();
        let mut bridge = FactoryHal::configured(&app, &INDEXED);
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
        assert!(
            bridge
                .service(1, &mut app, CLOSED, b"down get_properties 91 1\r")
                .1
                .is_none()
        );
        assert!(!app.link().extended());
        let now = 200;
        assert_eq!(
            bridge
                .service(now, &mut app, CLOSED, b"")
                .1
                .unwrap()
                .as_bytes(),
            b"get_down\r"
        );
        assert_eq!(
            bridge
                .service(now, &mut app, CLOSED, b"down get_properties 91 1\r")
                .1
                .unwrap()
                .as_bytes(),
            b"result 91 1 0 1\r",
        );
        assert!(app.link().extended());
    }

    #[test]
    fn delegated_extensions_share_oem_batches_and_keep_diagnostic_origin() {
        let mut app = appliance();
        let mut bridge = FactoryHal::configured(&app, &INDEXED);
        bridge.link = Link::new(bridge.project(0, &app, CLOSED).identity());
        bridge.service(0, &mut app, CLOSED, b"");
        for _ in 0..3 {
            bridge.service(0, &mut app, CLOSED, b"ok\r");
        }
        bridge.service(0, &mut app, CLOSED, b"offline\r");

        let mut now = 200;
        let mut exchange = |bridge: &mut FactoryHal, app: &mut Appliance, input| {
            let frame = loop {
                now += 1;
                if let Some(frame) = bridge.service(now, app, CLOSED, b"").1 {
                    if frame.as_bytes() == b"get_down\r" {
                        break bridge.service(now, app, CLOSED, input).1.unwrap();
                    }
                    assert!(app.link().extended(), "unarmed notification");
                    bridge.service(now, app, CLOSED, b"ok\r");
                }
                assert!(now < 3000, "Factory poll did not resume");
            };
            bridge.service(now, app, CLOSED, b"ok\r");
            frame
        };

        assert_eq!(
            exchange(&mut bridge, &mut app, b"down get_properties 91 50\r").as_bytes(),
            b"result 91 50 -4004\r",
        );
        assert_eq!(
            exchange(&mut bridge, &mut app, b"down range_get 91 62 91 21 1\r").as_bytes(),
            b"result 91 62 -4004\r",
        );
        assert!(
            exchange(&mut bridge, &mut app, b"down get_properties 91 40\r")
                .as_bytes()
                .starts_with(b"result 91 40 0 \"")
        );
        assert!(!app.link().extended());
        let reply = exchange(&mut bridge, &mut app, b"down get_properties 2 1 91 1 2 2\r");
        assert_eq!(reply.as_bytes(), b"result 2 1 0 false 91 1 0 1 2 2 0 0\r");
        assert!(app.link().extended());
        assert_eq!(
            exchange(&mut bridge, &mut app, b"down range_get 91 62 91 21 1\r").as_bytes(),
            b"result 91 62 0 \"1,91,21,1,0,600,1,0\"\r",
        );
        assert_eq!(
            exchange(&mut bridge, &mut app, b"down range_get 91 62 13 2 1\r").as_bytes(),
            b"result 91 62 0 \"1,13,2,1,0,2,1,0\"\r",
        );
        assert!(
            exchange(&mut bridge, &mut app, b"down air_get 91 50\r")
                .as_bytes()
                .starts_with(b"result 91 50 0 \"")
        );
        assert!(
            exchange(&mut bridge, &mut app, b"down get_properties 91 40\r")
                .as_bytes()
                .starts_with(b"result 91 40 0 \"")
        );
        assert_eq!(
            exchange(
                &mut bridge,
                &mut app,
                b"down set_properties 91 43 \"0100000001dc0511011ed0\"\r",
            )
            .as_bytes(),
            b"result 91 43 -4005\r",
        );
        assert_eq!(
            exchange(
                &mut bridge,
                &mut app,
                b"down set_properties 91 43 \"010000000060ea\"\r",
            )
            .as_bytes(),
            b"result 91 43 0\r",
        );
        assert_eq!(
            exchange(
                &mut bridge,
                &mut app,
                b"down set_properties 6 1 false 91 21 5\r"
            )
            .as_bytes(),
            b"result 6 1 0 91 21 0\r",
        );
        assert!(!app.settings().buzzer);
        assert_eq!(app.link_mut().take_identify(), Some(5));

        bridge.service(6000, &mut app, CLOSED, b"");
        assert!(!app.link().extended());
        assert_eq!(app.link_mut().take_identify(), Some(0));
    }

    #[test]
    fn delegated_notice_keeps_its_own_ack_slot_and_a_mixed_overflow_commits_nothing() {
        use core::fmt::Write;
        use miio_device::CommissioningAnswer;
        use miot_session::wire::Line;

        let mut app = appliance();
        let mut bridge = FactoryHal::configured(&app, &INDEXED);
        bridge.link = Link::new(bridge.project(0, &app, CLOSED).identity());
        bridge.service(0, &mut app, CLOSED, b"");
        for _ in 0..3 {
            bridge.service(0, &mut app, CLOSED, b"ok\r");
        }
        bridge.service(0, &mut app, CLOSED, b"offline\r");
        bridge.service(200, &mut app, CLOSED, b"");
        bridge.service(200, &mut app, CLOSED, b"down get_properties 91 1\r");
        // An early ACK may only acknowledge the result that was sent.
        assert!(app.link_mut().request_commissioning());
        bridge.service(200, &mut app, CLOSED, b"ok\r");
        assert_eq!(app.link_mut().take_commissioning(), None);
        let frame = bridge.service(201, &mut app, CLOSED, b"").1.unwrap();
        assert_eq!(frame.as_bytes(), b"event_occured 91 1\r");
        assert!(
            bridge
                .service(201, &mut app, CLOSED, b"down set_properties 91 21 5\r")
                .1
                .is_none()
        );
        assert_eq!(app.link_mut().take_identify(), None);
        // A non-ACK cannot complete the outer command schedule.
        assert_eq!(app.link_mut().take_commissioning(), None);

        let mut mixed = Line::new();
        mixed
            .write_str("down set_properties 6 1 false 91 21 5")
            .unwrap();
        for _ in 2..miio_device::BATCH_MAX {
            mixed.write_str(" 65535 65535 1").unwrap();
        }
        let mixed = mixed.finish();
        let mut now = 201;
        loop {
            now += 1;
            if let Some(frame) = bridge.service(now, &mut app, CLOSED, b"").1 {
                if frame.as_bytes() == b"get_down\r" {
                    break;
                }
                bridge.service(now, &mut app, CLOSED, b"ok\r");
            }
            assert!(now < 2000, "Factory poll did not resume");
        }
        let frame = bridge
            .service(now, &mut app, CLOSED, mixed.as_bytes())
            .1
            .unwrap();
        assert_eq!(frame.as_bytes(), b"error \"command error\" -5001\r");
        assert!(app.settings().buzzer);
        assert_eq!(app.link_mut().take_identify(), None);

        bridge.service(now, &mut app, CLOSED, b"ok\r");
        loop {
            now += 1;
            if let Some(frame) = bridge.service(now, &mut app, CLOSED, b"").1 {
                match frame.as_bytes() {
                    b"get_down\r" => {
                        bridge.service(now, &mut app, CLOSED, b"down none\r");
                    }
                    b"event_occured 91 1\r" => {
                        bridge.service(now, &mut app, CLOSED, b"ok\r");
                        break;
                    }
                    _ => {
                        bridge.service(now, &mut app, CLOSED, b"ok\r");
                    }
                }
            }
            assert!(now < 2800, "Factory did not offer the pending retry");
        }
        assert_eq!(
            app.link_mut().take_commissioning(),
            Some(CommissioningAnswer::Accepted)
        );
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
        // Exercise the 291-day rating with a tag and a mirrored counter.
        app.io.filter = crate::filter::TagAccount::new(INDEXED.filter_lifetime);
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
