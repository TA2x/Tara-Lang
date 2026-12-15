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
use std::{env, fs, process};

fn main() {
    let args: Vec<String> = env::args().collect();

    let (path, check_only) = match &args[1..] {
        [path] if path != "check" => (path, false),
        [command, path] if command == "check" => (path, true),
        _ => {
            eprintln!("Usage: {} [check] <file.tara>", args[0]);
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
    if check_only {
        if let Err(message) = types::ir::verify(&checked) {
            eprintln!("{path}: E5001 internal IR error: {message}");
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
