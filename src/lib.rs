//! Portable Tara bytecode. This crate has no dependency on the source compiler.
pub mod format;
pub mod number;
mod verify;
pub use verify::{verify, verify_with_context, Verified};
mod vm;
pub use vm::{execute, Limits};

pub fn run(program: &Verified, limits: Limits) -> Result<(), String> {
    use std::io::{self, Write};
    let mut out = io::BufWriter::new(io::stdout().lock());
    let result = execute(program, limits, &mut out);
    out.flush().map_err(|e| e.to_string())?;
    result
}
mod disasm;
pub use disasm::disassemble;
