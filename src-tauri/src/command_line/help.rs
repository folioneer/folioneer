//! What the command line prints about itself (CLI-016, CLI-023 to CLI-025): the overview, one page
//! per command, the hint after a mistake and the closest name to a mistyped one.

/// A page of help.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(super) enum HelpTopic {
    /// The commands, with examples.
    Overview,
    /// `holding open`.
    Open,
    /// `holding buy`.
    Buy,
    /// `holding sell`.
    Sell,
    /// `holding dividend`.
    Dividend,
    /// `account deposit`.
    Deposit,
    /// `account withdraw`.
    Withdraw,
    /// `account list`.
    AccountList,
    /// `asset list`.
    AssetList,
    /// `asset add`.
    AssetAdd,
    /// `asset price`.
    AssetPrice,
}

/// Every command, as typed after the program name, with its page — in the overview's order.
const PAGES: [(&str, HelpTopic); 10] = [
    ("holding open", HelpTopic::Open),
    ("holding buy", HelpTopic::Buy),
    ("holding sell", HelpTopic::Sell),
    ("holding dividend", HelpTopic::Dividend),
    ("account deposit", HelpTopic::Deposit),
    ("account withdraw", HelpTopic::Withdraw),
    ("account list", HelpTopic::AccountList),
    ("asset list", HelpTopic::AssetList),
    ("asset add", HelpTopic::AssetAdd),
    ("asset price", HelpTopic::AssetPrice),
];

const RECORDING_EXIT_CODES: &str = "Exit codes: 0 recorded, 1 refused, 2 wrong usage.";
const LISTING_EXIT_CODES: &str = "Exit codes: 0 listed, 1 refused, 2 wrong usage.";
const EXIT_CODES: &str = "Exit codes: 0 recorded or listed, 1 refused, 2 wrong usage.";

/// The commands, as typed after the program name.
pub(super) fn commands() -> Vec<&'static str> {
    PAGES.iter().map(|(command, _)| *command).collect()
}

impl HelpTopic {
    /// The page of a command as typed, or the overview when it names none.
    pub(super) fn of(group: Option<&str>, verb: Option<&str>) -> Self {
        let typed = format!("{} {}", group.unwrap_or(""), verb.unwrap_or(""));
        PAGES
            .iter()
            .find(|(command, _)| *command == typed)
            .map_or(Self::Overview, |(_, topic)| *topic)
    }

    /// What to type to read this page.
    pub(super) fn invocation(self, program: &str) -> String {
        match PAGES.iter().find(|(_, topic)| *topic == self) {
            Some((command, _)) => format!("{program} {command} --help"),
            None => format!("{program} --help"),
        }
    }
}

/// CLI-016 — the page of help for `topic`, naming the program as the user types it.
#[expect(clippy::too_many_lines, reason = "one match: a text per topic")]
pub(super) fn help(program: &str, topic: HelpTopic) -> String {
    match topic {
        HelpTopic::Overview => overview(program),
        HelpTopic::Open => page(
            program,
            "holding open",
            "Add an asset you already hold to an account, as an opening balance.",
            &[
                "--account <name> --asset <name> --quantity <n>",
                "--total-cost <amount> [options]",
            ],
            &[
                ("--account <name>", "Account name"),
                ("--asset <name>", "Asset name, reference, ISIN or REF@EXCHANGE"),
                ("--quantity <n>", "Quantity held"),
                ("--total-cost <amount>", "What the position cost in total"),
            ],
            &[RATE, ("--date <YYYY-MM-DD>", "Date", Some("today"))],
            "--account PEA --asset \"Air Liquide\" --quantity 10 --total-cost 1520",
        ),
        HelpTopic::Buy => page(
            program,
            "holding buy",
            "Record a purchase of an asset in an account.",
            &[
                "--account <name> --asset <name> --quantity <n>",
                "(--price <amount> | --total <amount>) [options]",
            ],
            &[
                ("--account <name>", "Account name"),
                ("--asset <name>", "Asset name, reference, ISIN or REF@EXCHANGE"),
                ("--quantity <n>", "Quantity bought"),
                ("--price <amount>", "Unit price"),
                (
                    "--total <amount>",
                    "or, in place of --price: total paid, fees included",
                ),
            ],
            &TRADE_OPTIONS,
            "--account PEA --asset ASML --quantity 1 --price 1236.50",
        ),
        HelpTopic::Sell => page(
            program,
            "holding sell",
            "Record a sale of an asset in an account.",
            &[
                "--account <name> --asset <name> --quantity <n>",
                "(--price <amount> | --total <amount>) [options]",
            ],
            &[
                ("--account <name>", "Account name"),
                ("--asset <name>", "Asset name, reference, ISIN or REF@EXCHANGE"),
                ("--quantity <n>", "Quantity sold"),
                ("--price <amount>", "Unit price"),
                (
                    "--total <amount>",
                    "or, in place of --price: total received, fees deducted",
                ),
            ],
            &TRADE_OPTIONS,
            "--account PEA --asset ASML --quantity 1 --total 1300",
        ),
        HelpTopic::AssetPrice => page(
            program,
            "asset price",
            "Record the price of an asset on a date.",
            &["--asset <name> --price <amount> [options]"],
            &[
                ("--asset <name>", "Asset name, reference, ISIN or REF@EXCHANGE"),
                ("--price <amount>", "Price of one unit, in the asset's currency"),
            ],
            &[("--date <YYYY-MM-DD>", "Date", Some("today"))],
            "--asset CW8 --price 512.30 --date 2025-12-31",
        ),
        HelpTopic::Dividend => page(
            program,
            "holding dividend",
            "Record a dividend an asset held in an account paid.",
            &["--account <name> --asset <name> --amount <amount> [options]"],
            &[
                ("--account <name>", "Account name"),
                ("--asset <name>", "Asset name, reference, ISIN or REF@EXCHANGE"),
                ("--amount <amount>", "Total net amount received"),
            ],
            &[
                DIVIDEND_CURRENCY,
                DIVIDEND_RATE,
                ("--date <YYYY-MM-DD>", "Date", Some("today")),
                ("--note <text>", "Note", None),
            ],
            "--account PEA --asset \"Air Liquide\" --amount 31.90",
        ),
        HelpTopic::Deposit => page(
            program,
            "account deposit",
            "Record cash paid into an account.",
            &["--account <name> --amount <amount> [options]"],
            &[
                ("--account <name>", "Account name"),
                ("--amount <amount>", "Amount, in the account's currency"),
            ],
            &CASH_OPTIONS,
            "--account PEA --amount 1500",
        ),
        HelpTopic::Withdraw => page(
            program,
            "account withdraw",
            "Record cash taken out of an account.",
            &["--account <name> --amount <amount> [options]"],
            &[
                ("--account <name>", "Account name"),
                ("--amount <amount>", "Amount, in the account's currency"),
            ],
            &CASH_OPTIONS,
            "--account PEA --amount 200 --date 2019-12-31",
        ),
        HelpTopic::AccountList => page(
            program,
            "account list",
            "List the accounts: the names --account takes, with their currency.",
            &["[options]"],
            &[],
            &[],
            "",
        ),
        HelpTopic::AssetAdd => page(
            program,
            "asset add",
            "Add an asset, so that a holding of it can be recorded.",
            &[
                "--name <name> --reference <ref> --currency <code>",
                "(--kind <kind> | --class <class>) [options]",
            ],
            &[
                ("--name <name>", "Asset name"),
                ("--reference <ref>", "Ticker or reference"),
                (
                    "--currency <code>",
                    "Currency it is quoted in (EUR, USD, ...)",
                ),
                (
                    "--kind <kind>",
                    "Listed (needs --isin), Crypto or Custom; decided from the class and the ISIN when left out",
                ),
                (
                    "--class <class>",
                    "RealEstate, Stocks, Bonds, ETF, ETP, MutualFunds, DigitalAsset or Derivatives; its kind's when left out",
                ),
            ],
            &[
                ("--isin <isin>", "ISIN", None),
                (
                    "--exchange <code>",
                    "Exchange, by its MIC code (XPAR, XNAS, ...)",
                    None,
                ),
                ("--risk <1-5>", "Risk level", Some("its class's")),
                ("--category <name>", "Category", Some("none")),
            ],
            "--name \"ASML Holding\" --reference ASML --class Stocks --currency EUR",
        ),
        HelpTopic::AssetList => page(
            program,
            "asset list",
            "List the assets: the names and references --asset takes.",
            &["[options]"],
            &[],
            &[("--archived", "Include archived assets", None)],
            "--archived",
        ),
    }
}

/// TRX-014 / CLI-014 — a rate has no default between two currencies.
const RATE: (&str, &str, Option<&str>) = (
    "--rate <rate>",
    "Exchange rate, needed when the asset is in another currency",
    None,
);

/// DIV-029 — a dividend is in the asset's currency or in the account's.
const DIVIDEND_CURRENCY: (&str, &str, Option<&str>) = (
    "--currency <code>",
    "Currency of the amount, needed when the asset and the account differ: one of the two",
    None,
);

/// DIV-029 — an amount in the account's currency takes no rate.
const DIVIDEND_RATE: (&str, &str, Option<&str>) = (
    "--rate <rate>",
    "Exchange rate, needed for an amount in another currency than the account's; none otherwise",
    None,
);

const TRADE_OPTIONS: [(&str, &str, Option<&str>); 4] = [
    ("--fees <amount>", "Fees", Some("0")),
    RATE,
    ("--date <YYYY-MM-DD>", "Date", Some("today")),
    ("--note <text>", "Note", None),
];

const CASH_OPTIONS: [(&str, &str, Option<&str>); 2] = [
    ("--date <YYYY-MM-DD>", "Date", Some("today")),
    ("--note <text>", "Note", None),
];

fn overview(program: &str) -> String {
    format!(
        "\
Record holdings in your Folioneer portfolio from a terminal.

Usage: {program} <command> [options]

Commands:
  holding open       Add an asset you already hold to an account (opening balance)
  holding buy        Record a purchase
  holding sell       Record a sale
  holding dividend   Record a dividend
  account deposit    Record cash paid into an account
  account withdraw   Record cash taken out of an account
  account list       List the accounts
  asset list         List the assets
  asset add          Add an asset
  asset price        Record the price of an asset on a date

Examples:
  {program} holding buy  --account PEA --asset ASML --quantity 1 --price 1236.50
  {program} holding open --account PEA --asset \"Air Liquide\" --quantity 10 --total-cost 1520
  {program} holding sell --account PEA --asset ASML --quantity 1 --total 1300 --json
  {program} asset list

Amounts and quantities are decimals with a dot; dates are YYYY-MM-DD.
Run '{program} <command> --help' for a command's options.
Close the Folioneer window before recording.
{EXIT_CODES}"
    )
}

/// One command's page: what it does, its usage on aligned lines, one option per line with
/// its default, an example and the exit codes. A command without required options — a
/// list — has no such section and exits 0 when it listed.
fn page(
    program: &str,
    command: &str,
    summary: &str,
    usage: &[&str],
    required: &[(&str, &str)],
    optional: &[(&str, &str, Option<&str>)],
    example: &str,
) -> String {
    const ALWAYS: [(&str, &str, Option<&str>); 2] = [
        ("--json", "Print the result as JSON", None),
        ("-h, --help", "Show this help", None),
    ];
    let lead = format!("Usage: {program} {command} ");
    let usage = usage.join(&format!("\n{}", " ".repeat(lead.len())));
    let optional: Vec<&(&str, &str, Option<&str>)> = optional.iter().chain(&ALWAYS).collect();
    let name_width = required
        .iter()
        .map(|(name, _)| name.len())
        .chain(optional.iter().map(|(name, ..)| name.len()))
        .max()
        .unwrap_or(0);
    let text_width = optional
        .iter()
        .filter(|(.., default)| default.is_some())
        .map(|(_, text, _)| text.len())
        .max()
        .unwrap_or(0);
    let exit_codes = if required.is_empty() {
        LISTING_EXIT_CODES
    } else {
        RECORDING_EXIT_CODES
    };
    let required: String = required
        .iter()
        .map(|(name, text)| format!("  {name:<name_width$}   {text}\n"))
        .collect();
    let required = if required.is_empty() {
        String::new()
    } else {
        format!("Required:\n{required}\n")
    };
    let example = format!("{program} {command} {example}");
    let example = example.trim_end();
    let optional: String = optional
        .iter()
        .map(|(name, text, default)| match default {
            Some(default) => {
                format!("  {name:<name_width$}   {text:<text_width$}   [default: {default}]\n")
            }
            None => format!("  {name:<name_width$}   {text}\n"),
        })
        .collect();
    format!(
        "\
{summary}

{lead}{usage}

{required}Options:
{optional}
Example:
  {example}

{exit_codes}"
    )
}

/// CLI-025 — the candidate closest to what was typed, when it is close enough to be a
/// typing mistake: at most two letters apart, and fewer than the letters typed.
pub(super) fn closest<'a>(typed: &str, candidates: &[&'a str]) -> Option<&'a str> {
    candidates
        .iter()
        .map(|candidate| (distance(typed, candidate), *candidate))
        .filter(|(distance, _)| *distance <= 2 && *distance < typed.chars().count())
        .min_by_key(|(distance, _)| *distance)
        .map(|(_, candidate)| candidate)
}

/// The number of letters to add, remove or replace to turn one text into the other.
fn distance(from: &str, to: &str) -> usize {
    let to: Vec<char> = to.chars().collect();
    let mut row: Vec<usize> = (0..=to.len()).collect();
    for (typed, letter) in from.chars().enumerate() {
        let mut next = vec![typed + 1];
        for (pair, other) in row.windows(2).zip(&to) {
            if let [diagonal, above] = pair {
                let left = next.last().copied().unwrap_or(0);
                let replaced = diagonal + usize::from(letter != *other);
                next.push(replaced.min(above + 1).min(left + 1));
            }
        }
        row = next;
    }
    row.last().copied().unwrap_or(0)
}

#[cfg(test)]
#[path = "help_tests.rs"]
mod tests;
