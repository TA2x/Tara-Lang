//! Embed the same declarations that readers and editors see in stdlib/.
//! Only imported modules enter the project. Collections are compiler built-ins.
const MODULES: &[(&str, &str)] = &[
    ("IO", include_str!("../../stdlib/IO.tara")),
    ("File", include_str!("../../stdlib/File.tara")),
    ("Math", include_str!("../../stdlib/Math.tara")),
    ("Strings", include_str!("../../stdlib/Strings.tara")),
    ("Testing", include_str!("../../stdlib/Testing.tara")),
    ("Iter", include_str!("../../stdlib/Iter.tara")),
    ("JSON", include_str!("../../stdlib/JSON.tara")),
    ("Dict", include_str!("../../stdlib/Dict.tara")),
    ("TCP", include_str!("../../stdlib/TCP.tara")),
    ("UDP", include_str!("../../stdlib/UDP.tara")),
    ("HTTP", include_str!("../../stdlib/HTTP.tara")),
    ("SQLite", include_str!("../../stdlib/SQLite.tara")),
    ("Collections", ""),
];

pub(crate) fn is_module(module: &str) -> bool {
    MODULES
        .iter()
        .any(|&(name, _)| name.eq_ignore_ascii_case(module))
}

pub(super) fn suggestion(module: &str) -> Option<&'static str> {
    if module.eq_ignore_ascii_case("console") {
        return Some("IO");
    }
    MODULES
        .iter()
        .map(|&(name, _)| name)
        .find(|name| name.eq_ignore_ascii_case(module))
}

pub(super) fn source(module: &str) -> Option<String> {
    MODULES
        .iter()
        .find(|&&(name, _)| name == module)
        .map(|&(_, text)| text.to_owned())
}

#[test]
fn bundled_declarations_match_tvm_services() {
    use tara::{format::Kind, standard::Service};

    fn spelling(kind: Kind) -> &'static str {
        match kind {
            Kind::Nil => "void",
            Kind::Bool => "bool",
            Kind::Str => "String",
            Kind::Json => "Json",
            Kind::Int => "int",
            Kind::Float => "float",
            _ => panic!("unsupported standard type"),
        }
    }

    let mut expected = Vec::new();
    for service in Service::ALL {
        let spec = service.signature();
        let args = spec
            .args
            .iter()
            .map(|(name, kind)| format!("{name}: {}", spelling(*kind)))
            .collect::<Vec<_>>()
            .join(", ");
        let visibility = if spec.name.starts_with('_') {
            ""
        } else {
            "public "
        };
        let throws = if spec.throws { " throws" } else { "" };
        let declaration = format!(
            "{visibility}native \"{}\" func {}({args}): {}{throws}",
            spec.module,
            spec.name,
            spelling(spec.result)
        );
        expected.push((spec.module, declaration));
    }
    let mut actual = Vec::new();
    for &(module, text) in MODULES {
        for line in text.lines().map(str::trim) {
            if line.starts_with("native ") || line.starts_with("public native ") {
                actual.push((module, line.to_owned()));
            }
        }
    }
    expected.sort_unstable();
    actual.sort_unstable();
    assert_eq!(actual, expected);
}
