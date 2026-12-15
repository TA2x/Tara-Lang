use std::{fs, path::PathBuf};

// The public examples and regression fixtures share the same output and
// portability checks. Each file stem identifies one snapshot and artifact.
pub fn programs() -> Vec<PathBuf> {
    let mut paths = Vec::new();
    for directory in ["examples", "tests/fixtures"] {
        for entry in fs::read_dir(directory).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_some_and(|ext| ext == "tara") {
                paths.push(path);
            }
        }
    }
    paths.sort();
    paths
}
