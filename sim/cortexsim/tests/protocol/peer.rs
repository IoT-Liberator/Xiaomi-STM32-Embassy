use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};
use std::time::{Duration, Instant};

pub struct Peer {
    child: Child,
    input: Option<ChildStdin>,
    output: BufReader<ChildStdout>,
}

impl Peer {
    pub fn spawn(command: &mut Command, name: &str) -> Self {
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .unwrap_or_else(|error| panic!("start {name}: {error}"));
        Self {
            input: child.stdin.take(),
            output: BufReader::new(child.stdout.take().unwrap()),
            child,
        }
    }

    pub fn write(&mut self, line: &str) {
        let input = self.input.as_mut().expect("peer input is closed");
        writeln!(input, "{line}").expect("write to peer");
        input.flush().expect("flush to peer");
    }

    pub fn ask(&mut self, line: &str) -> String {
        self.write(line);
        let mut reply = String::new();
        self.output.read_line(&mut reply).expect("read peer reply");
        assert!(reply.ends_with('\n'), "peer ended without a complete reply");
        reply.pop();
        reply
    }

    pub fn close(&mut self) {
        drop(self.input.take());
        let expiry = Instant::now() + Duration::from_secs(10);
        loop {
            if let Some(status) = self.child.try_wait().expect("wait for peer") {
                assert!(status.success(), "peer ended with {status}");
                return;
            }
            assert!(Instant::now() < expiry, "peer did not exit after EOF");
            std::thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Drop for Peer {
    fn drop(&mut self) {
        if matches!(self.child.try_wait(), Ok(None)) {
            let _ = self.child.kill();
            let _ = self.child.wait();
        }
    }
}
