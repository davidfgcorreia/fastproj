//! Promises: sentences about the code that have to be true for every input. A prover checks each one, and not a
//! handful of examples as a test does.
//!
//! A promise lies in the repo, next to the code or in it, in the form that its prover reads. Nothing about it is kept
//! elsewhere, so it cannot come to differ from what is proven. The answers of the provers are kept.

mod find;
mod prove;
mod provers;
pub mod suggest;

use std::{
    collections::{BTreeMap, BTreeSet, HashMap},
    fs,
    hash::{DefaultHasher, Hash, Hasher},
    path::Path,
};

use anyhow::Result;
use serde::{Deserialize, Serialize};

pub use self::{
    find::find,
    prove::Bench,
    provers::{Provers, ToolState},
};
use crate::{
    analyze::{Analysis, list_files},
    graph::Location,
    mistakes::Mistake,
};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Prover {
    /// Python.
    Crosshair,
    /// Rust.
    Kani,
    /// TypeScript, which LemmaScript translates.
    Dafny,
    /// The language that comes with its own proofs.
    Rattle,
}

impl Prover {
    pub const ALL: [Self; 4] = [Self::Crosshair, Self::Kani, Self::Dafny, Self::Rattle];

    pub fn of(file: &str) -> Option<Self> {
        Some(match file.rsplit_once('.')?.1 {
            "py" => Self::Crosshair,
            "rs" => Self::Kani,
            "ts" | "tsx" if !file.ends_with(".d.ts") => Self::Dafny,
            "rt" => Self::Rattle,
            _ => return None,
        })
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Crosshair => "CrossHair",
            Self::Kani => "Kani",
            Self::Dafny => "Dafny",
            Self::Rattle => "Rattle",
        }
    }

    /// What a proof says nothing about.
    pub fn limits(self) -> &'static str {
        match self {
            Self::Crosshair => "Every path through the code was followed, for all inputs of the types in the proof.",
            Self::Kani => {
                "Holds for every value of the types in the proof, and for loops up to the length written there."
            }
            Self::Dafny => "Numbers count as whole numbers of any size. Fractions, NaN and rounding are not covered.",
            Self::Rattle => "Holds down to the program that runs, unless the code calls into another language.",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Promise {
    /// The file and the name of the proof.
    pub id: String,
    pub name: String,
    /// In the words of a person.
    pub says: String,
    /// What goes wrong when it does not hold.
    pub harm: Option<String>,
    pub prover: Prover,
    pub location: Location,
    /// The last line of the proof.
    pub end: u32,
    /// The functions it is about.
    pub about: Vec<About>,
    /// What the prover checks, to notice when somebody makes it weaker.
    pub statement: String,
    /// Lines that the prover believes without a proof.
    pub trusts: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct About {
    pub name: String,
    pub location: Location,
    pub end: u32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum Verdict {
    /// For every input.
    Proven,
    /// There is an input for which it is not true.
    Broken,
    /// The prover could not tell. It can be true all the same.
    Open,
    /// The prover did not run, for example because the code does not build.
    Failed,
    /// The prover is not on this computer.
    NoProver,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Proof {
    pub verdict: Verdict,
    /// What the prover said, when it did not agree.
    #[serde(default)]
    pub detail: String,
    /// The input that breaks it.
    #[serde(default)]
    pub example: Option<String>,
    /// Small mistakes that were made in the code on purpose. A good promise is broken by most of them.
    #[serde(default)]
    pub mistakes: Vec<Mistake>,
}

impl Proof {
    fn new(verdict: Verdict, detail: impl Into<String>) -> Self {
        Self { verdict, detail: detail.into(), example: None, mistakes: Vec::new() }
    }

    pub fn is_proven(&self) -> bool {
        self.verdict == Verdict::Proven
    }

    /// It still holds after every mistake, so it says next to nothing about the code.
    pub fn is_weak(&self) -> bool {
        self.is_proven() && !self.mistakes.is_empty() && self.mistakes.iter().all(|it| !it.is_noticed)
    }

    pub fn describe(&self) -> String {
        let example = self.example.as_ref().map(|example| format!("It is not true for {example}."));
        let parts = [example.unwrap_or_default(), self.detail.clone()];
        parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join("\n")
    }
}

/// An answer, and which code it is about.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Answer {
    code: u64,
    pub proof: Proof,
}

/// What the provers said, by promise.
#[derive(Debug, Default, Clone, Serialize, Deserialize)]
pub struct Answers(BTreeMap<String, Answer>);

const FILE: &str = "proofs.json";

impl Answers {
    pub fn read(folder: &Path) -> Self {
        let text = fs::read(folder.join(FILE)).unwrap_or_default();
        serde_json::from_slice(&text).unwrap_or_default()
    }

    pub fn save(&self, folder: &Path) -> Result<()> {
        let mut file = tempfile::NamedTempFile::new_in(folder)?;
        serde_json::to_writer(&mut file, self)?;
        file.persist(folder.join(FILE))?;
        Ok(())
    }

    pub fn set(&mut self, promise: &Promise, code: &Code, proof: Proof) {
        self.0.insert(promise.id.clone(), Answer { code: code.version(promise), proof });
    }

    /// The answer, and whether it is about the code as it is now.
    pub fn get(&self, promise: &Promise, code: &Code) -> Option<(&Proof, bool)> {
        let answer = self.0.get(&promise.id)?;
        Some((&answer.proof, answer.code == code.version(promise)))
    }

    pub fn retain(&mut self, promises: &[Promise]) {
        self.0.retain(|id, _| promises.iter().any(|promise| promise.id == *id));
    }
}

/// What each promise depends on.
pub struct Code<'a> {
    root: &'a Path,
    uses: HashMap<&'a str, Vec<&'a str>>,
    files: Vec<String>,
}

impl<'a> Code<'a> {
    pub fn new(root: &'a Path, analysis: &'a Analysis) -> Result<Self> {
        let mut uses: HashMap<&str, Vec<&str>> = HashMap::new();
        for link in &analysis.modules.links {
            uses.entry(link.key.from.label()).or_default().push(link.key.to.label());
        }
        Ok(Self { root, uses, files: list_files(root)? })
    }

    /// Every file that can decide whether the promise holds.
    pub fn files<'b>(&'b self, promise: &'b Promise) -> BTreeSet<&'b str> {
        let mut next: Vec<&str> = vec![&promise.location.file];
        next.extend(promise.about.iter().map(|about| about.location.file.as_str()));
        let mut found = BTreeSet::new();
        while let Some(file) = next.pop() {
            if found.insert(file) {
                next.extend(self.uses.get(file).into_iter().flatten().copied());
            }
        }
        // A crate is compiled as a whole, and a proof of LemmaScript can have a file of its own.
        let folder = package(self.root, &promise.location.file, promise.prover);
        let is_near = |file: &&String| match promise.prover {
            Prover::Kani | Prover::Rattle => {
                let is_part = [".rs", ".rt", ".antt", ".toml", ".bazel"].iter().any(|end| file.ends_with(end));
                is_part && (folder.is_empty() || file.starts_with(&format!("{folder}/")))
            }
            Prover::Dafny => **file == proof_file(&promise.location.file),
            Prover::Crosshair => false,
        };
        found.extend(self.files.iter().filter(is_near).map(String::as_str));
        found
    }

    fn version(&self, promise: &Promise) -> u64 {
        let mut hasher = DefaultHasher::new();
        provers::version(promise.prover).hash(&mut hasher);
        for file in self.files(promise) {
            (file, fs::read(self.root.join(file)).ok()).hash(&mut hasher);
        }
        hasher.finish()
    }
}

/// Where the hints for a TypeScript file are.
fn proof_file(file: &str) -> String {
    format!("{}.dfy", file.rsplit_once('.').map_or(file, |(name, _)| name))
}

/// The folder that a prover works in, relative to the repo.
fn package(root: &Path, file: &str, prover: Prover) -> String {
    let manifests: &[&str] = match prover {
        Prover::Crosshair => &["pyproject.toml", "setup.py", "requirements.txt"],
        Prover::Kani => &["Cargo.toml"],
        Prover::Dafny => &["package.json"],
        Prover::Rattle => &["BUILD.bazel", "BUILD"],
    };
    let folders = Path::new(file).ancestors().skip(1);
    let own = folders.into_iter().find(|folder| manifests.iter().any(|name| root.join(folder).join(name).is_file()));
    own.unwrap_or(Path::new("")).to_string_lossy().into_owned()
}

/// The same sentence, however it is written down.
fn plain(text: &str) -> String {
    let words = text.split(|c: char| !c.is_alphanumeric()).filter(|word| !word.is_empty());
    words.map(str::to_lowercase).collect::<Vec<_>>().join(" ")
}

pub fn is_among(wanted: &[String], promise: &Promise) -> bool {
    wanted.iter().any(|says| plain(says) == plain(&promise.says))
}

/// The sentences that no promise in the code says.
pub fn missing<'a>(wanted: &'a [String], promises: &[Promise]) -> Vec<&'a String> {
    let known: BTreeSet<_> = promises.iter().map(|promise| plain(&promise.says)).collect();
    wanted.iter().filter(|says| !known.contains(&plain(says))).collect()
}

/// What was promised before and is not promised in the same way any more.
pub fn weakened(before: &[Promise], now: &[Promise]) -> Vec<String> {
    let told = before.iter().filter_map(|old| {
        let same = |new: &&Promise| new.id == old.id || plain(&new.says) == plain(&old.says);
        // It may move, as long as what is checked stays the same.
        if now.iter().any(|new| new.prover == old.prover && new.statement == old.statement) {
            return None;
        }
        Some(match now.iter().find(same) {
            None => format!("The promise \"{}\" in {} was taken away.", old.says, old.location.file),
            Some(new) => {
                format!(
                    "What is proven for \"{}\" in {} was changed. Make sure that it does not say less than before.{}{}",
                    old.says,
                    new.location.file,
                    only_in("Before", &old.statement, &new.statement),
                    only_in("Now", &new.statement, &old.statement)
                )
            }
        })
    });
    told.collect()
}

/// The lines of a proof that the other one does not have.
fn only_in(when: &str, statement: &str, other: &str) -> String {
    let lines = statement.lines().filter(|line| !other.lines().any(|it| it == *line));
    lines.map(|line| format!("\n{when}: {line}")).collect()
}

/// How an agent writes promises down.
pub fn brief(wanted: &[String]) -> String {
    format!(
        "\n## Promises that are proven\n\nThese sentences have to be true for every possible input. For each one, write a \
         proof that a prover checks when you finish:\n\n{}\n\n{HOW}",
        wanted.iter().map(|says| format!("- {says}")).collect::<Vec<_>>().join("\n")
    )
}

const HOW: &str = r#"Write the sentence into the proof word for word, because that is how it is found. Add a second sentence that starts with "Otherwise" and says what goes wrong for people when it does not hold.

Put the logic that a promise is about into a small function without side effects, and let the app use that function. A proof of a copy of the logic is worth nothing. Say exactly what the sentence says, not less. When the prover finds an input that breaks a promise, correct the code and not the promise. Leave proofs that are there already as they are, because the user has to approve every change to one. fastproj also makes small mistakes in the code to see whether the promise notices them.

**Python** (CrossHair). Write a file `<name>_promises.py` next to the module, with one function for each promise. All arguments need types.

```python
from app.price import discount


def discount_stays_in_range(price: int, percent: int) -> int:
    """A discount never makes a price negative.
    Otherwise customers would get money for ordering.

    pre: price >= 0 and percent >= 0
    post: 0 <= __return__ <= price
    """
    return discount(price, percent)
```

**Rust** (Kani). Write a module at the end of the file. `kani::any()` stands for every value. Add `#[kani::unwind(N)]` when there is a loop. Add `unexpected_cfgs = { level = "warn", check-cfg = ["cfg(kani)"] }` under `[lints.rust]` when the project denies warnings.

```rust
#[cfg(kani)]
mod promises {
    use super::*;

    /// A discount never makes a price negative.
    /// Otherwise customers would get money for ordering.
    #[kani::proof]
    fn discount_stays_in_range() {
        let (price, percent) = (kani::any(), kani::any());
        assert!(discount(price, percent) <= price);
    }
}
```

**TypeScript** (LemmaScript, which uses Dafny). Write the promise as the first lines of the function itself. `number` counts as a whole number. Only simple code can be translated: numbers, texts, booleans, arrays, objects, `if` and loops. A loop needs `//@ invariant` and `//@ decreases` as the first lines of its body. Never use `//@ assume`.

```ts
export function discount(price: number, percent: number): number {
  //@ verify
  //@ contract A discount never makes a price negative. Otherwise customers would get money for ordering.
  //@ requires price >= 0 && percent >= 0
  //@ ensures 0 <= \result && \result <= price
  const used = percent > 100 ? 100 : percent;
  return price - Math.floor((price * used) / 100);
}
```

**Rattle** (`.rt`). Write `requires` and `ensures` on the function, and the sentence as `///` above it.
"#;
