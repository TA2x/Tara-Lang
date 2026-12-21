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

pub(super) fn suggestion(module: &str) -> Option<&'static str> {
    if module.eq_ignore_ascii_case("console") {
        return Some("IO");
    }
    Service::ALL
        .iter()
        .map(|service| service.signature().module)
        .chain(["Collections"])
        .find(|candidate| candidate.eq_ignore_ascii_case(module))
}

pub(super) fn source(module: &str) -> Option<String> {
    let extra = match module {
        "Math" => include_str!("../../stdlib/Math.tara"),
        "Strings" | "File" | "Collections" => "",
        "Testing" => include_str!("../../stdlib/Testing.tara"),
        "IO" => include_str!("../../stdlib/IO.tara"),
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
