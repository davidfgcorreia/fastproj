//! Proves small promises with the real provers.
//!
//! The provers are large, so this looks for them where fastproj keeps them, or in `PROVERS`, and gets those it needs:
//! `cargo test --test promises -- --ignored`.

use std::{collections::BTreeMap, env, fs, path::Path, process::Command, sync::OnceLock};

use fastproj::{
    analyze::analyze,
    promises::{self, Answers, Bench, Code, Promise, Proof, Prover, Provers, Verdict},
};

struct Lab {
    folder: tempfile::TempDir,
}

fn provers(prover: Prover) -> Provers {
    static LOCK: OnceLock<std::sync::Mutex<()>> = OnceLock::new();
    let _lock = LOCK.get_or_init(Default::default).lock().unwrap();
    let data = env::var_os("PROVERS").map_or_else(|| dirs::data_local_dir().unwrap().join("fastproj"), Into::into);
    let provers = Provers::new(&data);
    provers.install(prover, &|| false, &|text| eprintln!("{text}")).unwrap();
    provers
}

impl Lab {
    fn new(files: &[(&str, &str)]) -> Self {
        let folder = tempfile::tempdir_in(env!("CARGO_TARGET_TMPDIR")).unwrap();
        let lab = Self { folder };
        for (file, text) in files {
            let place = lab.root().join(file);
            fs::create_dir_all(place.parent().unwrap()).unwrap();
            fs::write(place, text).unwrap();
        }
        fs::create_dir_all(lab.kept()).unwrap();
        let status = Command::new("sh")
            .args(["-c", "git init -q; git add -A; git -c user.name=t -c user.email=t@t commit -qm start"])
            .current_dir(lab.root())
            .status();
        assert!(status.unwrap().success());
        lab
    }

    fn root(&self) -> std::path::PathBuf {
        self.folder.path().join("repo")
    }

    fn kept(&self) -> std::path::PathBuf {
        self.folder.path().join("kept")
    }

    fn promises(&self) -> Vec<Promise> {
        promises::find(&self.root(), &analyze(&self.root()).unwrap().analysis).unwrap()
    }

    fn prove(&self, prover: Prover) -> BTreeMap<String, Proof> {
        let known = self.promises();
        let bench = Bench {
            root: &self.root(),
            provers: &provers(prover),
            kept: &self.kept(),
            is_stopped: &|| false,
            say: &|text| eprintln!("{text}"),
        };
        let proofs = bench.prove(&known.iter().collect::<Vec<_>>()).unwrap();
        let state = Command::new("git").args(["status", "--short"]).current_dir(self.root()).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&state.stdout), "", "a proof leaves nothing in the repo");
        // By the name of the proof.
        known.into_iter().map(|it| (it.name, proofs[&it.id].clone())).collect()
    }
}

fn verdicts(proofs: &BTreeMap<String, Proof>) -> Vec<(&str, Verdict)> {
    proofs.iter().map(|(name, proof)| (name.as_str(), proof.verdict)).collect()
}

fn noticed(proof: &Proof) -> usize {
    proof.mistakes.iter().filter(|mistake| mistake.is_noticed).count()
}

const PRICE_PY: &str = "def discount(price: int, percent: int) -> int:\n    if percent > 100:\n        percent = 100\n    return price - price * percent // 100\n\n\n\
    def pages(total: int, size: int) -> int:\n    return total // size + 1\n";
const PROMISES_PY: &str = r#"from app.price import discount, pages


def in_range(price: int, percent: int) -> int:
    """A discount never makes a price negative.
    Otherwise customers would get money for ordering.

    pre: price >= 0 and percent >= 0
    post: 0 <= __return__ <= price
    """
    return discount(price, percent)


def no_empty_page(total: int, size: int) -> int:
    """The last page is never empty.

    pre: total > 0 and size > 0
    post: (__return__ - 1) * size < total
    """
    return pages(total, size)


def says_nothing(price: int) -> int:
    """A discount gives a number.

    pre: price >= 0
    post: True
    """
    return discount(price, 10)
"#;

#[test]
#[ignore = "needs the provers"]
fn python_is_proven_with_crosshair() {
    let lab = Lab::new(
        &[("repo/app/__init__.py", ""), ("repo/app/price.py", PRICE_PY), ("repo/app/price_promises.py", PROMISES_PY)]
            .map(|(file, text)| (file.strip_prefix("repo/").unwrap(), text)),
    );
    let proofs = lab.prove(Prover::Crosshair);
    use Verdict::{Broken, Proven};
    assert_eq!(
        verdicts(&proofs),
        [("in_range", Proven), ("no_empty_page", Broken), ("says_nothing", Proven)],
        "{proofs:#?}"
    );
    let example = proofs["no_empty_page"].example.as_ref().unwrap();
    assert!(example.starts_with("no_empty_page("), "{example}");
    assert!(noticed(&proofs["in_range"]) > 0, "{proofs:#?}");
    assert!(proofs["says_nothing"].is_weak() && !proofs["in_range"].is_weak(), "{proofs:#?}");
}

#[test]
#[ignore = "needs the provers"]
fn rust_is_proven_with_kani() {
    let code = r#"pub fn discount(price: u32, percent: u32) -> u32 {
    let used = if percent > 100 { 100 } else { percent };
    price - (price as u64 * used as u64 / 100) as u32
}

pub fn middle(a: u32, b: u32) -> u32 {
    (a + b) / 2
}

pub fn count(to: u8) -> u8 {
    let mut n = 0;
    while n < to {
        n += 1;
    }
    n
}

#[cfg(kani)]
mod promises {
    use super::*;

    /// A discount never makes a price negative.
    #[kani::proof]
    fn in_range() {
        let (price, percent) = (kani::any(), kani::any());
        assert!(discount(price, percent) <= price);
    }

    /// The middle lies between both numbers.
    #[kani::proof]
    fn lies_between() {
        let (a, b): (u32, u32) = (kani::any(), kani::any());
        kani::assume(a <= b);
        assert!(a <= middle(a, b) && middle(a, b) <= b);
    }

    /// Counting ends at the right number.
    #[kani::proof]
    #[kani::unwind(3)]
    fn counts() {
        let to = kani::any();
        assert!(count(to) == to);
    }
}
"#;
    let lab = Lab::new(&[
        ("Cargo.toml", "[package]\nname = \"price\"\nversion = \"0.1.0\"\nedition = \"2024\"\n"),
        ("Cargo.lock", "version = 4\n\n[[package]]\nname = \"price\"\nversion = \"0.1.0\"\n"),
        ("src/lib.rs", code),
    ]);
    let proofs = lab.prove(Prover::Kani);
    use Verdict::{Broken, Open, Proven};
    assert_eq!(verdicts(&proofs), [("counts", Open), ("in_range", Proven), ("lies_between", Broken)], "{proofs:#?}");
    assert!(proofs["lies_between"].detail.contains("overflow"), "{proofs:#?}");
    assert!(proofs["lies_between"].example.as_ref().unwrap().contains(", "), "{proofs:#?}");
    assert!(noticed(&proofs["in_range"]) > 0, "{proofs:#?}");
}

#[test]
#[ignore = "needs the provers"]
fn typescript_is_proven_with_dafny() {
    let code = r#"export function discount(price: number, percent: number): number {
  //@ verify
  //@ contract A discount never makes a price negative. Otherwise customers would get money for ordering.
  //@ requires price >= 0 && percent >= 0
  //@ ensures 0 <= \result && \result <= price
  const used = percent > 100 ? 100 : percent;
  return price - Math.floor((price * used) / 100);
}

export function pages(total: number, size: number): number {
  //@ verify
  //@ contract The last page is never empty.
  //@ requires total > 0 && size > 0
  //@ ensures (\result - 1) * size < total
  return Math.floor(total / size) + 1;
}

export const other = () => fetch("/x");
"#;
    let lab = Lab::new(&[("package.json", "{}"), ("src/price.ts", code)]);
    let proofs = lab.prove(Prover::Dafny);
    use Verdict::{Open, Proven};
    assert_eq!(verdicts(&proofs), [("discount", Proven), ("pages", Open)], "{proofs:#?}");
    assert!(proofs["pages"].detail.contains("size = "), "{proofs:#?}");
    assert!(noticed(&proofs["discount"]) > 0, "{proofs:#?}");
}

/// An answer is about the code that it was given for, and also about what that code uses.
#[test]
fn an_answer_is_old_when_the_code_behind_it_changes() {
    let lab = Lab::new(&[
        ("app/__init__.py", ""),
        ("app/rates.py", "RATE = 3\n"),
        ("app/other.py", "x = 1\n"),
        (
            "app/price.py",
            "from app.rates import RATE\n\n\ndef discount(price: int, percent: int) -> int:\n    return price * RATE\n\n\ndef pages(a: int, b: int) -> int:\n    return a\n",
        ),
        ("app/price_promises.py", PROMISES_PY),
    ]);
    let known = lab.promises();
    assert_eq!(known.len(), 3);
    assert_eq!(
        known[0].about.iter().map(|it| (it.name.as_str(), it.location.file.as_str())).collect::<Vec<_>>(),
        [("discount", "app/price.py")]
    );
    let analysis = analyze(&lab.root()).unwrap();
    let root = lab.root();
    let mut answers = Answers::default();
    let proof: Proof = serde_json::from_str(r#"{"verdict":"proven"}"#).unwrap();
    answers.set(&known[0], &Code::new(&root, &analysis.analysis).unwrap(), proof);
    let is_new = |root: &Path| {
        let analysis = analyze(root).unwrap();
        answers.get(&known[0], &Code::new(root, &analysis.analysis).unwrap()).unwrap().1
    };
    assert!(is_new(&root));
    fs::write(root.join("app/other.py"), "x = 2\n").unwrap();
    assert!(is_new(&root), "nothing uses that file");
    fs::write(root.join("app/rates.py"), "RATE = -3\n").unwrap();
    assert!(!is_new(&root));
}

#[test]
fn a_promise_that_is_made_weaker_is_noticed() {
    let lab = Lab::new(&[("app/__init__.py", ""), ("app/price.py", PRICE_PY), ("app/price_promises.py", PROMISES_PY)]);
    let before = lab.promises();
    let wanted = ["A discount never makes a price  NEGATIVE".to_owned(), "Nobody pays twice.".to_owned()];
    assert_eq!(promises::missing(&wanted, &before), ["Nobody pays twice."]);
    let file = lab.root().join("app/price_promises.py");
    fs::write(
        &file,
        PROMISES_PY
            .replace("0 <= __return__ <= price", "0 <= __return__")
            .replace("The last page", "Any page")
            .replace("no_empty_page", "nice"),
    )
    .unwrap();
    let found = promises::weakened(&before, &lab.promises());
    assert_eq!(found.len(), 2, "{found:?}");
    assert!(found[0].contains("A discount never makes a price negative.") && found[0].contains("changed"), "{found:?}");
    // It says more now, and moved to another file.
    fs::write(&file, "").unwrap();
    fs::write(lab.root().join("app/more_promises.py"), PROMISES_PY.replace("Otherwise customers", "Otherwise people"))
        .unwrap();
    assert_eq!(promises::weakened(&before, &lab.promises()), Vec::<String>::new());
}
