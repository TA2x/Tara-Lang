//! Per-user installs share the verified source cache. The private index is
//! replaced in one rename, so readers never need to coordinate with writers.
use super::*;

const INDEX: &str = "installed.json";

fn read(home: &Path) -> Result<Option<Lock>> {
    let path = home.join(INDEX);
    if !path.try_exists()? {
        return Ok(None);
    }
    let text = store::read(&path, store::LOCK)?;
    let index: Lock = serde_json::from_str(&text)
        .map_err(|e| format!("invalid package index {}: {e}", path.display()))?;
    index
        .validate(true)
        .map_err(|e| format!("invalid package index {}: {e}", path.display()))?;
    Ok(Some(index))
}

pub(super) fn open(dir: &Path) -> Result<Option<Project>> {
    let home = store::home()?;
    Ok(read(&home)?
        .filter(|index| !index.dependencies.is_empty())
        .map(|lock| Project {
            root: dir.into(),
            lock,
            cache: home.join("blobs"),
            user: true,
        }))
}

fn install(
    root: &Path,
    deps: &mut Dependencies,
    source: &str,
    rename: Option<&str>,
) -> Result<String> {
    let (name, mut spec) = parse_source(root, source, rename)?;
    if let Spec::Local { base, .. } = &mut spec {
        *base = Some(root.into());
        spec.validate(true)?;
    }
    collision(root, &name, &spec)?;
    if let Some(current) = deps.get(&name) {
        if current.origin() != spec.origin() {
            return Err(format!(
                "'{name}' already refers to a different source. Use --as or uninstall first"
            )
            .into());
        }
        if matches!(spec, Spec::Github { version: None, .. }) {
            return Ok(name);
        }
    }
    deps.insert(name.clone(), spec);
    Ok(name)
}

fn publish(home: &Path, index: &Lock) -> Result<()> {
    let bytes = serde_json::to_vec(index)?;
    if bytes.len() > store::LOCK {
        return Err("package index too large".into());
    }
    store::atomic(&home.join(INDEX), &bytes)
}

pub(super) fn run(root: &Path, action: Action<'_>, offline: bool) -> Result<()> {
    let home = store::home()?;
    let cache = home.join("blobs");
    fs::create_dir_all(&cache)?;
    let _guard = transaction::guard(&home.join("writer"))?;
    let previous = read(&home)?;
    // Removing an alias never needs Git, the source directory or even a
    // healthy cache. Keep shared transitive dependencies reachable.
    if let Action::Uninstall(name) = action {
        let mut index = previous.ok_or_else(|| format!("unknown dependency '{name}'"))?;
        index.uninstall(name)?;
        publish(&home, &index)?;
        println!("Uninstalled {name}");
        return Ok(());
    }
    let mut deps = previous
        .as_ref()
        .map(|l| l.dependencies.clone())
        .unwrap_or_default();
    let mut update = None;
    let mut added = None;
    match action {
        Action::Install(source, alias) => added = Some(install(root, &mut deps, source, alias)?),
        Action::Update(name) => {
            if !deps.contains_key(name) {
                return Err(format!("unknown dependency '{name}'").into());
            }
            update = Some(name);
        }
        _ if deps.is_empty() => {
            return Err("no packages installed. Try Tara install owner/repository".into())
        }
        _ => {}
    }
    let project = graph::resolve(root, deps, cache, previous.as_ref(), update, offline, true)?;
    crate::project::Sources::validate_packages(&project)?;
    if previous.as_ref() != Some(&project.lock) {
        if matches!(action, Action::Locked) {
            return Err("installed dependency graph changed".into());
        }
        publish(&home, &project.lock)?;
    }
    if let Some(name) = added {
        println!("Installed {name} for this user. Use 'import {name}' in your program.");
    } else {
        println!("{} package(s) verified", project.lock.packages.len());
    }
    Ok(())
}
