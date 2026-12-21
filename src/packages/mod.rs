//! Compiler-side package management. Only explicit package commands can write
//! metadata or populate the cache. TVM never needs this module.
mod git;
mod graph;
mod store;
mod transaction;
use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    path::{Path, PathBuf},
};
use toml_edit::{DocumentMut, InlineTable, Item, Table, Value};

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;
type Dependencies = BTreeMap<String, Spec>;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged, deny_unknown_fields)]
enum Spec {
    Local {
        path: String,
    },
    Github {
        github: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        version: Option<String>,
    },
}
impl Spec {
    fn origin(&self) -> String {
        match self {
            Self::Local { path } => format!("path:{path}"),
            Self::Github { github, .. } => format!("github:{}", github.to_ascii_lowercase()),
        }
    }
    fn validate(&self) -> Result<()> {
        match self {
            Self::Local { path } if !store::portable(path) => {
                Err("expected a relative package path inside the project".into())
            }
            Self::Local { .. } => Ok(()),
            Self::Github { github, version } => git::validate(github, version.as_deref()),
        }
    }
    fn matches(&self, pkg: &Package) -> bool {
        match self {
            Self::Local { .. } => pkg.revision.is_none(),
            Self::Github { version, .. } => pkg
                .revision
                .as_ref()
                .is_some_and(|r| r.matches(version.as_deref())),
        }
    }
}

#[derive(Deserialize, Default)]
#[serde(deny_unknown_fields)]
struct Manifest {
    #[serde(default)]
    dependencies: Dependencies,
}

fn alias(name: &str) -> Result<()> {
    if name.len() > 96
        || !name.starts_with(|c: char| c.is_ascii_lowercase())
        || !name
            .bytes()
            .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'_')
        || !matches!(
            crate::lexer::Lexer::new(name).next_token().kind,
            crate::token::TokenKind::Identifier(_)
        )
        || matches!(
            name,
            "import"
                | "as"
                | "from"
                | "std"
                | "self"
                | "super"
                | "try"
                | "throw"
                | "throws"
                | "catch"
                | "native"
        )
        || crate::project::standard::is_module(name)
    {
        return Err(format!(
            "invalid or reserved package name '{name}'. Choose a lowercase name with --as"
        )
        .into());
    }
    Ok(())
}

fn dependencies(text: &str) -> Result<Dependencies> {
    scoped_dependencies(text, Some(""))
}

fn scoped_dependencies(text: &str, base: Option<&str>) -> Result<Dependencies> {
    if text.len() > store::MANIFEST {
        return Err("tara.toml exceeds 256 KiB".into());
    }
    let mut manifest: Manifest =
        toml_edit::de::from_str(text).map_err(|e| format!("tara.toml: {e}"))?;
    for (name, spec) in &mut manifest.dependencies {
        alias(name)?;
        let Spec::Local { path } = spec else {
            spec.validate()?;
            continue;
        };
        let mut parts = base
            .ok_or("GitHub packages cannot depend on host paths")?
            .split('/')
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>();
        for part in path.split('/') {
            match part {
                "." => {}
                ".." => {
                    parts
                        .pop()
                        .ok_or("expected a relative path inside the project")?;
                }
                value if store::component(value) => parts.push(value),
                _ => return Err("invalid relative package path".into()),
            }
        }
        *path = parts.join("/");
        spec.validate()?
    }
    Ok(manifest.dependencies)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Package {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    revision: Option<git::Revision>,
    digest: String,
    files: BTreeMap<String, String>,
    dependencies: Dependencies,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Lock {
    format: u32,
    dependencies: Dependencies,
    packages: BTreeMap<String, Package>,
}

impl Lock {
    fn read(root: &Path) -> Result<Self> {
        let text = store::read(&root.join("tara.lock"), store::LOCK)
            .map_err(|e| format!("tara.lock: {e}. Run Tara install"))?;
        let lock: Self =
            serde_json::from_str(&text).map_err(|e| format!("invalid tara.lock: {e}"))?;
        lock.validate()?;
        Ok(lock)
    }
}

fn discover(dir: &Path) -> Result<Option<PathBuf>> {
    for root in dir.ancestors() {
        if root.join("tara.toml").try_exists()? {
            return Ok(Some(root.into()));
        }
        if root.join(".git").try_exists()? {
            break;
        }
    }
    Ok(None)
}

#[derive(Clone)]
pub struct Project {
    root: PathBuf,
    lock: Lock,
    cache: PathBuf,
}
impl Project {
    pub fn open(dir: &Path) -> Result<Option<Self>> {
        let Some(root) = discover(dir)? else {
            return Ok(None);
        };
        let deps = dependencies(&store::read(&root.join("tara.toml"), store::MANIFEST)?)?;
        if deps.is_empty() {
            return Ok(None);
        }
        let lock = Lock::read(&root)?;
        if deps != lock.dependencies {
            return Err("tara.lock is out of date. Run Tara install".into());
        }
        Ok(Some(Self {
            root,
            lock,
            cache: store::home()?.join("blobs"),
        }))
    }
    pub fn contains_source(&self, target: &Path) -> bool {
        self.lock
            .packages
            .keys()
            .filter_map(|id| id.strip_prefix("path:"))
            .any(|path| target.starts_with(self.root.join(path)))
    }
    pub fn origins(&self) -> impl Iterator<Item = &String> {
        self.lock.packages.keys()
    }
    pub fn resolve(
        &self,
        owner: Option<&str>,
        module: &str,
        dir: &Path,
    ) -> Result<Option<(String, String)>> {
        let deps = owner.map_or(&self.lock.dependencies, |id| {
            &self.lock.packages[id].dependencies
        });
        let head = module.split('.').next().unwrap();
        if let Some(spec) = deps.get(head) {
            if head != module {
                return Err(
                    format!("'{head}' exposes only lib.tara. Import its public names").into(),
                );
            }
            if owner.is_none() {
                collision(dir, head, spec)?
            }
            return Ok(Some((spec.origin(), "lib.tara".into())));
        }
        if let Some(id) = owner {
            let key = format!("{}.tara", module.replace('.', "/"));
            if self.lock.packages[id].files.contains_key(&key) {
                return Ok(Some((id.into(), key)));
            }
        }
        Ok(None)
    }
    pub fn source(&self, id: &str, key: &str) -> Result<String> {
        let hash = &self.lock.packages[id].files[key];
        store::blob(&self.cache, hash).map_err(|e| {
            format!("package {id}/{key} missing or damaged: {e}. Run Tara install").into()
        })
    }
}

fn collision(root: &Path, name: &str, spec: &Spec) -> Result<()> {
    for file in [root.join(format!("{name}.tara")), root.join(name)] {
        if file.try_exists()? && !matches!(spec,Spec::Local{path} if file==root.join(path)) {
            return Err(format!(
                "package '{name}' conflicts with {}. Choose another name with --as",
                file.display()
            )
            .into());
        }
    }
    Ok(())
}

fn edges(files: &BTreeMap<String, String>, spec: &Spec, cache: &Path) -> Result<Dependencies> {
    match files.get("tara.toml") {
        None => Ok(Dependencies::new()),
        Some(key) => scoped_dependencies(
            &store::blob(cache, key)?,
            match spec {
                Spec::Local { path } => Some(path),
                _ => None,
            },
        ),
    }
}

fn snapshot(
    root: &Path,
    spec: &Spec,
    cache: &Path,
    previous: Option<&Package>,
    refresh: bool,
    offline: bool,
) -> Result<Package> {
    let old = previous.filter(|p| {
        spec.matches(p)
            && (!refresh
                || matches!(
                    spec,
                    Spec::Github {
                        version: Some(_),
                        ..
                    }
                ))
    });
    if let Some(old) = old {
        if old.files.values().all(|h| store::blob(cache, h).is_ok()) {
            if old.dependencies != edges(&old.files, spec, cache)? {
                return Err("locked dependencies differ from package manifest".into());
            }
            return Ok(old.clone());
        }
    }
    let (snap, revision) = match spec {
        Spec::Local { path } => (store::local(root, path, cache)?, None),
        Spec::Github { .. } if offline => {
            return Err("unavailable offline. Run Tara install with network access".into())
        }
        Spec::Github { github, version } => {
            let (snap, rev) = git::fetch(
                cache,
                github,
                version.as_deref(),
                old.and_then(|p| p.revision.as_ref()),
                previous.and_then(|p| p.revision.as_ref()),
            )?;
            (snap, Some(rev))
        }
    };
    let digest = store::index_hash(&snap.files)?;
    if old.is_some_and(|p| p.digest != digest) {
        return Err("source differs from locked snapshot. Review and run Tara update".into());
    }
    let dependencies = edges(&snap.files, spec, cache)?;
    Ok(Package {
        revision,
        digest,
        files: snap.files,
        dependencies,
    })
}

pub type Symbols = BTreeMap<String, &'static str>;

/// Read-only editor protocol. Return direct names or just one module's public API.
pub fn query(args: &[String]) -> Result<()> {
    if !(1..=2).contains(&args.len()) {
        return Err("usage: Tara packages <entry.tara> [package]".into());
    }
    let parent = Path::new(&args[0])
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."))
        .canonicalize()?;
    let mut names = Symbols::new();
    if let Some(project) = Project::open(&parent)? {
        if let Some(name) = args.get(1) {
            if let Some(spec) = project.lock.dependencies.get(name) {
                collision(&parent, name, spec)?;
                names = crate::project::Sources::package_symbols(&project, &spec.origin())?;
            }
        } else {
            for (name, spec) in &project.lock.dependencies {
                if collision(&parent, name, spec).is_ok() {
                    names.insert(name.clone(), "Module");
                }
            }
        }
    }
    println!("{}", serde_json::to_string(&names)?);
    Ok(())
}

fn list(root: &Path) -> Result<()> {
    let Some(project) = Project::open(root)? else {
        println!("No packages installed");
        return Ok(());
    };
    for (id, pkg) in &project.lock.packages {
        let names = project
            .lock
            .dependencies
            .iter()
            .filter(|(_, s)| &s.origin() == id)
            .map(|(name, _)| name.as_str())
            .collect::<Vec<_>>();
        let name = if names.is_empty() {
            "(transitive)".into()
        } else {
            names.join(", ")
        };
        let state = if pkg
            .files
            .values()
            .all(|h| store::blob(&project.cache, h).is_ok())
        {
            "ready"
        } else {
            "missing or damaged"
        };
        let label = pkg.revision.as_ref().map(|r| r.label()).unwrap_or_default();
        println!("{name}  {id}  {label}  {}  {state}", &pkg.digest[..12]);
    }
    Ok(())
}

fn add(doc: &mut DocumentMut, root: &Path, source: &str, rename: Option<&str>) -> Result<()> {
    let mut item = InlineTable::new();
    let default_name = if source.starts_with('.') {
        let path = Path::new(source);
        let absolute = std::env::current_dir()?.canonicalize()?.join(path);
        let relative = absolute
            .strip_prefix(root)
            .map_err(|_| "expected a relative package path inside the project")?;
        let key = relative
            .to_str()
            .ok_or("invalid package path")?
            .replace(std::path::MAIN_SEPARATOR, "/");
        item.insert("path", Value::from(key.trim_start_matches("./")));
        path.file_name()
            .and_then(|p| p.to_str())
            .ok_or("expected a package name")?
    } else {
        let (repo, version) = source
            .split_once('@')
            .map_or((source, None), |(repo, v)| (repo, Some(v)));
        git::validate(repo, version)?;
        item.insert("github", Value::from(repo.to_ascii_lowercase()));
        if let Some(v) = version {
            item.insert("version", Value::from(v));
        }
        repo.split_once('/').unwrap().1
    };
    let default_name = default_name.to_ascii_lowercase();
    let name = rename.unwrap_or(&default_name);
    alias(name)?;
    if !doc.contains_key("dependencies") {
        doc["dependencies"] = Item::Table(Table::new())
    }
    let table = doc["dependencies"]
        .as_table_like_mut()
        .ok_or("expected [dependencies]")?;
    if let Some(existing) = table.get(name) {
        let old = existing
            .as_table_like()
            .ok_or("expected dependency table")?;
        if !["github", "path"].iter().any(|key| {
            old.get(key)
                .and_then(Item::as_str)
                .is_some_and(|v| item.get(key).and_then(Value::as_str) == Some(v))
        }) {
            return Err(format!(
                "'{name}' already refers to a different source. Use --as or uninstall first"
            )
            .into());
        }
        if item.get("version").is_none() {
            return Ok(());
        }
    }
    table.insert(name, Item::Value(Value::InlineTable(item)));
    Ok(())
}

const USAGE:&str="Tara install [./path | owner/repository[@version]] [--as name] [--locked] [--offline], Tara list, Tara update name, Tara uninstall name";

pub fn run(args: &[String]) -> Result<()> {
    let cwd = std::env::current_dir()?.canonicalize()?;
    let root = discover(&cwd)?.unwrap_or(cwd);
    let command = args[0].as_str();
    let tail = &args[1..];
    if command == "list" && tail.is_empty() {
        return list(&root);
    }
    let writer = transaction::Writer::open(&root)?;
    let manifest = root.join("tara.toml");
    let original = if manifest.try_exists()? {
        store::read(&manifest, store::MANIFEST)?
    } else {
        String::new()
    };
    let mut doc = original.parse::<DocumentMut>()?;
    let mut update = None;
    let mut locked = false;
    let mut rest = tail.iter().map(String::as_str).collect::<Vec<_>>();
    if command == "install" {
        rest.retain(|s| *s != "--offline")
    }
    let offline = rest.len() != tail.len();
    match (command, rest.as_slice()) {
        ("install", []) => {}
        ("install", ["--locked"]) => locked = true,
        ("install", [source]) => add(&mut doc, &root, source, None)?,
        ("install", [source, "--as", alias]) => add(&mut doc, &root, source, Some(alias))?,
        ("update" | "uninstall", [name]) => {
            if !dependencies(&original)?.contains_key(*name) {
                return Err(format!("unknown dependency '{name}'").into());
            }
            if command == "uninstall" {
                doc["dependencies"]
                    .as_table_like_mut()
                    .unwrap()
                    .remove(name);
            } else {
                update = Some(*name)
            }
        }
        _ => return Err(USAGE.into()),
    }
    if !manifest.try_exists()? && doc.is_empty() {
        return Err("no tara.toml. Install a package first".into());
    }
    let text = if command == "uninstall" || command == "install" && !rest.is_empty() && !locked {
        doc.to_string()
    } else {
        original
    };
    let deps = dependencies(&text)?;
    let previous = if locked || root.join("tara.lock").try_exists()? {
        Some(Lock::read(&root)?)
    } else {
        None
    };
    if locked && previous.as_ref().unwrap().dependencies != deps {
        return Err("tara.lock is out of date. Run Tara install".into());
    }
    let cache = store::home()?.join("blobs");
    fs::create_dir_all(&cache)?;
    if locked && offline {
        let mut missing = Vec::new();
        for (id, pkg) in &previous.as_ref().unwrap().packages {
            if let Some(revision) = &pkg.revision {
                if pkg.files.values().any(|h| store::blob(&cache, h).is_err()) {
                    missing.push(format!("{id} {}", revision.label()));
                }
            }
        }
        if !missing.is_empty() {
            return Err(format!(
                "unavailable offline: {}. Run Tara install --locked with network access",
                missing.join(", ")
            )
            .into());
        }
    }
    let project = graph::resolve(&root, deps, cache, previous.as_ref(), update, offline)?;
    crate::project::Sources::validate_packages(&project)?;
    if locked {
        if previous.as_ref() != Some(&project.lock) {
            return Err("locked dependency graph changed".into());
        }
    } else {
        let lock = serde_json::to_string_pretty(&project.lock)? + "\n";
        writer.publish(&text, &lock)?;
    }
    println!("{} package(s) verified", project.lock.packages.len());
    Ok(())
}
