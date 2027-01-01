//! Drive a real request and hold the transmitter busy by changing its baud divider.
use cortexsim_core::mcu::Stop;
use firmware_scenarios::assembly::ProductBoard;

pub struct SlowReply {
    divider: u32,
    original: u32,
    completed: usize,
    control: u32,
    status: u32,
    enable: u32,
}

impl SlowReply {
    pub fn start(board: &mut ProductBoard, request: &str, modern_uart: bool) -> Self {
        let base = board.product.uart_base(board.product.miio);
        let (divider, control, status, enable) = if modern_uart {
            (base + 0x0c, base, base + 0x1c, 1)
        } else {
            (base + 8, base + 0x0c, base, 1 << 13)
        };
        let sys = board.mcu.sys.clone();
        let reply = Self {
            divider,
            original: sys.p.probe_read(&sys, divider, 4),
            completed: board.host.results.len(),
            control,
            status,
            enable,
        };
        assert_ne!(reply.original, 0, "radio UART not initialized");
        let from = board.host.sent.len();
        reply.set_divider(board, 0x9000);
        board.host.queue.push_back(request.to_owned());
        for _ in 0..2000 {
            assert_eq!(board.run_ms(1), Stop::Reached);
            if board.host.sent[from..]
                .iter()
                .any(|(_, sent)| sent.trim_end() == request)
                && sys.p.probe_read(&sys, status, 4) & (1 << 7) == 0
            {
                reply.assert_pending(board);
                return reply;
            }
        }
        panic!("no occupied TX register for {request}");
    }

    pub fn assert_pending(&self, board: &ProductBoard) {
        assert_eq!(
            board.host.results.len(),
            self.completed,
            "slow reply completed"
        );
    }

    pub fn restore(self, board: &mut ProductBoard) {
        let sys = board.mcu.sys.clone();
        let radio = board.product.miio;
        // Buffered writers may clear TC when aborting at their deadline.
        // On that UART, require a full quiet window with TXE set instead:
        // 40 ms exceeds two 8N1 frames at this divider on each test board.
        let mut quiet_ms = 0;
        for _ in 0..250 {
            let status = sys.p.probe_read(&sys, self.status, 4);
            if status & (1 << 6) != 0 || quiet_ms >= 40 {
                self.set_divider(board, self.original);
                return;
            }
            let sent = board.serial[radio].len();
            assert_eq!(board.run_ms(20), Stop::Reached);
            quiet_ms = if self.enable != 1
                && status & (1 << 7) != 0
                && board.serial[radio].len() == sent
            {
                quiet_ms + 20
            } else {
                0
            };
        }
        panic!("slow reply did not complete before reconfiguring the UART");
    }

    fn set_divider(&self, board: &ProductBoard, value: u32) {
        let sys = &board.mcu.sys;
        // GD32 and STM32F0 require UE clear for baud divider writes.
        let enabled = sys.p.probe_read(sys, self.control, 4);
        assert_ne!(enabled & self.enable, 0);
        sys.p
            .probe_write(sys, self.control, 4, enabled & !self.enable);
        sys.p.probe_write(sys, self.divider, 4, value);
        sys.p.probe_write(sys, self.control, 4, enabled);
    }
}

/// 91:30 places the conditional-settings generation after power and mode.
pub fn generation(fields: &str) -> u16 {
    fields
        .trim_matches('"')
        .split(',')
        .nth(2)
        .unwrap()
        .parse()
        .unwrap()
}
