//! Small mistakes that somebody could make in a file. Tests that are worth something notice most of them.

use std::sync::LazyLock;

use regex::Regex;
use serde::{Deserialize, Serialize};

/// The words around each operator keep generics, arrows and pointers out.
const SWAPS: [(&str, &str); 12] = [
    (" === ", " !== "),
    (" !== ", " === "),
    (" == ", " != "),
    (" != ", " == "),
    (" <= ", " > "),
    (" >= ", " < "),
    (" < ", " >= "),
    (" > ", " <= "),
    (" && ", " || "),
    (" || ", " && "),
    (" + ", " - "),
    (" - ", " + "),
];
const PYTHON: [(&str, &str); 4] = [(" and ", " or "), (" or ", " and "), ("True", "False"), ("False", "True")];
const OTHERS: [(&str, &str); 2] = [("true", "false"), ("false", "true")];
/// From here on a Rust file holds its own tests.
pub const OWN_TESTS: &str = "#[cfg(test)]";

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Mistake {
    pub file: String,
    pub line: u32,
    /// The line before and after, without the spaces around it.
    pub was: String,
    pub now: String,
    /// Whether a test failed because of it.
    pub is_noticed: bool,
}

/// At most `most`, spread over the file. Each comes with the whole text that has it.
pub fn think_of(file: &str, text: &str, most: usize) -> Vec<(Mistake, String)> {
    static NOT_CODE: LazyLock<Regex> =
        LazyLock::new(|| Regex::new(r"^\s*(//|/?\*|#|import\b|from\b|use\b|export \* |$)").expect("valid pattern"));
    let words: &[_] = if file.ends_with(".py") { &PYTHON } else { &OTHERS };
    let lines: Vec<&str> = text.split_inclusive('\n').collect();
    let mut found = Vec::new();
    let is_rust = file.ends_with(".rs");
    for (index, line) in lines.iter().enumerate() {
        if is_rust && line.contains(OWN_TESTS) {
            break;
        }
        if NOT_CODE.is_match(line) {
            continue;
        }
        // One for each line, so that they do not all look at the same thing.
        let first = SWAPS.iter().chain(words).filter_map(|(was, now)| Some((place(line, was)?, *was, *now))).min();
        if let Some((at, was, now)) = first {
            found.push((index, format!("{}{now}{}", &line[..at], &line[at + was.len()..])));
        }
    }
    let count = found.len().min(most);
    let chosen = (0..count).map(|place| &found[place * found.len() / count]);
    chosen
        .map(|(index, line)| {
            let mistake = Mistake {
                file: file.to_owned(),
                line: *index as u32 + 1,
                was: lines[*index].trim().to_owned(),
                now: line.trim().to_owned(),
                is_noticed: false,
            };
            let whole = [&lines[..*index], &[line.as_str()], &lines[index + 1..]].concat().concat();
            (mistake, whole)
        })
        .collect()
}

/// Where the code of a line has `word`, outside of texts and comments.
fn place(line: &str, word: &str) -> Option<usize> {
    let is_part = |c: char| c.is_alphanumeric() || c == '_';
    let is_word = word.starts_with(is_part);
    line.match_indices(word).map(|(at, _)| at).find(|at| {
        let (before, after) = (&line[..*at], &line[at + word.len()..]);
        let is_in_text = ['"', '\'', '`'].iter().any(|quote| before.matches(*quote).count() % 2 == 1);
        let is_cut = is_word && (before.ends_with(is_part) || after.starts_with(is_part));
        !is_in_text && !is_cut && !before.contains("//") && !before.contains(" # ")
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn mistakes_are_made_in_code_and_not_in_what_only_looks_like_it() {
        let text = "// a === b\nimport { a } from \"x\";\nif (a === b) {}\nsay(\"a && b\");\nconst f = (x: Map<A, B>) => x;\n\
                    const isTrueish = istrue;\nreturn a && true; // c || d\n";
        let made = think_of("a.ts", text, 9);
        let changes: Vec<_> = made.iter().map(|(it, _)| (it.line, it.now.as_str())).collect();
        assert_eq!(changes, [(3, "if (a !== b) {}"), (7, "return a || true; // c || d")]);
        assert_eq!(made[0].1, text.replacen("if (a === b)", "if (a !== b)", 1));

        let python = think_of("a.py", "x = 1  # a and b\nif x and True:\n    pass\n", 9);
        assert_eq!(python.iter().map(|(it, _)| it.now.as_str()).collect::<Vec<_>>(), ["if x or True:"]);
        let rust = think_of("a.rs", "let a = b + 1;\n#[cfg(test)]\nmod tests { a == b }\n", 9);
        assert_eq!(rust.len(), 1);
        let many = "a = b + c\n".repeat(100);
        let lines: Vec<_> = think_of("a.py", &many, 4).iter().map(|(it, _)| it.line).collect();
        assert_eq!(lines, [1, 26, 51, 76]);
    }
}
