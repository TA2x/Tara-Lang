mod common;

use std::{fs, path::Path, process::Command};

#[test]
fn program_output_matches_snapshots() {
    let snapshots = Path::new("tests/expected");
    let mut seen = std::collections::HashSet::new();
    for source in common::programs()
        .into_iter()
        .chain(["examples/modules/scoreboard.tara".into()])
    {
        let snapshot = snapshots
            .join(source.file_stem().unwrap())
            .with_extension("stdout");
        let expected = fs::read_to_string(&snapshot)
            .unwrap_or_else(|e| panic!("{}: {e}", snapshot.display()))
            .replace("\r\n", "\n")
            .replace("\\s\n", " \n");
        let output = Command::new(env!("CARGO_BIN_EXE_Tara"))
            .arg(&source)
            .output()
            .unwrap();
        assert!(
            output.status.success() && output.stderr.is_empty(),
            "{source:?}: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        assert_eq!(
            String::from_utf8(output.stdout).unwrap(),
            expected,
            "{source:?}"
        );
        assert!(
            seen.insert(snapshot),
            "duplicate program name in {source:?}"
        );
    }
    assert!(!seen.is_empty());
    assert_eq!(
        seen.len(),
        fs::read_dir(snapshots).unwrap().count(),
        "missing example or orphaned snapshot"
    );
}
