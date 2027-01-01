//! Radio and MCU advance in 20 ms steps on both sides of a power cut.
//! Adapted from CortexSim 72932f29, tests/products.rs. See CortexSim-LICENSE.
use cortexsim_core::{board::Board, mcu::Stop};
use firmware_scenarios::{
    assembly::{reference_stimuli, AfterReset, Product},
    cosim::Setup,
    devices::fan::FanParams,
    elf::Elf,
    miio::MiioHost,
    runner::open_with_stimuli,
};

pub fn exercise(
    id: &str,
    model: &str,
    image: Elf,
    (on_s, on_p): (u32, u32),
    (service, property): (u32, u32),
) {
    let product = Product::by_id(id).expect("co-simulation assembly");
    // Compare all products with the same H44 stream and 15-pulse fan.
    // The compatibility server also supports a divided-rate timing fixture.
    let mut stimuli = reference_stimuli(product);
    stimuli.fan = FanParams::direct_feedback();
    stimuli.header = 0x44;
    let mut board = open_with_stimuli(
        product,
        Setup {
            image,
            start: product.vectors,
            after_reset: AfterReset::Halt,
        },
        stimuli,
    )
    .expect("open application");
    board.set_input("pm25", 35).unwrap();
    let link = board.link_uart();
    let (_, base) = *board.uarts().iter().find(|port| port.0 == link).unwrap();
    let mut seen = 0;
    let mut now = 0;
    for cycle in 1..=2 {
        let mut host = MiioHost::new();
        host.queue
            .push_back(format!("down set_properties {on_s} {on_p} true"));
        for step in 1..=400 {
            now += 20;
            assert_eq!(
                board.run_until_ns(now * 1_000_000),
                Stop::Reached,
                "{id} at {now} ms"
            );
            let output = board.sent(link);
            let sent: Vec<_> = output[seen..].iter().map(|x| x.1).collect();
            seen = output.len();
            let reply = host.pump(now, &sent);
            board
                .mcu()
                .sys
                .uart_send(link, base, &reply)
                .expect("radio UART");
            if step == 250 {
                host.queue.push_back(format!(
                    "down get_properties {on_s} {on_p} {service} {property}"
                ));
            }
        }
        let name = format!("model {model}");
        assert!(
            host.lines.iter().any(|l| l.1 == name),
            "{id} boot {cycle}: model"
        );
        let answer = &host.results.last().expect("power and PM2.5 reply").1;
        assert_eq!(
            answer,
            &format!("result {on_s} {on_p} 0 true {service} {property} 0 35"),
            "{id} boot {cycle}"
        );
        let outputs = board.observe();
        assert!(
            outputs.contains(&("display_on", 1)),
            "{id} boot {cycle}: panel"
        );
        assert!(
            outputs
                .iter()
                .any(|(name, value)| *name == "fan_rpm" && *value > 100),
            "{id} boot {cycle}: fan, observed {outputs:?}"
        );
        board.power_cut();
        assert_eq!(board.resets().len(), cycle, "{id} boot {cycle}");
    }
}
