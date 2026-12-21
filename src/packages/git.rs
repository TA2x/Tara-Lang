//! Git is an install-time transport only. Fetch a single commit into a fresh
//! bare repository, then read tracked blobs without a checkout or filters.
use super::*;
use std::io::{Read, Seek, Write};
use std::process::Command;
use std::time::{Duration, Instant};

pub fn validate(repo: &str, request: Option<&str>) -> Result<()> {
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
    if !safe(owner) || !safe(name) || name.ends_with(".git") {
        return Err("expected GitHub owner/repository without a URL or .git suffix".into());
    }
    if request.is_some_and(|r| !commit(r) && version(r).is_none()) {
        return Err("expected a stable x.y.z version or full 40-character commit ID".into());
    }
    Ok(())
}

pub fn commit(s: &str) -> bool {
    s.len() == 40 && s.bytes().all(|b| b.is_ascii_hexdigit())
}
pub fn version(s: &str) -> Option<[u64; 3]> {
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
}

impl Revision {
    pub fn matches(&self, request: Option<&str>) -> bool {
        commit(&self.commit)
            && self.tag.as_ref().is_none_or(|v| version(v).is_some())
            && match request {
                Some(id) if commit(id) => self.commit.eq_ignore_ascii_case(id),
                Some(v) => self.tag.as_deref().and_then(version) == version(v),
                None => true,
            }
    }
    pub fn label(&self) -> String {
        format!(
            "{}@{}",
            self.tag.as_deref().unwrap_or("commit"),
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

    fn files(&self, cache: &Path, revision: &Revision) -> Result<store::Snapshot> {
        let listing = self.git(&["ls-tree", "-rlz", &revision.commit], &[], 4 * 1024 * 1024)?;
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
    let url = format!("https://github.com/{github}.git");
    let repo = Repository(tempfile::tempdir()?);
    repo.git(&["init", "--bare", "--quiet", "--template="], &[], 1024)?;
    // Fetch HEAD in one operation. The remote selects its default branch,
    // even if it has no tags or uses a name other than main. A restore
    // always fetches the original commit, never a moving ref.
    let revision = if let Some(rev) = pin {
        Some(rev.clone())
    } else if let Some(id) = request.filter(|id| commit(id)) {
        Some(Revision {
            commit: id.to_ascii_lowercase(),
            tag: None,
        })
    } else if request.is_none() && previous.and_then(|p| p.tag.as_ref()).is_none() {
        None
    } else {
        // Preserve same-major updates for existing release-based projects.
        let tags = repo.git(&["ls-remote", "--tags", &url], &[], 4 * 1024 * 1024)?;
        Some(choose(std::str::from_utf8(&tags)?, request, previous)?)
    };
    if revision.as_ref().is_some_and(|r| !r.matches(request)) {
        return Err("invalid Git revision".into());
    }
    repo.git(
        &[
            "fetch",
            "--quiet",
            "--depth=1",
            "--no-tags",
            "--no-recurse-submodules",
            &url,
            revision.as_ref().map_or("HEAD", |r| r.commit.as_str()),
        ],
        &[],
        4096,
    )?;
    let actual = repo.git(&["rev-parse", "--verify", "FETCH_HEAD^{commit}"], &[], 1024)?;
    let actual = std::str::from_utf8(&actual)?.trim();
    if !commit(actual) {
        return Err("Git did not return a commit for the default branch".into());
    }
    let revision = revision.unwrap_or_else(|| Revision {
        commit: actual.to_owned(),
        tag: None,
    });
    if actual != revision.commit {
        return Err("Git returned a different commit".into());
    }
    Ok((repo.files(cache, &revision)?, revision))
}
