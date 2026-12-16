mod ast;
mod diagnostic;
mod interpreter;
mod lexer;
mod parser;
mod resolver;
mod token;
mod types;

use interpreter::Interpreter;
use lexer::Lexer;
use parser::Parser;
use std::{
    env, fs,
    io::{self, Write},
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

fn main() {
    let args: Vec<String> = env::args().collect();

    if let [command, path] = &args[1..] {
        if path.ends_with(".tbc") && matches!(command.as_str(), "run" | "verify" | "disassemble") {
            let result = tara::format::read(Path::new(path))
                .and_then(tara::verify)
                .and_then(|verified| {
                    if command == "run" {
                        tara::run(&verified, tara::Limits::default())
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
    let (path, mode, output) = match &args[1..] {
        [path] if path.ends_with(".tara") => (path, "ast", None),
        [command, path] if matches!(command.as_str(), "check" | "ir" | "build" | "run") => {
            (path, command.as_str(), None)
        }
        [command, path, flag, out] if command == "build" && flag == "-o" => {
            (path, "build", Some(out))
        }
        _ => {
            eprintln!(
                "Usage: {} [check|ir|run|build] <file.tara> [-o file.tbc] or run|verify|disassemble <file.tbc>",
                args[0]
            );
            process::exit(1);
        }
    };

    if !path.ends_with(".tara") {
        eprintln!("Error: file must have a .tara extension");
        process::exit(1);
    }

    let source = match fs::read_to_string(path) {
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
    let program = match Parser::new(Lexer::new(&source))
        .parse_program()
        .and_then(resolver::resolve)
    {
        Ok(p) => p,
        Err(err) => {
            eprintln!("{}", err.render(path, &source));
            process::exit(1);
        }
    };

    let mut checked = match types::check(&program) {
        Ok(checked) => checked,
        Err(err) => {
            eprintln!("{}", err.render(path, &source));
            process::exit(1);
        }
    };
    if mode == "build" {
        let destination = output.map_or_else(|| Path::new(path).with_extension("tbc"), Into::into);
        if destination.extension().is_none_or(|ext| ext != "tbc") {
            eprintln!("Output must have a .tbc extension");
            process::exit(1);
        }
        let result = types::ir::bytecode(&checked, path, &source)
            .and_then(|verified| tara::format::encode(verified.module()))
            .and_then(|bytes| {
                save(&destination, &bytes).map_err(|e| format!("{}: {e}", destination.display()))
            });
        if let Err(message) = result {
            eprintln!("{path}: build failed: {message}");
            process::exit(1);
        }
        return;
    }
    if mode == "run" || (mode == "ast" && checked.collections) {
        let result = types::ir::bytecode(&checked, path, &source);
        drop(checked);
        drop(program);
        drop(source);
        if let Err(err) = result.and_then(|module| tara::run(&module, tara::Limits::default())) {
            eprintln!("{path}: TVM: {err}");
            process::exit(1);
        }
        return;
    }
    if mode != "ast" {
        if let Err(message) = types::ir::verify(&checked, mode == "ir", path, &source) {
            eprintln!("{path}: {message}");
            process::exit(1);
        }
        return;
    }
    let numbers = std::mem::take(&mut checked.numbers);
    drop(checked);
    if let Err(err) = Interpreter::new(numbers).run(&program) {
        eprintln!("{}", err.render(path, &source));
        process::exit(1);
    }
}
