//! Attribute each line to the exchange that produced it. Private UART text
//! stays here and in the comparator. Only static stop reasons cross into logs.

pub(crate) struct Observation {
    pub line: String,
    pub strict_errors: usize,
}

#[derive(Default)]
pub(crate) struct Trace {
    pub gaps: crate::gaps::Gaps,
    // Keep service traffic and unsolicited reports in order. Never serialize
    // this vector. Sensitivity runs export just an equality result.
    uart: Vec<String>,
    pub timer_reads: u64,
    pub timer_writes: u64,
    identity: Vec<Observation>,
    pub replies: Vec<Observation>,
    pub strict_errors: usize,
    pub attempted: usize,
    pub reports: usize,
    pub stop: Option<&'static str>,
}

pub(crate) enum Response {
    Service(&'static str),
    Command(String),
}

impl Trace {
    pub fn same_uart(&self, other: &Self) -> bool {
        self.uart == other.uart && self.attempted == other.attempted && self.stop == other.stop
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
    pub fn identity_result(&self, expected: &[String; 3]) -> (bool, usize) {
        for (observed, want) in self.identity.iter().zip(expected) {
            if observed.line != *want {
                return (false, observed.strict_errors);
            }
        }
        match self.identity.as_slice() {
            [_, _, last] => (true, last.strict_errors),
            _ => (false, self.strict_errors),
        }
    }

    pub fn receive(
        &mut self,
        line: String,
        commands: &[&str],
        strict_errors: usize,
    ) -> Result<Response, &'static str> {
        use Response::{Command, Service};

        self.uart.push(line.clone());
        match line.as_str() {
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
        let observed = Observation {
            line,
            strict_errors,
        };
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
            let response = trace.receive(line, &[], 0).unwrap();
            assert!(matches!(response, Response::Service("ok")));
            trace.sent(response);
        }
        trace
    }

    fn send(trace: &mut Trace, commands: &[&str], errors: usize) {
        let down = trace.receive("get_down".into(), commands, errors).unwrap();
        assert!(matches!(&down, Response::Command(text)
            if text == &format!("down {}", commands[trace.attempted])));
        trace.sent(down);
    }

    #[test]
    fn only_observed_services_and_reports_may_interrupt_an_exchange() {
        let mut trace = boot(Pin::find(1).unwrap());
        let commands = ["get_properties 2 1"];
        send(&mut trace, &commands, 0);
        for (request, expected) in [
            ("net", "local"),
            ("time posix", "1700000000"),
            ("country_code", "ok"),
            ("mac", "ok"),
            ("props led_b 1", "ok"),
            ("properties_changed 2 1 true", "ok"),
        ] {
            let service = trace.receive(request.into(), &commands, 0).unwrap();
            assert!(matches!(service, Response::Service(s) if s == expected));
            trace.sent(service);
        }
        assert_eq!(trace.reports, 2);
        assert!(trace.awaiting_reply());
        assert_eq!(trace.attempted, 1);
        assert!(trace.receive("model wrong".into(), &commands, 0).is_err());
        assert!(trace.receive("unknown".into(), &commands, 0).is_err());
        assert!(!trace.complete(&commands));
    }

    #[test]
    fn duplicate_announcements_and_unsolicited_results_stop_the_script() {
        let mut early = Trace::default();
        assert!(early.receive("get_down".into(), &["get_prop"], 0).is_err());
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
            assert!(trace.receive(line.into(), &[], 0).is_err());
        }
        assert!(trace.replies.is_empty());
        let commands = ["MIIO_model_req"];
        send(&mut trace, &commands, 0);
        trace.receive("model wrong".into(), &commands, 0).unwrap();
        assert_eq!(trace.replies[0].line, "model wrong");
        assert!(trace.complete(&commands));
    }

    #[test]
    fn a_stop_before_uart_delivery_and_a_missing_reply_have_different_counts() {
        let pin = Pin::find(1).unwrap();
        let script = scenarios::scripts(pin.selector)[0].1;
        let commands = [script[0].command, script[1].command];
        let mut trace = boot(pin);
        let down = trace.receive("get_down".into(), &commands, 0).unwrap();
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
        trace.stop = trace.receive("get_down".into(), &commands, 0).err();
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
            send(&mut trace, &commands, 0);
            trace.receive(first.into(), &commands, 0).unwrap();
            send(&mut trace, &commands, 1);
            trace
                .receive(script[1].expected.into(), &commands, 1)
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
        assert!(trace.receive("get_down".into(), &commands, 0).is_err());
        trace.receive(last.line, &commands, 1).unwrap();
        trace.strict_errors = 1;
        assert_eq!(trace.identity_result(&pin.identity()), (true, 1));
        send(&mut trace, &commands, 1);
        trace
            .receive(script[0].expected.into(), &commands, 1)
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
    fn timer_controls_compare_reports_as_well_as_commands_and_stops() {
        let pin = Pin::find(3).unwrap();
        let mut a = boot(pin);
        let mut b = boot(pin);
        a.receive("props led_b 1".into(), &[], 2).unwrap();
        b.receive("props led_b 1".into(), &[], 0).unwrap();
        assert!(a.same_uart(&b));
        a.receive("props led_b 2".into(), &[], 2).unwrap();
        b.receive("props led_b 1".into(), &[], 0).unwrap();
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
                    send(&mut trace, &commands, 0);
                    trace.receive(case.expected.into(), &commands, 0).unwrap();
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
