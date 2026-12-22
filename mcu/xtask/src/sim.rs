use anyhow::{Context, Result, bail};
use std::{
    env, fs,
    path::{Path, PathBuf},
    process::Command,
};

fn executable() -> PathBuf {
    env::var_os("RENODE_TEST")
        .map(PathBuf::from)
        .unwrap_or_else(|| {
            env::split_paths(&env::var_os("PATH").unwrap_or_default())
                .map(|p| p.join("renode-test"))
                .find(|p| p.is_file())
                .unwrap_or_else(|| PathBuf::from("/opt/renode/renode-test"))
        })
}
pub(crate) fn repo() -> Result<PathBuf> {
    Ok(crate::cargo::root()?
        .parent()
        .context("repository root")?
        .to_path_buf())
}
fn run_suite(
    root: &Path,
    results: &Path,
    elf: &Path,
    suite: &str,
    args: &[String],
) -> Result<std::process::ExitStatus> {
    fs::create_dir_all(results)?;
    Command::new(executable())
        .current_dir(results)
        .arg(root.join("sim/renode/tests").join(suite))
        .arg("--variable")
        .arg(format!("ELF:{}", elf.display()))
        .arg("--variable")
        .arg(format!("XTASK:{}", env::current_exe()?.display()))
        .args(args)
        .status()
        .context("run renode-test")
}
pub fn product(elf: &Path, id: &str, payload: &[u8], args: &[String]) -> Result<()> {
    let root = repo()?;
    let dir = root.join("sim/renode/results").join(id);
    fs::create_dir_all(&dir)?;
    // A second boot exercises the verified payload without ELF loader metadata.
    let path = dir.join("verified-payload.bin");
    fs::write(&path, payload)?;
    let mut options = vec![
        "--variable".to_owned(),
        format!("PRODUCT:{id}"),
        "--variable".to_owned(),
        format!("FW_VERSION:{}", env!("CARGO_PKG_VERSION")),
        "--variable".to_owned(),
        format!("PAYLOAD:{}", path.display()),
    ];
    options.extend_from_slice(args);
    if !run_suite(&root, &dir, elf, "products.robot", &options)?.success() {
        bail!("{id} simulation failed");
    }
    Ok(())
}
pub fn run(opts: crate::cargo::CargoOpts, args: &[String]) -> Result<()> {
    let (elf, _) = crate::cargo::build(crate::board::MB3, true, true, opts)?;
    let root = repo()?;
    let results = root.join("sim/renode/results");
    if !run_suite(&root, &results.join("smoke"), &elf, "smoke.robot", args)?.success() {
        bail!("smoke.robot failed");
    }
    let mut safety_args = args.to_vec();
    safety_args.extend([
        "--exclude".to_owned(),
        "variant-params-unknown".to_owned(),
        "--exclude".to_owned(),
        "variant-brake".to_owned(),
    ]);
    if !run_suite(&root, &results, &elf, "safety.robot", &safety_args)?.success() {
        bail!("safety.robot failed");
    }
    if !run_suite(&root, &results.join("link"), &elf, "link.robot", args)?.success() {
        bail!("link.robot failed");
    }
    if !run_suite(&root, &results.join("update"), &elf, "update.robot", args)?.success() {
        bail!("update.robot failed");
    }
    if !run_suite(&root, &results.join("buzzer"), &elf, "buzzer.robot", args)?.success() {
        bail!("buzzer.robot failed");
    }
    if !run_suite(&root, &results.join("button"), &elf, "button.robot", args)?.success() {
        bail!("button.robot failed");
    }
    if !run_suite(&root, &results.join("touch"), &elf, "touch.robot", args)?.success() {
        bail!("touch.robot failed");
    }
    if !run_suite(&root, &results.join("pm"), &elf, "pm.robot", args)?.success() {
        bail!("pm.robot failed");
    }
    if !run_suite(&root, &results.join("climate"), &elf, "climate.robot", args)?.success() {
        bail!("climate.robot failed");
    }
    if !run_suite(&root, &results.join("nv"), &elf, "nv.robot", args)?.success() {
        bail!("nv.robot failed");
    }
    if !run_suite(&root, &results.join("filter"), &elf, "filter.robot", args)?.success() {
        bail!("filter.robot failed");
    }
    if !run_suite(&root, &results.join("display"), &elf, "display.robot", args)?.success() {
        bail!("display.robot failed");
    }
    if !run_suite(&root, &results.join("input"), &elf, "input.robot", args)?.success() {
        bail!("input.robot failed");
    }
    if !run_suite(&root, &results.join("events"), &elf, "events.robot", args)?.success() {
        bail!("events.robot failed");
    }
    if !run_suite(&root, &results.join("handoff"), &elf, "handoff.robot", args)?.success() {
        bail!("handoff.robot failed");
    }
    if !run_suite(
        &root,
        &results.join("bootattempt"),
        &elf,
        "bootattempt.robot",
        args,
    )?
    .success()
    {
        bail!("bootattempt.robot failed");
    }
    let curve = build_variant(opts, "sim,sim-curve-forced", "target/sim-curve-forced")?;
    if !run_suite(&root, &results.join("curve"), &curve, "curve.robot", args)?.success() {
        bail!("curve.robot failed");
    }
    let variant = build_variant(opts, "sim,sim-params-unknown", "target/sim-params-unknown")?;
    let variant_args = ["--include".to_owned(), "variant-params-unknown".to_owned()];
    if !run_suite(
        &root,
        &results.join("params-unknown"),
        &variant,
        "safety.robot",
        &variant_args,
    )?
    .success()
    {
        bail!("unknown-parameters safety test failed");
    }
    let fault = build_fault(opts)?;
    let mut fault_args = args.to_vec();
    fault_args.extend(["--exclude".to_owned(), "variant-brake".to_owned()]);
    if !run_suite(
        &root,
        &results.join("fault"),
        &fault,
        "fault.robot",
        &fault_args,
    )?
    .success()
    {
        bail!("fault suite failed");
    }
    for (features, target, directory, suite, variant_args) in brake_variants() {
        let elf = build_variant(opts, features, target)?;
        let mut robot_args = args.to_vec();
        robot_args.extend(variant_args.iter().map(|s| (*s).to_owned()));
        if !run_suite(&root, &results.join(directory), &elf, suite, &robot_args)?.success() {
            bail!("{directory} suite failed");
        }
    }
    Ok(())
}
fn brake_variants() -> [(
    &'static str,
    &'static str,
    &'static str,
    &'static str,
    &'static [&'static str],
); 2] {
    [
        (
            "sim,fan-brake",
            "target/sim-fan-brake",
            "fan-brake",
            "safety.robot",
            &[
                "--exclude",
                "variant-params-unknown",
                "--exclude",
                "variant-clock-only",
                "--variable",
                "BRAKE:True",
            ],
        ),
        (
            "sim,sim-fault-inject,fan-brake",
            "target/sim-fan-brake-fault",
            "fan-brake-fault",
            "fault.robot",
            &[
                "--exclude",
                "variant-clock-only",
                "--variable",
                "BRAKE:True",
            ],
        ),
    ]
}
fn build_fault(opts: crate::cargo::CargoOpts) -> Result<PathBuf> {
    build_variant(opts, "sim,sim-fault-inject", "target/sim-fault-inject")
}
pub(crate) fn build_variant(
    opts: crate::cargo::CargoOpts,
    features: &str,
    target: &str,
) -> Result<PathBuf> {
    crate::cargo::run(
        &[
            "build",
            "--release",
            "-p",
            crate::board::MB3.app,
            "--target",
            crate::cargo::TARGET,
            "--no-default-features",
            "--features",
            features,
            "--target-dir",
            target,
        ],
        opts,
    )?;
    Ok(crate::cargo::root()?
        .join(target)
        .join(crate::cargo::TARGET)
        .join("release")
        .join(crate::board::MB3.app))
}
// Robot's final status is the last status element inside each test; nested
// keyword failures do not establish the test outcome.
fn verify_failures(xml: &str, required: &[(&str, &str)]) -> Result<()> {
    for &(name, expected_message) in required {
        let name_attr = format!(" name=\"{name}\"");
        let mut matches = xml.split("<test ").skip(1).filter_map(|part| {
            let (body, _) = part.split_once("</test>")?;
            let (opening, _) = body.split_once('>')?;
            if format!(" {opening}").contains(&name_attr) {
                Some(body)
            } else {
                None
            }
        });
        let body = matches
            .next()
            .with_context(|| format!("missing test {name}"))?;
        if matches.next().is_some() {
            bail!("duplicate test {name}");
        }
        let (_, status) = body
            .rsplit_once("<status ")
            .with_context(|| format!("missing status for {name}"))?;
        let (attributes, text) = status.split_once('>').context("malformed status")?;
        if !format!(" {attributes} ").contains(" status=\"FAIL\"") {
            bail!("test {name} did not fail");
        }
        let (message, _) = text
            .split_once("</status>")
            .context("missing status text")?;
        let message = message
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&apos;", "'")
            .replace("&amp;", "&");
        if message.contains("Setup failed") || message.contains("Could not execute command") {
            bail!("test {name} failed due to infrastructure: {message}");
        }
        if !message.contains(expected_message) {
            bail!("unexpected failure for {name}: {message}");
        }
    }
    Ok(())
}

fn verify_failure_count(xml: &str, expected: usize) -> Result<()> {
    let failed = xml
        .split("<test ")
        .skip(1)
        .filter(|part| {
            part.split_once("</test>")
                .and_then(|(body, _)| body.rsplit_once("<status "))
                .and_then(|(_, status)| status.split_once('>'))
                .is_some_and(|(attributes, _)| {
                    format!(" {attributes} ").contains(" status=\"FAIL\"")
                })
        })
        .count();
    if failed != expected {
        bail!("unexpected number of failed tests: {failed}");
    }
    Ok(())
}

fn select_names<'a>(only: Option<&str>, valid: &[&'a str]) -> Result<Vec<&'a str>> {
    let Some(names) = only else {
        return Ok(valid.to_vec());
    };
    let mut selected = Vec::new();
    for name in names.split(',') {
        let Some(&found) = valid.iter().find(|&&candidate| candidate == name) else {
            bail!("unknown mutant {name}; valid names: {}", valid.join(", "));
        };
        selected.push(found);
    }
    Ok(selected)
}

// Group by name so a mutant exercised with several firmware variants always
// runs together. Retain registration order to share each suite's baseline.
fn shard_names<'a>(shard: &str, valid: &[&'a str]) -> Result<Vec<&'a str>> {
    let (index, count) = shard
        .split_once('/')
        .context("expected a shard such as 1/4")?;
    let (index, count) = (index.parse::<usize>()?, count.parse::<usize>()?);
    let mut names = Vec::new();
    for &name in valid {
        if !names.contains(&name) {
            names.push(name);
        }
    }
    if index == 0 || index > count || count > names.len() {
        bail!("invalid shard {shard} for {} mutant names", names.len());
    }
    let start = names.len() * (index - 1) / count;
    let end = names.len() * index / count;
    Ok(names[start..end].to_vec())
}

type ExpectedTest = (&'static str, &'static str);
/// One mutant in one firmware variant: the suite that must reject it, and how.
pub(crate) struct Case<'a> {
    pub mutant: &'a str,
    /// Features besides `sim` and the mutant's.
    pub extra: &'a str,
    pub suffix: &'a str,
    pub suite: &'a str,
    /// Arguments for renode-test.
    pub args: Vec<String>,
    pub expected: &'a [ExpectedTest],
    /// Nothing but `expected` may fail.
    pub exact: bool,
}
/// The registered mutants that are selected, the same for both simulators.
pub(crate) fn cases(only: Option<&str>, shard: Option<&str>) -> Result<Vec<Case<'static>>> {
    type MutantCase = (
        &'static str,
        &'static str,
        &'static str,
        &'static str,
        &'static [ExpectedTest],
    );
    const CASES: &[MutantCase] = &[
        (
            "mutant-beep-ignores-setting",
            "buzzer.robot",
            "buzzer-setting",
            "",
            &[(
                "Buzzer Setting Suppresses Chirps But Not Presses",
                "buzzer: chirp despite disabled setting",
            )],
        ),
        (
            "mutant-beep-update-keeps-tone",
            "buzzer.robot",
            "buzzer-update",
            "",
            &[(
                "Update Hold Silences The Panel",
                "buzzer: tone during update hold",
            )],
        ),
        (
            "mutant-fault-keeps-buzzer",
            "fault.robot",
            "buzzer-fault",
            "sim-fault-inject",
            &[("A Fault Silences The Buzzer", "fault: buzzer not silenced")],
        ),
        (
            "mutant-button-no-debounce",
            "button.robot",
            "button-debounce",
            "",
            &[(
                "A Bounce Shorter Than The Debounce Time Is Ignored",
                "button: bounce reported",
            )],
        ),
        (
            "mutant-button-short-after-long",
            "button.robot",
            "button-long",
            "",
            &[(
                "A Long Press Is Reported While Held And Not Again On Release",
                "button: press after long press",
            )],
        ),
        (
            "mutant-button-held-at-start",
            "button.robot",
            "button-start",
            "",
            &[(
                "A Button Held At Start Reports Nothing For That Press",
                "button: start-up press reported",
            )],
        ),
        (
            "mutant-filter-counts-stopped",
            "filter.robot",
            "filter-stopped",
            "",
            &[(
                "A Stopped Fan Does Not Wear The Filter",
                "stopped: advanced while off",
            )],
        ),
        (
            "mutant-filter-flat-wear",
            "filter.robot",
            "filter-flat",
            "",
            &[
                (
                    "Heavy Air Wears At Twice The Rate",
                    "wear: next hour missing",
                ),
                (
                    "Medium Air Wears At One And A Half Times The Rate",
                    "wear: next hour missing",
                ),
            ],
        ),
        (
            "mutant-filter-seed-ignored",
            "filter.robot",
            "filter-seed",
            "",
            &[
                (
                    "Stored Filter Values Are Reported",
                    "seed: stored values missing",
                ),
                (
                    "An Out Of Range Filter Life Falls Back To The Default",
                    "seed: default life missing",
                ),
                (
                    "An Exhausted Filter Reports Zero",
                    "seed: exhausted life missing",
                ),
            ],
        ),
        (
            "mutant-nv-blocks-th",
            "nv.robot",
            "nv-bus",
            "",
            &[(
                "An EEPROM That Never Reads The Same Twice Is A Storage Fault And The Bus Stays In Use",
                "bus: T/RH polling waited for the read-out",
            )],
        ),
        (
            "mutant-nv-no-verify",
            "nv.robot",
            "nv-verify",
            "",
            &[(
                "A Read Glitch Is Caught By The Second Pass",
                "verify: digest of the loaded image differs",
            )],
        ),
        (
            "mutant-nv-marker-ignored",
            "nv.robot",
            "nv-marker",
            "",
            &[(
                "A Blank EEPROM Is Reported As A Storage Fault",
                "nvm: 91:3 bit 5 missing",
            )],
        ),
        (
            "mutant-nv-writes",
            "nv.robot",
            "nv-write",
            "",
            &[
                (
                    "The Whole EEPROM Is Read Twice And Never Written",
                    "write: the EEPROM was written",
                ),
                (
                    "A Blank EEPROM Is Reported As A Storage Fault",
                    "write: the EEPROM was written",
                ),
                (
                    "A Read Glitch Is Caught By The Second Pass",
                    "write: the EEPROM was written",
                ),
                (
                    "An EEPROM That Never Reads The Same Twice Is A Storage Fault And The Bus Stays In Use",
                    "write: the EEPROM was written",
                ),
            ],
        ),
        (
            "mutant-nv-demand-early",
            "nv.robot",
            "nv-demand",
            "",
            &[(
                "A Stored Off Never Runs The Motor, Even With A Slow Read-Out",
                "nv: the motor ran before or despite the stored Off",
            )],
        ),
        (
            "mutant-nv-fault-dropped",
            "nv.robot",
            "nv-fault",
            "",
            &[(
                "An EEPROM That Never Reads The Same Twice Is A Storage Fault And The Bus Stays In Use",
                "nvm: 91:3 bit 5 missing",
            )],
        ),
        (
            "mutant-update-fan-running",
            "update.robot",
            "update",
            "",
            &[(
                "Miio Update Fw Stops The Fan Writes Only The Flag And Resets",
                "update: hand-over before standstill",
            )],
        ),
        (
            "mutant-update-skips-flag",
            "update.robot",
            "update",
            "",
            &[
                (
                    "Miio Update Fw Stops The Fan Writes Only The Flag And Resets",
                    "update: flag byte not programmed",
                ),
                (
                    "The Same Path Works For A Host That Never Probed Service 91",
                    "update: flag byte not programmed",
                ),
            ],
        ),
        (
            "mutant-boot-attempt-never-returns",
            "bootattempt.robot",
            "bootattempt",
            "",
            &[(
                "After Three Unhealthy Attempts Control Returns To The Loader",
                "bootattempt: loader did not regain control",
            )],
        ),
        (
            "mutant-healthy-never-marked",
            "bootattempt.robot",
            "bootattempt",
            "",
            &[
                (
                    "A Fresh Start Counts One Attempt And Marks It Healthy",
                    "bootattempt: healthy mark missing",
                ),
                (
                    "An Earlier Unhealthy Attempt Is Counted",
                    "bootattempt: healthy mark missing",
                ),
            ],
        ),
        (
            "mutant-handoff-not-cleaned",
            "handoff.robot",
            "handoff",
            "",
            &[
                (
                    "Firmware Starts Normally From The Stock Hand-Off State",
                    "handoff: fan did not start",
                ),
                (
                    "A Request Arriving Around The Hand-Off Never Reaches A Run-Time Handler",
                    "handoff: fan did not start after a request around the hand-off",
                ),
            ],
        ),
        (
            "mutant-early-irq-not-silenced",
            "handoff.robot",
            "handoff",
            "",
            &[(
                "A Request Arriving Around The Hand-Off Never Reaches A Run-Time Handler",
                "handoff: the start-up table did not mask interrupts",
            )],
        ),
        (
            "mutant-door-event-dropped",
            "events.robot",
            "events-door",
            "",
            &[(
                "Door Event Is Reported And The Level Follows",
                "event 9 2 missing",
            )],
        ),
        (
            "mutant-door-pulse-dropped",
            "events.robot",
            "events-pulse",
            "",
            &[(
                "A Door Opening Shorter Than The Link Poll Is Still Reported",
                "event 9 2 missing",
            )],
        ),
        (
            "mutant-auto-no-hysteresis",
            "pm.robot",
            "pm-hysteresis",
            "",
            &[(
                "Auto Hysteresis Holds The Step Inside The Band",
                "pm-hysteresis: step left inside the band",
            )],
        ),
        (
            "mutant-th-crc-ignored",
            "climate.robot",
            "th-crc",
            "",
            &[(
                "Corrupt Frames Are Never Reported",
                "crc: corrupt reading reported",
            )],
        ),
        (
            "mutant-th-stale-ignored",
            "climate.robot",
            "th-stale",
            "",
            &[(
                "A Silent Sensor Is Reported As No Reading And As A Fault",
                "stale: reading kept after the sensor went silent",
            )],
        ),
        (
            "mutant-th-fault-dropped",
            "climate.robot",
            "th-fault",
            "",
            &[
                (
                    "A Silent Sensor Is Reported As No Reading And As A Fault",
                    "fault: 91:3 bit 3 is",
                ),
                (
                    "A Sensor That Never Answers Is A Fault From Boot",
                    "fault: 91:3 bit 3 is",
                ),
            ],
        ),
        (
            "mutant-th-no-restart",
            "climate.robot",
            "th-restart",
            "",
            &[(
                "Measurement Is Restarted After The Sensor Loses Its Mode",
                "restart: readings did not resume",
            )],
        ),
        (
            "mutant-pm-checksum-ignored",
            "pm.robot",
            "pm-checksum",
            "",
            &[(
                "Corrupt Frames Are Ignored",
                "checksum: clock changed on corrupt frames",
            )],
        ),
        (
            "mutant-pm-stale-ignored",
            "pm.robot",
            "pm-stale",
            "",
            &[(
                "Sensor Silence Falls Back To The No-Reading Speed",
                "stale: no-reading speed not reached",
            )],
        ),
        (
            "mutant-fault-always-halts",
            "fault.robot",
            "fault",
            "sim-fault-inject",
            &[
                (
                    "Three Faulting Starts End In The Loader Window",
                    "fault: no reset before the healthy mark",
                ),
                (
                    "A Panic Before The Healthy Mark Stops The Fan And Requests A Reset",
                    "fault: no reset before the healthy mark",
                ),
                (
                    "An Undefined Instruction Before The Healthy Mark Stops The Fan And Requests A Reset",
                    "fault: no reset before the healthy mark",
                ),
                (
                    "An Unexpected Interrupt Before The Healthy Mark Stops The Fan And Requests A Reset",
                    "fault: no reset before the healthy mark",
                ),
                (
                    "A Supervisor Panic Before The Healthy Mark Stops The Fan And Requests A Reset",
                    "fault: no reset before the healthy mark",
                ),
                (
                    "A Supervisor Stall Before The Healthy Mark Stops The Fan And Requests A Reset",
                    "fault: no reset before the healthy mark",
                ),
                (
                    "A Critical Section Stall Before The Healthy Mark Stops The Fan And Requests A Reset",
                    "fault: no reset before the healthy mark",
                ),
            ],
        ),
        (
            "mutant-fault-always-resets",
            "fault.robot",
            "fault",
            "sim-fault-inject",
            &[
                (
                    "S3a Panic Stops The Clock And It Stays Stopped",
                    "fault: reset requested after the healthy mark",
                ),
                (
                    "S3a Undefined Instruction Stops The Clock And It Stays Stopped",
                    "fault: reset requested after the healthy mark",
                ),
                (
                    "S3a Unexpected Interrupt Stops The Clock And It Stays Stopped",
                    "fault: reset requested after the healthy mark",
                ),
                (
                    "S3a Panic In The Supervisor Executor Stops The Clock And It Stays Stopped",
                    "fault: reset requested after the healthy mark",
                ),
                (
                    "A Fault With A Damaged Record Halts",
                    "fault: reset requested without a valid record",
                ),
            ],
        ),
        (
            "mutant-fault-keeps-fan",
            "fault.robot",
            "fault",
            "sim-fault-inject",
            &[
                (
                    "S3a Panic Stops The Clock And It Stays Stopped",
                    "fault: handler did not stop the timer",
                ),
                (
                    "S3a Undefined Instruction Stops The Clock And It Stays Stopped",
                    "fault: handler did not stop the timer",
                ),
                (
                    "S3a Unexpected Interrupt Stops The Clock And It Stays Stopped",
                    "fault: handler did not stop the timer",
                ),
                (
                    "S3a HardFault Entry With An Exhausted Stack Stops The Clock",
                    "fault: handler did not stop the timer",
                ),
                (
                    "S3a Panic In The Supervisor Executor Stops The Clock And It Stays Stopped",
                    "fault: handler did not stop the timer",
                ),
            ],
        ),
        (
            "mutant-deadline-ungated",
            "fault.robot",
            "deadline",
            "sim-fault-inject",
            &[
                (
                    "Fan Timer Is Gated By The Deadline Timer",
                    "deadline: fan timer is not gated",
                ),
                (
                    "S3b Lost Timer Interrupts Close The Hardware Gate",
                    "deadline: clock did not stop within 50 ms",
                ),
                (
                    "S3b Masked Interrupts Close The Hardware Gate",
                    "deadline: clock did not stop with interrupts masked",
                ),
            ],
        ),
        (
            "mutant-deadline-maskable",
            "fault.robot",
            "deadline",
            "sim-fault-inject",
            &[
                (
                    "Only The Supervisor Deadline Is Above The Critical-Section Mask",
                    "priorities: the supervisor deadline is not above the critical-section mask",
                ),
                (
                    "S3b Supervisor Starved By A Critical Section Is Stopped By The Deadline Interrupt",
                    "deadline: the interrupt path did not stop the timer inside a critical section",
                ),
            ],
        ),
        (
            "mutant-deadline-fed-by-tick",
            "fault.robot",
            "deadline",
            "sim-fault-inject",
            &[(
                "S3b Stalled Supervisor Is Preempted By The Deadline Interrupt",
                "deadline: clock did not stop after the supervisor stalled",
            )],
        ),
        (
            "mutant-deadline-irq-ignored",
            "fault.robot",
            "deadline",
            "sim-fault-inject",
            &[
                (
                    "S3b Lost Supervisor Tick Stops The Clock And Halts",
                    "deadline: the interrupt path did not stop the timer",
                ),
                (
                    "S3b Stalled Supervisor Is Preempted By The Deadline Interrupt",
                    "deadline: the interrupt path did not stop the timer",
                ),
            ],
        ),
        (
            "mutant-door-ignored",
            "safety.robot",
            "S1",
            "",
            &[(
                "S1 Door Open Stops The Clock Within 50 ms",
                "S1: clock still running after door open",
            )],
        ),
        (
            "mutant-stall-ignored",
            "safety.robot",
            "S2",
            "",
            &[(
                "S2 Stall Stops, Retries Are Bounded, Then Latches",
                "S2: stalled clock did not stop",
            )],
        ),
        (
            "mutant-tach-dropped",
            "safety.robot",
            "healthy",
            "",
            &[(
                "Healthy Fan Runs For 30 s Without A Stop",
                "healthy: unexpected run episodes",
            )],
        ),
        (
            "mutant-link-loss-stops-fan",
            "link.robot",
            "S4-link-loss",
            "",
            &[(
                "S4 Host Loss Keeps The Fan Running And The Interlock Alive",
                "S4: ClockHz after host loss",
            )],
        ),
        (
            "mutant-level-unchecked",
            "link.robot",
            "S5",
            "",
            &[("S5 Commands Are Requests", "S5: expected -4005 for level 9")],
        ),
    ];
    let mut expanded: Vec<Case<'static>> = CASES
        .iter()
        .map(|&(mutant, suite, tag, extra, expected)| Case {
            mutant,
            extra,
            suffix: "",
            suite,
            args: vec![
                "--include".into(),
                tag.into(),
                "--exclude".into(),
                "variant-brake".into(),
            ],
            expected,
            exact: false,
        })
        .collect();
    expanded.push(Case {
        mutant: "mutant-brake-not-asserted",
        extra: "fan-brake",
        suffix: "",
        suite: "safety.robot",
        args: vec![
            "--exclude".into(),
            "variant-params-unknown".into(),
            "--exclude".into(),
            "variant-clock-only".into(),
            "--variable".into(),
            "BRAKE:True".into(),
        ],
        expected: &[
            (
                "S1 Door Open Stops The Clock Then Asserts The Brake Within 50 ms",
                "S1: brake",
            ),
            ("S2 Stall Stop Asserts The Brake", "S2: brake"),
        ],
        exact: true,
    });
    expanded.push(Case {
        mutant: "mutant-brake-not-asserted",
        extra: "sim-fault-inject,fan-brake",
        suffix: "-fault",
        suite: "fault.robot",
        args: vec![
            "--exclude".into(),
            "variant-clock-only".into(),
            "--variable".into(),
            "BRAKE:True".into(),
        ],
        expected: &[
            ("Fault Stop Asserts The Brake", "fault: brake"),
            (
                "S3b Lost Supervisor Tick Stops The Clock And Halts",
                "deadline: brake not asserted by the interrupt path",
            ),
            (
                "S3b Stalled Supervisor Is Preempted By The Deadline Interrupt",
                "deadline: brake not asserted by the interrupt path",
            ),
            (
                "S3b Supervisor Starved By A Critical Section Is Stopped By The Deadline Interrupt",
                "deadline: brake not asserted inside a critical section",
            ),
        ],
        exact: true,
    });
    let valid: Vec<&str> = expanded.iter().map(|case| case.mutant).collect();
    let selected = match shard {
        Some(shard) => shard_names(shard, &valid)?,
        None => select_names(only, &valid)?,
    };
    expanded.retain(|case| selected.contains(&case.mutant));
    Ok(expanded)
}

pub fn mutants(
    opts: crate::cargo::CargoOpts,
    only: Option<&str>,
    shard: Option<&str>,
) -> Result<()> {
    let filtered = only.is_some() || shard.is_some();
    let expanded = cases(only, shard)?;
    let needed = |suite: &str| !filtered || expanded.iter().any(|case| case.suite == suite);
    let root = repo()?;
    let (baseline, _) = crate::cargo::build(crate::board::MB3, true, true, opts)?;
    let baseline_results = root.join("sim/renode/results/mutants/baseline");
    let baseline_args = [
        "--exclude".to_owned(),
        "variant-params-unknown".to_owned(),
        "--exclude".to_owned(),
        "variant-brake".to_owned(),
    ];
    if needed("safety.robot")
        && !run_suite(
            &root,
            &baseline_results,
            &baseline,
            "safety.robot",
            &baseline_args,
        )?
        .success()
    {
        bail!("baseline safety suite failed; cannot validate mutants");
    }
    if needed("link.robot")
        && !run_suite(
            &root,
            &baseline_results.join("link"),
            &baseline,
            "link.robot",
            &[],
        )?
        .success()
    {
        bail!("baseline link suite failed; cannot validate mutants");
    }
    if needed("pm.robot")
        && !run_suite(
            &root,
            &baseline_results.join("pm"),
            &baseline,
            "pm.robot",
            &[],
        )?
        .success()
    {
        bail!("baseline PM suite failed; cannot validate mutants");
    }
    if needed("climate.robot")
        && !run_suite(
            &root,
            &baseline_results.join("climate"),
            &baseline,
            "climate.robot",
            &[],
        )?
        .success()
    {
        bail!("baseline climate suite failed; cannot validate mutants");
    }
    if needed("nv.robot")
        && !run_suite(
            &root,
            &baseline_results.join("nv"),
            &baseline,
            "nv.robot",
            &[],
        )?
        .success()
    {
        bail!("baseline nv suite failed; cannot validate mutants");
    }
    if needed("filter.robot")
        && !run_suite(
            &root,
            &baseline_results.join("filter"),
            &baseline,
            "filter.robot",
            &[],
        )?
        .success()
    {
        bail!("baseline filter suite failed; cannot validate mutants");
    }
    if needed("events.robot")
        && !run_suite(
            &root,
            &baseline_results.join("events"),
            &baseline,
            "events.robot",
            &[],
        )?
        .success()
    {
        bail!("baseline events suite failed; cannot validate mutants");
    }
    if needed("handoff.robot")
        && !run_suite(
            &root,
            &baseline_results.join("handoff"),
            &baseline,
            "handoff.robot",
            &[],
        )?
        .success()
    {
        bail!("baseline handoff suite failed; cannot validate mutants");
    }
    if needed("bootattempt.robot")
        && !run_suite(
            &root,
            &baseline_results.join("bootattempt"),
            &baseline,
            "bootattempt.robot",
            &[],
        )?
        .success()
    {
        bail!("baseline bootattempt suite failed; cannot validate mutants");
    }
    if needed("update.robot")
        && !run_suite(
            &root,
            &baseline_results.join("update"),
            &baseline,
            "update.robot",
            &[],
        )?
        .success()
    {
        bail!("baseline update suite failed; cannot validate mutants");
    }
    if needed("fault.robot") {
        let fault_baseline = build_fault(opts)?;
        if needed("fault.robot")
            && !run_suite(
                &root,
                &baseline_results.join("fault"),
                &fault_baseline,
                "fault.robot",
                &["--exclude".to_owned(), "variant-brake".to_owned()],
            )?
            .success()
        {
            bail!("baseline fault suite failed; cannot validate mutants");
        }
    }
    for (features, target, directory, suite, args) in brake_variants() {
        if filtered
            && !expanded
                .iter()
                .any(|case| case.mutant == "mutant-brake-not-asserted" && case.suite == suite)
        {
            continue;
        }
        let elf = build_variant(opts, features, target)?;
        let args: Vec<String> = args.iter().map(|s| (*s).to_owned()).collect();
        if !run_suite(&root, &baseline_results.join(directory), &elf, suite, &args)?.success() {
            bail!("baseline {directory} suite failed; cannot validate mutants");
        }
    }
    if needed("buzzer.robot")
        && !run_suite(
            &root,
            &baseline_results.join("buzzer"),
            &baseline,
            "buzzer.robot",
            &[],
        )?
        .success()
    {
        bail!("baseline buzzer suite failed; cannot validate mutants");
    }
    if needed("button.robot")
        && !run_suite(
            &root,
            &baseline_results.join("button"),
            &baseline,
            "button.robot",
            &[],
        )?
        .success()
    {
        bail!("baseline button suite failed; cannot validate mutants");
    }
    for case in expanded {
        let Case {
            mutant,
            extra,
            suffix,
            suite,
            args,
            expected,
            exact,
        } = case;
        let target = format!("target/sim-{mutant}{suffix}");
        let features = format!("sim,{extra},{mutant}").replace(",,", ",");
        let elf = build_variant(opts, &features, &target)?;
        let results = root
            .join("sim/renode/results/mutants")
            .join(format!("{mutant}{suffix}"));
        if results.exists() {
            fs::remove_dir_all(&results)
                .with_context(|| format!("remove {}", results.display()))?;
        }
        let status = run_suite(&root, &results, &elf, suite, &args)?;
        if !matches!(status.code(), Some(1..=250)) {
            bail!("infrastructure failure or surviving mutant {mutant}: renode-test {status}");
        }
        let report = results.join("robot_output.xml");
        let xml = fs::read_to_string(&report)
            .with_context(|| format!("infrastructure failure: read {}", report.display()))?;
        verify_failures(&xml, expected)
            .with_context(|| format!("infrastructure failure: unexpected {mutant} results"))?;
        if exact {
            verify_failure_count(&xml, expected.len())?;
        }
        println!(
            "{mutant} rejected (renode-test exit code {})",
            status.code().unwrap_or(1)
        );
        prune(&target)?;
    }
    Ok(())
}

/// Each mutant is a full build in its own target directory. A hosted CI runner does not have the
/// disk for all of them at once, so the directory can be dropped once judged.
pub(crate) fn prune(target: &str) -> Result<()> {
    if env::var("XTASK_PRUNE_MUTANT_TARGETS").is_ok_and(|v| v == "1") {
        let dir = crate::cargo::root()?.join(target);
        fs::remove_dir_all(&dir).with_context(|| format!("remove {}", dir.display()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{brake_variants, select_names, verify_failure_count, verify_failures};

    #[test]
    fn shards_cover_every_name_once_and_keep_variants_together() {
        let cases = ["a", "b", "brake", "c", "d", "brake"];
        let left = super::shard_names("1/2", &cases).unwrap();
        let right = super::shard_names("2/2", &cases).unwrap();
        assert_eq!(left, ["a", "b"]);
        assert_eq!(right, ["brake", "c", "d"]);
        for name in cases {
            assert_ne!(left.contains(&name), right.contains(&name));
        }
        for bad in ["0/1", "1/0", "1", "2/1", "1/6"] {
            assert!(super::shard_names(bad, &cases).is_err());
        }
    }

    #[test]
    fn selects_mutants_and_rejects_unknown_names() {
        let valid = ["a", "b", "c"];
        assert_eq!(select_names(None, &valid).unwrap(), valid);
        assert_eq!(select_names(Some("c,a"), &valid).unwrap(), ["c", "a"]);
        assert!(select_names(Some("a,missing"), &valid).is_err());
    }

    #[test]
    fn brake_variants_and_failure_count() {
        let variants = brake_variants();
        assert!(variants[0].0.contains("fan-brake"));
        assert!(variants[1].0.contains("sim-fault-inject"));
        assert_ne!(variants[0].1, variants[1].1);
        assert!(variants.iter().all(|v| v.4.contains(&"BRAKE:True")));
        let xml = r#"<test name="a"><status status="FAIL">x</status></test><test name="b"><kw><status status="FAIL">nested</status></kw><status elapsed="1" status="PASS"/></test>"#;
        assert!(verify_failure_count(xml, 1).is_ok());
        assert!(verify_failure_count(xml, 2).is_err());
    }

    #[test]
    fn checks_the_named_tests_final_status_and_message() {
        let xml = r#"<robot><suite>
          <test id="1" name="pass"><kw><status status="FAIL">nested</status></kw><status status="PASS"/></test>
          <test name="assertion" id="2"><kw><status status="FAIL">inner</status></kw><status status="FAIL">S1: clock still running after door open</status></test>
          <test name="setup"><status status="FAIL">Setup failed: assertion</status></test>
          <test name="command"><status status="FAIL">Could not execute command: assertion</status></test>
        </suite></robot>"#;
        assert!(verify_failures(xml, &[("assertion", "S1: clock still running")]).is_ok());
        assert!(verify_failures(xml, &[("pass", "nested")]).is_err());
        assert!(verify_failures(xml, &[("setup", "assertion")]).is_err());
        assert!(verify_failures(xml, &[("command", "assertion")]).is_err());
        assert!(verify_failures(xml, &[("assertion", "unrelated")]).is_err());
        assert!(verify_failures(xml, &[("missing", "S1")]).is_err());
    }
}
