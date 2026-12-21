//! Compiler-side package management. Only explicit package commands can write
//! metadata or populate the cache. TVM never needs this module.
mod environment;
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
        // Only user installations can carry a host directory. Never accept
        // one from a project's manifest or lock, including transitive edges.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        base: Option<PathBuf>,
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
            Self::Local { path, base: None } => format!("path:{path}"),
            Self::Local {
                path,
                base: Some(base),
            } => {
                let mut dir = base.clone();
                dir.extend(path.split('/'));
                format!("path:{}", dir.display())
            }
            Self::Github { github, .. } => format!("github:{}", git::canonical(github)),
        }
    }
    fn validate(&self, user: bool) -> Result<()> {
        match self {
            Self::Local { base, .. }
                if base.is_some() != user
                    || base
                        .as_ref()
                        .is_some_and(|dir| !dir.is_absolute() || dir.to_str().is_none()) =>
            {
                Err("invalid local package base".into())
            }
            Self::Local { path, .. } if !store::portable(path) => {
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
        || !name.starts_with(|c: char| c.is_ascii_alphabetic())
        || !name
            .bytes()
            .all(|b| b.is_ascii_alphabetic() || b.is_ascii_digit() || b == b'_')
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
            "invalid or reserved package name '{name}'. Choose a valid name with --as"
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
        let Spec::Local { path, .. } = spec else {
            spec.validate(false)?;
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
        spec.validate(false)?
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
        lock.validate(false)
            .map_err(|e| format!("invalid tara.lock: {e}"))?;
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
    user: bool,
}
impl Project {
    pub fn open(dir: &Path) -> Result<Option<Self>> {
        let Some(root) = discover(dir)? else {
            return environment::open(dir);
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
            user: false,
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
            if owner.is_none() {
                if self.user {
                    if shadowed(dir, head, spec)?.is_some() {
                        return Ok(None);
                    }
                } else {
                    collision(dir, head, spec)?
                }
            }
            if head != module {
                return Err(
                    format!("'{head}' exposes only lib.tara. Import its public names").into(),
                );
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

fn shadowed(root: &Path, name: &str, spec: &Spec) -> Result<Option<PathBuf>> {
    for file in [root.join(format!("{name}.tara")), root.join(name)] {
        if file.try_exists()?
            && !matches!(spec,Spec::Local{path,base} if file==base.as_deref().unwrap_or(root).join(path))
        {
            return Ok(Some(file));
        }
    }
    Ok(None)
}

fn collision(root: &Path, name: &str, spec: &Spec) -> Result<()> {
    if let Some(file) = shadowed(root, name, spec)? {
        return Err(format!(
            "package '{name}' conflicts with {}. Choose another name with --as",
            file.display()
        )
        .into());
    }
    Ok(())
}

fn edges(files: &BTreeMap<String, String>, spec: &Spec, cache: &Path) -> Result<Dependencies> {
    match files.get("tara.toml") {
        None => Ok(Dependencies::new()),
        Some(key) => {
            let text = store::blob(cache, key)?;
            let Spec::Local { path, base } = spec else {
                return scoped_dependencies(&text, None);
            };
            let mut deps = scoped_dependencies(&text, Some(path))?;
            for child in deps.values_mut() {
                if let Spec::Local { base: dir, .. } = child {
                    *dir = base.clone();
                }
            }
            Ok(deps)
        }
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
                    Spec::Github { version: Some(v), .. } if git::branch(v).is_none()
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
        Spec::Local { path, base } => (
            store::local(base.as_deref().unwrap_or(root), path, cache)?,
            None,
        ),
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
            if let Some((id, _)) = project.resolve(None, name, &parent)? {
                names = crate::project::Sources::package_symbols(&project, &id)?;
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

fn parse_source(root: &Path, source: &str, rename: Option<&str>) -> Result<(String, Spec)> {
    let (default_name, spec) = if source.starts_with('.') {
        let path = Path::new(source);
        let absolute = std::env::current_dir()?.canonicalize()?.join(path);
        let relative = absolute
            .strip_prefix(root)
            .map_err(|_| "expected a relative package path inside the project")?;
        let key = relative
            .to_str()
            .ok_or("invalid package path")?
            .replace(std::path::MAIN_SEPARATOR, "/");
        let name = path
            .file_name()
            .and_then(|p| p.to_str())
            .ok_or("expected a package name")?;
        (
            name,
            Spec::Local {
                path: key.trim_start_matches("./").into(),
                base: None,
            },
        )
    } else {
        let (repo, version) = source
            .split_once('@')
            .map_or((source, None), |(repo, v)| (repo, Some(v)));
        git::validate(repo, version)?;
        (
            repo.rsplit('/').next().unwrap(),
            Spec::Github {
                github: git::canonical(repo),
                version: version.map(String::from),
            },
        )
    };
    let name = rename.unwrap_or(default_name);
    spec.validate(false)?;
    alias(name)?;
    Ok((name.into(), spec))
}

fn add(doc: &mut DocumentMut, root: &Path, source: &str, rename: Option<&str>) -> Result<()> {
    let (name, spec) = parse_source(root, source, rename)?;
    let name = name.as_str();
    let mut item = InlineTable::new();
    match spec {
        Spec::Local { path, .. } => {
            item.insert("path", Value::from(path));
        }
        Spec::Github { github, version } => {
            item.insert("github", Value::from(github));
            if let Some(v) = version {
                item.insert("version", Value::from(v));
            }
        }
    }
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
        let same_source = match old.get("github").and_then(Item::as_str) {
            Some(source) => {
                item.get("github").and_then(Value::as_str) == Some(git::canonical(source).as_str())
            }
            None => old
                .get("path")
                .and_then(Item::as_str)
                .is_some_and(|v| item.get("path").and_then(Value::as_str) == Some(v)),
        };
        if !same_source {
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

const USAGE:&str="Tara install [./path | owner/repository[/folder][@branch|version|commit]] [--as name] [--locked] [--offline], Tara list, Tara update name, Tara uninstall name";

#[derive(Clone, Copy)]
enum Action<'a> {
    Restore,
    Locked,
    Install(&'a str, Option<&'a str>),
    Update(&'a str),
    Uninstall(&'a str),
}

pub fn run(args: &[String]) -> Result<()> {
    let cwd = std::env::current_dir()?.canonicalize()?;
    let command = args[0].as_str();
    let tail = &args[1..];
    let mut rest = tail.iter().map(String::as_str).collect::<Vec<_>>();
    if command == "install" {
        rest.retain(|s| *s != "--offline")
    }
    let offline = rest.len() != tail.len();
    let action = match (command, rest.as_slice()) {
        ("list", []) => return list(&cwd),
        ("install", []) => Action::Restore,
        ("install", ["--locked"]) => Action::Locked,
        ("install", [source]) => Action::Install(source, None),
        ("install", [source, "--as", alias]) => Action::Install(source, Some(alias)),
        ("update", [name]) => Action::Update(name),
        ("uninstall", [name]) => Action::Uninstall(name),
        _ => return Err(USAGE.into()),
    };
    let Some(root) = discover(&cwd)? else {
        return environment::run(&cwd, action, offline);
    };
    let writer = transaction::Writer::open(&root)?;
    let original = store::read(&root.join("tara.toml"), store::MANIFEST)?;
    let mut doc = original.parse::<DocumentMut>()?;
    let mut update = None;
    let locked = matches!(action, Action::Locked);
    match action {
        Action::Install(source, alias) => add(&mut doc, &root, source, alias)?,
        Action::Update(name) | Action::Uninstall(name) => {
            if !dependencies(&original)?.contains_key(name) {
                return Err(format!("unknown dependency '{name}'").into());
            }
            if matches!(action, Action::Uninstall(_)) {
                doc["dependencies"]
                    .as_table_like_mut()
                    .unwrap()
                    .remove(name);
            } else {
                update = Some(name)
            }
        }
        _ => {}
    }
    let text = if matches!(action, Action::Install(..) | Action::Uninstall(_)) {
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
    let project = graph::resolve(
        &root,
        deps,
        cache,
        previous.as_ref(),
        update,
        offline,
        false,
    )?;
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
