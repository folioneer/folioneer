//! What of a log line can be read in a report: its values masked (REP-020), the kind of an
//! error kept (REP-021).

use crate::core::log_lines::{LogLine, LoggedValue};

/// What replaces a value, whatever its length.
const MASK: &str = "xxxxxxxxxx";
/// The labels an error, or its code, is logged under.
const ERROR_LABELS: [&str; 3] = ["err", "error", "code"];

/// How deep an error is read: past it, it is masked whole.
const DEEPEST: usize = 32;

/// A part of a line, after its text.
#[derive(Debug, PartialEq, Eq)]
pub(super) enum Part {
    /// The kind of an error: never masked.
    Kind(String),
    /// A value and its label.
    Value { label: String, value: String },
}

impl Part {
    fn value(label: &str, value: &str) -> Self {
        Self::Value {
            label: label.to_string(),
            value: value.to_string(),
        }
    }

    /// The part as a report writes it.
    pub(super) fn shown(&self, masked: bool) -> String {
        match self {
            Self::Kind(kind) => kind.clone(),
            Self::Value { label, value } if masked => format!("{label}={}", mask(value)),
            Self::Value { label, value } => format!("{label}={}", on_one_line(value)),
        }
    }
}

/// REP-020 — a value that starts with a letter keeps it, followed by nine `x`; any other, and
/// any file or folder, is ten `x`.
fn mask(value: &str) -> String {
    match value.chars().next() {
        Some(first) if first.is_alphabetic() && !names_a_file(value) => {
            let rest: String = MASK.chars().skip(1).collect();
            format!("{first}{rest}")
        }
        _ => MASK.to_string(),
    }
}

/// Whether the value is a path, or ends as a file's name does. A symbol with its exchange
/// (`MC.PA`) is a name.
fn names_a_file(value: &str) -> bool {
    value.contains(['/', '\\'])
        || value.rsplit_once('.').is_some_and(|(name, extension)| {
            (1..=9).contains(&extension.chars().count())
                && extension.chars().all(char::is_alphanumeric)
                && !is_a_symbol(name, extension)
        })
}

/// Short and in capitals on both sides of the dot: `MC.PA`, `BRK-B.US`; `BOOK.CSV` is a file.
/// A file that looks like one, `DATA.DB`, keeps its first letter and no more: accepted.
fn is_a_symbol(name: &str, exchange: &str) -> bool {
    let capitals = |text: &str| {
        text.chars()
            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '-')
    };
    name.len() <= 6 && exchange.len() <= 2 && capitals(name) && capitals(exchange)
}

fn on_one_line(value: &str) -> String {
    value
        .chars()
        .map(|character| match character {
            character if character.is_control() => ' ',
            '\u{2028}' | '\u{2029}' => ' ',
            character => character,
        })
        .collect()
}

/// The text of a line, then its parts. A library's text may hold a value: it is one.
pub(super) fn read_line(line: &LogLine) -> (String, Vec<Part>) {
    let mut parts = Vec::new();
    let text = if line.is_ours() {
        line.text.clone()
    } else {
        parts.push(Part::value("message", &line.text));
        line.target.clone()
    };
    for LoggedValue { label, value } in &line.values {
        parts.extend(read_value(label, value));
    }
    (text, parts)
}

fn read_value(label: &str, value: &str) -> Vec<Part> {
    if !ERROR_LABELS.contains(&label) {
        return vec![Part::value(label, value)];
    }
    ErrorText::new(value)
        .read()
        .unwrap_or_else(|| vec![Part::value(label, value)])
}

/// Reads an error as Rust's `Debug` writes it: `Refused(NoCash { currency: "EUR" })`. Every
/// string is quoted there, so a name outside quotes is the program's own. Anything else, such
/// as a sentence, is not read: the caller masks it whole.
struct ErrorText<'a> {
    left: &'a str,
    /// How many values the one being read is held in.
    depth: usize,
}

impl<'a> ErrorText<'a> {
    fn new(text: &'a str) -> Self {
        Self {
            left: text.trim(),
            depth: 0,
        }
    }

    fn read(mut self) -> Option<Vec<Part>> {
        let mut parts = Vec::new();
        self.error(&mut parts)?;
        self.left.trim().is_empty().then_some(parts)
    }

    /// A kind, then what it holds.
    fn error(&mut self, parts: &mut Vec<Part>) -> Option<()> {
        let kind = self.name()?;
        if !is_kind(kind) {
            return None;
        }
        match self.left.trim_start().chars().next() {
            None | Some('(' | '{' | ')' | ',' | '}') => {}
            Some(_) => return None,
        }
        parts.push(Part::Kind(kind.to_string()));
        self.held("detail", parts, true)
    }

    /// What follows a name: nothing, `( … )` or `{ label: … }`. The kind an error wraps first
    /// is a kind too.
    fn held(&mut self, label: &str, parts: &mut Vec<Part>, of_an_error: bool) -> Option<()> {
        if self.take('(') {
            let mut first = of_an_error;
            while !self.take(')') {
                self.member(label, parts, first)?;
                first = false;
                self.take(',');
            }
        } else if self.take('{') {
            while !self.take('}') {
                if self.left.trim_start().starts_with("..") {
                    self.left = self.left.trim_start().trim_start_matches('.');
                    continue;
                }
                let label = self.name()?;
                if !self.take(':') {
                    return None;
                }
                self.member(label, parts, ERROR_LABELS.contains(&label))?;
                self.take(',');
            }
        }
        Some(())
    }

    /// One value, unless it is held deeper than any error of ours.
    fn member(&mut self, label: &str, parts: &mut Vec<Part>, may_be_kind: bool) -> Option<()> {
        if self.depth == DEEPEST {
            return None;
        }
        self.depth += 1;
        self.value(label, parts, may_be_kind)?;
        self.depth -= 1;
        Some(())
    }

    /// A string, a list, a name with what it holds, or a figure.
    fn value(&mut self, label: &str, parts: &mut Vec<Part>, may_be_kind: bool) -> Option<()> {
        self.left = self.left.trim_start();
        if self.left.starts_with('"') {
            let text = self.quoted()?;
            parts.push(if may_be_kind && label == "code" && is_kind(&text) {
                Part::Kind(text)
            } else {
                Part::value(label, &text)
            });
            return Some(());
        }
        if self.take('[') {
            while !self.take(']') {
                self.member(label, parts, false)?;
                self.take(',');
            }
            return Some(());
        }
        let before = self.left;
        if let Some(name) = self.name() {
            let holds = self.left.trim_start().starts_with(['(', '{']);
            if may_be_kind && is_kind(name) {
                self.left = before;
                return self.error(parts);
            }
            if holds {
                return self.held(label, parts, false);
            }
            if self.at_the_end_of_a_member() {
                parts.push(Part::value(label, name));
                return Some(());
            }
            self.left = before;
        }
        let end = self.left.find([',', ')', '}', ']'])?;
        let (figure, left) = self.left.split_at_checked(end)?;
        if figure.trim().is_empty() || figure.contains(['"', '(', '{', '[']) {
            return None;
        }
        parts.push(Part::value(label, figure.trim()));
        self.left = left;
        Some(())
    }

    fn at_the_end_of_a_member(&self) -> bool {
        self.left.trim_start().starts_with([',', ')', '}', ']'])
    }

    fn take(&mut self, character: char) -> bool {
        match self.left.trim_start().strip_prefix(character) {
            Some(left) => {
                self.left = left;
                true
            }
            None => false,
        }
    }

    /// A name of the program: `NoCash`, `sqlx::Error`.
    fn name(&mut self) -> Option<&'a str> {
        let text = self.left.trim_start();
        let end = text
            .find(|c: char| !(c.is_ascii_alphanumeric() || c == '_' || c == ':'))
            .unwrap_or(text.len());
        let name = text.get(..end)?.trim_end_matches(':');
        if !name.starts_with(|c: char| c.is_ascii_alphabetic() || c == '_') {
            return None;
        }
        self.left = text.get(name.len()..)?;
        Some(name)
    }

    /// A quoted string, its quotes and backslashes as they were.
    fn quoted(&mut self) -> Option<String> {
        let text = self.left.strip_prefix('"')?;
        let mut escaped = false;
        for (at, character) in text.char_indices() {
            match character {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => {
                    self.left = text.get(at + 1..)?;
                    return text
                        .get(..at)
                        .map(|text| text.replace("\\\"", "\"").replace("\\\\", "\\"));
                }
                _ => {}
            }
        }
        None
    }
}

/// Whether a name is a kind of error: `NoCash`, not `EUR` nor `Account 1`.
fn is_kind(name: &str) -> bool {
    let last = name.rsplit("::").next().unwrap_or(name);
    last.starts_with(|c: char| c.is_ascii_uppercase())
        && last.chars().any(|c| c.is_ascii_lowercase())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '_' | ':'))
}

#[cfg(test)]
#[path = "masking_tests.rs"]
mod tests;
