//! Finds the promises in the code of a repo.

use std::{collections::HashMap, fs, path::Path, sync::LazyLock};

use anyhow::Result;
use regex::Regex;

use super::{About, Promise, Prover, package, proof_file};
use crate::{
    analyze::{Analysis, list_files},
    graph::Location,
};

fn pattern(text: &str) -> Regex {
    Regex::new(text).expect("valid pattern")
}

/// What a proof looks like before it is known what it is about.
struct Found {
    name: String,
    /// The first and the last line, counted from zero.
    lines: (usize, usize),
    words: String,
    statement: String,
    trusts: Vec<String>,
}

pub fn find(root: &Path, analysis: &Analysis) -> Result<Vec<Promise>> {
    let mut uses: HashMap<&str, Vec<&str>> = HashMap::new();
    for link in &analysis.modules.links {
        uses.entry(link.key.from.label()).or_default().push(link.key.to.label());
    }
    let mut promises = Vec::new();
    for file in list_files(root)? {
        let Some(prover) = Prover::of(&file) else { continue };
        let Ok(text) = fs::read_to_string(root.join(&file)) else { continue };
        let mark = match prover {
            Prover::Crosshair => "post:",
            Prover::Kani => "kani::proof",
            Prover::Dafny => "//@ ensures",
            Prover::Rattle => "ensures",
        };
        if !text.contains(mark) {
            continue;
        }
        let lines: Vec<&str> = text.lines().collect();
        let mut found = match prover {
            Prover::Crosshair => python(&lines),
            Prover::Kani => rust(&lines),
            Prover::Dafny => typescript(&lines),
            Prover::Rattle => rattle(&lines),
        };
        if prover == Prover::Dafny {
            let hints = fs::read_to_string(root.join(proof_file(&file))).unwrap_or_default();
            let believed = believed(&hints.lines().collect::<Vec<_>>(), &AXIOM);
            found.iter_mut().for_each(|found| found.trusts.extend(believed.clone()));
        }
        if prover == Prover::Rattle {
            let folder = root.join(package(root, &file, prover));
            let build = ["BUILD.bazel", "BUILD"].iter().find_map(|name| fs::read_to_string(folder.join(name)).ok());
            let believed = believed(&build.unwrap_or_default().lines().collect::<Vec<_>>(), &UNPROVED);
            found.iter_mut().for_each(|found| found.trusts.extend(believed.clone()));
        }
        let is_apart = matches!(prover, Prover::Crosshair) && file.contains("promises") || prover == Prover::Kani;
        for found in found {
            let own = About {
                name: found.name.clone(),
                location: Location { file: file.clone(), line: found.lines.0 as u32 + 1 },
                end: found.lines.1 as u32 + 1,
            };
            let about = if is_apart {
                let near = uses.get(file.as_str()).into_iter().flatten().copied();
                let near = near.chain([file.as_str()]).filter(|other| Prover::of(other) == Some(prover));
                called(root, &lines[found.lines.0..=found.lines.1], near, &own)
            } else {
                vec![own.clone()]
            };
            let (says, harm) = split(&found.words, &found.name);
            promises.push(Promise {
                id: format!("{file}#{}", found.name),
                name: found.name,
                says,
                harm,
                prover,
                location: own.location,
                end: own.end,
                about,
                statement: found.statement,
                trusts: found.trusts,
            });
        }
    }
    Ok(promises)
}

/// The sentence of the promise, and the one that says what happens otherwise.
fn split(words: &str, name: &str) -> (String, Option<String>) {
    let words = words.split_whitespace().collect::<Vec<_>>().join(" ");
    let words = words.trim_matches('"');
    let (says, harm) = match words.find("Otherwise") {
        Some(at) => (&words[..at], Some(words[at..].trim().to_owned())),
        None => (words, None),
    };
    let says = says.trim();
    // Proofs from before fastproj have no sentence.
    let says = if says.is_empty() { name.replace('_', " ") } else { says.to_owned() };
    (says, harm)
}

fn indent(line: &str) -> usize {
    line.len() - line.trim_start().len()
}

/// The last line of a function in braces that starts at `start`.
fn end_of_braces(lines: &[&str], start: usize) -> usize {
    let mut depth = 0_i32;
    let mut has_begun = false;
    for (at, line) in lines.iter().enumerate().skip(start) {
        let line = line.split("//").next().unwrap_or("");
        for c in line.chars() {
            match c {
                '{' => {
                    depth += 1;
                    has_begun = true;
                }
                '}' => depth -= 1,
                _ => {}
            }
        }
        if has_begun && depth <= 0 {
            return at;
        }
    }
    lines.len() - 1
}

/// The last line of a Python function that starts at `start`.
fn end_of_indent(lines: &[&str], start: usize) -> usize {
    let own = indent(lines[start]);
    let is_out = |line: &str| !line.trim().is_empty() && indent(line) <= own && !line.trim_start().starts_with(')');
    let next = (start + 1..lines.len()).find(|at| is_out(lines[*at])).unwrap_or(lines.len());
    (start..next).rev().find(|at| !lines[*at].trim().is_empty()).unwrap_or(start)
}

static PYTHON: LazyLock<Regex> = LazyLock::new(|| pattern(r"^\s*(?:async\s+)?def\s+(\w+)"));
static RUST: LazyLock<Regex> = LazyLock::new(|| pattern(r"\bfn\s+(\w+)"));
static CONDITION: LazyLock<Regex> = LazyLock::new(|| pattern(r"^:?(pre|post|raises|inv)\b[^:]*:"));

fn python(lines: &[&str]) -> Vec<Found> {
    let mut found = Vec::new();
    for (start, line) in lines.iter().enumerate() {
        let Some(name) = PYTHON.captures(line) else { continue };
        let end = end_of_indent(lines, start);
        let body = lines[start..=end].join("\n");
        let Some(text) = ["\"\"\"", "'''"].iter().find_map(|quote| body.split(quote).nth(1)) else { continue };
        let (conditions, words): (Vec<_>, Vec<_>) =
            text.lines().map(str::trim).filter(|line| !line.is_empty()).partition(|line| CONDITION.is_match(line));
        if !conditions.iter().any(|line| line.trim_start_matches(':').starts_with("post")) {
            continue;
        }
        // The body as well, because it says what the conditions are about.
        let code = body.replacen(text, "", 1);
        found.push(Found {
            name: name[1].to_owned(),
            lines: (start, end),
            words: words.join(" "),
            statement: squeezed(&format!("{}\n{code}", conditions.join("\n"))),
            trusts: Vec::new(),
        });
    }
    found
}

static STUB: LazyLock<Regex> = LazyLock::new(|| pattern(r"kani::stub"));
static AXIOM: LazyLock<Regex> =
    LazyLock::new(|| pattern(r"\{:axiom\}|\{:verify false\}|\{:extern|^\s*assume\b|\bassume\s*\{"));
static BELIEF: LazyLock<Regex> = LazyLock::new(|| pattern(r"^\s*//@\s*(assume|extern|havoc|autohavoc|skip)\b"));
static UNPROVED: LazyLock<Regex> = LazyLock::new(|| pattern(r"proved\s*=\s*False|unproved|axioms"));

fn believed(lines: &[&str], what: &Regex) -> Vec<String> {
    lines.iter().filter(|line| what.is_match(line)).map(|line| line.trim().to_owned()).collect()
}

/// The comment and the attributes above a line.
fn above(lines: &[&str], at: usize) -> usize {
    let is_part = |line: &str| line.starts_with("///") || line.starts_with("#[");
    (0..at).rev().take_while(|at| is_part(lines[*at].trim_start())).last().unwrap_or(at)
}

fn comment(lines: &[&str]) -> String {
    let words = lines.iter().filter_map(|line| line.trim_start().strip_prefix("///"));
    words.map(str::trim).collect::<Vec<_>>().join(" ")
}

fn rust(lines: &[&str]) -> Vec<Found> {
    let mut found = Vec::new();
    for (at, line) in lines.iter().enumerate() {
        if !line.trim_start().starts_with("#[kani::proof") {
            continue;
        }
        let Some(start) = (at..lines.len()).find(|at| RUST.is_match(lines[*at])) else { continue };
        let name = RUST.captures(lines[start]).expect("it was found")[1].to_owned();
        let first = above(lines, start);
        let end = end_of_braces(lines, start);
        let own = &lines[first..=end];
        let code: Vec<_> = own.iter().filter(|line| !line.trim_start().starts_with("//")).copied().collect();
        found.push(Found {
            name,
            lines: (first, end),
            words: comment(own),
            statement: squeezed(&code.join("\n")),
            trusts: believed(own, &STUB),
        });
    }
    found
}

fn typescript(lines: &[&str]) -> Vec<Found> {
    static NAME: LazyLock<Regex> = LazyLock::new(|| {
        pattern(
            r"(?x) \bfunction\s*\*?\s*(\w+)
              | \b(?:const|let)\s+(\w+)\s*(?::[^=]+)?=\s*(?:async\s*)?(?:function|\(|<)
              | ^\s*(?:(?:public|private|protected|static|async|readonly)\s+)*(\w+)\s*(?:<[^>]*>)?\(",
        )
    });
    static KEPT: LazyLock<Regex> = LazyLock::new(|| pattern(r"^//@\s*(requires|ensures|type)\b"));
    let is_note = |line: &str| line.trim_start().starts_with("//@");
    let mut found = Vec::new();
    let mut at = 0;
    while at < lines.len() {
        if !is_note(lines[at]) {
            at += 1;
            continue;
        }
        let first = at;
        while at < lines.len() && is_note(lines[at]) {
            at += 1;
        }
        let notes: Vec<_> = lines[first..at].iter().map(|line| line.trim()).collect();
        if !notes.iter().any(|note| note.starts_with("//@ ensures")) {
            continue;
        }
        let named = (0..first).rev().take(20).find_map(|at| {
            let name = NAME.captures(lines[at])?;
            let name = (1..=3).find_map(|part| name.get(part))?.as_str().to_owned();
            (!["if", "for", "while", "switch", "return"].contains(&name.as_str())).then_some((at, name))
        });
        let Some((start, name)) = named else { continue };
        let words = notes.iter().filter_map(|note| note.strip_prefix("//@ contract"));
        let end = end_of_braces(lines, start);
        found.push(Found {
            name,
            lines: (start, end),
            words: words.map(str::trim).collect::<Vec<_>>().join(" "),
            statement: squeezed(
                &notes.iter().filter(|note| KEPT.is_match(note)).copied().collect::<Vec<_>>().join("\n"),
            ),
            trusts: believed(&lines[start..=end], &BELIEF),
        });
        at = at.max(end);
    }
    found
}

fn rattle(lines: &[&str]) -> Vec<Found> {
    let mut found = Vec::new();
    for (start, line) in lines.iter().enumerate() {
        let Some(name) = RUST.captures(line) else { continue };
        // The conditions stand between the signature and the line that opens the body.
        let clauses: Vec<_> = lines[start + 1..]
            .iter()
            .take_while(|line| line.trim() != "{" && !RUST.is_match(line))
            .map(|line| line.trim())
            .filter(|line| line.starts_with("requires") || line.starts_with("ensures"))
            .collect();
        if !clauses.iter().any(|line| line.starts_with("ensures")) {
            continue;
        }
        let first = above(lines, start);
        let body = (start..lines.len()).find(|at| lines[*at].trim() == "{").unwrap_or(start);
        found.push(Found {
            name: name[1].to_owned(),
            lines: (first, end_of_braces(lines, body)),
            words: comment(&lines[first..start]),
            statement: squeezed(&clauses.join("\n")),
            trusts: Vec::new(),
        });
    }
    found
}

/// Without what a formatter changes.
fn squeezed(text: &str) -> String {
    text.lines()
        .map(|line| line.split_whitespace().collect::<Vec<_>>().join(" "))
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// The functions that a proof calls.
fn called<'a>(root: &Path, proof: &[&str], near: impl Iterator<Item = &'a str>, own: &About) -> Vec<About> {
    static CALL: LazyLock<Regex> = LazyLock::new(|| pattern(r"\b(\w+)\s*(?:::<[^>]*>)?\("));
    let text = proof.join("\n");
    let names: Vec<_> = CALL.captures_iter(&text).map(|call| call[1].to_owned()).collect();
    let mut found: Vec<About> = Vec::new();
    for file in near {
        let Ok(text) = fs::read_to_string(root.join(file)) else { continue };
        let lines: Vec<&str> = text.lines().collect();
        let is_python = file.ends_with(".py");
        for (at, line) in lines.iter().enumerate() {
            let is_proof = file == own.location.file && (own.location.line..=own.end).contains(&(at as u32 + 1));
            let Some(name) = (if is_python { &PYTHON } else { &RUST }).captures(line) else { continue };
            if is_proof || line.trim_start().starts_with("//") || !names.contains(&name[1].to_owned()) {
                continue;
            }
            let end = if is_python { end_of_indent(&lines, at) } else { end_of_braces(&lines, at) };
            let about = About {
                name: name[1].to_owned(),
                location: Location { file: file.to_owned(), line: at as u32 + 1 },
                end: end as u32 + 1,
            };
            if !found.contains(&about) {
                found.push(about);
            }
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lines(text: &str) -> Vec<&str> {
        text.lines().collect()
    }

    #[test]
    fn a_promise_in_python_has_its_sentence_and_what_is_proven() {
        let text = "from price import discount\n\ndef helper(a):\n    \"\"\"Nothing is promised here.\"\"\"\n    return a\n\n\
                    def in_range(\n    price: int,\n) -> int:\n    \"\"\"A discount never makes a price negative.\n    Otherwise people\n    get money.\n\n    \
                    pre: price >= 0\n    post: __return__ >= 0\n    \"\"\"\n    return discount(price)\n\nx = 1\n";
        let found = python(&lines(text));
        assert_eq!(found.len(), 1);
        assert_eq!((found[0].name.as_str(), found[0].lines), ("in_range", (6, 16)));
        let (says, harm) = split(&found[0].words, "in_range");
        assert_eq!(says, "A discount never makes a price negative.");
        assert_eq!(harm.unwrap(), "Otherwise people get money.");
        assert!(found[0].statement.contains("post: __return__ >= 0"));
        assert!(found[0].statement.contains("return discount(price)"));
        assert!(!found[0].statement.contains("Otherwise"));
    }

    #[test]
    fn a_promise_in_rust_ends_with_its_function() {
        let text = "fn a() {}\n#[cfg(kani)]\nmod promises {\n    /// The middle lies between.\n    #[kani::proof]\n    #[kani::unwind(3)]\n    \
                    fn middle() {\n        if x { y }\n    }\n    #[kani::proof]\n    fn no_words() { a() }\n}\n";
        let found = rust(&lines(text));
        assert_eq!(
            found.iter().map(|it| (it.name.as_str(), it.lines)).collect::<Vec<_>>(),
            [("middle", (3, 8)), ("no_words", (9, 10))]
        );
        assert_eq!(split(&found[0].words, "middle").0, "The middle lies between.");
        assert_eq!(split(&found[1].words, &found[1].name).0, "no words");
    }

    #[test]
    fn a_promise_in_typescript_names_what_it_believes() {
        let text = "export function pages(total: number,\n  size: number): number {\n  //@ verify\n  //@ contract There is no empty page.\n  \
                    //@ requires size > 0\n  //@ ensures \\result >= 0\n  //@ assume size < 10\n  while (total > 0) {\n    //@ invariant total >= 0\n    total--;\n  }\n  return 1;\n}\n\
                    const plain = (a: number) => {\n  //@ ensures \\result > 0\n  return a;\n};\n";
        let found = typescript(&lines(text));
        assert_eq!(
            found.iter().map(|it| (it.name.as_str(), it.lines)).collect::<Vec<_>>(),
            [("pages", (0, 12)), ("plain", (13, 16))]
        );
        assert_eq!(found[0].statement, "//@ requires size > 0\n//@ ensures \\result >= 0");
        assert_eq!(found[0].trusts, ["//@ assume size < 10"]);
    }

    #[test]
    fn a_contract_in_rattle_is_a_promise() {
        let text = "/// Keeps only small items.\n#[total]\npub fn small(items: &[u32]) -> Vec<u32>\n    requires { true }\n    ensures { result ≡ below }\n{\n    items\n}\n\nfn other() {\n}\n";
        let found = rattle(&lines(text));
        assert_eq!(found.len(), 1);
        assert_eq!(
            (found[0].name.as_str(), found[0].lines, found[0].words.as_str()),
            ("small", (0, 7), "Keeps only small items.")
        );
    }
}
