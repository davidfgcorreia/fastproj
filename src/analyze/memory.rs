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
use serde::{Deserialize, Serialize, de::DeserializeOwned};

use super::{Analysis, list_files, read_code, snapshot::Snapshot};

/// Each one takes some megabytes. Runs that nobody looks at do not need theirs.
const MOST: usize = 8;
const MOST_ON_DISK: usize = 40;
const OLDEST: Duration = Duration::from_secs(30 * 24 * 3600);
/// Two changes of a file this close to each other could look like one.
const TICK: Duration = Duration::from_millis(20);

/// The code of one folder at one moment.
#[derive(Debug)]
pub struct Known {
    /// Stays the same as long as no file changes.
    pub mark: String,
    /// The same for all folders with the same code.
    pub analysis: Arc<Analysis>,
}

/// What is kept on the disk about a folder.
#[derive(Serialize, Deserialize)]
struct Folder {
    mark: String,
    /// The name of its code.
    code: String,
}

type Slot<T> = Arc<Mutex<Option<Arc<T>>>>;
/// The one that was used last is at the end.
type Recent<K, T> = Mutex<Vec<(K, Slot<T>)>>;
static KNOWN: Recent<PathBuf, Known> = Mutex::new(Vec::new());
/// By the name of the code. Every task begins in a new folder, and most begin with code that was read before.
static CODES: Recent<String, Analysis> = Mutex::new(Vec::new());
static FOLDER: OnceLock<PathBuf> = OnceLock::new();

/// Also keeps it on the disk, for the next start.
pub fn remember_in(folder: PathBuf) -> Result<()> {
    fs::create_dir_all(&folder)?;
    for (age, file) in by_age(&folder)? {
        if age > OLDEST {
            let _ = fs::remove_file(file);
        }
    }
    let _ = FOLDER.set(folder);
    Ok(())
}

/// The files of a folder and how long ago each was written, the newest first.
fn by_age(folder: &Path) -> Result<Vec<(Duration, PathBuf)>> {
    let age = |entry: &fs::DirEntry| entry.metadata().ok()?.modified().ok()?.elapsed().ok();
    let mut files: Vec<_> =
        fs::read_dir(folder)?.flatten().map(|entry| (age(&entry).unwrap_or_default(), entry.path())).collect();
    files.sort();
    Ok(files)
}

fn slot<K: PartialEq, T>(recent: &Recent<K, T>, key: K) -> Slot<T> {
    let mut all = recent.lock().unwrap_or_else(PoisonError::into_inner);
    let found = all.iter().position(|(known, _)| *known == key).map(|index| all.remove(index));
    let entry = found.unwrap_or_else(|| (key, Slot::default()));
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

const CODE: &str = "code-";
fn file_of_code(code: &str) -> Option<PathBuf> {
    Some(FOLDER.get()?.join(format!("{CODE}{code}.json")))
}

fn load<T: DeserializeOwned>(file: Option<PathBuf>) -> Option<T> {
    serde_json::from_slice(&fs::read(file?).ok()?).ok()
}

fn from_disk(root: &Path) -> Option<Arc<Known>> {
    let Folder { mark, code } = load(file_of(root))?;
    Some(Arc::new(Known { mark, analysis: Arc::new(load(file_of_code(&code))?) }))
}

/// What the code says now. Only reads it again when a file changed.
pub fn known(root: &Path) -> Result<Arc<Known>> {
    let slot = slot(&KNOWN, root.to_owned());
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
    let snapshot = Snapshot::take(root)?;
    let code = name(&snapshot)?;
    let known = Arc::new(Known { mark, analysis: analysis_of(&code, &snapshot)? });
    *slot = Some(known.clone());
    // Without it, the next start is only slower.
    let _ = save(file_of(root), &Folder { mark: known.mark.clone(), code });
    Ok(known)
}

/// Reads the code, unless the same code was read before, in this folder or in another.
fn analysis_of(code: &str, snapshot: &Snapshot) -> Result<Arc<Analysis>> {
    let slot = slot(&CODES, code.to_owned());
    let mut slot = slot.lock().unwrap_or_else(PoisonError::into_inner);
    if slot.is_none() {
        *slot = load(file_of_code(code)).map(Arc::new);
    }
    if let Some(analysis) = slot.as_ref() {
        return Ok(analysis.clone());
    }
    let analysis = Arc::new(read_code(snapshot)?);
    *slot = Some(analysis.clone());
    let _ = save(file_of_code(code), &*analysis).and_then(|()| forget_old_codes());
    Ok(analysis)
}

/// Agents change the code all the time, and each version takes some megabytes.
fn forget_old_codes() -> Result<()> {
    let Some(folder) = FOLDER.get() else { return Ok(()) };
    let is_code = |file: &Path| file.file_name().is_some_and(|name| name.to_string_lossy().starts_with(CODE));
    for (_, file) in by_age(folder)?.into_iter().filter(|(_, file)| is_code(file)).skip(MOST_ON_DISK) {
        let _ = fs::remove_file(file);
    }
    Ok(())
}

fn save(file: Option<PathBuf>, value: &impl Serialize) -> Result<()> {
    let Some(file) = file else { return Ok(()) };
    let mut new = tempfile::NamedTempFile::new_in(file.parent().expect("a file in a folder"))?;
    serde_json::to_writer(std::io::BufWriter::new(new.as_file_mut()), value)?;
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
    let slot = slot(&KNOWN, root.to_owned());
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

/// Says what is in all files, wherever they are. Also changes with the programs that read them.
fn name(snapshot: &Snapshot) -> Result<String> {
    // Two of them, because one is short enough for two versions to have the same by chance.
    let mut hashers = [DefaultHasher::new(), DefaultHasher::new()];
    1.hash(&mut hashers[1]);
    let mut add = |part: &[u8]| hashers.iter_mut().for_each(|hasher| part.hash(hasher));
    add(readers().as_bytes());
    for file in &snapshot.files {
        add(file.as_bytes());
        add(&fs::read(snapshot.path().join(file))?);
    }
    Ok(hashers.map(|hasher| format!("{:016x}", hasher.finish())).concat())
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
