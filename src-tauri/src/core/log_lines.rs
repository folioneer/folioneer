//! The log kept line by line, each value beside its label: what a problem report reads
//! (REP-010). `app.log` holds the same lines as text, where a value cannot be told from what
//! surrounds it.

use std::fs;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use tracing::field::{Field, Visit};
use tracing::{Event, Level, Subscriber};
use tracing_subscriber::layer::{Context, Layer};

use super::logger::FRONTEND;

/// The file beside `app.log`.
const FILE_NAME: &str = "lines.jsonl";
/// Past this size, the file keeps only its latest lines when the application starts.
const LARGEST_FILE: u64 = 1_000_000;
/// How many lines are then kept.
const LINES_KEPT: usize = 1_000;
/// The field the window's values arrive in, as JSON (`log_frontend`).
pub const WINDOW_VALUES: &str = "values";

/// One value of a line, with the label the code gives it.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LoggedValue {
    /// Its label.
    pub label: String,
    /// The value as the log writes it.
    pub value: String,
}

/// One line of the log.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LogLine {
    /// When it was written.
    pub at: DateTime<Utc>,
    /// `INFO`, `WARN` or `ERROR`.
    pub level: String,
    /// The part of the program that wrote it.
    pub target: String,
    /// Its text.
    pub text: String,
    /// Its values, in the order written.
    pub values: Vec<LoggedValue>,
}

impl LogLine {
    /// Whether this application wrote the text itself: a library's may hold a value.
    pub fn is_ours(&self) -> bool {
        matches!(self.target.as_str(), super::logger::BACKEND | FRONTEND)
            || self.target.starts_with("folioneer")
    }

    /// REP-010 — whether it only says that a part of the window is on screen.
    fn only_says_on_screen(&self) -> bool {
        let after_tag = self.text.split_once("] ").map(|(_, after)| after);
        self.target == FRONTEND
            && after_tag.is_some_and(|said| {
                ["mounted", "hook mounted", "opened"]
                    .iter()
                    .filter_map(|shown| said.strip_prefix(shown))
                    .any(|rest| rest.is_empty() || rest.starts_with(' '))
            })
    }
}

/// Writes each information, warning and error to the file, at once: the application may close
/// right after.
pub struct LogLinesLayer {
    file: Mutex<fs::File>,
}

impl LogLinesLayer {
    /// The writer of the file in `log_dir`, shortened first when it has grown large.
    pub fn open(log_dir: &Path) -> io::Result<Self> {
        let path = log_dir.join(FILE_NAME);
        shorten(&path)?;
        let file = fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)?;
        Ok(Self {
            file: Mutex::new(file),
        })
    }
}

/// Keeps the latest lines of a file past `LARGEST_FILE`. It is rewritten in place: another
/// process of the application may be writing to it, and what it writes between the read and the
/// write is lost. Accepted: a few lines of a log, at most once per start.
fn shorten(path: &Path) -> io::Result<()> {
    if !fs::metadata(path).is_ok_and(|metadata| metadata.len() > LARGEST_FILE) {
        return Ok(());
    }
    let text = String::from_utf8_lossy(&fs::read(path)?).into_owned();
    let first_kept = text.lines().count().saturating_sub(LINES_KEPT);
    let mut kept = text.lines().skip(first_kept).collect::<Vec<_>>().join("\n");
    kept.push('\n');
    fs::write(path, kept)
}

impl<S: Subscriber> Layer<S> for LogLinesLayer {
    fn on_event(&self, event: &Event<'_>, _context: Context<'_, S>) {
        let metadata = event.metadata();
        // Debug and trace lines are no part of a report (REP-010).
        if *metadata.level() > Level::INFO {
            return;
        }
        let mut read = LineVisitor::default();
        event.record(&mut read);
        let line = LogLine {
            at: Utc::now(),
            level: metadata.level().to_string(),
            target: metadata.target().to_string(),
            text: read.text,
            values: read.values,
        };
        let Ok(mut written) = serde_json::to_vec(&line) else {
            return;
        };
        written.push(b'\n');
        // Best effort, as any log: a line that cannot be written is lost.
        let _ = self
            .file
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .write_all(&written);
    }
}

#[derive(Default)]
struct LineVisitor {
    text: String,
    values: Vec<LoggedValue>,
}

impl Visit for LineVisitor {
    fn record_str(&mut self, field: &Field, value: &str) {
        match field.name() {
            "message" => self.text = value.to_string(),
            WINDOW_VALUES => self.values.extend(window_values(value)),
            label => self.values.push(LoggedValue {
                label: label.to_string(),
                value: value.to_string(),
            }),
        }
    }

    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        self.record_str(field, &format!("{value:?}"));
    }
}

/// The window's values, each under its own name whatever it was nested in.
fn window_values(json: &str) -> Vec<LoggedValue> {
    let mut values = Vec::new();
    match serde_json::from_str(json) {
        Ok(value) => flatten("detail", &value, &mut values),
        // Not what the window writes: one value, never text.
        Err(_) => values.push(LoggedValue {
            label: "detail".to_string(),
            value: json.to_string(),
        }),
    }
    values
}

fn flatten(label: &str, value: &serde_json::Value, values: &mut Vec<LoggedValue>) {
    use serde_json::Value;
    match value {
        Value::Object(members) => {
            for (name, member) in members {
                flatten(name, member, values);
            }
        }
        Value::Array(members) => {
            for member in members {
                flatten(label, member, values);
            }
        }
        Value::String(text) => values.push(LoggedValue {
            label: label.to_string(),
            value: text.clone(),
        }),
        other => values.push(LoggedValue {
            label: label.to_string(),
            value: other.to_string(),
        }),
    }
}

/// The log lines of this computer, read back.
#[derive(Clone)]
pub struct LogLines {
    path: PathBuf,
}

impl LogLines {
    /// The lines `LogLinesLayer` writes in `log_dir`.
    pub fn new(log_dir: &Path) -> Self {
        Self {
            path: log_dir.join(FILE_NAME),
        }
    }

    /// REP-010 — the `count` latest lines that count, written by `until`, oldest first.
    pub fn latest(&self, count: usize, until: DateTime<Utc>) -> io::Result<Vec<LogLine>> {
        let text = String::from_utf8_lossy(&fs::read(&self.path)?).into_owned();
        let mut lines: Vec<LogLine> = text
            .lines()
            .rev()
            // A line cut short when the application closed is left out.
            .filter_map(|line| serde_json::from_str::<LogLine>(line).ok())
            .filter(|line| line.at <= until && !line.only_says_on_screen())
            .take(count)
            .collect();
        lines.reverse();
        Ok(lines)
    }
}

#[cfg(test)]
#[path = "log_lines_tests.rs"]
mod tests;
