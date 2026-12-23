//! Remembers what was read from the code, so that the same code is only read once.

use std::{
    collections::hash_map::DefaultHasher,
    env, fs,
    hash::{Hash, Hasher},
    os::unix::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{Arc, Mutex, OnceLock, PoisonError},
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use anyhow::Result;
use serde::{Deserialize, Serialize};

use super::{Analysis, list_files, read_code};

/// Each one takes some megabytes. Runs that nobody looks at do not need theirs.
const MOST: usize = 8;
const OLDEST: Duration = Duration::from_secs(30 * 24 * 3600);
/// Two changes of a file this close to each other could look like one.
const TICK: Duration = Duration::from_millis(20);

/// The code of one folder at one moment.
#[derive(Debug, Serialize, Deserialize)]
pub struct Known {
    /// Stays the same as long as no file changes.
    pub mark: String,
    pub analysis: Analysis,
}

type Slot = Arc<Mutex<Option<Arc<Known>>>>;
/// The one that was used last is at the end.
static KNOWN: Mutex<Vec<(PathBuf, Slot)>> = Mutex::new(Vec::new());
static FOLDER: OnceLock<PathBuf> = OnceLock::new();

/// Also keeps it on the disk, for the next start.
pub fn remember_in(folder: PathBuf) -> Result<()> {
    fs::create_dir_all(&folder)?;
    for entry in fs::read_dir(&folder)?.flatten() {
        let age = entry.metadata().and_then(|info| info.modified()).ok().and_then(|at| at.elapsed().ok());
        if age.is_some_and(|age| age > OLDEST) {
            let _ = fs::remove_file(entry.path());
        }
    }
    let _ = FOLDER.set(folder);
    Ok(())
}

fn slot(root: &Path) -> Slot {
    let mut all = KNOWN.lock().unwrap_or_else(PoisonError::into_inner);
    let found = all.iter().position(|(path, _)| path == root).map(|index| all.remove(index));
    let entry = found.unwrap_or_else(|| (root.to_owned(), Slot::default()));
    let slot = entry.1.clone();
    all.push(entry);
    if all.len() > MOST {
        all.remove(0);
    }
    slot
}

fn file_of(root: &Path) -> Option<PathBuf> {
    let mut hasher = DefaultHasher::new();
    root.hash(&mut hasher);
    Some(FOLDER.get()?.join(format!("{:016x}.json", hasher.finish())))
}

fn from_disk(root: &Path) -> Option<Arc<Known>> {
    serde_json::from_slice(&fs::read(file_of(root)?).ok()?).ok().map(Arc::new)
}

/// What the code says now. Only reads it again when a file changed.
pub fn known(root: &Path) -> Result<Arc<Known>> {
    let slot = slot(root);
    // Whoever asks at the same time waits for this one, instead of doing the same work.
    let mut slot = slot.lock().unwrap_or_else(PoisonError::into_inner);
    // Taken first. A file that changes while the code is read then has another mark the next time.
    let mark = mark(root)?;
    if slot.is_none() {
        *slot = from_disk(root);
    }
    if let Some(known) = slot.as_ref().filter(|known| known.mark == mark) {
        return Ok(known.clone());
    }
    let known = Arc::new(Known { mark, analysis: read_code(root)? });
    *slot = Some(known.clone());
    if let Some(file) = file_of(root) {
        // Without it, the next start is only slower.
        let _ = save(&file, &known);
    }
    Ok(known)
}

fn save(file: &Path, known: &Known) -> Result<()> {
    let mut new = tempfile::NamedTempFile::new_in(file.parent().expect("a file in a folder"))?;
    serde_json::to_writer(std::io::BufWriter::new(new.as_file_mut()), known)?;
    new.persist(file)?;
    Ok(())
}

impl std::ops::Deref for Known {
    type Target = Analysis;

    fn deref(&self) -> &Analysis {
        &self.analysis
    }
}

/// What the code said the last time, which can be out of date. Does not wait while it is read again.
pub fn latest(root: &Path) -> Option<Arc<Known>> {
    let slot = slot(root);
    match slot.try_lock() {
        Ok(mut slot) => {
            if slot.is_none() {
                *slot = from_disk(root);
            }
            slot.clone()
        }
        Err(_) => from_disk(root),
    }
}

/// Changes with every file, and with the programs that read them.
fn mark(root: &Path) -> Result<String> {
    loop {
        let mut hasher = DefaultHasher::new();
        readers().hash(&mut hasher);
        let mut newest = 0;
        for file in list_files(root)? {
            // Nobody can set the time of a change to the metadata back.
            if let Ok(info) = root.join(&file).symlink_metadata() {
                let changed = info.ctime() as i128 * 1_000_000_000 + i128::from(info.ctime_nsec());
                newest = newest.max(changed);
                (&file, info.dev(), info.ino(), info.mode(), info.size(), changed).hash(&mut hasher);
            }
        }
        let now = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos() as i128;
        if (0..TICK.as_nanos() as i128).contains(&(now - newest)) {
            thread::sleep(TICK);
            continue;
        }
        return Ok(format!("{:016x}", hasher.finish()));
    }
}

/// The size and age of this program and of `codegraph`.
fn readers() -> &'static str {
    static READERS: OnceLock<String> = OnceLock::new();
    READERS.get_or_init(|| {
        let folders = env::var_os("PATH").unwrap_or_default();
        let codegraph = env::split_paths(&folders).map(|folder| folder.join("codegraph")).find(|file| file.is_file());
        let programs = [env::current_exe().ok(), codegraph.and_then(|file| file.canonicalize().ok())];
        let info = |path: PathBuf| path.metadata().map(|info| (path, info.len(), info.mtime_nsec(), info.mtime())).ok();
        format!("{:?}", programs.map(|program| program.and_then(info)))
    })
}
