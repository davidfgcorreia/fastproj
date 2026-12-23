use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    ffi::OsStr,
    fs::{self, File, OpenOptions},
    hash::{DefaultHasher, Hash, Hasher},
    io::{ErrorKind, Write},
    os::unix::ffi::{OsStrExt, OsStringExt},
    path::{Path, PathBuf},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Run;
use crate::{
    checks::{
        Place, changed_scripts, detect, is_check_setting, is_test, manifest_settings, package_settings, set_up,
        set_up_untrusted,
    },
    demo,
    git::{CHECKOUT, git, git_with_index, output, refuse_nested_repositories, worktree_of},
    installed,
    local::RUN_BRANCHES,
    progress::Progress,
    surroundings::Surroundings,
};

/// How long a git command may take before its lock counts as left behind.
const LOCK_PATIENCE: Duration = Duration::from_secs(10);

pub struct Worktree {
    pub workspace: PathBuf,
    pub base: String,
}

/// Makes a worktree for a new branch that starts at `commit`.
pub fn create(repo: &Path, target: &Path, branch: &str, commit: &str) -> Result<Worktree> {
    let base = git(repo, &["rev-parse", "--verify", commit]).context("the repo needs at least one commit")?;
    let subfolder = git(repo, &["rev-parse", "--show-prefix"])?;
    let path = target.to_str().context("the data folder path is not valid text")?;
    git(repo, &["worktree", "add", "--quiet", "-b", branch, path, &base])?;
    Ok(Worktree { workspace: target.join(subfolder), base })
}

/// Removes what `create` made.
pub fn remove(repo: &Path, target: &Path, branch: &str) -> Result<()> {
    ensure!(branch.starts_with(RUN_BRANCHES), "{branch} is not the branch of a run");
    let path = target.to_str().context("the data folder path is not valid text")?;
    // Twice, because the worktree can be locked.
    let forget = || git(repo, &["worktree", "remove", "--force", "--force", path]);
    // Git refuses a folder that is damaged, but forgets one that is gone.
    if forget().is_err() {
        if target.exists() {
            fs::remove_dir_all(target)?;
        }
        let _ = forget();
    }
    if git(repo, &["rev-parse", "--verify", "--quiet", &format!("refs/heads/{branch}")]).is_ok() {
        git(repo, &["branch", "--quiet", "-D", branch])?;
    }
    Ok(())
}

/// The user's own list of files that git leaves out in every repo.
pub fn ignored_everywhere(repo: &Path) -> String {
    let file = git(repo, &["config", "--type=path", "--get", "core.excludesFile"]).map(PathBuf::from);
    let file = file.ok().or_else(|| Some(dirs::config_dir()?.join("git/ignore")));
    file.and_then(|file| fs::read_to_string(file).ok()).unwrap_or_default()
}

/// Runs `work`, and then undoes what it did. Checks build things and write reports, which are not part of the feature.
///
/// With `may_fix`, edits of files the agent wrote stay, because linters repair code. The code of a person stays exactly
/// as it was.
pub fn without_traces<T>(run: &Run, ignored: &Path, may_fix: bool, work: impl FnOnce(&Traces) -> T) -> Result<T> {
    let of_agent =
        if may_fix && run.source.is_none() { changed_files(run)?.into_iter().collect() } else { BTreeSet::new() };
    let traces = Traces { run, before: tree(run)?, of_agent };
    let result = work(&traces);
    let after = traces.restore()?;
    let mut list = OpenOptions::new().append(true).create(true).open(ignored)?;
    for file in traces.differ(&after, "--diff-filter=A")? {
        // The work deleted this file, and a check made it again.
        if git(&run.workspace, &["cat-file", "-e", &format!("{}:./{file}", run.base)]).is_ok() {
            fs::remove_file(run.workspace.join(&file))?;
        } else {
            writeln!(list, "\n{}", ignore_entry(run, &file)?)?;
        }
    }
    Ok(result)
}

/// The worktree as it was before checks ran in it.
pub struct Traces<'a> {
    run: &'a Run,
    before: String,
    /// Files that may stay changed.
    of_agent: BTreeSet<String>,
}

impl Traces<'_> {
    fn differ(&self, after: &str, filter: &str) -> Result<Vec<String>> {
        let options = ["diff", "-z", "--relative", "--name-only", "--no-renames", "--ignore-submodules=all", filter];
        let files = git(&self.run.workspace, &[options.as_slice(), &[&self.before, after]].concat())?;
        Ok(files.split('\0').filter(|file| !file.is_empty()).map(str::to_owned).collect())
    }

    /// Puts back what was edited or deleted. Returns the tree from before that.
    pub fn restore(&self) -> Result<String> {
        let after = tree(self.run)?;
        let deleted = self.differ(&after, "--diff-filter=D")?;
        let edited = self.differ(&after, "--diff-filter=ad")?;
        for file in deleted.iter().chain(edited.iter().filter(|file| !self.of_agent.contains(*file))) {
            let options = ["--literal-pathspecs", "restore", "--worktree", "--source", &self.before, "--", file];
            git(&self.run.workspace, &options)?;
        }
        Ok(after)
    }
}

/// Everything in the worktree that git does not leave out, as a git tree. Stages nothing.
pub fn tree(run: &Run) -> Result<String> {
    refuse_nested_repositories(&worktree_of(&run.workspace)?)?;
    let folder = tempfile::tempdir()?;
    let index = folder.path().join("index");
    // Git only reads files again that differ from what the index says.
    fs::copy(git(&run.workspace, &["rev-parse", "--path-format=absolute", "--git-path", "index"])?, &index)?;
    git_with_index(&run.workspace, &index, &["add", "--all", "."])?;
    git_with_index(&run.workspace, &index, &["write-tree"])
}

/// Remembers a file the agent wrote, and takes it off the list of things that checks made.
pub fn agent_wrote(run: &Run, file: &str, written: &Path, ignored: &Path) -> Result<()> {
    writeln!(OpenOptions::new().append(true).create(true).open(written)?, "{file}")?;
    let list = fs::read_to_string(ignored).unwrap_or_default();
    let entry = ignore_entry(run, file)?;
    if list.lines().any(|line| line == entry) {
        fs::write(ignored, list.lines().filter(|line| *line != entry).collect::<Vec<_>>().join("\n") + "\n")?;
    }
    Ok(())
}

/// Files the agent wrote that git leaves out, so they would be missing from the branch.
pub fn left_out(run: &Run, written: &Path) -> Vec<String> {
    let files: BTreeSet<String> = fs::read_to_string(written).unwrap_or_default().lines().map(str::to_owned).collect();
    let is_left_out = |file: &String| {
        *file != demo::FILE
            && run.workspace.join(file).exists()
            && git(&run.workspace, &["check-ignore", "--quiet", "--", file]).is_ok()
    };
    files.into_iter().filter(is_left_out).collect()
}

/// Characters with a meaning in a list of ignored files are taken as they are.
fn ignore_entry(run: &Run, file: &str) -> Result<String> {
    let prefix = git(&run.workspace, &["rev-parse", "--show-prefix"])?;
    let plain: String = file.chars().flat_map(|c| ["\\*?[ ".contains(c).then_some('\\'), Some(c)]).flatten().collect();
    Ok(format!("/{prefix}{plain}"))
}

/// The repo as it was before the run, with its dependencies installed. All runs from one commit share it.
///
/// Checks run here too, so there can be files that are not in the commit.
pub fn base(run: &Run, folder: &Path) -> Result<PathBuf> {
    checkout(&run.workspace, &run.base, folder)
}

/// Exactly the files of the commit from before the run.
pub fn base_code(run: &Run, folder: &Path) -> Result<PathBuf> {
    check_out(&run.workspace, &run.base, folder, "code", |_| Ok(()))
}

/// Whether the user has the commit on a branch of their own. Everything else can hold code that nobody has read yet.
pub fn is_of_user(repo: &Path, commit: &str) -> Result<bool> {
    let having = git(repo, &["for-each-ref", "--format=%(refname:lstrip=2)", "--contains", commit, "refs/heads"])?;
    Ok(having.lines().any(|name| !name.starts_with(RUN_BRANCHES)))
}

/// Installs what the code needs. That can run scripts of the project, so only code of the user may do it outside of the
/// sandbox.
pub fn install(place: &Place, is_of_user: bool) -> Result<()> {
    let packages = detect(place.root)?;
    let steps = if is_of_user { set_up(place.root, &packages) } else { set_up_untrusted(place, &packages) };
    installed::settle(&worktree_of(place.root)?)?;
    for step in steps {
        ensure!(step.passed, "{} failed: {}", step.name, step.output);
    }
    Ok(())
}

/// A checkout of `commit` with its dependencies installed. It is made once and kept in `folder`.
pub fn checkout(repo: &Path, commit: &str, folder: &Path) -> Result<PathBuf> {
    check_out(repo, commit, folder, "worktree", |workspace| {
        let place = Place {
            root: workspace,
            surroundings: &Surroundings::default(),
            is_cancelled: &|| false,
            progress: &Progress::default(),
        };
        install(&place, is_of_user(repo, commit)?)
    })
}

/// Removes the checkouts in `folder` that nobody needs any more. What stays only takes room.
pub fn clear_checkouts(repo: &Path, folder: &Path, is_needed: &dyn Fn(&str) -> bool) {
    for entry in fs::read_dir(folder).into_iter().flatten().flatten() {
        let name = entry.file_name().to_string_lossy().into_owned();
        let Some(path) = entry.path().join("worktree").to_str().map(str::to_owned) else { continue };
        if entry.path().join(CHECKOUT).exists() && !is_needed(&name) {
            let _ = fs::remove_file(folder.join(format!("{name}.ready")));
            let _ = git(repo, &["worktree", "remove", "--force", "--force", &path]);
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

fn check_out(
    repo: &Path,
    commit: &str,
    folder: &Path,
    name: &str,
    prepare: impl FnOnce(&Path) -> Result<()>,
) -> Result<PathBuf> {
    let stamp = if name == "worktree" { "ready" } else { name };
    let ready = folder.join(format!("{commit}.{stamp}"));
    let folder = folder.join(commit);
    fs::create_dir_all(&folder)?;
    let lock = File::create(folder.join("lock"))?;
    lock.lock()?;
    if name == "worktree" {
        File::create(folder.join(CHECKOUT))?;
    }
    let worktree = folder.join(name);
    let workspace = worktree.join(git(repo, &["rev-parse", "--show-prefix"])?);
    if !ready.exists() {
        // What an interrupted attempt left behind.
        let path = worktree.to_str().context("the data folder path is not valid text")?;
        let _ = git(repo, &["worktree", "remove", "--force", path]);
        git(repo, &["worktree", "add", "--quiet", "--force", "--detach", path, commit])?;
        // The project can be a folder that did not exist yet.
        fs::create_dir_all(&workspace)?;
        prepare(&workspace)?;
        File::create(ready)?;
    }
    Ok(workspace)
}

/// A file that both sides changed, as git left it.
#[derive(Clone, Serialize, Deserialize)]
pub struct Conflict {
    /// Relative to the workspace.
    pub file: String,
    /// Git marks the places in text. It cannot when a side deleted the file, or in a picture.
    pub is_marked: bool,
    content: u64,
    /// The commit of the run and the one of the user, from before they came together.
    sides: [String; 2],
    /// How many characters a mark has.
    mark: usize,
    /// Whether git kept the version of the user, because the run has none.
    is_of_user: bool,
}

/// The conflicts of a run that nobody settled yet.
#[derive(Default)]
pub struct Unsettled {
    /// Files in which a conflict is still marked.
    pub marked: Vec<String>,
    /// Files without marks that are still as git left them, and what that is. Keeping them so can be right, but nobody
    /// can tell.
    pub undecided: Vec<String>,
}

/// Merges `commit` into the worktree without saving the result, and returns the conflicts.
///
/// After an error it can be half done. `undo_merge` puts the worktree back.
pub fn bring_in(run: &Run, commit: &str) -> Result<Vec<Conflict>> {
    let ours = git(&run.workspace, &["rev-parse", "HEAD"])?;
    let options = ["-c", "rerere.enabled=false", "merge", "--quiet", "--no-ff", "--no-commit", commit];
    let merged = output(&run.workspace, None, &options)?;
    // `<mode> <commit> <side>\t<path>`. Side 1 is from before both, 2 is the run, and 3 is the user.
    let list = output(&run.workspace, None, &["ls-files", "--unmerged", "-z", "--full-name", ":/"])?.stdout;
    let mut files: BTreeMap<&str, Vec<&str>> = BTreeMap::new();
    for entry in list.split(|byte| *byte == 0).filter(|entry| !entry.is_empty()) {
        let Ok(entry) = str::from_utf8(entry) else {
            let entry = String::from_utf8_lossy(entry);
            let name = entry.split_once('\t').map_or(&*entry, |(_, name)| name);
            bail!("{name} has a conflict, and its name is not valid text. Merge it yourself.");
        };
        let (about, file) = entry.split_once('\t').context("read the conflicts")?;
        files.entry(file).or_default().push(about.rsplit(' ').next().unwrap_or_default());
    }
    let errors = String::from_utf8_lossy(&merged.stderr);
    ensure!(merged.status.success() || !files.is_empty(), "git merge: {}", errors.trim());
    let prefix = git(&run.workspace, &["rev-parse", "--show-prefix"])?;
    let conflicts = files.into_iter().map(|(file, versions)| {
        let inside = file.strip_prefix(&prefix);
        let file = inside.with_context(|| format!("{file} has a conflict, and is outside of this project"))?;
        // Both sides moved the file away, each to another place. Those places are in the list too.
        let Some(content) = content_of(&run.workspace.join(file)) else { return Ok(None) };
        let size = git(&run.workspace, &["check-attr", "conflict-marker-size", "--", file])?;
        let mark = size.rsplit(' ').next().and_then(|size| size.parse().ok()).unwrap_or(7);
        let sides = [ours.clone(), commit.to_owned()];
        let hash = hash(&Some(&content));
        let conflict = Conflict {
            file: file.to_owned(),
            is_marked: false,
            content: hash,
            sides,
            mark,
            is_of_user: !versions.contains(&"2"),
        };
        Ok(Some(Conflict { is_marked: conflict.is_still_marked(run), ..conflict }))
    });
    let conflicts = conflicts.filter_map(Result::transpose).collect::<Result<_>>()?;
    // The agent settles the conflicts in the files. For git they are settled now.
    git(&run.workspace, &["add", "--all", ":/"])?;
    Ok(conflicts)
}

pub fn unsettled(run: &Run, conflicts: &[Conflict]) -> Result<Unsettled> {
    if conflicts.is_empty() {
        return Ok(Unsettled::default());
    }
    // The agent can have moved the code to another file, with the marks.
    let is_marked = |file: &String| match conflicts.iter().find(|conflict| conflict.file == *file) {
        Some(conflict) => conflict.is_marked && conflict.is_still_marked(run),
        None => {
            let content = content_of(&run.workspace.join(file)).unwrap_or_default();
            let has = |mark| content.split(|byte| *byte == b'\n').any(|line| is_mark(line, mark, 7));
            has(b'<') && has(b'>')
        }
    };
    let undecided = conflicts.iter().filter(|conflict| conflict.is_undecided(run)).map(|conflict| {
        let is_there = run.workspace.join(&conflict.file).symlink_metadata().is_ok();
        let now = match conflict.is_of_user {
            _ if !is_there => "now deleted",
            true if conflict.version(run, 1).is_none() => "new on your branch, and moved here",
            true => "now as on your branch",
            false => "now as on the branch of this run",
        };
        format!("{} ({now})", conflict.file)
    });
    Ok(Unsettled {
        marked: changed_files(run)?.into_iter().filter(is_marked).collect(),
        undecided: undecided.collect(),
    })
}

impl Conflict {
    pub fn is_undecided(&self, run: &Run) -> bool {
        !self.is_marked && hash(&content_of(&run.workspace.join(&self.file)).as_ref()) == self.content
    }

    /// The same open question, after more of the user's branch was brought in.
    pub fn renewed(self, run: &Run) -> Self {
        let content = hash(&content_of(&run.workspace.join(&self.file)).as_ref());
        Self { content, sides: [self.sides[0].clone(), run.base.clone()], ..self }
    }

    /// The file as one of the sides had it.
    fn version(&self, run: &Run, side: usize) -> Option<Vec<u8>> {
        let name = format!("{}:./{}", self.sides[side], self.file);
        let found = output(&run.workspace, None, &["cat-file", "blob", &name]).ok()?;
        found.status.success().then_some(found.stdout)
    }

    /// Whether there is a line that git put there, and that neither side had.
    ///
    /// A heading in a text can look like the line between both sides, so what is above it counts as well.
    fn is_still_marked(&self, run: &Run) -> bool {
        let marks = |content: &[u8]| -> HashSet<(Vec<u8>, Vec<u8>)> {
            let lines: Vec<_> = content.split(|byte| *byte == b'\n').map(<[u8]>::trim_ascii_end).collect();
            let above = |place: usize| if place > 0 && lines[place][0] == b'=' { lines[place - 1] } else { b"" };
            let found =
                lines.iter().enumerate().filter(|(_, line)| b"<|=>".iter().any(|mark| is_mark(line, *mark, self.mark)));
            found.map(|(place, line)| (above(place).to_vec(), line.to_vec())).collect()
        };
        let known: HashSet<_> =
            [0, 1].iter().filter_map(|side| self.version(run, *side)).flat_map(|it| marks(&it)).collect();
        let now = content_of(&run.workspace.join(&self.file)).unwrap_or_default();
        marks(&now).iter().any(|mark| !known.contains(mark))
    }
}

/// `<<<<<<< name`, or `=======` on its own.
fn is_mark(line: &[u8], mark: u8, size: usize) -> bool {
    let line = line.trim_ascii_end();
    let length = line.iter().take_while(|byte| **byte == mark).count();
    length == size && if mark == b'=' { line.len() == size } else { matches!(line.get(size), None | Some(b' ')) }
}

/// What git keeps of a file. For a link that is where it leads.
fn content_of(path: &Path) -> Option<Vec<u8>> {
    let kind = path.symlink_metadata().ok()?.file_type();
    if kind.is_symlink() {
        return Some(fs::read_link(path).ok()?.into_os_string().into_vec());
    }
    // A folder here is a submodule.
    Some(fs::read(path).unwrap_or_default())
}

fn hash(content: &Option<&Vec<u8>>) -> u64 {
    let mut hash = DefaultHasher::new();
    content.hash(&mut hash);
    hash.finish()
}

/// Saves the agent's work on the run's own branch.
pub fn commit(run: &Run) -> Result<()> {
    let unmerged = output(&run.workspace, None, &["ls-files", "--unmerged", "-z", ":/"])?.stdout;
    let folder = run.workspace.display();
    ensure!(
        unmerged.is_empty(),
        "A merge in {folder} is not finished. Settle its conflicts there and stage the files."
    );
    refuse_nested_repositories(&worktree_of(&run.workspace)?)?;
    remove_old_lock(run)?;
    git(&run.workspace, &["add", "--all", "."])?;
    let is_merging = git(&run.workspace, &["rev-parse", "--verify", "--quiet", "MERGE_HEAD"]).is_ok();
    let staged = git(&run.workspace, &["diff", "--cached", "--name-only", "--ignore-submodules=all"])?;
    if is_merging || !staged.is_empty() {
        let options = ["-c", "commit.gpgSign=false", "commit", "--quiet", "--no-verify", "-m", &run.design.title];
        git(&run.workspace, &options)?;
    }
    Ok(())
}

/// Removes the lock of a git that was killed. One that is still at work lets go of it in time.
fn remove_old_lock(run: &Run) -> Result<()> {
    let lock = git(&run.workspace, &["rev-parse", "--path-format=absolute", "--git-path", "index.lock"])?;
    let deadline = Instant::now() + LOCK_PATIENCE;
    while Path::new(&lock).exists() {
        if Instant::now() > deadline {
            fs::remove_file(&lock).context("remove the lock of git")?;
        }
        thread::sleep(Duration::from_millis(50));
    }
    Ok(())
}

/// Removes settings for agents that the code of the project left in the worktree. An agent would follow them, and they
/// are not in the review. Those that were committed stay.
pub fn remove_agent_settings(run: &Run) -> Result<()> {
    let wanted = [":(top,glob)**/.claude/**", ":(top,glob)**/.mcp.json", ":(top,exclude,glob)**/node_modules/**"];
    let found = output(&run.workspace, None, &[&["ls-files", "-z", "--others", "--"], wanted.as_slice()].concat())?;
    ensure!(found.status.success(), "git ls-files: {}", String::from_utf8_lossy(&found.stderr).trim());
    for file in found.stdout.split(|byte| *byte == 0).filter(|file| !file.is_empty()) {
        // Git names them relative to where it runs, and does not go into links.
        fs::remove_file(run.workspace.join(OsStr::from_bytes(file)))?;
    }
    Ok(())
}

/// Changes whenever the agent changes a file.
pub fn fingerprint(run: &Run) -> Result<String> {
    let mut hash = DefaultHasher::new();
    // Committing changes the order in which git lists them.
    let mut files = changed_files(run)?;
    files.sort();
    // Git leaves the demo out, but it is work of the agent too.
    for file in files.into_iter().chain([demo::FILE.to_owned()]) {
        fs::read(run.workspace.join(&file)).ok().hash(&mut hash);
        file.hash(&mut hash);
    }
    Ok(format!("{:x}", hash.finish()))
}

/// Puts the worktree back to `start`, where a merge of `commit` began. All work of the run was saved before that.
///
/// Git only notes that it merges after it has written the files, so nothing it says about a merge that was killed counts.
pub fn undo_merge(run: &Run, start: &str, commit: &str) -> Result<()> {
    // Left behind by a git that was killed. No other git works here while this runs.
    let index_lock = git(&run.workspace, &["rev-parse", "--path-format=absolute", "--git-path", "index.lock"])?;
    if let Err(error) = fs::remove_file(index_lock) {
        ensure!(error.kind() == ErrorKind::NotFound, "remove the lock of git: {error}");
    }
    git(&run.workspace, &["reset", "--quiet", "--hard", start])?;
    // New files that git had written but not noted yet. Their names can be any bytes.
    let options = ["diff", "-z", "--name-only", "--no-renames", "--diff-filter=A", start, commit];
    let added = output(&run.workspace, None, &options)?;
    ensure!(added.status.success(), "git diff: {}", String::from_utf8_lossy(&added.stderr).trim());
    let top = worktree_of(&run.workspace)?.canonicalize()?;
    for file in added.stdout.split(|byte| *byte == 0).filter(|file| !file.is_empty()) {
        let file = top.join(OsStr::from_bytes(file));
        // A folder in the way of a link would lead out of the worktree.
        let is_inside =
            file.parent().and_then(|folder| folder.canonicalize().ok()).is_some_and(|it| it.starts_with(&top));
        if is_inside && fs::symlink_metadata(&file).is_ok_and(|info| !info.is_dir()) {
            fs::remove_file(&file).with_context(|| format!("remove {}", file.display()))?;
        }
    }
    Ok(())
}

/// Whether nothing is left of a run because the work it took in had made the same. It can take in work several times, and
/// only the merge that came first after its own change still shows that.
pub fn made_the_same(run: &Run) -> Result<bool> {
    let own = format!("^{}", run.base);
    let merges = git(&run.workspace, &["rev-list", "--first-parent", "--merges", "--parents", "HEAD", &own])?;
    let mut sides: Vec<_> = merges
        .lines()
        .filter_map(|line| Some((line.split(' ').nth(1)?.to_owned(), line.split(' ').nth(2)?.to_owned())))
        .collect();
    // Until the merge is saved, both sides are still apart.
    if let Ok(theirs) = git(&run.workspace, &["rev-parse", "--verify", "--quiet", "MERGE_HEAD"]) {
        sides.push(("HEAD".to_owned(), theirs));
    }
    for (ours, theirs) in sides {
        let start = git(&run.workspace, &["merge-base", &ours, &theirs])?;
        if !git(&run.workspace, &["diff", "--name-only", &start, &ours])?.is_empty() {
            return Ok(true);
        }
    }
    Ok(false)
}

/// Files the agent added, edited or deleted, relative to the workspace.
pub fn changed_files(run: &Run) -> Result<Vec<String>> {
    let edited = git(
        &run.workspace,
        &["diff", "-z", "--relative", "--name-only", "--no-renames", "--ignore-submodules=all", &run.base],
    )?;
    let added = git(&run.workspace, &["ls-files", "-z", "--others", "--exclude-standard", "."])?;
    Ok(edited.split('\0').chain(added.split('\0')).filter(|file| !file.is_empty()).map(str::to_owned).collect())
}

/// Changes that could make a check pass without the code being right. Only a person can judge these.
pub fn check_setting_changes(run: &Run, changed: &[String]) -> Vec<String> {
    let mut notes = Vec::new();
    for file in changed {
        let now = fs::read_to_string(run.workspace.join(file)).ok();
        let before = git(&run.workspace, &["show", &format!("{}:./{file}", run.base)]).ok();
        let name = file.rsplit('/').next().unwrap_or(file);
        let settings = |text: &Option<String>| -> Option<Value> {
            match name {
                "package.json" => package_settings(text.as_deref()?),
                "pyproject.toml" | "Cargo.toml" => serde_json::to_value(manifest_settings(text.as_deref()?)?).ok(),
                _ => None,
            }
        };
        if name == "package.json"
            && let Some((before, now)) = before.as_deref().zip(now.as_deref())
        {
            let changed = changed_scripts(before, now).into_iter();
            notes.extend(changed.map(|name| format!("The `{name}` script in {file} was changed.")));
        }
        if is_check_setting(file) {
            notes.push(format!("{file} was changed."));
        } else if is_test(file) && before.is_some() && now.is_none() {
            notes.push(format!("{file} was deleted."));
        } else if before.is_some() && settings(&now) != settings(&before) {
            notes.push(format!("The tool settings in {file} were changed."));
        }
    }
    notes
}
