//! CLI-only UTF-8 I/O. The embedding API does not grant ambient file access.
use super::*;
use std::{
    fs::{self, File, OpenOptions},
    io::{self, BufRead, Read},
    path::{Component, Path, PathBuf},
};

const MAX_FILE: usize = 8 * 1024 * 1024;
const MAX_LINE: usize = 1024 * 1024;

// Refuse links, special files and traversal. This is a guard against mistakes,
// not isolation against another process concurrently changing the directory.
fn path(name: &str) -> io::Result<PathBuf> {
    let mut result = PathBuf::new();
    let mut parts = Path::new(name).components().peekable();
    while let Some(part) = parts.next() {
        if part == Component::CurDir {
            continue;
        }
        let Component::Normal(value) = part else {
            return Err(io::Error::other(
                "expected a relative path inside the working directory",
            ));
        };
        if value.to_string_lossy().contains(':') {
            return Err(io::Error::other("invalid path component"));
        }
        result.push(value);
        match fs::symlink_metadata(&result) {
            Ok(meta)
                if if parts.peek().is_some() {
                    meta.is_dir()
                } else {
                    meta.is_file()
                } => {}
            Err(e) if e.kind() == io::ErrorKind::NotFound && parts.peek().is_none() => {}
            Err(e) => return Err(e),
            _ => {
                return Err(io::Error::other(
                    "expected a regular file without symbolic links",
                ))
            }
        }
    }
    if result.as_os_str().is_empty() {
        return Err(io::Error::other("expected a file name"));
    }
    Ok(result)
}

pub(super) fn exists(name: &str) -> bool {
    path(name).is_ok_and(|p| p.is_file())
}

pub(super) fn write(name: &str, value: &str, append: bool) -> Result<(), String> {
    let save = || -> io::Result<()> {
        let path = path(name)?;
        if append {
            return OpenOptions::new()
                .create(true)
                .append(true)
                .open(path)?
                .write_all(value.as_bytes());
        }
        let parent = path
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new("."));
        let mut temp = tempfile::NamedTempFile::new_in(parent)?;
        temp.write_all(value.as_bytes())?;
        temp.persist(path)?;
        Ok(())
    };
    save().map_err(|e| format!("Cannot write {name}: {e}"))
}

pub(super) fn read(name: &str, limits: &mut Limits) -> Result<Value, String> {
    let file = path(name)
        .and_then(File::open)
        .map_err(|e| format!("Cannot read {name}: {e}"))?;
    let cap = MAX_FILE.min(limits.string_bytes);
    let size = file.metadata().map_err(|e| e.to_string())?.len();
    if size > cap as u64 {
        return Err("File exceeds the read limit".into());
    }
    let mut bytes = Vec::with_capacity(size as usize + 1);
    file.take(cap as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.len() > cap {
        return Err("File exceeds the read limit".into());
    }
    work(limits, bytes.len())?;
    text(
        limits,
        std::str::from_utf8(&bytes).map_err(|_| "File is not valid UTF-8")?,
    )
}

pub(super) fn line(limits: &mut Limits) -> Result<Value, String> {
    let mut input = io::stdin().lock();
    let mut bytes = Vec::new();
    let cap = MAX_LINE.min(limits.string_bytes);
    let n = input
        .by_ref()
        .take(cap as u64 + 2)
        .read_until(b'\n', &mut bytes)
        .map_err(|e| e.to_string())?;
    if n == 0 {
        return Err("End of input".into());
    }
    work(limits, n)?;
    if bytes.last() == Some(&b'\n') {
        bytes.pop();
        if bytes.last() == Some(&b'\r') {
            bytes.pop();
        }
    } else if n > cap {
        // Drain a rejected line without growing the buffer.
        let skipped = input.skip_until(b'\n').map_err(|e| e.to_string())?;
        work(limits, skipped)?;
    }
    if bytes.len() > cap {
        return Err("Line exceeds the input limit".into());
    }
    text(
        limits,
        std::str::from_utf8(&bytes).map_err(|_| "Input is not valid UTF-8")?,
    )
}
