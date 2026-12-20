//! Portable Tara bytecode. This crate has no dependency on the source compiler.
pub mod format;
pub mod native;
pub mod number;
mod verify;
pub use verify::{verify, verify_with_context, Verified};
mod vm;
pub use vm::{execute, execute_with_trust, Limits};

pub fn run(program: &Verified, limits: Limits) -> Result<(), String> {
    run_with_trust(program, limits, &[])
}

pub fn run_with_trust(
    program: &Verified,
    limits: Limits,
    grants: &[std::path::PathBuf],
) -> Result<(), String> {
    use std::io::{self, Write};
    let mut out = io::BufWriter::new(io::stdout().lock());
    let result = execute_with_trust(program, limits, &mut out, grants);
    out.flush().map_err(|e| e.to_string())?;
    result
}
mod disasm;
pub use disasm::disassemble;
