//! Standalone runner. No lexer, parser, compiler or source files required.
use std::{env, path::Path, process::ExitCode};
use tara::{cli::RunOptions, format, verify};

fn main() -> ExitCode {
    match start() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("TVM: {e}");
            ExitCode::FAILURE
        }
    }
}

fn start() -> Result<(), String> {
    let args: Vec<_> = env::args().skip(1).collect();
    let usage = || {
        format!(
            "usage: tvm --version | --help
  tvm file.tbc --inspect|--inspect-json
  tvm file.tbc [--profile|--profile-json] [--trust manifest] [controls]
Controls: {}",
            tara::cli::FLAGS
        )
    };
    let Some((path, flags)) = args.split_first() else {
        return Err(usage());
    };
    if matches!(path.as_str(), "--help" | "-h") && flags.is_empty() {
        println!("{}", usage());
        return Ok(());
    }
    if matches!(path.as_str(), "--version" | "-V") && flags.is_empty() {
        println!("{}", tara::inspect::version("tvm"));
        return Ok(());
    }
    let path = Path::new(path);
    if let [mode] = flags {
        if matches!(mode.as_str(), "--inspect" | "--inspect-json") {
            let (module, minor) = format::read_versioned(path)?;
            let verified = verify(module)?;
            return tara::inspect::Inspection::new(&verified, Some(minor))
                .report(std::io::stdout().lock(), mode == "--inspect-json")
                .map_err(|e| e.to_string());
        }
    }
    let options = RunOptions::parse("tvm", flags)?;
    let verified = verify(format::read(path)?)?;
    // SAFETY: grants come from the operator or saved approvals.
    unsafe { options.execute(&verified, path) }
}
