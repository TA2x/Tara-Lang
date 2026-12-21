//! Git is an install-time transport only. Fetch a single commit into a fresh
//! bare repository, then read tracked blobs without a checkout or filters.
use super::*;
use std::io::{Read, Seek, Write};
use std::process::Command;
use std::time::{Duration, Instant};

// GitHub owner and repository names are case-insensitive. Git tree
// paths are case-sensitive, including on Windows.
fn split_source(source: &str) -> (&str, Option<&str>) {
    match source.match_indices('/').nth(1) {
        Some((i, _)) => (&source[..i], Some(&source[i + 1..])),
        None => (source, None),
    }
}

pub fn canonical(source: &str) -> String {
    let (repo, folder) = split_source(source);
    let mut result = repo.to_ascii_lowercase();
    if let Some(path) = folder {
        result.push('/');
        result.push_str(path);
    }
    result
}

pub fn validate(source: &str, request: Option<&str>) -> Result<()> {
    let (repo, folder) = split_source(source);
    let (owner, name) = repo
        .split_once('/')
        .ok_or("expected GitHub owner/repository")?;
    let safe = |s: &str| {
        !s.is_empty()
            && s.len() <= 100
            && !s.starts_with(['-', '.'])
            && !s.ends_with('.')
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
    };
    if !safe(owner) || !safe(name) || name.to_ascii_lowercase().ends_with(".git") {
        return Err("expected GitHub owner/repository without a URL or .git suffix".into());
    }
    if folder.is_some_and(|path| !portable_source(path)) {
        return Err(
            "invalid package folder. Use a relative path such as owner/repo/libs/Scores".into(),
        );
    }
    if let Some(name) = request.and_then(branch) {
        // A single branch under refs/heads, never a Git refspec or revision expression.
        if name.len() > 255
            || name.starts_with('-')
            || name == "HEAD"
            || name.contains("..")
            || name.ends_with('.')
            || !name
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-/".contains(&b))
            || name
                .split('/')
                .any(|part| part.is_empty() || part.starts_with('.') || part.ends_with(".lock"))
        {
            return Err(
                "invalid Git branch name. Use a branch such as dev or feature/parser".into(),
            );
        }
    }
    Ok(())
}

// Numeric tags and full commit IDs keep their existing meaning. The
// explicit prefix also allows a branch named like a release.
pub fn branch(request: &str) -> Option<&str> {
    if commit(request) || version(request).is_some() {
        None
    } else {
        Some(request.strip_prefix("branch:").unwrap_or(request))
    }
}

fn commit(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
fn version(s: &str) -> Option<[u64; 3]> {
    let mut parts = s.strip_prefix('v').unwrap_or(s).split('.');
    let mut result = [0; 3];
    for n in &mut result {
        let part = parts.next()?;
        if part.len() > 1 && part.starts_with('0') || !part.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *n = part.parse().ok()?;
    }
    parts.next().is_none().then_some(result)
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Revision {
    pub commit: String,
    pub tag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
}

impl Revision {
    pub fn matches(&self, request: Option<&str>) -> bool {
        commit(&self.commit)
            && self.tag.as_ref().is_none_or(|v| version(v).is_some())
            && self.branch.as_deref() == request.and_then(branch)
            && match request {
                Some(id) if commit(id) => self.commit.eq_ignore_ascii_case(id),
                Some(v) if version(v).is_some() => {
                    self.tag.as_deref().and_then(version) == version(v)
                }
                Some(_) => self.tag.is_none(),
                None => true,
            }
    }
    pub fn label(&self) -> String {
        format!(
            "{}@{}",
            self.branch
                .as_deref()
                .or(self.tag.as_deref())
                .unwrap_or("commit"),
            &self.commit[..12]
        )
    }
}

fn choose(tags: &str, request: Option<&str>, previous: Option<&Revision>) -> Result<Revision> {
    let mut commits = BTreeMap::new();
    for line in tags.lines() {
        let Some((hash, reference)) = line.split_once("\trefs/tags/") else {
            continue;
        };
        let tag = reference.strip_suffix("^{}").unwrap_or(reference);
        if version(tag).is_some() && commit(hash) {
            if tag != reference {
                commits.insert(tag, hash);
            } else {
                commits.entry(tag).or_insert(hash);
            }
        }
    }
    let mut releases = BTreeMap::new();
    for (tag, hash) in commits {
        let number = version(tag).unwrap();
        if let Some(old) = releases.insert(
            number,
            Revision {
                commit: hash.into(),
                tag: Some(tag.into()),
                branch: None,
            },
        ) {
            if old.commit != hash {
                return Err(format!("conflicting tags for {tag}").into());
            }
        }
    }
    let selected = if let Some(want) = request {
        releases.remove(&version(want).ok_or("invalid release")?)
    } else if let Some(current) = previous.and_then(|p| p.tag.as_deref()).and_then(version) {
        if let Some((latest, _)) = releases.last_key_value() {
            if latest[0] > current[0] {
                println!(
                    "New major release {}.{}.{} available. Install that version explicitly.",
                    latest[0], latest[1], latest[2]
                )
            }
        }
        releases
            .into_iter()
            .rev()
            .find(|(n, _)| n[0] == current[0] && *n >= current)
            .map(|(_, r)| r)
    } else {
        releases.pop_last().map(|(_, r)| r)
    };
    let selected =
        selected.ok_or("no matching numeric Git tag. Check the tag name (for example v1.0.0), or omit @version to use the default branch")?;
    if let Some(pin) = previous {
        if pin.tag.as_deref().and_then(version) == selected.tag.as_deref().and_then(version)
            && pin.commit != selected.commit
        {
            return Err(
                "release tag moved. Review the change and explicitly install a commit ID".into(),
            );
        }
    }
    Ok(selected)
}

struct Repository(tempfile::TempDir);
impl Repository {
    fn git(&self, args: &[&str], input: &[u8], limit: u64) -> Result<Vec<u8>> {
        let dir = self.0.path();
        let mut cmd = Command::new("git");
        for (name, _) in std::env::vars_os() {
            if name
                .to_string_lossy()
                .to_ascii_uppercase()
                .starts_with("GIT_")
            {
                cmd.env_remove(name);
            }
        }
        let mut stdin = tempfile::tempfile()?;
        stdin.write_all(input)?;
        stdin.rewind()?;
        let mut out = tempfile::tempfile()?;
        let mut err = tempfile::tempfile()?;
        let mut child = cmd
            .current_dir(dir)
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CONFIG_GLOBAL", dir.join("empty-config"))
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_ALLOW_PROTOCOL", "https")
            .env_remove("SSH_ASKPASS")
            .args([
                "-c",
                "http.followRedirects=false",
                "-c",
                "fetch.unpackLimit=1",
                "-c",
                "fetch.fsckObjects=true",
            ])
            .args(args)
            .stdin(stdin)
            .stdout(out.try_clone()?)
            .stderr(err.try_clone()?)
            .spawn()
            .map_err(|e| format!("cannot launch Git ({e}). Install Git and check PATH"))?;
        let start = Instant::now();
        let status = loop {
            let pack_size = fs::read_dir(dir.join("objects/pack"))
                .into_iter()
                .flatten()
                .flatten()
                .filter_map(|e| e.metadata().ok())
                .map(|m| m.len())
                .sum::<u64>();
            if start.elapsed() > Duration::from_secs(90)
                || out.metadata()?.len() > limit
                || err.metadata()?.len() > 65536
                || pack_size > 128 * 1024 * 1024
            {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Git exceeded the time or size limit".into());
            }
            if let Some(status) = child.try_wait()? {
                break status;
            }
            std::thread::sleep(Duration::from_millis(10));
        };
        if !status.success() {
            err.rewind()?;
            let mut message = String::new();
            err.take(2048).read_to_string(&mut message)?;
            return Err(format!("git {} failed: {}", args[0], message.trim()).into());
        }
        out.rewind()?;
        let mut bytes = Vec::new();
        out.take(limit + 1).read_to_end(&mut bytes)?;
        if bytes.len() as u64 > limit {
            return Err("Git output too large".into());
        }
        Ok(bytes)
    }

    fn files(
        &self,
        cache: &Path,
        revision: &Revision,
        folder: Option<&str>,
    ) -> Result<store::Snapshot> {
        // List only the selected tree, with paths relative to it. Neither
        // sibling sources nor the parent manifest enter this snapshot.
        let tree = folder.map(|path| format!("{}:{path}", revision.commit));
        let target = tree.as_deref().unwrap_or(&revision.commit);
        let listing = self
            .git(&["ls-tree", "-rlz", target], &[], 4 * 1024 * 1024)
            .map_err(|e| match folder {
                Some(path) => format!(
                    "cannot read package folder '{path}' at {}: {e}",
                    revision.label()
                ),
                None => e.to_string(),
            })?;
        let mut files = Vec::new();
        let mut input = String::new();
        let mut total = 0;
        for line in std::str::from_utf8(&listing)?.split_terminator('\0') {
            let (meta, name) = line.split_once('\t').ok_or("invalid Git tree")?;
            let fields = meta.split_whitespace().collect::<Vec<_>>();
            let ["100644" | "100755", "blob", id, size] = fields.as_slice() else {
                return Err("links and submodules are not supported".into());
            };
            if name != "tara.toml" && !name.ends_with(".tara") {
                continue;
            }
            let size = size.parse::<usize>()?;
            if !portable_source(name)
                || !commit(id)
                || files.len() >= store::MAX_TREES
                || size > store::MAX_FILE
                || size > store::MAX_TOTAL - total
            {
                return Err(format!("invalid or oversized Git package file '{name}'").into());
            }
            files.push((name, *id, size));
            total += size;
            input.push_str(id);
            input.push('\n');
        }
        if !files.iter().any(|(name, _, _)| *name == "lib.tara") {
            let entry =
                folder.map_or_else(|| "lib.tara".to_owned(), |path| format!("{path}/lib.tara"));
            return Err(format!(
                "package needs a lib.tara entry. Missing '{entry}' at {}",
                revision.label()
            )
            .into());
        }
        let bytes = self.git(
            &["cat-file", "--batch"],
            input.as_bytes(),
            (total + files.len() * 80) as u64,
        )?;
        let mut rest = bytes.as_slice();
        let mut snapshot = store::Snapshot::default();
        for (name, id, size) in files {
            let header = format!("{id} blob {size}\n");
            rest = rest
                .strip_prefix(header.as_bytes())
                .ok_or("unexpected Git object")?;
            let content = rest.get(..size).ok_or("truncated Git object")?;
            snapshot.add(cache, name.into(), std::str::from_utf8(content)?.to_owned())?;
            rest = rest[size..]
                .strip_prefix(b"\n")
                .ok_or("invalid Git object")?;
        }
        Ok(snapshot)
    }
}

fn portable_source(name: &str) -> bool {
    store::portable(name)
        && !name
            .split('/')
            .any(|part| part.eq_ignore_ascii_case(".git"))
}

pub fn fetch(
    cache: &Path,
    github: &str,
    request: Option<&str>,
    pin: Option<&Revision>,
    previous: Option<&Revision>,
) -> Result<(store::Snapshot, Revision)> {
    validate(github, request)?;
    let (repository, folder) = split_source(github);
    let url = format!("https://github.com/{repository}.git");
    let repo = Repository(tempfile::tempdir()?);
    repo.git(&["init", "--bare", "--quiet", "--template="], &[], 1024)?;
    // Only a new install or explicit update follows a moving branch.
    // Restores always fetch the recorded commit, even after a branch moves.
    let named = request.and_then(branch);
    let revision = if let Some(rev) = pin {
        Some(rev.clone())
    } else if let Some(id) = request.filter(|id| commit(id)) {
        Some(Revision {
            commit: id.to_ascii_lowercase(),
            tag: None,
            branch: None,
        })
    } else if named.is_some()
        || request.is_none() && previous.and_then(|p| p.tag.as_ref()).is_none()
    {
        None
    } else {
        // Preserve same-major updates for existing release-based projects.
        let tags = repo.git(&["ls-remote", "--tags", &url], &[], 4 * 1024 * 1024)?;
        Some(choose(std::str::from_utf8(&tags)?, request, previous)?)
    };
    if revision.as_ref().is_some_and(|r| !r.matches(request)) {
        return Err("invalid Git revision".into());
    }
    let reference = named.map(|name| format!("refs/heads/{name}"));
    let target = revision
        .as_ref()
        .map(|r| r.commit.as_str())
        .or(reference.as_deref())
        .unwrap_or("HEAD");
    repo.git(
        &[
            "fetch",
            "--quiet",
            "--depth=1",
            "--no-tags",
            "--no-recurse-submodules",
            &url,
            target,
        ],
        &[],
        4096,
    )
    .map_err(|e| match (named, &revision) {
        (Some(name), None) => format!("could not fetch branch '{name}': {e}"),
        _ => e.to_string(),
    })?;
    let actual = repo.git(&["rev-parse", "--verify", "FETCH_HEAD^{commit}"], &[], 1024)?;
    let actual = std::str::from_utf8(&actual)?.trim();
    if !commit(actual) {
        return Err("Git did not return a commit".into());
    }
    let revision = revision.unwrap_or_else(|| Revision {
        commit: actual.to_owned(),
        tag: None,
        branch: named.map(String::from),
    });
    if actual != revision.commit {
        return Err("Git returned a different commit".into());
    }
    Ok((repo.files(cache, &revision, folder)?, revision))
}
