//! Attribute each line to the exchange that produced it. Private UART text
//! stays here and in the comparator. Only static stop reasons cross into logs.

pub(crate) struct Observation {
    pub line: String,
    pub uncertain: bool,
}

/// Private I²C activity, including pointer bytes, repeated starts and
/// partial writes. Compare the sequence even when final memory agrees.
#[derive(PartialEq, Eq)]
pub(crate) enum EepromEvent {
    Start { read: bool },
    Write(u8),
    Read(u8),
    Stop,
}

#[derive(Default)]
pub(crate) struct Trace {
    pub gaps: crate::gaps::Gaps,
    // Keep service traffic and unsolicited reports in order. Never serialize
    // this vector. Sensitivity runs export just an equality result.
    uart: Vec<String>,
    // Retain every transmitted byte, including an unterminated suffix.
    wire: Vec<u8>,
    completed_ns: Vec<u64>,
    pub eeprom: Option<Vec<EepromEvent>>,
    pub eeprom_ns: Vec<u64>,
    pub interruptions: u64,
    pub timers: crate::timers::Activity,
    identity: Vec<Observation>,
    pub replies: Vec<Observation>,
    pub strict_errors: usize,
    pub attempted: usize,
    pub reports: usize,
    pub restore_requests: usize,
    pub first_restore_uncertain: Option<bool>,
    pub stop_on_line: Option<bool>,
    pub stop: Option<&'static str>,
}

pub(crate) enum Response {
    Service(&'static str),
    Command(String),
}

fn max_offset(left: &[u64], right: &[u64]) -> Option<u64> {
    if left.len() != right.len() {
        return None;
    }
    left.iter().zip(right).map(|(a, b)| a.abs_diff(*b)).max()
}

impl Trace {
    pub fn uncertain(&self) -> bool {
        self.strict_errors != 0 || self.interruptions != 0
    }

    pub fn same_uart(&self, other: &Self) -> bool {
        self.uart == other.uart
            && self.wire == other.wire
            && self.attempted == other.attempted
            && self.stop == other.stop
            && self.interruptions == other.interruptions
    }

    pub fn transmitted(&mut self, byte: u8, ns: u64) {
        self.wire.push(byte);
        self.completed_ns.push(ns);
    }

    // Only align times when the entire exchange is comparable.
    pub fn max_skew_ns(&self, other: &Self) -> Option<u64> {
        if !self.same_uart(other) {
            return None;
        }
        max_offset(&self.completed_ns, &other.completed_ns)
    }

    pub fn eeprom_skew_ns(&self, other: &Self) -> Option<u64> {
        let events = self.eeprom.as_ref()?;
        if self.eeprom != other.eeprom || events.len() != self.eeprom_ns.len() {
            return None;
        }
        max_offset(&self.eeprom_ns, &other.eeprom_ns)
    }

    pub fn awaiting_reply(&self) -> bool {
        self.attempted > self.replies.len()
    }

    /// Count a command when it enters the UART. A scheduled response can
    /// still be lost to a stop before that point.
    pub fn sent(&mut self, response: Response) {
        if matches!(response, Response::Command(_)) {
            self.attempted += 1;
        }
    }

    pub fn complete(&self, commands: &[&str]) -> bool {
        self.identity.len() == 3 && self.replies.len() == commands.len()
    }

    /// The first wrong announcement is decisive. A complete identity is
    /// known at its last line, and a missing suffix only at the terminal stop.
    pub fn identity_result(&self, expected: &[String; 3]) -> (bool, bool) {
        for (observed, want) in self.identity.iter().zip(expected) {
            if observed.line != *want {
                return (false, observed.uncertain);
            }
        }
        match self.identity.as_slice() {
            [_, _, last] => (true, last.uncertain),
            _ => (false, self.uncertain()),
        }
    }

    pub fn receive(
        &mut self,
        line: String,
        commands: &[&str],
        uncertain: bool,
    ) -> Result<Response, &'static str> {
        use Response::{Command, Service};

        self.uart.push(line.clone());
        match line.as_str() {
            // Acknowledge only on the synthetic radio. Preserve the
            // unexpected request in the verdict, even if polling resumes.
            "restore" if self.identity.len() == 3 && !self.awaiting_reply() => {
                self.restore_requests += 1;
                self.first_restore_uncertain.get_or_insert(uncertain);
                return Ok(Service("ok"));
            }
            "country_code" | "mac" => return Ok(Service("ok")),
            "net" => return Ok(Service("local")),
            "time posix" => return Ok(Service("1700000000")),
            "get_down" if self.identity.len() < 3 => return Err("poll before announcements"),
            "get_down" if self.awaiting_reply() => return Err("missing command reply"),
            "get_down" => {
                return Ok(match commands.get(self.replies.len()) {
                    Some(command) => Command(format!("down {command}")),
                    None => Service("down none"),
                });
            }
            _ => {}
        }
        // Unsolicited property reports are not replies to a pending command.
        if line.starts_with("props ") || line.starts_with("properties_changed ") {
            self.reports += 1;
            return Ok(Service("ok"));
        }

        let model = line.starts_with("model ");
        let version = line.starts_with("mcu_version ");
        let identity = model || version || line.starts_with("ble_config set ");
        let reply = line.starts_with("result ") || line.starts_with("error ");
        let observed = Observation { line, uncertain };
        if self.awaiting_reply() {
            let command = commands[self.replies.len()];
            if reply
                || (model && command == "MIIO_model_req")
                || (version && command == "MIIO_mcu_version_req")
            {
                self.replies.push(observed);
                return Ok(Service("ok"));
            }
        }
        if identity && self.identity.len() < 3 {
            self.identity.push(observed);
        } else if identity {
            return Err("unexpected identity line");
        } else if reply {
            return Err("unsolicited command reply");
        } else {
            return Err("unexpected radio line");
        }
        Ok(Service("ok"))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{report, scenarios, Pin};
    use std::process::ExitCode;

    fn boot(pin: Pin) -> Trace {
        let mut trace = Trace::default();
        for line in pin.identity() {
            let response = trace.receive(line, &[], false).unwrap();
            assert!(matches!(response, Response::Service("ok")));
            trace.sent(response);
        }
        trace
    }

    fn send(trace: &mut Trace, commands: &[&str], uncertain: bool) {
        let down = trace
            .receive("get_down".into(), commands, uncertain)
            .unwrap();
        assert!(matches!(&down, Response::Command(text)
            if text == &format!("down {}", commands[trace.attempted])));
        trace.sent(down);
    }

    #[test]
    fn only_observed_services_and_reports_may_interrupt_an_exchange() {
        let mut trace = boot(Pin::find(1).unwrap());
        let commands = ["get_properties 2 1"];
        send(&mut trace, &commands, false);
        for (request, expected) in [
            ("net", "local"),
            ("time posix", "1700000000"),
            ("country_code", "ok"),
            ("mac", "ok"),
            ("props led_b 1", "ok"),
            ("properties_changed 2 1 true", "ok"),
        ] {
            let service = trace.receive(request.into(), &commands, false).unwrap();
            assert!(matches!(service, Response::Service(s) if s == expected));
            trace.sent(service);
        }
        assert_eq!(trace.reports, 2);
        assert!(trace.awaiting_reply());
        assert_eq!(trace.attempted, 1);
        assert!(trace
            .receive("model wrong".into(), &commands, false)
            .is_err());
        assert!(trace.receive("unknown".into(), &commands, false).is_err());
        assert!(!trace.complete(&commands));
    }

    #[test]
    fn duplicate_announcements_and_unsolicited_results_stop_the_script() {
        let mut early = Trace::default();
        assert!(early
            .receive("get_down".into(), &["get_prop"], false)
            .is_err());
        let mut trace = boot(Pin::find(2).unwrap());
        for line in [
            "model wrong",
            "mcu_version 0013",
            "ble_config set 1059 1234",
            "result 0",
            "error -1",
            "net extra",
            "props",
            "",
        ] {
            assert!(trace.receive(line.into(), &[], false).is_err());
        }
        assert!(trace.replies.is_empty());
        let commands = ["MIIO_model_req"];
        send(&mut trace, &commands, false);
        trace
            .receive("model wrong".into(), &commands, false)
            .unwrap();
        assert_eq!(trace.replies[0].line, "model wrong");
        assert!(trace.complete(&commands));
    }

    #[test]
    fn a_stop_before_uart_delivery_and_a_missing_reply_have_different_counts() {
        let pin = Pin::find(1).unwrap();
        let script = scenarios::scripts(pin.selector)[0].1;
        let commands = [script[0].command, script[1].command];
        let mut trace = boot(pin);
        let down = trace.receive("get_down".into(), &commands, false).unwrap();
        trace.stop = Some("reference receive path unavailable");
        assert_eq!(trace.attempted, 0);
        assert_eq!(
            report(
                pin,
                scenarios::Fixture::Standard,
                script,
                &trace,
                &mut Vec::new()
            ),
            Ok(ExitCode::FAILURE)
        );

        trace.sent(down);
        trace.stop = trace.receive("get_down".into(), &commands, false).err();
        assert_eq!(trace.stop, Some("missing command reply"));
        assert_eq!(trace.attempted, 1);
        assert!(trace.replies.is_empty());
        assert_eq!(
            report(
                pin,
                scenarios::Fixture::Standard,
                script,
                &trace,
                &mut Vec::new()
            ),
            Ok(ExitCode::FAILURE)
        );
        trace.strict_errors = 1;
        assert_eq!(
            report(
                pin,
                scenarios::Fixture::Standard,
                script,
                &trace,
                &mut Vec::new()
            ),
            Ok(ExitCode::from(2))
        );
    }

    #[test]
    fn a_late_strict_stop_cannot_hide_a_cleanly_observed_mismatch() {
        let pin = Pin::find(1).unwrap();
        let script = scenarios::scripts(pin.selector)[0].1;
        let commands = [script[0].command, script[1].command];
        for (first, expected) in [
            (script[0].expected, ExitCode::from(2)),
            ("result wrong", ExitCode::FAILURE),
        ] {
            let mut trace = boot(pin);
            send(&mut trace, &commands, false);
            trace.receive(first.into(), &commands, false).unwrap();
            send(&mut trace, &commands, true);
            trace
                .receive(script[1].expected.into(), &commands, true)
                .unwrap();
            trace.strict_errors = 1;
            trace.stop = Some("reference radio timeout");
            let mut output = Vec::new();
            assert_eq!(
                report(
                    pin,
                    scenarios::Fixture::Standard,
                    script,
                    &trace,
                    &mut output
                ),
                Ok(expected)
            );
            let report = String::from_utf8(output).unwrap();
            assert!(!report.contains("result wrong"));
            assert!(report.contains("EMULATOR_UNCERTAIN"));
        }
        let mut trace = boot(pin);
        trace.identity[0].line = "model wrong".into();
        trace.strict_errors = 1;
        trace.stop = Some("reference execution stopped");
        assert_eq!(
            report(
                pin,
                scenarios::Fixture::Standard,
                script,
                &trace,
                &mut Vec::new()
            ),
            Ok(ExitCode::FAILURE)
        );
    }

    #[test]
    fn a_matching_identity_completed_after_a_strict_fault_is_uncertain() {
        let pin = Pin::find(1).unwrap();
        let script = &scenarios::scripts(pin.selector)[0].1[..1];
        let commands = [script[0].command];
        let mut trace = boot(pin);
        let last = trace.identity.pop().unwrap();
        assert!(!trace.complete(&commands));
        assert!(trace.receive("get_down".into(), &commands, false).is_err());
        trace.receive(last.line, &commands, true).unwrap();
        trace.strict_errors = 1;
        assert_eq!(trace.identity_result(&pin.identity()), (true, true));
        send(&mut trace, &commands, true);
        trace
            .receive(script[0].expected.into(), &commands, true)
            .unwrap();
        assert!(trace.complete(&commands));
        assert_eq!(
            report(
                pin,
                scenarios::Fixture::Standard,
                script,
                &trace,
                &mut Vec::new()
            ),
            Ok(ExitCode::from(2))
        );
    }

    #[test]
    fn a_suspended_frame_only_limits_conclusions_from_that_point_onward() {
        let pin = Pin::find(1).unwrap();
        let script = &scenarios::scripts(pin.selector)[0].1[..2];
        let commands = [script[0].command, script[1].command];
        for (first, status) in [
            (script[0].expected, ExitCode::from(2)),
            ("result early mismatch", ExitCode::FAILURE),
        ] {
            let mut trace = boot(pin);
            send(&mut trace, &commands, false);
            trace.receive(first.into(), &commands, false).unwrap();
            send(&mut trace, &commands, false);
            trace.interruptions = 1;
            trace
                .receive(script[1].expected.into(), &commands, true)
                .unwrap();
            assert!(!trace.replies[0].uncertain);
            assert!(trace.replies[1].uncertain);
            let mut output = Vec::new();
            assert_eq!(
                report(
                    pin,
                    scenarios::Fixture::Standard,
                    script,
                    &trace,
                    &mut output
                ),
                Ok(status)
            );
            let report = String::from_utf8(output).unwrap();
            assert!(report.contains("mixed_targets EMULATOR_UNCERTAIN matched=true"));
            assert!(report.contains("usart1_interruptions=1"));
            assert!(report.contains("strict_errors=0"));
            assert!(!report.contains("early mismatch"));
        }
    }

    #[test]
    fn an_unrequested_restore_remains_visible_after_polling_resumes() {
        let pin = Pin::find(9).unwrap();
        let (fixture, script) = scenarios::scripts(9)[0];
        let commands = [script[0].command];
        for (uncertain, status) in [(false, ExitCode::FAILURE), (true, ExitCode::from(2))] {
            let mut trace = boot(pin);
            let ack = trace
                .receive("restore".into(), &commands, uncertain)
                .unwrap();
            assert!(matches!(ack, Response::Service("ok")));
            trace.sent(ack);
            assert_eq!(trace.attempted, 0);
            send(&mut trace, &commands, uncertain);
            trace
                .receive(script[0].expected.into(), &commands, uncertain)
                .unwrap();
            assert!(trace.complete(&commands));
            trace.strict_errors = 1; // A later diagnostic cannot erase an earlier failure.
            let mut output = Vec::new();
            assert_eq!(
                report(pin, fixture, &script[..1], &trace, &mut output),
                Ok(status)
            );
            assert!(String::from_utf8(output)
                .unwrap()
                .contains("restore_requests=1"));
        }
        let mut trace = boot(pin);
        send(&mut trace, &commands, false);
        assert!(trace.receive("restore".into(), &commands, false).is_err());
        assert!(trace.awaiting_reply());
    }

    #[test]
    fn timer_controls_compare_reports_as_well_as_commands_and_stops() {
        let pin = Pin::find(3).unwrap();
        let mut a = boot(pin);
        let mut b = boot(pin);
        a.receive("props led_b 1".into(), &[], true).unwrap();
        b.receive("props led_b 1".into(), &[], false).unwrap();
        assert!(a.same_uart(&b));
        a.receive("props led_b 2".into(), &[], true).unwrap();
        b.receive("props led_b 1".into(), &[], false).unwrap();
        assert!(!a.same_uart(&b));
        b.uart.clone_from(&a.uart);
        b.stop = Some("reference radio timeout");
        assert!(!a.same_uart(&b));
    }

    #[test]
    fn public_transcripts_finish_with_exactly_one_reply_per_command() {
        for selector in [1, 2, 3, 4, 8, 9] {
            let pin = Pin::find(selector).unwrap();
            for &(fixture, script) in scenarios::scripts(selector) {
                let commands: Vec<_> = script.iter().map(|case| case.command).collect();
                let mut trace = boot(pin);
                for case in script {
                    send(&mut trace, &commands, false);
                    trace
                        .receive(case.expected.into(), &commands, false)
                        .unwrap();
                }
                assert!(trace.complete(&commands));
                assert_eq!(trace.attempted, script.len());
                assert_eq!(
                    report(pin, fixture, script, &trace, &mut Vec::new()),
                    Ok(ExitCode::SUCCESS)
                );
            }
        }
    }
}
