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
use std::{env, fs, path::Path, process};

fn main() {
    let args: Vec<String> = env::args().collect();

    let (path, mode, output) = match &args[1..] {
        [path] if path.ends_with(".tara") => (path, "run", None),
        [command, path] if matches!(command.as_str(), "check" | "ir" | "build") => {
            (path, command.as_str(), None)
        }
        [command, path, flag, out] if command == "build" && flag == "-o" => {
            (path, "build", Some(out))
        }
        _ => {
            eprintln!(
                "Usage: {} [check|ir|build] <file.tara> [-o file.tbc]",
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

    let checked = match types::check(&program) {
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
        let result = types::ir::bytecode(&checked)
            .and_then(|verified| tara::format::encode(verified.module()))
            .and_then(|bytes| {
                fs::write(&destination, bytes)
                    .map_err(|e| format!("{}: {e}", destination.display()))
            });
        if let Err(message) = result {
            eprintln!("{path}: build failed: {message}");
            process::exit(1);
        }
        return;
    }
    if mode != "run" {
        if let Err(message) = types::ir::verify(&checked, mode == "ir") {
            eprintln!("{path}: {message}");
            process::exit(1);
        }
        return;
    }
    drop(checked);

    if let Err(err) = Interpreter::new().run(&program) {
        eprintln!("{}", err.render(path, &source));
        process::exit(1);
    }
}
