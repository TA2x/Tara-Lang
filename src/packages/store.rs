//! Bounded source snapshots. Only the index lives in the project. The compiler
//! fetches verified blobs on demand and never evaluates a package's host paths.
use super::*;
use sha2::{Digest, Sha256};
use std::io::{Read, Write};

pub const MANIFEST: usize = 256 * 1024;
pub const LOCK: usize = 4 * 1024 * 1024;
pub const MAX_FILE: usize = 4 * 1024 * 1024;
pub const MAX_TOTAL: usize = 32 * 1024 * 1024;
pub const MAX_TREES: usize = 1024;

pub fn home() -> Result<PathBuf> {
    let base = std::env::var_os("TARA_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::home_dir().map(|p| p.join(".tara")))
        .filter(|p| p.is_absolute())
        .ok_or("set TARA_HOME to an absolute private directory")?;
    Ok(base.join("packages/v1"))
}

pub fn hash(bytes: &[u8]) -> String {
    format!("{:x}", Sha256::digest(bytes))
}
pub fn valid_hash(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

pub fn read(path: &Path, cap: usize) -> Result<String> {
    let meta = fs::symlink_metadata(path)?;
    if !meta.is_file() || meta.len() > cap as u64 {
        return Err(format!(
            "{} must be a regular file of at most {cap} bytes",
            path.display()
        )
        .into());
    }
    let mut text = String::new();
    fs::File::open(path)?
        .take(cap as u64 + 1)
        .read_to_string(&mut text)?;
    if text.len() > cap {
        return Err("input too large".into());
    }
    Ok(text)
}

pub fn atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    let mut tmp = tempfile::NamedTempFile::new_in(path.parent().unwrap())?;
    tmp.write_all(bytes)?;
    tmp.as_file().sync_all()?;
    tmp.persist(path)?;
    Ok(())
}

pub fn component(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 128
        && !name.ends_with(['.', ' '])
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._- ".contains(&b))
        && !matches!(
            name.split('.')
                .next()
                .unwrap()
                .to_ascii_lowercase()
                .as_str(),
            "con"
                | "prn"
                | "aux"
                | "nul"
                | "com1"
                | "com2"
                | "com3"
                | "com4"
                | "com5"
                | "com6"
                | "com7"
                | "com8"
                | "com9"
                | "lpt1"
                | "lpt2"
                | "lpt3"
                | "lpt4"
                | "lpt5"
                | "lpt6"
                | "lpt7"
                | "lpt8"
                | "lpt9"
        )
}

pub fn portable(path: &str) -> bool {
    path.len() <= 512 && path.split('/').count() <= 64 && path.split('/').all(component)
}

pub fn index_hash(files: &BTreeMap<String, String>) -> Result<String> {
    if !files.contains_key("lib.tara") {
        return Err("package needs a lib.tara entry".into());
    }
    let mut digest = Sha256::new();
    let mut names = std::collections::HashSet::new();
    for (key, hash) in files {
        if !portable(key) || !valid_hash(hash) || !names.insert(key.to_ascii_lowercase()) {
            return Err(format!("invalid or case-colliding package file '{key}'").into());
        }
        digest.update((key.len() as u64).to_le_bytes());
        digest.update(key.as_bytes());
        digest.update(hash.as_bytes());
    }
    Ok(format!("{:x}", digest.finalize()))
}

pub fn blob(cache: &Path, hash: &str) -> Result<String> {
    if !valid_hash(hash) {
        return Err("invalid locked digest".into());
    }
    let source = read(&cache.join(hash), MAX_FILE)?;
    if self::hash(source.as_bytes()) != hash {
        return Err("cache integrity check failed".into());
    }
    Ok(source)
}

#[derive(Default)]
pub struct Snapshot {
    pub files: BTreeMap<String, String>,
    pub bytes: usize,
}

impl Snapshot {
    pub fn add(&mut self, cache: &Path, name: String, mut text: String) -> Result<()> {
        self.bytes += text.len();
        if self.bytes > MAX_TOTAL
            || self.files.len() >= MAX_TREES
            || text.len() > MAX_FILE
            || (name == "tara.toml" && text.len() > MANIFEST)
        {
            return Err("package exceeds snapshot limits".into());
        }
        if text.contains("\r\n") {
            text = text.replace("\r\n", "\n")
        }
        let digest = hash(text.as_bytes());
        if blob(cache, &digest).is_err() {
            atomic(&cache.join(&digest), text.as_bytes())?;
        }
        if self.files.insert(name, digest).is_some() {
            return Err("duplicate package file".into());
        }
        Ok(())
    }
}

pub fn local(root: &Path, path: &str, cache: &Path) -> Result<Snapshot> {
    if !portable(path) {
        return Err("expected a relative package path inside the project".into());
    }
    let mut base = root.to_owned();
    for part in path.split('/') {
        base.push(part);
        if !fs::symlink_metadata(&base)?.is_dir() {
            return Err("package must be a directory without symlinks".into());
        }
    }
    let mut out = Snapshot::default();
    let mut pending = vec![String::new()];
    let mut entries = 0;
    while let Some(prefix) = pending.pop() {
        for entry in fs::read_dir(base.join(&prefix))? {
            entries += 1;
            if entries > 8192 {
                return Err("too many package directory entries".into());
            }
            let entry = entry?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| "non-UTF-8 file name")?;
            let kind = entry.file_type()?;
            if !kind.is_file() && !kind.is_dir() {
                return Err("links and special files are not supported in packages".into());
            }
            if matches!(name.as_str(), ".git" | "target" | ".tara") {
                continue;
            }
            let key = format!("{prefix}{name}");
            if kind.is_dir() {
                if !portable(&key) {
                    return Err(format!("invalid package directory '{key}'").into());
                }
                pending.push(format!("{key}/"));
            } else if key == "tara.toml" || key.ends_with(".tara") {
                if !portable(&key) {
                    return Err(format!("invalid package file '{key}'").into());
                }
                out.add(cache, key, read(&entry.path(), MAX_FILE)?)?;
            }
        }
    }
    Ok(out)
}
