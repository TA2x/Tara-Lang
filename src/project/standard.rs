//! Generate type-checked module declarations from TVM's own service table.
//! Only modules imported by a program enter its source graph.
use std::fmt::Write;
use tara::{format::Kind, standard::Service};

fn spelling(k: Kind) -> &'static str {
    match k {
        Kind::Nil => "void",
        Kind::Bool => "bool",
        Kind::Str => "String",
        Kind::Int => "int",
        Kind::Float => "float",
        _ => unreachable!("standard type"),
    }
}

pub(super) fn source(module: &str) -> Option<String> {
    let extra = match module {
        "math" => include_str!("../../stdlib/math.tara"),
        "strings" | "file" | "collections" => "",
        "testing" => include_str!("../../stdlib/testing.tara"),
        "console" => include_str!("../../stdlib/console.tara"),
        _ => return None,
    };
    let mut source = String::new();
    for service in Service::ALL {
        let spec = service.signature();
        if spec.module != module {
            continue;
        }
        if !spec.name.starts_with('_') {
            source.push_str("public ");
        }
        write!(source, "native \"{module}\" func {}(", spec.name).unwrap();
        for (index, (arg, kind)) in spec.args.iter().enumerate() {
            if index > 0 {
                source.push_str(", ")
            }
            write!(source, "{arg}: {}", spelling(*kind)).unwrap();
        }
        writeln!(
            source,
            "): {}{}",
            spelling(spec.result),
            if spec.throws { " throws" } else { "" }
        )
        .unwrap();
    }
    source.push_str(extra);
    Some(source)
}
