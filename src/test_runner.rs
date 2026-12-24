//! Each test file runs in a fresh process. A trap or bad import in one file
//! cannot suppress the rest of the report. Discovery never follows links.
use std::{
    env, fs, io,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

fn collect(dir: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name();
        let name = name.to_string_lossy();
        if (name.ends_with("_test.tara") || (name.starts_with("test_") && name.ends_with(".tara")))
            && entry.file_type()?.is_file()
        {
            files.push(entry.path())
        }
    }
    Ok(())
}

pub fn run(args: &[String]) -> Result<(), String> {
    let (root, flags) = match args {
        [path, flags @ ..] if !path.starts_with("--") => (Path::new(path), flags),
        _ => (Path::new("."), args),
    };
    tara::cli::RunOptions::parse("test", flags)?;
    let mut files = vec![];
    if root.is_dir() {
        collect(root, &mut files).map_err(|e| e.to_string())?;
        let tests = root.join("tests");
        match fs::symlink_metadata(&tests) {
            Ok(m) if m.is_dir() => collect(&tests, &mut files).map_err(|e| e.to_string())?,
            Err(e) if e.kind() != io::ErrorKind::NotFound => return Err(e.to_string()),
            _ => {}
        }
        files.sort()
    } else if root.is_file() && root.extension().is_some_and(|s| s == "tara") {
        files.push(root.to_path_buf());
    } else {
        return Err(format!(
            "expected a directory or .tara file at {}",
            root.display()
        ));
    }
    if files.is_empty() {
        return Err(format!(
            "no tests in {}. Create a file named example_test.tara",
            root.display()
        ));
    }
    let exe = env::current_exe().map_err(|e| e.to_string())?;
    let mut failed = 0;
    for file in &files {
        let status = Command::new(&exe)
            .arg("run")
            .arg(file)
            .args(flags)
            .stdin(Stdio::null())
            .status()
            .map_err(|e| e.to_string())?;
        let result = if status.success() {
            "PASS"
        } else {
            failed += 1;
            "FAIL"
        };
        println!("{result} {}", file.display());
    }
    println!("{} passed, {failed} failed", files.len() - failed);
    if failed > 0 {
        Err("test suite failed".into())
    } else {
        Ok(())
    }
}
