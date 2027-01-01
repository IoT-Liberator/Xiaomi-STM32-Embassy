//! Report the same UART budgets the linker, HAL and control workers consume.
use purifier_profiles::transport::{
    HOST_WRITE_MS, INPUT_SLOTS, PARTICLE_WRITE_MS, Ports, SCAN_MS, Transport,
};

pub(super) fn describe(plan: Ports, explain: bool) {
    println!("Serial transport (8N1)");
    port("Radio", plan.radio, explain);
    if explain {
        println!(
            "                Printable ASCII + CR, {} reply per poll, {} ms peer timeout",
            miio_device::RESPONSE_BURST,
            miio_device::REPLY_MS,
        );
        if plan.radio.tx == 0 {
            println!(
                "                DMA halves of {} B, TXE streams the reply from consumed RX staging",
                plan.radio.rx / 2,
            );
        } else {
            println!(
                "                Full request during a stall, whole reply write within {HOST_WRITE_MS} ms"
            );
            println!(
                "                Nominal control wake target {} ms",
                plan.control_wake_ms,
            );
        }
    }
    port("Particle", plan.particles, explain);
    if explain {
        let pm = plan.particles;
        println!("                TX deadline {PARTICLE_WRITE_MS} ms including completion");
        if pm.receive_slots != 0 {
            println!(
                "                {} queued events, {} TX slot, including diagnostic requests",
                pm.receive_slots, pm.send_slots
            );
        } else {
            println!("                RX register, TXE streaming, no diagnostic queue");
        }
    }
    if let Some(gestures) = plan.gestures {
        port("Gesture", gestures, explain);
        if explain {
            println!(
                "                Silent TX pad, {SCAN_MS} ms key scan delay, {INPUT_SLOTS} shared events"
            );
        }
    }
}

fn port(name: &str, plan: Transport, explain: bool) {
    println!("  {name} buffers RX {} B, TX {} B", plan.rx, plan.tx);
    if explain {
        println!(
            "                RX payload {} B, wire {} B, decoder storage {} B, read up to {} B",
            plan.frame.payload, plan.frame.wire, plan.frame.staging, plan.read_chunk
        );
        if let Some((gap_ms, arrivals)) = plan.stream {
            println!(
                "                Provision {gap_ms} ms at line rate, {arrivals} arrivals rounded up to {} B",
                plan.rx
            );
        }
        if plan.tx_us > 0 {
            println!(
                "                Largest TX {} B in {} us at nominal baud",
                plan.write_bytes, plan.tx_us
            );
        }
    }
}
