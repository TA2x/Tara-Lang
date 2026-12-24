mod aot;
mod ast;
mod diagnostic;
mod interpreter;
mod lexer;
mod packages;
mod parser;
mod project;
mod resolver;
mod test_runner;
mod token;
mod types;

use interpreter::Interpreter;
use parser::Parser;
use std::{
    env, fs,
    io::{self, Read, Write},
    path::Path,
    process,
};

// Publish only complete artifacts. Never follow an output symlink or
// truncate a previous build before a successful write.
fn save(destination: &Path, bytes: &[u8]) -> io::Result<()> {
    let temp = destination.with_extension(format!("tbc.{}.tmp", process::id()));
    let mut file = fs::File::create_new(&temp)?;
    let written = file.write_all(bytes);
    drop(file);
    let result = written.and_then(|()| fs::rename(&temp, destination));
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

fn build_target(value: &str) -> Result<u16, String> {
    (0..=tara::format::MAX_MINOR)
        .find(|minor| value == format!("{}.{minor}", tara::format::VERSION))
        .ok_or_else(|| {
            format!(
                "invalid TBC target {value:?}. Choose 1.0 through 1.{}",
                tara::format::MAX_MINOR
            )
        })
}

fn usage(exe: &str) -> String {
    format!(
        "Usage: {exe} <file.tara> | --version | --help
  check|ir <file.tara>
  build <file.tara> [-o file.tbc] [--target-tbc 1.N]
  native <file.tara> [-o program]
  inspect <file.tara|file.tbc> [--json]
  verify|disassemble <file.tbc>
  run <file.tara|file.tbc> [controls] [--trust manifest]
  profile <file.tara|file.tbc> [--json] [controls] [--trust manifest]
  test [file.tara|directory] [controls]
  install|list|update|uninstall|packages
  libs|trust|untrust <file.tara|file.tbc>
Controls: {}",
        tara::cli::FLAGS
    )
}

fn main() {
    let mut args: Vec<String> = env::args().collect();
    if matches!(&args[1..], [flag] if flag == "--help" || flag == "-h") {
        println!("{}", usage(&args[0]));
        return;
    }
    if matches!(&args[1..], [flag] if flag == "--version" || flag=="-V") {
        println!("{}", tara::inspect::version("Tara"));
        return;
    }
    if args.get(1).is_some_and(|cmd| cmd == "packages") {
        if let Err(err) = packages::query(&args[2..]) {
            eprintln!("Tara packages: {err}");
            process::exit(1)
        }
        return;
    }
    if args
        .get(1)
        .is_some_and(|cmd| matches!(cmd.as_str(), "install" | "list" | "update" | "uninstall"))
    {
        if let Err(error) = packages::run(&args[1..]) {
            eprintln!("Tara {}: {error}", args[1]);
            process::exit(1)
        }
        return;
    }
    if args.get(1).is_some_and(|cmd| cmd == "test") {
        if let Err(error) = test_runner::run(&args[2..]) {
            eprintln!("Tara test: {error}");
            process::exit(1)
        }
        return;
    }
    let mut options = tara::cli::RunOptions::default();
    let mut json = false;
    if matches!(&args[1..],[cmd,_,flag] if cmd=="inspect" && flag=="--json") {
        json = true;
        args.pop();
    }
    if args.len() >= 3 && matches!(args[1].as_str(), "run" | "profile") {
        options = tara::cli::RunOptions::parse(&args[1], &args[3..]).unwrap_or_else(|e| {
            eprintln!("Tara {}: {e}", args[1]);
            process::exit(1);
        });
        args.truncate(3);
    }

    let action = |program: &tara::Verified, path: &str, command: &str| {
        use tara::native::project;
        let entry = Path::new(path);
        match command {
            "inspect" => tara::inspect::Inspection::new(program, None)
                .report(io::stdout().lock(), json)
                .map_err(|e| e.to_string()),
            "libs" => project::check(program, entry, true),
            "check" => project::check(program, entry, false),
            // SAFETY: only the operator may approve adapters via trust or
            // --trust. The CLI keeps approvals outside the project.
            "trust" => unsafe { project::trust(program, entry) },
            _ => unsafe { options.execute(program, entry) },
        }
    };
    if let [command, path] = &args[1..] {
        if command == "untrust" {
            if let Err(e) = tara::native::project::untrust(Path::new(path)) {
                eprintln!("{path}: {e}");
                process::exit(1);
            }
            return;
        }
    }
    if let [command, path] = &args[1..] {
        if path.ends_with(".tbc")
            && matches!(
                command.as_str(),
                "run" | "profile" | "inspect" | "verify" | "disassemble" | "libs" | "trust"
            )
        {
            let result =
                tara::format::read_versioned(Path::new(path)).and_then(|(module, minor)| {
                    let verified = tara::verify(module)?;
                    if command == "inspect" {
                        tara::inspect::Inspection::new(&verified, Some(minor))
                            .report(io::stdout().lock(), json)
                            .map_err(|e| e.to_string())
                    } else if matches!(command.as_str(), "run" | "profile" | "libs" | "trust") {
                        action(&verified, path, command)
                    } else if command == "disassemble" {
                        let mut out = std::io::BufWriter::new(std::io::stdout().lock());
                        tara::disassemble(&verified, &mut out).map_err(|e| e.to_string())
                    } else {
                        Ok(())
                    }
                });
            if let Err(err) = result {
                eprintln!("{path}: TVM: {err}");
                process::exit(1);
            }
            return;
        }
    }
    let mut target = None;
    if matches!(args.get(1),Some(cmd) if cmd=="build") && args.len() >= 5 {
        // Parse flag/value pairs, so an output path can never be interpreted
        // as a version flag or vice versa.
        if let Some(i) = (3..args.len() - 1)
            .step_by(2)
            .find(|&i| args[i] == "--target-tbc")
        {
            target = Some(build_target(&args[i + 1]).unwrap_or_else(|e| {
                eprintln!("Tara build: {e}");
                process::exit(1)
            }));
            args.drain(i..i + 2);
        }
    }
    let (path, mode, output) = match &args[1..] {
        [path] if path.ends_with(".tara") => (path, "ast", None),
        [command, path]
            if matches!(
                command.as_str(),
                "check"
                    | "ir"
                    | "build"
                    | "native"
                    | "run"
                    | "profile"
                    | "inspect"
                    | "libs"
                    | "trust"
            ) =>
        {
            (path, command.as_str(), None)
        }
        [command, path, flag] if command == "check" && flag == "--stdin" => (path, "check", None),
        [command, path, flag, out]
            if matches!(command.as_str(), "build" | "native") && flag == "-o" =>
        {
            (path, command.as_str(), Some(out))
        }
        _ => {
            eprintln!("{}", usage(&args[0]));
            process::exit(1);
        }
    };

    if !path.ends_with(".tara") {
        eprintln!("Error: file must have a .tara extension");
        process::exit(1);
    }

    let input = if mode == "check" && args.len() == 4 {
        let mut text = String::new();
        io::stdin().read_to_string(&mut text).map(|_| text)
    } else {
        fs::read_to_string(path)
    };
    let source = match input {
        Ok(s) => s,
        Err(err) => {
            eprintln!("Error reading '{}': {}", path, err);
            process::exit(1);
        }
    };

    if source.len() > u32::MAX as usize {
        eprintln!("Source exceeds the 4 GiB span limit");
        process::exit(1);
    }
    let mut sources = project::Sources::load(path, source).unwrap_or_else(|err| {
        eprintln!("{err}");
        process::exit(1);
    });
    let program = match Parser::project(&sources).and_then(resolver::resolve) {
        Ok(p) => p,
        Err(err) => {
            eprintln!("{}", err.report(&sources));
            process::exit(1);
        }
    };

    // The parser has linked all names. Diagnostics need only file spans and text.
    for file in &mut sources.0 {
        file.imports = Vec::new();
    }
    let mut checked = match types::check(&program) {
        Ok(checked) => checked,
        Err(err) => {
            eprintln!("{}", err.report(&sources));
            process::exit(1);
        }
    };
    if mode == "native" {
        let dest = output.map_or_else(
            || Path::new(path).with_extension(env::consts::EXE_EXTENSION),
            Into::into,
        );
        let result =
            types::ir::bytecode(&checked, &sources).and_then(|program| aot::build(&program, &dest));
        if let Err(e) = result {
            eprintln!("{path}: native build failed: {e}");
            process::exit(1);
        }
        return;
    }
    if mode == "build" {
        let destination = output.map_or_else(|| Path::new(path).with_extension("tbc"), Into::into);
        if destination.extension().is_none_or(|ext| ext != "tbc") {
            eprintln!("Output must have a .tbc extension");
            process::exit(1);
        }
        let result = types::ir::bytecode(&checked, &sources)
            .and_then(|verified|{
                if let Some(max)=target{
                    let needed=verified.module().minor();
                    if needed>max {
                        return Err(format!("program requires TBC 1.{needed}, target supports up to 1.{max}. Check the runner with tvm --version"));
                    }
                }
                tara::format::encode(verified.module())
            })
            .and_then(|bytes| {
                save(&destination, &bytes).map_err(|e| format!("{}: {e}", destination.display()))
            });
        if let Err(message) = result {
            eprintln!("{path}: build failed: {message}");
            process::exit(1);
        }
        return;
    }
    if matches!(mode, "run" | "profile" | "inspect" | "libs" | "trust")
        || (mode == "ast" && checked.collections)
        || (mode == "check" && args.len() == 3 && checked.has_native())
    {
        let result = types::ir::bytecode(&checked, &sources);
        drop(checked);
        drop(program);
        drop(sources);
        if let Err(err) = result.and_then(|module| action(&module, path, mode)) {
            eprintln!("{path}: TVM: {err}");
            process::exit(1);
        }
        return;
    }
    if mode != "ast" {
        if let Err(message) = types::ir::verify(&checked, mode == "ir", &sources) {
            eprintln!("{path}: {message}");
            process::exit(1);
        }
        return;
    }
    let numbers = std::mem::take(&mut checked.numbers);
    drop(checked);
    if let Err(err) = Interpreter::new(numbers).run(&program) {
        eprintln!("{}", err.report(&sources));
        process::exit(1);
    }
}
