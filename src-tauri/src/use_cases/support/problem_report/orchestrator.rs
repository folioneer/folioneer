//! Prepares a problem report and opens it as an email (REP-010 to REP-036).

use std::sync::{Arc, Mutex, PoisonError};

use async_trait::async_trait;
use chrono::{DateTime, Local, Utc};
use percent_encoding::{utf8_percent_encode, AsciiSet, NON_ALPHANUMERIC};
use serde::{Deserialize, Serialize};
use specta::Type;

use super::error::ProblemReportError;
use super::masking::read_line;
use crate::core::log_lines::{LogLine, LogLines};
use crate::core::BACKEND;

/// Where a report goes.
const RECIPIENT: &str = "contact@folioneer.com";
/// REP-010 — how many lines of the log a report holds.
const LOG_LINES: usize = 10;
/// REP-012 — the longest text, in characters.
const LONGEST_TEXT: usize = 1_000;
/// REP-030 — the longest link that opens an email.
const LONGEST_LINK: usize = 2_000;
/// What an email's link keeps as it is (RFC 3986, unreserved).
const ENCODED: &AsciiSet = &NON_ALPHANUMERIC
    .remove(b'-')
    .remove(b'.')
    .remove(b'_')
    .remove(b'~');

/// REP-036 — where the user reads their email.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Deserialize, Type)]
pub enum EmailPlace {
    /// Gmail, in the browser.
    Gmail,
    /// Outlook.com, in the browser.
    OutlookCom,
    /// Proton Mail, in the browser.
    ProtonMail,
    /// The computer's email program.
    EmailProgram,
}

impl EmailPlace {
    const ALL: [Self; 4] = [
        Self::Gmail,
        Self::OutlookCom,
        Self::ProtonMail,
        Self::EmailProgram,
    ];

    /// The link that opens a new email there, its subject and its body already encoded.
    fn link(self, subject: &str, body: &str) -> String {
        match self {
            Self::Gmail => format!(
                "https://mail.google.com/mail/?view=cm&fs=1&to={RECIPIENT}&su={subject}&body={body}"
            ),
            Self::OutlookCom => format!(
                "https://outlook.live.com/mail/0/deeplink/compose?to={RECIPIENT}&subject={subject}&body={body}"
            ),
            // Proton Mail reads an email program's link, after the `#`.
            Self::ProtonMail => format!(
                "https://mail.proton.me/inbox/#mailto={}",
                Self::EmailProgram.link(subject, body)
            ),
            Self::EmailProgram => format!("mailto:{RECIPIENT}?subject={subject}&body={body}"),
        }
    }
}

/// Opens an email where the user reads theirs.
#[async_trait]
pub trait EmailOpener: Send + Sync {
    /// Opens the new email `link` describes; an error when the computer says it could not.
    async fn open(&self, link: &str) -> std::io::Result<()>;
}

/// What the window asks a report for.
#[derive(Debug, Clone, Deserialize, Type)]
pub struct ReportRequest {
    /// What the user wrote.
    pub text: String,
    /// REP-022 — whether the values of the log lines are masked.
    pub masked: bool,
    /// The report's `as_of`, once it was read: the same lines are then given again.
    pub as_of: Option<DateTime<Utc>>,
    /// REP-013 — the sentence that says the log is missing, in the user's language.
    pub without_log: String,
    /// REP-018 — what happened to an update, a line for each fact, in the user's language; none
    /// when the report is not about one (REP-015). Never masked (REP-019) nor left out (REP-031).
    pub update_failure: Vec<String>,
}

/// ProblemReport — all that is added to the user's text.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Type)]
pub struct ProblemReport {
    /// The version, followed by its distribution channel (UPD-030).
    pub build: String,
    /// The operating system and its version.
    pub system: String,
    /// The latest lines of the log that fit in the email, oldest first (REP-010, REP-031).
    pub log_lines: Vec<String>,
    /// REP-013 — whether the log could be read and holds a line that counts.
    pub has_log: bool,
    /// When the log was read.
    pub as_of: DateTime<Utc>,
    /// Where it goes.
    pub recipient: String,
}

/// REP — prepares the report of a problem or an opinion.
pub struct ProblemReportUseCase {
    log: LogLines,
    /// REP-033 — the lines last read, as the log has them, and when: a report shown, then sent,
    /// holds the same ones.
    last_read: Mutex<Option<(DateTime<Utc>, Vec<LogLine>)>>,
    build: String,
    system: String,
    email_opener: Arc<dyn EmailOpener>,
}

impl ProblemReportUseCase {
    /// The use case for the build `version` of `channel`, running on `system`.
    pub fn new(
        log: LogLines,
        version: &str,
        channel: Option<&str>,
        system: String,
        email_opener: Arc<dyn EmailOpener>,
    ) -> Self {
        Self {
            log,
            last_read: Mutex::default(),
            build: build_name(version, channel),
            system,
            email_opener,
        }
    }

    /// REP-012 — what is added to the text, which may still be empty.
    pub async fn report(&self, request: &ReportRequest) -> ProblemReport {
        let as_of = request.as_of.unwrap_or_else(Utc::now);
        let lines = self.lines(as_of).await;
        // REP-014, REP-033 — read again after midnight, the lines are still those shown.
        let today = as_of.with_timezone(&Local).date_naive();
        let mut report = ProblemReport {
            build: self.build.clone(),
            system: self.system.clone(),
            has_log: !lines.is_empty(),
            log_lines: lines
                .iter()
                .map(|line| written(line, request.masked, today))
                .collect(),
            as_of,
            recipient: RECIPIENT.to_string(),
        };
        // REP-031 — the oldest lines give way to the text.
        while !report.log_lines.is_empty() && !self.fits(request, &report) {
            report.log_lines.remove(0);
        }
        report
    }

    /// REP-010, REP-013 — the lines written by `as_of`, read from the log once; none when it
    /// cannot be read.
    async fn lines(&self, as_of: DateTime<Utc>) -> Vec<LogLine> {
        let kept = self
            .last_read
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone();
        if let Some((_, lines)) = kept.filter(|(read_at, _)| *read_at == as_of) {
            return lines;
        }
        let log = self.log.clone();
        let lines = tokio::task::spawn_blocking(move || log.latest(LOG_LINES, as_of))
            .await
            .map_err(std::io::Error::other)
            .flatten()
            .unwrap_or_else(|error| {
                tracing::warn!(target: BACKEND, err = ?error.kind(), "problem report: the log could not be read");
                Vec::new()
            });
        *self
            .last_read
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = Some((as_of, lines.clone()));
        lines
    }

    /// REP-012, REP-033 — the whole message, to be copied.
    pub async fn message(&self, request: &ReportRequest) -> Result<String, ProblemReportError> {
        ensure_text(request)?;
        Ok(body(request, &self.report(request).await))
    }

    /// REP-030 to REP-036 — opens the message, ready to be sent, in `place`. `Ok` says that
    /// the computer answered it opened, not that the email shows.
    pub async fn send(
        &self,
        request: &ReportRequest,
        place: EmailPlace,
    ) -> Result<(), ProblemReportError> {
        ensure_text(request)?;
        let report = self.report(request).await;
        // REP-032 — given a longer link, a browser or an email program would cut it silently.
        if !self.fits(request, &report) {
            return Err(ProblemReportError::NotOpened);
        }
        let link = self.link(place, request, &report);
        self.email_opener.open(&link).await.map_err(|error| {
            tracing::warn!(target: BACKEND, err = ?error.kind(), "problem report: the email was not opened");
            ProblemReportError::NotOpened
        })
    }

    /// REP-030 — whether the email can be opened in each place: the report is one for all.
    fn fits(&self, request: &ReportRequest, report: &ProblemReport) -> bool {
        EmailPlace::ALL
            .iter()
            .all(|place| self.link(*place, request, report).len() <= LONGEST_LINK)
    }

    fn link(&self, place: EmailPlace, request: &ReportRequest, report: &ProblemReport) -> String {
        // RFC 6068 — an email's line ends with both characters.
        let body = body(request, report).replace('\n', "\r\n");
        place.link(
            &utf8_percent_encode(&self.build, ENCODED).to_string(),
            &utf8_percent_encode(&body, ENCODED).to_string(),
        )
    }
}

fn ensure_text(request: &ReportRequest) -> Result<(), ProblemReportError> {
    // What leaves is the text without the spaces around it.
    let text = request.text.trim();
    // REP-016 — what happened to an update says enough.
    if text.is_empty() && request.update_failure.is_empty() {
        return Err(ProblemReportError::EmptyText);
    }
    if text.chars().count() > LONGEST_TEXT {
        return Err(ProblemReportError::TextTooLong);
    }
    Ok(())
}

/// The operating system and its version: `Windows 11`, `Ubuntu 26.04`.
pub fn system_name() -> String {
    let system = os_info::get();
    match system.version() {
        os_info::Version::Unknown => system.os_type().to_string(),
        version => format!("{} {version}", system.os_type()),
    }
}

/// `Folioneer 0.29.0 Alpha`.
fn build_name(version: &str, channel: Option<&str>) -> String {
    let mut name = format!("Folioneer {version}");
    if let Some(channel) = channel {
        let mut letters = channel.chars();
        name.push(' ');
        name.extend(letters.next().into_iter().flat_map(char::to_uppercase));
        name.push_str(letters.as_str());
    }
    name
}

/// REP-033 — the message shown, copied and sent.
fn body(request: &ReportRequest, report: &ProblemReport) -> String {
    let mut build = format!("{} · {}", report.build, report.system);
    for line in &request.update_failure {
        build.push('\n');
        build.push_str(line);
    }
    let log = if report.has_log {
        report.log_lines.join("\n")
    } else {
        request.without_log.clone()
    };
    let parts = [request.text.trim().to_string(), build, log];
    parts
        .into_iter()
        .filter(|part| !part.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// REP-014 — a line as the report writes it.
fn written(line: &LogLine, masked: bool, today: chrono::NaiveDate) -> String {
    let at = line.at.with_timezone(&Local);
    let time = if at.date_naive() == today {
        at.format("%H:%M:%S")
    } else {
        at.format("%Y-%m-%d %H:%M:%S")
    };
    let (text, parts) = read_line(line);
    let mut written = format!("{time}  {:<5} {text}", line.level);
    for part in parts {
        written.push_str("  ");
        written.push_str(&part.shown(masked));
    }
    written
}

#[cfg(test)]
#[path = "orchestrator_tests.rs"]
mod tests;
