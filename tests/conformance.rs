use std::{fs, path::Path, process::Command};

#[test]
fn v0_1_example_output() {
    let snapshots = Path::new("spec/v0.1/examples");
    let mut count = 0;
    for entry in fs::read_dir("examples").unwrap() {
        let source = entry.unwrap().path();
        if source.extension().is_none_or(|ext| ext != "tara") {
            continue;
        }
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
        count += 1;
    }
    assert!(count > 0);
    assert_eq!(
        count,
        fs::read_dir(snapshots).unwrap().count(),
        "missing example or orphaned snapshot"
    );
}
