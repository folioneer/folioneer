use super::*;
use crate::core::log_lines::LogLinesLayer;
use chrono::Duration;
use std::path::Path;
use std::sync::Mutex;
use tracing_subscriber::prelude::*;

#[derive(Default)]
struct FakeEmailOpener {
    missing: bool,
    opened: Mutex<Vec<String>>,
}

impl FakeEmailOpener {
    fn times_opened(&self) -> usize {
        self.opened.lock().unwrap().len()
    }
}

#[async_trait]
impl EmailOpener for FakeEmailOpener {
    async fn open(&self, link: &str) -> std::io::Result<()> {
        if self.missing {
            return Err(std::io::ErrorKind::NotFound.into());
        }
        self.opened.lock().unwrap().push(link.to_string());
        Ok(())
    }
}

fn use_case(folder: &Path, email_opener: &Arc<FakeEmailOpener>) -> ProblemReportUseCase {
    ProblemReportUseCase::new(
        LogLines::new(folder),
        "0.29.0",
        Some("alpha"),
        "Windows 11".to_string(),
        Arc::clone(email_opener) as _,
    )
}

fn logged(folder: &Path, write: impl FnOnce()) {
    let layer = LogLinesLayer::open(folder).expect("log");
    tracing::subscriber::with_default(tracing_subscriber::registry().with(layer), write);
}

fn request(text: &str) -> ReportRequest {
    ReportRequest {
        text: text.to_string(),
        masked: true,
        as_of: None,
        without_log: "The log could not be read.".to_string(),
        update_failure: Vec::new(),
    }
}

/// What a link opens a new email with: its address, its subject and its body.
fn read_email(link: &str) -> (String, String, String) {
    let link = link.replace(
        "mailto:contact@folioneer.com?",
        "mailto:?to=contact@folioneer.com&",
    );
    let fields = link.split_once('?').expect("fields").1;
    let field = |names: [&str; 2]| {
        let encoded = fields
            .split('&')
            .filter_map(|field| field.split_once('='))
            .find(|(name, _)| names.contains(name))
            .expect("the field")
            .1;
        percent_encoding::percent_decode_str(encoded)
            .decode_utf8()
            .expect("utf-8")
            .into_owned()
    };
    (
        field(["to", "to"]),
        field(["su", "subject"]),
        field(["body", "body"]),
    )
}

// REP-S1 — the account, the amounts and the currency are masked; what was done, when and why
// it was refused is not.
#[tokio::test]
async fn rep_s1_names_and_amounts_are_masked_in_the_log() {
    let folder = tempfile::tempdir().expect("folder");
    logged(folder.path(), || {
        tracing::info!(target: BACKEND, name = %"PEA Phil", "creating account");
        tracing::info!(target: BACKEND, amount = 12_450_000_000_i64, "record_deposit");
        tracing::error!(target: BACKEND, err = r#"InsufficientCash { currency: "EUR", balance: 12450000000 }"#, "withdrawal refused");
    });
    let email_opener = Arc::new(FakeEmailOpener::default());
    let uc = use_case(folder.path(), &email_opener);

    let report = uc.report(&request("")).await;

    assert_eq!(report.build, "Folioneer 0.29.0 Alpha");
    assert_eq!(report.system, "Windows 11");
    assert!(report.has_log);
    // REP-014 — a time alone for today's line, then the level, the text and the values.
    let after_time: Vec<&str> = report
        .log_lines
        .iter()
        .map(|line| line.split_once("  ").expect("a time").1)
        .collect();
    assert_eq!(
        after_time,
        [
            "INFO  creating account  name=Pxxxxxxxxx",
            "INFO  record_deposit  amount=xxxxxxxxxx",
            "ERROR withdrawal refused  InsufficientCash  currency=Exxxxxxxxx  balance=xxxxxxxxxx",
        ]
    );
    assert_eq!(
        report.log_lines[0]
            .split_once("  ")
            .expect("a time")
            .0
            .len(),
        8
    );
}

// REP-S9, REP-022 — the values shown on purpose are those the log holds, and leave with it.
#[tokio::test]
async fn rep_s9_the_values_shown_on_purpose_leave() {
    let folder = tempfile::tempdir().expect("folder");
    logged(folder.path(), || {
        tracing::info!(target: BACKEND, name = %"PEA Phil", "creating account");
        tracing::info!(target: BACKEND, amount = 12_450_000_000_i64, "record_deposit");
    });
    let email_opener = Arc::new(FakeEmailOpener::default());
    let uc = use_case(folder.path(), &email_opener);
    let asked = ReportRequest {
        masked: false,
        ..request("text")
    };

    let shown = uc.report(&asked).await;
    uc.send(&asked, EmailPlace::Gmail).await.expect("sent");

    assert!(shown.log_lines[0].ends_with("name=PEA Phil"));
    assert!(shown.log_lines[1].ends_with("amount=12450000000"));
    let body = read_email(&email_opener.opened.lock().unwrap()[0]).2;
    assert!(body.contains("name=PEA Phil"));
}

// REP-033 — the log is read once for a report: what leaves is what was shown, even once the
// log no longer holds it.
#[tokio::test]
async fn rep_033_the_log_is_read_once_for_a_report() {
    let folder = tempfile::tempdir().expect("folder");
    logged(folder.path(), || {
        tracing::info!(target: BACKEND, "a line");
    });
    let uc = use_case(folder.path(), &Arc::new(FakeEmailOpener::default()));
    let shown = uc.report(&request("")).await;
    std::fs::remove_file(folder.path().join("lines.jsonl")).expect("removed");

    let asked = ReportRequest {
        as_of: Some(shown.as_of),
        ..request("text")
    };
    assert_eq!(uc.report(&asked).await.log_lines, shown.log_lines);
    // The next report reads it again.
    assert!(!uc.report(&request("text")).await.has_log);
}

// REP-014 — a line of another day tells its date.
#[test]
fn rep_014_a_line_of_another_day_tells_its_date() {
    let line = LogLine {
        at: Utc::now(),
        level: "WARN".to_string(),
        target: BACKEND.to_string(),
        text: "late".to_string(),
        values: Vec::new(),
    };
    let today = line.at.with_timezone(&Local).date_naive();
    assert!(!written(&line, true, today).starts_with(&today.to_string()));
    let tomorrow = today + Duration::days(1);
    assert!(written(&line, true, tomorrow).starts_with(&format!("{today} ")));
}

// REP-S2, REP-S10, REP-033, REP-035, REP-036 — wherever it opens, the email is addressed, its subject names the build alone, and
// its body is the message copied and the lines shown, whatever was logged since.
#[tokio::test]
async fn rep_s2_rep_s10_the_email_holds_what_was_shown() {
    let folder = tempfile::tempdir().expect("folder");
    logged(folder.path(), || {
        tracing::info!(target: BACKEND, name = %"PEA & Phil", "creating account");
    });
    let email_opener = Arc::new(FakeEmailOpener::default());
    let uc = use_case(folder.path(), &email_opener);
    let shown = uc.report(&request("")).await;
    logged(folder.path(), || {
        tracing::info!(target: BACKEND, "after the report was shown");
    });
    let asked = ReportRequest {
        as_of: Some(shown.as_of),
        ..request("Rien ne s'est passé & 100 % gris ?\nDeux fois.")
    };

    let copied = uc.message(&asked).await.expect("message");
    for place in EmailPlace::ALL {
        uc.send(&asked, place).await.expect("sent");
    }

    assert_eq!(
        copied,
        format!(
            "Rien ne s'est passé & 100 % gris ?\nDeux fois.\n\nFolioneer 0.29.0 Alpha · Windows 11\n\n{}",
            shown.log_lines.join("\n")
        )
    );
    let opened = email_opener.opened.lock().unwrap();
    for (link, start) in opened.iter().zip([
        "https://mail.google.com/mail/?view=cm&",
        "https://outlook.live.com/mail/0/deeplink/compose?",
        "https://mail.proton.me/inbox/#mailto=mailto:contact@folioneer.com?",
        "mailto:contact@folioneer.com?",
    ]) {
        assert!(link.starts_with(start), "{link}");
        let (address, subject, body) = read_email(link);
        assert_eq!(address, "contact@folioneer.com");
        assert_eq!(subject, "Folioneer 0.29.0 Alpha");
        assert_eq!(body, copied.replace('\n', "\r\n"));
        assert!(!link.contains([' ', '\n', '"']));
    }
    assert_eq!(opened.len(), 4);
}

// REP-012 — no text, or one over its limit, is neither copied nor sent.
#[tokio::test]
async fn rep_012_a_report_without_a_text_is_refused() {
    let folder = tempfile::tempdir().expect("folder");
    let email_opener = Arc::new(FakeEmailOpener::default());
    let uc = use_case(folder.path(), &email_opener);
    for (text, refused) in [
        (" \n\t".to_string(), ProblemReportError::EmptyText),
        ("é".repeat(1_001), ProblemReportError::TextTooLong),
    ] {
        assert_eq!(uc.message(&request(&text)).await, Err(refused.clone()));
        assert_eq!(
            uc.send(&request(&text), EmailPlace::Gmail).await,
            Err(refused)
        );
    }
    assert_eq!(email_opener.times_opened(), 0);
    // Spaces around the text do not leave with it, and do not count.
    for text in ["e".repeat(1_000), format!("  {}\n", "e".repeat(1_000))] {
        assert!(uc.message(&request(&text)).await.is_ok());
    }
}

// REP-S5, REP-030, REP-031 — the whole text leaves, the oldest lines give way to it.
#[tokio::test]
async fn rep_s5_the_oldest_lines_give_way_to_a_long_text() {
    let folder = tempfile::tempdir().expect("folder");
    logged(folder.path(), || {
        for number in 0..10 {
            tracing::info!(target: BACKEND, number, "a line of the log, long enough to count in the email");
        }
    });
    let email_opener = Arc::new(FakeEmailOpener::default());
    let uc = use_case(folder.path(), &email_opener);
    let short = uc.report(&request("short")).await;
    let long = request(&"e".repeat(1_000));

    let report = uc.report(&long).await;
    for place in EmailPlace::ALL {
        uc.send(&long, place).await.expect("sent");
    }

    // The lines kept are the latest, and one more would not fit.
    let left_out = short.log_lines.len() - report.log_lines.len();
    assert!(left_out > 0 && !report.log_lines.is_empty());
    assert_eq!(report.log_lines, short.log_lines[left_out..]);
    let one_more = ProblemReport {
        log_lines: short.log_lines[left_out - 1..].to_vec(),
        ..report.clone()
    };
    assert!(uc.fits(&long, &report) && !uc.fits(&long, &one_more));
    assert!(report.has_log);
    let opened = email_opener.opened.lock().unwrap();
    for link in opened.iter() {
        assert!(link.len() <= 2_000, "{}", link.len());
        assert!(read_email(link).2.starts_with(&long.text));
    }
}

// REP-S6, REP-032 — a text that fills the email alone opens nothing, and is copied whole.
#[tokio::test]
async fn rep_s6_a_text_too_long_once_encoded_is_copied_instead() {
    let folder = tempfile::tempdir().expect("folder");
    logged(folder.path(), || {
        tracing::info!(target: BACKEND, "a line");
    });
    let email_opener = Arc::new(FakeEmailOpener::default());
    let uc = use_case(folder.path(), &email_opener);
    let greek = request(&"ω".repeat(900));

    assert_eq!(
        uc.send(&greek, EmailPlace::Gmail).await,
        Err(ProblemReportError::NotOpened)
    );
    assert_eq!(email_opener.times_opened(), 0);
    let copied = uc.message(&greek).await.expect("message");
    assert!(copied.starts_with(&greek.text));
    assert!(!copied.contains("a line"));
}

// REP-S7, REP-013 — without a log, the report says so and still leaves.
#[tokio::test]
async fn rep_s7_a_report_leaves_without_the_log() {
    let folder = tempfile::tempdir().expect("folder");
    let email_opener = Arc::new(FakeEmailOpener::default());
    let uc = use_case(folder.path(), &email_opener);

    let report = uc.report(&request("text")).await;
    uc.send(&request("text"), EmailPlace::Gmail)
        .await
        .expect("sent");

    assert!(!report.has_log && report.log_lines.is_empty());
    let body = read_email(&email_opener.opened.lock().unwrap()[0]).2;
    assert!(body.ends_with("\r\n\r\nThe log could not be read."));

    // A log that only says what is on screen holds nothing to report.
    logged(folder.path(), || {
        tracing::info!(target: crate::core::logger::FRONTEND, "[Page] mounted");
    });
    assert!(!uc.report(&request("text")).await.has_log);
}

// REP-014, REP-033 — shown before midnight and sent after it, the lines are those shown.
#[tokio::test]
async fn rep_033_the_lines_shown_before_midnight_are_those_sent() {
    let folder = tempfile::tempdir().expect("folder");
    let written = chrono::Local::now() - Duration::days(1);
    std::fs::write(
        folder.path().join("lines.jsonl"),
        format!(
            r#"{{"at":"{}","level":"INFO","target":"{BACKEND}","text":"a line","values":[]}}"#,
            written.to_rfc3339()
        ),
    )
    .expect("written");
    let uc = use_case(folder.path(), &Arc::new(FakeEmailOpener::default()));

    let sent = uc
        .report(&ReportRequest {
            as_of: Some(written.to_utc()),
            ..request("text")
        })
        .await;

    assert_eq!(
        sent.log_lines,
        [format!("{}  INFO  a line", written.format("%H:%M:%S"))]
    );
}

// REP-034 — the computer could not open it: told, and the message can still be copied.
#[tokio::test]
async fn rep_034_an_email_not_opened_is_told() {
    let folder = tempfile::tempdir().expect("folder");
    let email_opener = Arc::new(FakeEmailOpener {
        missing: true,
        ..FakeEmailOpener::default()
    });
    let uc = use_case(folder.path(), &email_opener);

    assert_eq!(
        uc.send(&request("text"), EmailPlace::Gmail).await,
        Err(ProblemReportError::NotOpened)
    );
    assert!(uc.message(&request("text")).await.is_ok());
}

// UPD-030 — a build of no channel is named by its version alone.
#[test]
fn a_build_of_no_channel_is_its_version() {
    assert_eq!(build_name("1.0.0", None), "Folioneer 1.0.0");
    assert!(!system_name().is_empty());
}

fn about_an_update() -> Vec<String> {
    vec![
        "Update: from 0.30.0 to 0.31.0".to_string(),
        "Error: MigrationFailed".to_string(),
    ]
}

// REP-S12, REP-016, REP-019 — what happened to an update goes without a text, and unmasked.
#[tokio::test]
async fn rep_s12_an_update_is_reported_without_a_word() {
    let folder = tempfile::tempdir().expect("folder");
    let email_opener = Arc::new(FakeEmailOpener::default());
    let uc = use_case(folder.path(), &email_opener);
    let mut request = request("  ");
    assert_eq!(
        uc.message(&request).await,
        Err(ProblemReportError::EmptyText)
    );
    request.update_failure = about_an_update();

    let message = uc.message(&request).await.expect("a message");

    assert_eq!(
        message,
        "Folioneer 0.29.0 Alpha · Windows 11\nUpdate: from 0.30.0 to 0.31.0\nError: MigrationFailed\n\nThe log could not be read."
    );
    uc.send(&request, EmailPlace::EmailProgram)
        .await
        .expect("opened");
    let opened = email_opener.opened.lock().unwrap()[0].clone();
    assert_eq!(read_email(&opened).2, message.replace('\n', "\r\n"));
}

// REP-031 — the log gives way to a long text, what happened to an update does not.
#[tokio::test]
async fn rep_031_what_happened_to_an_update_is_never_left_out() {
    let folder = tempfile::tempdir().expect("folder");
    logged(folder.path(), || {
        for _ in 0..10 {
            tracing::info!(target: BACKEND, "a line of the log, long enough to take room in the email");
        }
    });
    let uc = use_case(folder.path(), &Arc::new(FakeEmailOpener::default()));
    let mut request = request(&"a".repeat(LONGEST_TEXT));
    let lines = uc.report(&request).await.log_lines.len();
    request.update_failure = about_an_update();

    let message = uc.message(&request).await.expect("a message");

    assert!(message.contains("Update: from 0.30.0 to 0.31.0\nError: MigrationFailed"));
    assert!(uc.report(&request).await.log_lines.len() < lines);
}

// REP-S15, REP-017 — sent with what stopped the opening and the latest lines of the log: the
// report asks nothing of the portfolio.
#[tokio::test]
async fn rep_s15_a_portfolio_that_does_not_open_is_reported() {
    let folder = tempfile::tempdir().expect("folder");
    logged(folder.path(), || {
        tracing::error!(target: BACKEND, "Database initialization failed");
    });
    let email_opener = Arc::new(FakeEmailOpener::default());
    let uc = use_case(folder.path(), &email_opener);
    let mut request = request("");
    request.update_failure = vec!["Failed step: opening of the portfolio".to_string()];

    uc.send(&request, EmailPlace::EmailProgram)
        .await
        .expect("opened");

    let opened = email_opener.opened.lock().unwrap()[0].clone();
    let body = read_email(&opened).2;
    assert!(
        body.contains("Failed step: opening of the portfolio"),
        "{body}"
    );
    assert!(body.contains("Database initialization failed"), "{body}");
}
