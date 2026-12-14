use super::*;
use crate::core::logger::BACKEND;
use chrono::Duration;
use tracing_subscriber::prelude::*;

fn texts(lines: &[LogLine]) -> Vec<&str> {
    lines.iter().map(|line| line.text.as_str()).collect()
}

fn value(label: &str, value: &str) -> LoggedValue {
    LoggedValue {
        label: label.to_string(),
        value: value.to_string(),
    }
}

/// Runs `write` with the lines kept in `folder`, as one run of the application.
fn run(folder: &Path, write: impl FnOnce()) {
    let layer = LogLinesLayer::open(folder).expect("the file opens");
    tracing::subscriber::with_default(tracing_subscriber::registry().with(layer), write);
}

// REP-010, REP-S3 — what was written before the application closed is read back, its values
// apart from its text; a debug line is not kept.
#[test]
fn rep_s3_the_lines_of_an_earlier_run_are_read_back() {
    let folder = tempfile::tempdir().expect("folder");
    run(folder.path(), || {
        tracing::info!(target: BACKEND, name = %"PEA Phil", count = 2, "creating account");
        tracing::debug!(target: BACKEND, "not kept");
    });
    run(folder.path(), || {
        tracing::error!(target: FRONTEND, values = r#"{"code":"InsufficientCash","held":{"amount":12}}"#, "{}", "[Withdrawal] refused");
    });

    let lines = LogLines::new(folder.path())
        .latest(10, Utc::now())
        .expect("lines");

    assert_eq!(texts(&lines), ["creating account", "[Withdrawal] refused"]);
    assert_eq!(lines[0].level, "INFO");
    assert_eq!(
        lines[0].values,
        [value("name", "PEA Phil"), value("count", "2")]
    );
    assert_eq!(
        lines[1].values,
        [value("code", "InsufficientCash"), value("amount", "12")]
    );
}

// REP-010 — the ten latest, oldest first, among those that count, written by the time asked.
#[test]
fn rep_010_only_the_latest_lines_that_count_are_read() {
    let folder = tempfile::tempdir().expect("folder");
    run(folder.path(), || {
        for number in 0..12 {
            tracing::info!(target: BACKEND, "line {number}");
            tracing::info!(target: FRONTEND, "[Page] mounted");
            tracing::info!(target: FRONTEND, "[Settings] opened");
        }
    });
    let log = LogLines::new(folder.path());
    let read_at = Utc::now();
    let later = |text: &str| LogLine {
        at: read_at + Duration::seconds(1),
        level: "WARN".to_string(),
        target: FRONTEND.to_string(),
        text: text.to_string(),
        values: Vec::new(),
    };
    let path = folder.path().join(FILE_NAME);
    let mut written = fs::read_to_string(&path).expect("text");
    for line in [
        later("[Page] mounted twice? no: refused"),
        later("[Page] save refused"),
    ] {
        written.push_str(&serde_json::to_string(&line).expect("json"));
        written.push('\n');
    }
    fs::write(&path, written).expect("written");

    let lines = log.latest(10, read_at).expect("lines");
    assert_eq!(
        texts(&lines),
        [
            "line 2", "line 3", "line 4", "line 5", "line 6", "line 7", "line 8", "line 9",
            "line 10", "line 11"
        ]
    );
    let later = log
        .latest(1, read_at + Duration::seconds(2))
        .expect("lines");
    assert_eq!(texts(&later), ["[Page] save refused"]);
}

// A file cut short when the application closed still gives its whole lines, and a missing one
// is an error, told apart from an empty log (REP-013).
#[test]
fn a_line_cut_short_is_left_out_and_a_missing_file_is_an_error() {
    let folder = tempfile::tempdir().expect("folder");
    let log = LogLines::new(folder.path());
    assert!(log.latest(10, Utc::now()).is_err());

    run(folder.path(), || {
        tracing::info!(target: BACKEND, "whole");
    });
    let path = folder.path().join(FILE_NAME);
    let mut text = fs::read_to_string(&path).expect("text");
    text.push_str(r#"{"at":"2026-12-13T10:"#);
    fs::write(&path, text).expect("written");

    assert_eq!(
        texts(&log.latest(10, Utc::now()).expect("lines")),
        ["whole"]
    );
}

// A file grown large keeps its latest lines when the application starts again.
#[test]
fn a_large_file_is_shortened_to_its_latest_lines() {
    let folder = tempfile::tempdir().expect("folder");
    let line = |number: usize| {
        serde_json::to_string(&LogLine {
            at: Utc::now() - Duration::minutes(1),
            level: "INFO".to_string(),
            target: BACKEND.to_string(),
            text: format!("line {number}"),
            values: vec![value("padding", &"x".repeat(1_000))],
        })
        .expect("json")
    };
    let text: Vec<String> = (0..LINES_KEPT + 100).map(line).collect();
    let path = folder.path().join(FILE_NAME);
    fs::write(&path, text.join("\n")).expect("written");

    run(folder.path(), || {
        tracing::info!(target: BACKEND, "after");
    });

    let kept = fs::read_to_string(&path).expect("text");
    assert_eq!(kept.lines().count(), LINES_KEPT + 1);
    let lines = LogLines::new(folder.path())
        .latest(2, Utc::now())
        .expect("lines");
    assert_eq!(
        texts(&lines),
        [format!("line {}", LINES_KEPT + 99).as_str(), "after"]
    );
}

/// The arguments of each call of `macro_names` in `source`, with its line.
fn calls<'a>(source: &'a str, openings: &[&str]) -> Vec<(usize, &'a str)> {
    let mut found = Vec::new();
    for opening in openings {
        for (at, _) in source.match_indices(opening) {
            let arguments = &source[at + opening.len()..];
            let (mut depth, mut quote, mut escaped) = (1, None, false);
            let end = arguments.char_indices().find_map(|(index, c)| {
                match (quote, c) {
                    _ if escaped => escaped = false,
                    (Some(_), '\\') => escaped = true,
                    (Some(open), _) if c == open => quote = None,
                    (Some(_), _) => {}
                    (None, '"' | '`') => quote = Some(c),
                    (None, '(' | '{' | '[') => depth += 1,
                    (None, ')' | '}' | ']') => depth -= 1,
                    _ => {}
                }
                (depth == 0).then_some(index)
            });
            let line = source[..at].matches('\n').count() + 1;
            found.push((line, &arguments[..end.expect("the call is closed")]));
        }
    }
    found
}

/// `arguments` without what its strings hold.
fn code_outside_strings(arguments: &str) -> String {
    arguments.split('"').step_by(2).collect()
}

/// Each source file under `folder` with one of `extensions`, its tests left out.
fn sources(folder: &Path, extensions: &[&str], found: &mut Vec<(PathBuf, String)>) {
    for entry in fs::read_dir(folder).expect("folder") {
        let path = entry.expect("entry").path();
        let name = path
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned();
        if path.is_dir() {
            sources(&path, extensions, found);
        } else if extensions.iter().any(|extension| name.ends_with(extension))
            && !name.contains(".test.")
            && !name.ends_with("_tests.rs")
        {
            let text = fs::read_to_string(&path).expect("text");
            let code = text
                .split("#[cfg(test)]\nmod tests {")
                .next()
                .unwrap_or_default();
            found.push((path, code.to_string()));
        }
    }
}

// REP-020 — a report masks values, never a text: so no text of the log holds one. A value goes
// beside it, under its label (a field in Rust, an object in the window).
#[test]
fn rep_020_no_text_of_the_log_holds_a_value() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let mut wrong = Vec::new();
    let mut read = 0;

    let mut rust = Vec::new();
    sources(&root.join("src"), &[".rs"], &mut rust);
    let macros = ["trace!(", "debug!(", "info!(", "warn!(", "error!("];
    for (path, code) in &rust {
        if path.ends_with("core/logger.rs") || path.ends_with("core\\logger.rs") {
            continue; // Passes on the window's texts, read below.
        }
        for (line, arguments) in calls(code, &macros) {
            read += 1;
            let text = arguments.trim().trim_end_matches(',').trim_end();
            // The text comes last, a literal with nothing to fill in.
            let literal = text
                .strip_suffix('"')
                .and_then(|rest| rest.rsplit_once('"'));
            // A field of that name is read as the text.
            let named = code_outside_strings(arguments).contains("message =");
            if named || literal.is_none_or(|(_, text)| text.contains(['{', '}'])) {
                wrong.push(format!("{}:{line}: {text}", path.display()));
            }
        }
    }

    let mut window = Vec::new();
    sources(&root.join("../src"), &[".ts", ".tsx"], &mut window);
    let loggers = [
        "logger.trace(",
        "logger.debug(",
        "logger.info(",
        "logger.warn(",
        "logger.error(",
    ];
    for (path, code) in &window {
        for (line, arguments) in calls(code, &loggers) {
            read += 1;
            // One literal, then the values: nothing is added to it.
            let after = arguments
                .trim_start()
                .strip_prefix('"')
                .and_then(|rest| rest.split_once('"'))
                .map(|(_, after)| after.trim_start());
            if !after.is_some_and(|after| after.is_empty() || after.starts_with(',')) {
                wrong.push(format!("{}:{line}: {arguments}", path.display()));
            }
        }
    }

    assert!(read > 500, "only {read} calls were found");
    assert!(
        wrong.is_empty(),
        "a value inside a text:\n{}",
        wrong.join("\n")
    );
}
