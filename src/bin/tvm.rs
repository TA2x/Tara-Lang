//! Standalone runner. No lexer, parser, compiler or source files required.
use std::{env, path::Path, process::ExitCode};
use tara::{format, native::project, verify, Limits};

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
    let mut limits = Limits::default();
    let mut profile = None;
    let mut grants = Vec::new();
    let mut args = env::args().skip(1).collect::<Vec<_>>().into_iter();
    let usage = "usage: tvm file.tbc --inspect|--inspect-json or tvm file.tbc [--profile|--profile-json] [--frames N] [--fuel N] [--trust manifest]...";
    let path = args.next().ok_or(usage)?;
    if matches!(path.as_str(), "--version" | "-V") && args.len() == 0 {
        println!("{}", tara::inspect::version("tvm"));
        return Ok(());
    }
    if args.len() == 1 {
        let mode = args.clone().next().unwrap();
        if matches!(mode.as_str(), "--inspect" | "--inspect-json") {
            let (module, minor) = format::read_versioned(Path::new(&path))?;
            let verified = verify(module)?;
            return tara::inspect::Inspection::new(&verified, Some(minor))
                .report(std::io::stdout().lock(), mode == "--inspect-json")
                .map_err(|e| e.to_string());
        }
    }
    while let Some(opt) = args.next() {
        if matches!(opt.as_str(), "--profile" | "--profile-json") && profile.is_none() {
            profile = Some(opt == "--profile-json");
            continue;
        }
        let n = args.next().ok_or(usage)?;
        match opt.as_str() {
            "--trust" => grants.push(n.into()),
            "--frames" => limits.frames = n.parse().map_err(|_| usage)?,
            "--fuel" => limits.fuel = n.parse().map_err(|_| usage)?,
            _ => return Err(usage.into()),
        }
    }
    let verified = verify(format::read(Path::new(&path))?)?;
    // SAFETY: trust is granted by the operator via --trust or a saved approval.
    unsafe {
        match profile {
            Some(json) => project::profile(&verified, limits, Path::new(&path), &grants, json),
            None => project::run(&verified, limits, Path::new(&path), &grants),
        }
    }
}
