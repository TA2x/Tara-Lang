//! Writers serialize per project. A private journal holds the previous pair
//! until both atomic renames complete. Readers reject mismatched files.
use super::*;
use serde::{Deserialize, Serialize};
use store::{atomic, hash, read, LOCK, MANIFEST};

pub struct Writer {
    _guard: fs::File,
    root: PathBuf,
    journal: PathBuf,
}

#[derive(Serialize, Deserialize)]
struct Record {
    before: [Option<String>; 2],
    after: [String; 2],
}
const NAMES: [&str; 2] = ["tara.toml", "tara.lock"];

fn current(root: &Path) -> Result<[Option<String>; 2]> {
    let load = |i: usize| -> Result<Option<String>> {
        let file = root.join(NAMES[i]);
        if !file.try_exists()? {
            return Ok(None);
        }
        Ok(Some(read(&file, [MANIFEST, LOCK][i])?))
    };
    Ok([load(0)?, load(1)?])
}

pub(super) fn guard(path: &Path) -> Result<fs::File> {
    let guard = fs::File::options()
        .create(true)
        .read(true)
        .write(true)
        .truncate(false)
        .open(path)?;
    guard.lock()?;
    Ok(guard)
}

impl Writer {
    pub fn open(root: &Path) -> Result<Self> {
        let dir = store::home()?.join("transactions");
        fs::create_dir_all(&dir)?;
        let key = dir.join(hash(root.as_os_str().as_encoded_bytes()));
        let guard = guard(&key)?;
        let writer = Self {
            _guard: guard,
            root: root.into(),
            journal: key.with_extension("json"),
        };
        if writer.journal.try_exists()? {
            writer.rollback()?
        }
        Ok(writer)
    }

    fn rollback(&self) -> Result<()> {
        let record: Record = serde_json::from_str(&read(&self.journal, 8 * LOCK)?)?;
        let now = current(&self.root)?;
        for (i, text) in now.iter().enumerate() {
            if *text != record.before[i]
                && !text
                    .as_ref()
                    .is_some_and(|v| hash(v.as_bytes()) == record.after[i])
            {
                return Err(format!(
                    "{} changed during an interrupted install. Review {}",
                    NAMES[i],
                    self.journal.display()
                )
                .into());
            }
        }
        for (i, name) in NAMES.iter().enumerate() {
            if now[i] == record.before[i] {
                continue;
            }
            let file = self.root.join(name);
            if let Some(old) = &record.before[i] {
                atomic(&file, old.as_bytes())?
            } else {
                fs::remove_file(file)?
            }
        }
        fs::remove_file(&self.journal)?;
        Ok(())
    }

    pub fn publish(&self, manifest: &str, lock: &str) -> Result<()> {
        if manifest.len() > MANIFEST || lock.len() > LOCK {
            return Err("project metadata too large".into());
        }
        let data = [manifest, lock];
        let record = Record {
            before: current(&self.root)?,
            after: data.map(|v| hash(v.as_bytes())),
        };
        if data
            .iter()
            .enumerate()
            .all(|(i, v)| record.before[i].as_deref() == Some(*v))
        {
            return Ok(());
        }
        atomic(&self.journal, &serde_json::to_vec(&record)?)?;
        for (i, value) in data.iter().enumerate() {
            if record.before[i].as_deref() != Some(*value) {
                if let Err(err) = atomic(&self.root.join(NAMES[i]), value.as_bytes()) {
                    self.rollback()?;
                    return Err(err);
                }
            }
        }
        fs::remove_file(&self.journal)?;
        Ok(())
    }
}

#[test]
fn interrupted_pair_is_recovered_at_every_write_boundary() {
    for written in 0..=2 {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        let guard = fs::File::create(root.join("guard")).unwrap();
        let writer = Writer {
            root: root.into(),
            journal: root.join("journal"),
            _guard: guard,
        };
        fs::write(root.join("tara.toml"), "# previous").unwrap();
        let data = ["[dependencies]", "{}"];
        let record = Record {
            before: current(root).unwrap(),
            after: data.map(|s| hash(s.as_bytes())),
        };
        atomic(&writer.journal, &serde_json::to_vec(&record).unwrap()).unwrap();
        for i in 0..written {
            atomic(&root.join(NAMES[i]), data[i].as_bytes()).unwrap()
        }
        writer.rollback().unwrap();
        assert_eq!(current(root).unwrap(), record.before);
        assert!(!writer.journal.exists());
    }
}
