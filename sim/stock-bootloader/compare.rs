//! Side-by-side observations for the two loaders. Compare the entire flash
//! after the loader sectors and the complete wire transcript, except the
//! seven characters specific to the loader's result message.
use super::{host::*, image::*, machine::*, transfer::two_offers};

struct Scenario {
    flag: u8,
    primary: Vec<u8>,
    staging: Vec<u8>,
    host: Host,
    cut: Option<usize>,
    restart: bool,
}
impl Scenario {
    fn new(flag: u8, primary: Vec<u8>, staging: Vec<u8>, host: Host) -> Self {
        Self {
            flag,
            primary,
            staging,
            host,
            cut: None,
            restart: false,
        }
    }
    fn transfer(host: Host) -> Self {
        Self::new(1, primary_slot(), primary_slot(), host)
    }
    fn interrupted(mut self) -> Self {
        self.cut = Some(staging_slot().len() / 2);
        self
    }
    fn restart(mut self) -> Self {
        self.restart = true;
        self
    }
}
struct Observed {
    history: Vec<(Exit, Changes)>,
    link: Vec<u8>,
    flash: Vec<u8>,
    silence: Option<u64>,
}
fn observe(boot: &[u8], case: &Scenario) -> Observed {
    let mut m = Machine::new(
        boot,
        case.flag,
        &case.primary,
        &case.staging,
        case.host.clone(),
    );
    // Compare the senders at the register boundary, excluding serialization time.
    m.mcu.sys.p.f4.uart_instant_tx.set(1 << 1);
    let mut history = Vec::new();
    if let Some(n) = case.cut {
        m.cut = Some(n);
        assert_eq!(m.run(), Exit::Cut);
        history.push((Exit::Cut, m.changes.clone()));
        m.reboot(false);
    }
    history.extend(m.follow());
    if case.restart {
        m.mcu.load(&[1], FLAG);
        m.reboot(false);
        history.extend(m.follow());
    }
    let wire = std::mem::take(&mut m.host.wire);
    let mut link: Vec<_> = wire.iter().map(|&(_, b)| b).collect();
    for i in 0..link.len() {
        if link[i..].starts_with(b"result ") {
            assert_eq!(link.get(i + 14), Some(&b'\r'));
            link[i + 7..i + 14].fill(b'.');
        }
    }
    let cancel = wire.iter().find(|r| r.1 == CAN);
    let ack = wire.iter().rev().find(|r| r.1 == ACK);
    let silence = cancel
        .zip(ack)
        .and_then(|(c, a)| c.0.checked_sub(a.0))
        .filter(|&t| t > 0);
    Observed {
        history,
        link,
        flash: m.bytes(FLAG, SIZE - 0x8000),
        silence,
    }
}
fn compare(case: Scenario) {
    let a = observe(stock(), &case);
    let b = observe(standin(), &case);
    assert!(a.flash == b.flash, "post-boot flash differs");
    assert!(a.link == b.link, "serial response differs");
    assert!(
        a.history == b.history,
        "flash operation or reset sequence differs"
    );
    match (a.silence, b.silence) {
        (None, None) => {}
        (Some(t), Some(u)) => {
            assert!(
                (16000..=16800).contains(&t),
                "captured receiver waited {t} ms"
            );
            assert_eq!(u, 16000);
        }
        _ => panic!("only one receiver cancelled after silence"),
    }
}
macro_rules! comparison {
    ($($name:ident => $input:expr;)*) => {$(
        #[test] #[ignore="requires a local 3H flash capture"]
        fn $name(){compare($input)}
    )*};
}
fn checksum() -> Host {
    let mut h = Host::offer(staging_slot());
    h.checksum = true;
    h
}
fn without_eot() -> Host {
    let mut h = Host::offer(staging_slot());
    h.no_eot = true;
    h
}
comparison! {
    same_image=>Scenario::new(0,primary_slot(),primary_slot(),Host::silent());
    replacement=>Scenario::new(0,primary_slot(),staging_slot(),Host::silent());
    no_backup=>Scenario::new(0,corrupt(primary_slot()),vec![],Host::silent());
    recovery=>Scenario::new(0,corrupt(primary_slot()),primary_slot(),Host::silent());
    silence=>Scenario::transfer(Host::silent());
    no_offer=>Scenario::new(255,primary_slot(),primary_slot(),Host::reply(b"down none\r"));
    normal=>Scenario::transfer(Host::offer(staging_slot()));
    wrap=>Scenario::transfer(Host::offer(app(0x22,0x9000)));
    check_byte=>Scenario::transfer(checksum());
    corrupt_block=>Scenario::transfer(Host::offer(staging_slot()).with(Fault::Corrupt));
    duplicate=>Scenario::transfer(Host::offer(staging_slot()).with(Fault::Duplicate));
    stall=>Scenario::transfer(Host::offer(staging_slot()).with(Fault::Stall));
    cancel=>Scenario::transfer(Host::offer(staging_slot()).with(Fault::Cancel));
    no_end=>Scenario::transfer(without_eot());
    fresh_session=>Scenario::transfer(two_offers()).restart();
    interrupted_transfer=>Scenario::transfer(Host::offer(staging_slot())).interrupted();
    interrupted_copy=>Scenario::new(0,primary_slot(),staging_slot(),Host::silent()).interrupted();
}
#[test]
fn application_requests_loader() {
    let slot = standin_slot();
    assert_eq!(word(&slot, 0), crc(&slot[8..]));
    assert_eq!(word(&slot, 4) as usize, slot.len());
    let mut m = Machine::new(standin(), 0, &slot, &slot, Host::reply(b"down none\r"));
    m.stop_at_app = false;
    assert_eq!(m.run_for(3000), Exit::Limit);
    assert!(m.host.polls.len() >= 3 && m.host.lines.iter().all(|l| l == b"get_down"));
    assert_eq!(m.reg(VTOR), VECTOR);
    assert!(m.changes.operations.is_empty());
    m.host = Host::reply(OFFER);
    assert_eq!(m.run(), Exit::Reset);
    assert!(m.host.lines.last().unwrap().starts_with(b"result "));
    assert_eq!(
        m.changes.operations,
        [Operation::Erase(2), Operation::Program(FLAG, 1)]
    );
    m.host = Host::offer(staging_slot());
    m.stop_at_app = true;
    m.reboot(false);
    let h = m.follow();
    assert_eq!(
        h.iter().map(|r| r.0).collect::<Vec<_>>(),
        [Exit::Reset, Exit::Entry]
    );
    assert!(m.host.done && m.matches(PRIMARY, &staging_slot()));
    assert_eq!(m.flag(), 0);
    // The synthetic application's first instruction branches to itself.
    m.mcu.step();
    assert_eq!(m.pc(), ENTRY);
}
