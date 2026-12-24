//! CLI policy. A project never supplies its own permission to load code.
use super::{name, package, Bindings, Code};
use crate::{Limits, Verified};
use sha2::{Digest, Sha256};
use std::{
    collections::{BTreeSet, HashMap},
    env, fs,
    io::Write,
    path::{Path, PathBuf},
};

type Packages = HashMap<String, package::Artifact>;

fn required(program: &Verified) -> BTreeSet<&str> {
    let m = program.module();
    m.functions
        .iter()
        .filter_map(|f| f.blocks[0].ops.first())
        .filter(|op| op.code == Code::Native)
        .map(|op| name(m, op.b).expect("verified package"))
        .collect()
}

fn receipt(entry: &Path) -> Result<PathBuf, String> {
    let root = env::var_os("TARA_HOME")
        .map(PathBuf::from)
        .or_else(|| env::home_dir().map(|p| p.join(".tara")))
        .filter(|p| p.is_absolute())
        .ok_or("set TARA_HOME to an absolute private directory")?;
    // An adjacent build and its source share one approval. Moving a project
    // or changing its entry name requires a new approval.
    let key = entry
        .canonicalize()
        .map_err(|e| e.to_string())?
        .with_extension("");
    let hash = Sha256::digest(key.as_os_str().as_encoded_bytes());
    Ok(root.join("trust-v1").join(format!("{hash:x}")))
}

fn discover(
    program: &Verified,
    entry: &Path,
    optional: bool,
    report: bool,
) -> Result<(Packages, String), String> {
    let mut found = HashMap::new();
    let mut pin = Sha256::new();
    let packages = required(program);
    if packages.is_empty() {
        return Ok((found, String::new()));
    }
    let absolute = entry.canonicalize().map_err(|e| e.to_string())?;
    let parent = absolute.parent().ok_or("invalid project path")?;
    let mut roots = vec![parent.join("native"), parent.join("target/native")];
    // An editor may run from the source directory and a terminal from
    // the repository root. Prefer the same project build in both cases.
    if let Some(root) = parent
        .ancestors()
        .find(|p| p.join("tara.toml").is_file() || p.join("Cargo.toml").is_file())
    {
        if root != parent {
            roots.push(root.join("target/native"));
        }
    } else {
        roots.push(PathBuf::from("target/native"));
    }
    for package in packages {
        let mut manifest = None;
        for root in &roots {
            let path = root.join(format!("{package}.manifest"));
            match fs::symlink_metadata(&path) {
                Ok(_) => {
                    manifest = Some(path);
                    break;
                }
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => continue,
                Err(e) => return Err(format!("{}: {e}", path.display())),
            }
        }
        let Some(path) = manifest else {
            if optional {
                continue;
            }
            return Err(format!("native package '{package}' requires explicit trust. Build or install {package}.manifest and its library in {} or target/native, then run Tara libs {}", roots[0].display(),entry.display()));
        };
        let (actual, mut artifact) =
            package::read(&path).map_err(|e| format!("{}: {e}", path.display()))?;
        if actual != package {
            return Err(format!(
                "{}: expected package '{package}', found '{actual}'",
                path.display()
            ));
        }
        let dir = path
            .parent()
            .unwrap()
            .canonicalize()
            .map_err(|e| e.to_string())?;
        artifact.source = dir.join(artifact.source.file_name().unwrap());
        if report || optional {
            artifact.check()?;
        }
        if report {
            println!(
                "{package}  {}  sha256={}",
                artifact.source.display(),
                artifact.digest
            );
        }
        for part in [
            package.as_bytes(),
            artifact.source.as_os_str().as_encoded_bytes(),
            artifact.digest.as_bytes(),
        ] {
            pin.update((part.len() as u64).to_le_bytes());
            pin.update(part);
        }
        found.insert(actual, artifact);
    }
    Ok((found, format!("{:x}", pin.finalize())))
}

/// Check available artifacts without invoking a dynamic loader. An ordinary
/// check may target a different machine. An explicit library audit is strict.
pub fn check(program: &Verified, entry: &Path, strict: bool) -> Result<(), String> {
    let (found, pin) = discover(program, entry, !strict, strict)?;
    if strict {
        if found.is_empty() {
            println!("No native packages required.");
        } else if approved(entry, &pin)? {
            println!("Approved for this entry.");
        } else {
            println!(
                "After reviewing these libraries, run Tara trust {}",
                entry.display()
            );
        }
    }
    Ok(())
}

fn approved(entry: &Path, pin: &str) -> Result<bool, String> {
    let path = receipt(entry)?;
    match fs::symlink_metadata(&path) {
        Ok(meta) if meta.is_file() && meta.len() == 64 => {
            Ok(fs::read(path).map_err(|e| e.to_string())? == pin.as_bytes())
        }
        Ok(_) => Ok(false),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(e) => Err(e.to_string()),
    }
}

/// # Safety
/// The operator must have explicitly approved loading the discovered
/// adapters and dependencies. Constructors and resolvers execute here.
pub unsafe fn trust(program: &Verified, entry: &Path) -> Result<(), String> {
    let (found, pin) = discover(program, entry, false, false)?;
    if found.is_empty() {
        return Err("no native packages to approve".into());
    }
    let path = receipt(entry)?;
    // Only record trust after every hash, ABI and signature has passed.
    drop(Bindings::link(program.module(), found)?);
    let dir = path.parent().unwrap();
    let save = || -> std::io::Result<()> {
        fs::create_dir_all(dir)?;
        let mut file = tempfile::NamedTempFile::new_in(dir)?;
        file.write_all(pin.as_bytes())?;
        file.persist(&path)?;
        Ok(())
    };
    save().map_err(|e| format!("{}: {e}", path.display()))?;
    println!(
        "Approved native libraries for {}. Run with Tara run {}",
        entry.display(),
        entry.display()
    );
    Ok(())
}

pub fn untrust(entry: &Path) -> Result<(), String> {
    match fs::remove_file(receipt(entry)?) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e.to_string()),
    }
}

/// # Safety
/// Only the CLI operator may grant trust. Protect TARA_HOME and the OS loader
/// environment. One-shot manifests take precedence over saved approvals.
pub unsafe fn run(
    program: &Verified,
    limits: Limits,
    entry: &Path,
    grants: &[PathBuf],
) -> Result<(), String> {
    crate::run_bound(
        program,
        limits,
        load_approved(program, entry, grants)?,
        true,
    )
}

/// Execute under the same trust and host policy as run and report to stderr.
///
/// # Safety
/// The caller must enforce the same operator approvals as [run].
pub unsafe fn profile(
    program: &Verified,
    mut limits: Limits,
    entry: &Path,
    grants: &[PathBuf],
    json: bool,
) -> Result<(), String> {
    let bindings = load_approved(program, entry, grants)?;
    let mut counters = crate::vm::profile::Counters::new(program.module(), limits);
    let mut out = std::io::BufWriter::new(std::io::stdout().lock());
    let start = std::time::Instant::now();
    let result = crate::vm::execute_bound(
        program,
        &mut limits,
        &mut out,
        bindings,
        true,
        &mut counters,
    );
    out.flush().map_err(|e| e.to_string())?;
    let profile = counters.finish(limits, start.elapsed().as_nanos());
    profile
        .report(std::io::stderr().lock(), json)
        .map_err(|e| e.to_string())?;
    result
}

unsafe fn load_approved(
    program: &Verified,
    entry: &Path,
    grants: &[PathBuf],
) -> Result<Bindings, String> {
    if !grants.is_empty() || required(program).is_empty() {
        return Bindings::load(program.module(), grants);
    }
    let (found, pin) = discover(program, entry, false, false)?;
    if !approved(entry, &pin)? {
        let names = required(program).into_iter().collect::<Vec<_>>().join(", ");
        return Err(format!("native package '{names}' requires explicit trust. Run Tara libs {} to review, then Tara trust {} once",entry.display(),entry.display()));
    }
    // Never reread manifests after comparing the approval. Staging checks
    // the bytes against the exact digests covered by the saved receipt.
    Bindings::link(program.module(), found)
}
