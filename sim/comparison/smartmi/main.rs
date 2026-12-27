//! Trusted runner adapter. Read one authorized image on stdin, emit only
//! allowlisted metadata and verdicts. The public STM32F0 tests need no image.
mod ca4_bus;
mod eeprom;
mod gaps;
mod reference;
mod scenarios;
mod timers;
mod trace;
mod verdict;

use cortexsim_core::f0::tim::TimerBusMode;
use std::io::{self, Read, Write};
use std::process::{Command, ExitCode, Stdio};
use verdict::{Outcome, Pin};

const PAYLOAD_LEN: usize = 56_318;

fn main() -> ExitCode {
    // A panic inside an emulator must not print its memory or CPU state.
    std::panic::set_hook(Box::new(|_| eprintln!("reference emulator stopped")));
    match run() {
        Ok(code) => code,
        Err(reason) => {
            eprintln!("reference rejected: {reason}");
            ExitCode::FAILURE
        }
    }
}

fn run() -> Result<ExitCode, &'static str> {
    let selector = std::env::args()
        .nth(1)
        .and_then(|s| s.parse().ok())
        .ok_or("supply one numeric selector")?;
    let pin = Pin::find(selector)?;
    let mut image = Vec::new();
    io::stdin()
        .take((PAYLOAD_LEN + 5) as u64)
        .read_to_end(&mut image)
        .map_err(|_| "input error")?;
    // The transfer has an additional four-byte integrity trailer. When
    // supplied, validate the entire transfer before removing the trailer.
    if image.len() == PAYLOAD_LEN + 4 && digest(&image)? == pin.transfer {
        image.truncate(PAYLOAD_LEN);
    }
    if image.len() != PAYLOAD_LEN || digest(&image)? != pin.payload {
        return Err("wrong input length or SHA-256");
    }
    let mut status = ExitCode::SUCCESS;
    let mut output = Vec::new();
    for &(fixture, script) in scenarios::scripts(selector) {
        let commands = script.iter().map(|case| case.command).collect::<Vec<_>>();
        let trace = reference::run(
            &image,
            selector,
            fixture,
            timers::Experiment::All(TimerBusMode::Strict),
            &commands,
        )?;
        let result = report(pin, fixture, script, &trace, &mut output)?;
        // A sensitivity experiment never adjudicates a command or consults
        // the exception list. Preserve the verdict from the strict boot.
        if selector != 1 && trace.strict_errors != 0 {
            timers::compare(
                selector,
                script[0].name,
                &trace,
                |experiment| reference::run(&image, selector, fixture, experiment, &commands),
                &mut output,
            )?;
        }
        if status == ExitCode::SUCCESS || result == ExitCode::FAILURE {
            status = result;
        }
    }
    // Only the typed reporter writes to this file. A trusted runner can
    // discard the entire emulator process's stdout and stderr independently.
    if let Some(path) = std::env::var_os("SMARTMI_RESULT_FILE") {
        std::fs::File::create_new(path).and_then(|mut file| file.write_all(&output))
    } else {
        io::stdout().lock().write_all(&output)
    }
    .map_err(|_| "result output unavailable")?;
    Ok(status)
}

// A later emulator fault limits subsequent observations. It cannot revoke
// a mismatch or a stale exception observed before the first fault.
fn record(status: &mut ExitCode, outcome: Outcome) {
    match outcome {
        Outcome::Unexpected | Outcome::Stale => *status = ExitCode::FAILURE,
        Outcome::Uncertain if *status == ExitCode::SUCCESS => *status = ExitCode::from(2),
        _ => {}
    }
}

fn report(
    pin: Pin,
    fixture: scenarios::Fixture,
    script: &[scenarios::Case],
    trace: &trace::Trace,
    output: &mut Vec<u8>,
) -> Result<ExitCode, &'static str> {
    let mut status = ExitCode::SUCCESS;
    let mut emit = |args: std::fmt::Arguments<'_>| {
        writeln!(output, "{args}").map_err(|_| "result formatting failed")
    };
    let (mut matched, mut differences) = (0, 0);
    for (index, reply) in trace.replies.iter().enumerate() {
        let case = &script[index];
        let same = reply.line == case.expected;
        let signature = if same {
            matched += 1;
            String::new()
        } else {
            differences += 1;
            digest(reply.line.as_bytes())?
        };
        let outcome = verdict::classify(
            pin,
            fixture,
            &script[..=index],
            same,
            reply.uncertain,
            &signature,
            verdict::EXCEPTIONS,
        );
        emit(format_args!(
            "{} {} {} {} matched={}",
            pin.model,
            pin.version,
            case.name,
            outcome.label(),
            same
        ))?;
        record(&mut status, outcome);
    }

    for line in trace.gaps.lines(pin.selector) {
        emit(format_args!("{line}"))?;
    }
    let (identity_match, uncertain) = trace.identity_result(&pin.identity());
    let identity = if identity_match && !uncertain {
        Outcome::Pass
    } else {
        failure(uncertain)
    };
    emit(format_args!(
        "{} {} identity {} matched={identity_match}",
        pin.model,
        pin.version,
        identity.label()
    ))?;
    record(&mut status, identity);
    // A diagnostic after the last complete reply still limits the boot.
    if trace.uncertain() {
        record(&mut status, Outcome::Uncertain);
    }
    if trace.interruptions != 0 {
        emit(format_args!(
            "{} {} {} EMULATOR_UNCERTAIN usart1_interruptions={}",
            pin.model, pin.version, script[0].name, trace.interruptions
        ))?;
    }
    if let Some(uncertain) = trace.first_restore_uncertain {
        let outcome = failure(uncertain);
        emit(format_args!(
            "{} {} {} {} restore_requests={}",
            pin.model,
            pin.version,
            script[0].name,
            outcome.label(),
            trace.restore_requests
        ))?;
        record(&mut status, outcome);
    }
    if let Some(reason) = trace.stop {
        let outcome = failure(trace.stop_on_line.unwrap_or_else(|| trace.uncertain()));
        let at = if trace.awaiting_reply() {
            script[trace.replies.len()].name
        } else {
            "radio"
        };
        emit(format_args!(
            "{} {} {} {} reason={}",
            pin.model,
            pin.version,
            at,
            outcome.label(),
            reason
        ))?;
        record(&mut status, outcome);
    }
    emit(format_args!(
        "model={} region={} revision={} version={} payload_sha256={} first_case={} identity_match={} matched={} differences={} strict_errors={} attempted={} unanswered={} unattempted={} reports={}",
        pin.model, pin.region, pin.selector, pin.version, pin.payload, script[0].name, identity_match,
        matched, differences, trace.strict_errors, trace.attempted,
        trace.attempted - trace.replies.len(), script.len() - trace.attempted, trace.reports
    ))?;
    Ok(status)
}

fn failure(uncertain: bool) -> Outcome {
    if !uncertain {
        Outcome::Unexpected
    } else {
        Outcome::Uncertain
    }
}

fn digest(bytes: &[u8]) -> Result<String, &'static str> {
    let mut process = Command::new("openssl")
        .args(["dgst", "-sha256", "-binary"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "SHA-256 unavailable")?;
    process
        .stdin
        .take()
        .ok_or("stdin unavailable")?
        .write_all(bytes)
        .map_err(|_| "digest input failed")?;
    let result = process.wait_with_output().map_err(|_| "hash failure")?;
    if !result.status.success() || result.stdout.len() != 32 {
        return Err("invalid digest");
    }
    Ok(result
        .stdout
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}
