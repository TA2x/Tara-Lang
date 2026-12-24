//! Portable Tara bytecode. This crate has no dependency on the source compiler.
pub mod cli;
pub mod format;
pub mod inspect;
pub mod native;
pub mod number;
pub mod standard;
mod verify;
pub use verify::{verify, verify_with_context, Verified};
mod vm;
pub use vm::{execute, execute_with_trust, Limits};

pub fn run(program: &Verified, limits: Limits) -> Result<(), String> {
    // SAFETY: no code can be loaded without a grant.
    unsafe { run_with_trust(program, limits, &[]) }
}

/// Run with explicitly trusted native manifests and write to stdout.
///
/// # Safety
/// Each manifest must satisfy the safety contract of [execute_with_trust].
pub unsafe fn run_with_trust(
    program: &Verified,
    limits: Limits,
    grants: &[std::path::PathBuf],
) -> Result<(), String> {
    let bindings = native::Bindings::load(program.module(), grants)?;
    run_bound(program, limits, bindings, false)
}

fn run_bound(
    program: &Verified,
    mut limits: Limits,
    bindings: native::Bindings,
    host_io: bool,
) -> Result<(), String> {
    use std::io::{self, Write};
    let mut out = io::BufWriter::new(io::stdout().lock());
    let result = vm::execute_bound(program, &mut limits, &mut out, bindings, host_io, &mut ());
    out.flush().map_err(|e| e.to_string())?;
    result
}
mod disasm;
pub use disasm::disassemble;
