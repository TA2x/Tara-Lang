//! A lock is also compiler input. Validate all edges before indexing into it,
//! even when install was run on another machine.
use super::*;

impl Lock {
    pub(super) fn validate(&self) -> Result<()> {
        if self.format != 1 {
            return Err("unsupported tara.lock format".into());
        }
        let mut heights = BTreeMap::new();
        self.check_edges(&self.dependencies, &mut heights, 0)?;
        if heights.len() != self.packages.len() {
            return Err("unreachable package in tara.lock".into());
        }
        let mut files = 0;
        for (id, pkg) in &self.packages {
            files += pkg.files.len();
            if files > store::MAX_TREES {
                return Err("more than 1024 package files".into());
            }
            if store::index_hash(&pkg.files)? != pkg.digest {
                return Err(format!("tara.lock integrity mismatch for {id}").into());
            }
            for name in pkg.dependencies.keys() {
                if pkg.files.keys().any(|file| {
                    file == &format!("{name}.tara") || file.starts_with(&format!("{name}/"))
                }) {
                    return Err(format!(
                        "'{name}' conflicts with a local module in {id}. Rename the dependency"
                    )
                    .into());
                }
            }
        }
        Ok(())
    }

    // Memoize the longest suffix, so a shorter path visited first cannot
    // hide a later overlong path through the same package.
    fn check_edges(
        &self,
        deps: &Dependencies,
        heights: &mut BTreeMap<String, Option<usize>>,
        depth: usize,
    ) -> Result<usize> {
        if depth >= 64 {
            return Err("dependency chain exceeds 64 levels".into());
        }
        let mut height = 0;
        for (name, spec) in deps {
            alias(name)?;
            spec.validate()?;
            let id = spec.origin();
            let pkg = self
                .packages
                .get(&id)
                .ok_or("incomplete tara.lock. Run Tara install")?;
            if !spec.matches(pkg) {
                return Err(format!("tara.lock does not satisfy {name} ({id})").into());
            }
            let below = match heights.get(&id) {
                Some(Some(n)) => *n,
                Some(None) => return Err(format!("dependency cycle in tara.lock at {id}").into()),
                None => {
                    heights.insert(id.clone(), None);
                    let n = self.check_edges(&pkg.dependencies, heights, depth + 1)?;
                    heights.insert(id, Some(n));
                    n
                }
            };
            height = height.max(below + 1);
        }
        if depth + height >= 64 {
            return Err("dependency chain exceeds 64 levels".into());
        }
        Ok(height)
    }
}

struct Resolver<'a> {
    root: &'a Path,
    cache: &'a Path,
    previous: Option<&'a Lock>,
    refresh: Option<String>,
    offline: bool,
    paths: BTreeMap<String, String>,
    chain: Vec<String>,
    packages: BTreeMap<String, Package>,
    files: usize,
}

impl Resolver<'_> {
    fn visit(&mut self, spec: &Spec) -> Result<()> {
        let id = spec.origin();
        if let Some(p) = self.packages.get(&id) {
            if !spec.matches(p) {
                return Err(format!(
                    "conflicting revisions for {id}: {} and {} -> {id}. Align both requirements",
                    self.paths[&id],
                    self.chain.join(" -> ")
                )
                .into());
            }
            return Ok(());
        }
        if self.chain.contains(&id) {
            return Err(format!("dependency cycle: {} -> {id}", self.chain.join(" -> ")).into());
        }
        if self.chain.len() >= 63 {
            return Err("dependency chain exceeds 64 levels".into());
        }
        self.chain.push(id.clone());
        self.paths.insert(id.clone(), self.chain.join(" -> "));
        let previous = self.previous.and_then(|l| l.packages.get(&id));
        let pkg = snapshot(
            self.root,
            spec,
            self.cache,
            previous,
            self.refresh.as_ref() == Some(&id),
            self.offline,
        )
        .map_err(|e| format!("{}: {e}", self.chain.join(" -> ")))?;
        self.files += pkg.files.len();
        if self.files > store::MAX_TREES {
            return Err("more than 1024 package files".into());
        }
        for dep in pkg.dependencies.values() {
            self.visit(dep)?
        }
        if self.refresh.as_ref() == Some(&id) {
            if let Some(before) = self.previous.and_then(|l| l.packages.get(&id)) {
                let display = |p: &Package| {
                    p.revision
                        .as_ref()
                        .map(|r| r.label())
                        .unwrap_or_else(|| p.digest[..12].into())
                };
                println!("{id}: {} -> {}", display(before), display(&pkg));
            }
        }
        self.chain.pop();
        self.packages.insert(id, pkg);
        Ok(())
    }
}

pub(super) fn resolve(
    root: &Path,
    deps: Dependencies,
    cache: PathBuf,
    previous: Option<&Lock>,
    update: Option<&str>,
    offline: bool,
) -> Result<Project> {
    let mut graph = Resolver {
        root,
        cache: &cache,
        previous,
        refresh: update.map(|name| deps[name].origin()),
        offline,
        paths: BTreeMap::new(),
        chain: Vec::new(),
        packages: BTreeMap::new(),
        files: 0,
    };
    for (name, spec) in &deps {
        collision(root, name, spec)?;
        graph.visit(spec)?;
    }
    let lock = Lock {
        format: 1,
        dependencies: deps,
        packages: graph.packages,
    };
    lock.validate()?;
    Ok(Project {
        root: root.to_owned(),
        lock,
        cache,
    })
}
