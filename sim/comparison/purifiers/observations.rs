//! Additional physical observations from the authorized reference alone.
//! Reuse the comparison's in-memory SHA-256 check before starting any model.
use firmware_scenarios::{assembly::ProductBoard, miio::tokens};

mod companion;
mod mb3;

fn reference(id: &'static str) -> Vec<u8> {
    let source = super::Source::load(id);
    assert!(source.pin.is_some(), "expected PEMU_COMPARE=1");
    source.image
}

fn ask(
    board: &mut ProductBoard,
    command: &str,
    limit_ms: u64,
    mut run: impl FnMut(&mut ProductBoard, u64),
) -> Vec<String> {
    let result_index = board.host.results.len();
    board.host.queue.push_back(command.into());
    for _ in (0..limit_ms).step_by(20) {
        run(board, 20);
        if let Some((_, reply)) = board.host.results.get(result_index) {
            return tokens(&reply.split_whitespace().skip(1).collect::<Vec<_>>());
        }
    }
    panic!("no result for {command} within {limit_ms} ms");
}
