use super::{abi, identifier};
use libloading::Library;
use sha2::{Digest, Sha256};
use std::{
    collections::HashMap,
    env::consts::{ARCH, DLL_SUFFIX, OS},
    fs::{self, File},
    io::{Read, Write},
    path::{Path, PathBuf},
};
use tempfile::TempDir;

pub(super) struct Artifact {
    pub(super) source: PathBuf,
    pub(super) digest: String,
}

pub(super) fn read(path: &Path) -> Result<(String, Artifact), String> {
    let mut text = String::new();
    if !fs::symlink_metadata(path)
        .map_err(|e| format!("{}: {e}", path.display()))?
        .is_file()
    {
        return Err("expected a regular native manifest file".into());
    }
    let file = File::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    if !file.metadata().map_err(|e| e.to_string())?.is_file() {
        return Err("expected a native manifest file".into());
    }
    file.take(8193)
        .read_to_string(&mut text)
        .map_err(|e| e.to_string())?;
    if text.len() > 8192 {
        return Err("native manifest too large".into());
    }
    let mut fields = HashMap::new();
    for line in text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
    {
        let (key, value) = line
            .split_once('=')
            .ok_or("expected key=value in native manifest")?;
        let key = key.trim();
        if !matches!(key, "name" | "abi" | "os" | "arch" | "library" | "sha256")
            || fields.insert(key, value.trim()).is_some()
        {
            return Err(format!("unknown or duplicate native manifest key '{key}'"));
        }
    }
    let field = |key: &str| {
        fields
            .get(key)
            .copied()
            .ok_or_else(|| format!("missing native manifest key '{key}'"))
    };
    let name = field("name")?;
    if !identifier(name) {
        return Err("invalid native package name".into());
    }
    if field("abi")? != abi::VERSION.to_string() {
        return Err("unsupported native ABI version".into());
    }
    if field("os")? != OS || field("arch")? != ARCH {
        return Err(format!(
            "native package '{name}' requires a build for {OS}/{ARCH}"
        ));
    }
    let library = field("library")?;
    if !library.strip_suffix(DLL_SUFFIX).is_some_and(identifier) {
        return Err(format!(
            "expected a plain library filename ending in {DLL_SUFFIX}"
        ));
    }
    let digest = field("sha256")?;
    if digest.len() != 64 || !digest.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err("invalid native SHA-256 digest".into());
    }
    Ok((
        name.into(),
        Artifact {
            source: path.with_file_name(library),
            digest: digest.to_ascii_lowercase(),
        },
    ))
}

pub(super) struct Staged {
    dir: TempDir,
    path: PathBuf,
}

impl Artifact {
    pub fn check(&self) -> Result<(), String> {
        self.stream(std::io::sink())
            .map_err(|e| format!("{}: {e}", self.source.display()))
    }

    pub fn stage(self) -> Result<Staged, String> {
        self.copy_verified()
            .map_err(|e| format!("{}: {e}", self.source.display()))
    }

    // Hash exactly the bytes copied into a private directory. Never reopen
    // the original path after verifying it. Memory stays bounded for large DLLs.
    fn copy_verified(&self) -> std::io::Result<Staged> {
        let dir = private_temp_dir()?;
        let path = dir
            .path()
            .canonicalize()?
            .join(self.source.file_name().unwrap());
        self.stream(File::create_new(&path)?)?;
        Ok(Staged { dir, path })
    }

    fn stream(&self, mut copy: impl Write) -> std::io::Result<()> {
        let meta = fs::symlink_metadata(&self.source)?;
        if !meta.is_file() {
            return Err(std::io::Error::other("expected a regular library file"));
        }
        let mut input = File::open(&self.source)?;
        let mut hash = Sha256::new();
        let mut buf = [0; 32768];
        loop {
            let n = input.read(&mut buf)?;
            if n == 0 {
                break;
            }
            hash.update(&buf[..n]);
            copy.write_all(&buf[..n])?;
        }
        if format!("{:x}", hash.finalize()) != self.digest {
            return Err(std::io::Error::other("native SHA-256 mismatch"));
        }
        Ok(())
    }
}

fn private_temp_dir() -> std::io::Result<TempDir> {
    let mut builder = tempfile::Builder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        builder.permissions(fs::Permissions::from_mode(0o700));
    }
    builder.prefix("tara-").tempdir()
}

pub(super) struct Loaded {
    pub resolve: abi::Resolve,
    // Field order matters on Windows. Unload before removing the staged file.
    _library: Library,
    _dir: TempDir,
}

impl Staged {
    pub fn load(self) -> Result<Loaded, String> {
        // SAFETY: the user explicitly trusts the manifest and its dependencies
        // to provide the ABI v1 entry point and safe initialization/teardown.
        let library = unsafe { Library::new(&self.path) }
            .map_err(|e| format!("cannot load native library: {e}"))?;
        let resolve = unsafe {
            *library
                .get::<abi::Resolve>(b"tara_resolve_v1\0")
                .map_err(|e| format!("missing tara_resolve_v1: {e}"))?
        };
        Ok(Loaded {
            resolve,
            _library: library,
            _dir: self.dir,
        })
    }
}
