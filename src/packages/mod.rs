//! Compiler-side package management. Only explicit package commands can write
//! metadata or populate the cache. TVM never needs this module.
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
#[serde(deny_unknown_fields)]
struct Spec {
    path: String,
}
impl Spec {
    fn origin(&self) -> String {
        format!("path:{}", self.path)
    }
    fn validate(&self) -> Result<()> {
        if !store::portable(&self.path) {
            return Err("expected a relative package path inside the project".into());
        }
        Ok(())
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
    if text.len() > store::MANIFEST {
        return Err("tara.toml exceeds 256 KiB".into());
    }
    let manifest: Manifest =
        toml_edit::de::from_str(text).map_err(|e| format!("tara.toml: {e}"))?;
    for (name, spec) in &manifest.dependencies {
        alias(name)?;
        spec.validate()?
    }
    Ok(manifest.dependencies)
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Package {
    digest: String,
    files: BTreeMap<String, String>,
    dependencies: Dependencies,
}

#[derive(Debug, Serialize, Deserialize, PartialEq, Eq)]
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
    fn validate(&self) -> Result<()> {
        if self.format != 1 {
            return Err("unsupported tara.lock format".into());
        }
        for (name, spec) in &self.dependencies {
            alias(name)?;
            spec.validate()?;
            if !self.packages.contains_key(&spec.origin()) {
                return Err("incomplete tara.lock. Run Tara install".into());
            }
        }
        for pkg in self.packages.values() {
            if store::index_hash(&pkg.files)? != pkg.digest {
                return Err("tara.lock integrity mismatch".into());
            }
            if !pkg.dependencies.is_empty() {
                return Err("nested dependencies require graph resolution".into());
            }
        }
        Ok(())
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

pub struct Project {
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
            lock,
            cache: store::home()?.join("blobs"),
        }))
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
        if file.try_exists()? && file != root.join(&spec.path) {
            return Err(format!(
                "package '{name}' conflicts with {}. Choose another name with --as",
                file.display()
            )
            .into());
        }
    }
    Ok(())
}

fn snapshot(root: &Path, spec: &Spec, cache: &Path, old: Option<&Package>) -> Result<Package> {
    if let Some(old) = old {
        if old.files.values().all(|h| store::blob(cache, h).is_ok()) {
            return Ok(old.clone());
        }
    }
    let snap = store::local(root, &spec.path, cache)?;
    let digest = store::index_hash(&snap.files)?;
    if old.is_some_and(|p| p.digest != digest) {
        return Err("source differs from locked snapshot. Review and run Tara update".into());
    }
    let dependencies = match snap.files.get("tara.toml") {
        None => Dependencies::new(),
        Some(key) => dependencies(&store::blob(cache, key)?)?,
    };
    Ok(Package {
        digest,
        files: snap.files,
        dependencies,
    })
}

fn resolve(
    root: &Path,
    deps: Dependencies,
    cache: PathBuf,
    previous: Option<&Lock>,
    update: Option<&str>,
) -> Result<Project> {
    let mut packages = BTreeMap::new();
    for (name, spec) in &deps {
        collision(root, name, spec)?;
        let id = spec.origin();
        let old = previous
            .and_then(|lock| lock.packages.get(&id))
            .filter(|_| update != Some(name));
        let pkg = snapshot(root, spec, &cache, old)
            .map_err(|e| format!("package '{name}' ({id}): {e}"))?;
        packages.insert(id, pkg);
    }
    let lock = Lock {
        format: 1,
        dependencies: deps,
        packages,
    };
    lock.validate()?;
    Ok(Project { lock, cache })
}

fn list(root: &Path) -> Result<()> {
    let Some(project) = Project::open(root)? else {
        println!("No packages installed");
        return Ok(());
    };
    for (name, spec) in &project.lock.dependencies {
        let id = spec.origin();
        let pkg = &project.lock.packages[&id];
        let state = if pkg
            .files
            .values()
            .all(|h| store::blob(&project.cache, h).is_ok())
        {
            "ready"
        } else {
            "missing or damaged"
        };
        println!("{name}  {id}  {}  {state}", &pkg.digest[..12]);
    }
    Ok(())
}

fn add(doc: &mut DocumentMut, root: &Path, source: &str, rename: Option<&str>) -> Result<()> {
    let path = Path::new(source);
    if !source.starts_with('.') {
        return Err("use ./path for a local package".into());
    }
    let name = rename
        .or_else(|| path.file_name()?.to_str())
        .ok_or("expected a package name")?;
    alias(name)?;
    let absolute = std::env::current_dir()?.canonicalize()?.join(path);
    let relative = absolute
        .strip_prefix(root)
        .map_err(|_| "package outside the project")?;
    let path = relative
        .to_str()
        .ok_or("invalid package path")?
        .replace(std::path::MAIN_SEPARATOR, "/");
    if !doc.contains_key("dependencies") {
        doc["dependencies"] = Item::Table(Table::new())
    }
    let table = doc["dependencies"]
        .as_table_like_mut()
        .ok_or("expected [dependencies]")?;
    let mut item = InlineTable::new();
    item.insert("path", Value::from(path.trim_start_matches("./")));
    table.insert(name, Item::Value(Value::InlineTable(item)));
    Ok(())
}

const USAGE:&str="Tara install [./path [--as name] | --locked] [--offline], Tara list, Tara update name, Tara uninstall name";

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
    let project = resolve(&root, deps, cache, previous.as_ref(), update)?;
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
