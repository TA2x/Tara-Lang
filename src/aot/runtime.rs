// Small, dependency-free runtime linked into a native Tara program.
#![allow(unused, unused_assignments)]
use std::fmt::Write;
use std::io::Write as IoWrite;

struct Runtime {
    fuel: u64,
    remaining: usize,
    line: String,
    output: std::io::BufWriter<std::io::StdoutLock<'static>>,
}
impl Runtime {
    #[cold]
    fn trap(&mut self, reason: &str) -> ! {
        let _ = self.output.flush();
        eprintln!("Tara: {reason}");
        std::process::exit(1)
    }
    #[inline]
    fn charge(&mut self, amount: u64) {
        if amount > self.fuel {
            self.trap("instruction limit exceeded")
        }
        self.fuel -= amount;
    }
    fn part(&mut self, value: impl std::fmt::Display) {
        write!(self.line, "{value}").unwrap();
        if self.line.len() >= self.remaining {
            self.trap("output limit exceeded")
        }
    }
    fn newline(&mut self) {
        self.line.push('\n');
        if self.line.len() > self.remaining {
            self.trap("output limit exceeded")
        }
        self.remaining -= self.line.len();
        if self.output.write_all(self.line.as_bytes()).is_err() {
            self.trap("output error")
        }
        self.line.clear();
    }
    #[inline]
    fn checked(&mut self, value: Option<i64>) -> i64 {
        value.unwrap_or_else(|| self.trap("integer overflow"))
    }
    fn range_sum(&mut self, start: i64, end: i64) -> i64 {
        if start >= end {
            return 0;
        }
        let triangle = |n: i128| n * (n - 1) / 2;
        let first = triangle(start as i128);
        if start < 0 && end > 0 {
            self.checked(i64::try_from(-first).ok());
        }
        self.checked(i64::try_from(triangle(end as i128) - first).ok())
    }
}
