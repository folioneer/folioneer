//! Reading a command line (CLI-010): the command, its options and their values, in
//! micro-units (TRX-024). Anything wrong is a usage error (CLI-022).

use crate::context::account::AmountPaid;
use crate::context::asset::{AssetClass, AssetCreationDefaults, AssetKind, NamedAsset};
use crate::shared::domain::iso_date::parse_iso_date;
use crate::shared::domain::quantity::{stored_non_cash_quantity, FigureTextError};
use crate::use_cases::transaction::cash::{Cash, CashAmount};
use jiff::civil::Date;

use crate::context::asset::PriceAt;
use crate::use_cases::transaction::shared::decimal_to_micro;

use crate::use_cases::transaction::income::DividendAmount;
use crate::use_cases::transaction::trade::{Target, Trade, TradeAmount, TradeAsked};

use super::help::{closest, commands, HelpTopic};

/// A command that lists what the others can name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Listed {
    /// The accounts (CLI-018).
    Accounts,
    /// The assets a command can name (CLI-019), archived ones too when asked.
    Assets { archived: bool },
}

/// A command that writes: refused while the window is open (CLI-030).
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Writing {
    /// Record an opening balance, a purchase or a sale.
    Record(TradeAsked),
    /// Move cash into or out of an account (CLI-027).
    Cash(CashAmount, Cash),
    /// Record a dividend of a held asset (`command-line.md § holding dividend`).
    Dividend(DividendAmount),
    /// Add an asset (CLI-026).
    AddAsset(NamedAsset),
    /// Record the price of an asset at a date (CLI-029).
    Price(PriceAt),
}

/// A command the user asked for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) enum Command {
    /// Record a transaction or add an asset.
    Write(Writing),
    /// List accounts or assets; reads only.
    List(Listed),
}

/// What the command line asks for.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) enum Invocation {
    /// Run a command, printing text or JSON.
    Run { command: Command, json: bool },
    /// Print a page of help.
    Help(HelpTopic),
}

/// A command line that cannot be run: the reason, and the page of help to point at.
#[derive(Debug, Clone, PartialEq, Eq)]
pub(super) struct UsageError {
    /// What is wrong, with the closest name when one was mistyped (CLI-025).
    pub message: String,
    /// The page that says how to type it (CLI-024).
    pub topic: HelpTopic,
}

/// Why a command line cannot be run.
struct Reason(String);

/// CLI-010 — reads the arguments after the program name.
pub(super) fn parse(args: &[String]) -> Result<Invocation, UsageError> {
    let words: Vec<&str> = args
        .iter()
        .map(String::as_str)
        .filter(|arg| !is_help(arg))
        .collect();
    let topic = HelpTopic::of(words.first().copied(), words.get(1).copied());
    if args.iter().any(|arg| is_help(arg)) {
        return Ok(Invocation::Help(topic));
    }
    read(args).map_err(|Reason(message)| UsageError { message, topic })
}

fn is_help(argument: &str) -> bool {
    argument == "--help" || argument == "-h"
}

/// `unknown <what> "<typed>"`, with the closest of `candidates` when it is a typing mistake
/// (CLI-025). What was typed is echoed with its control characters escaped.
fn unknown(what: &str, typed: &str, candidates: &[&str]) -> Reason {
    let echoed = typed.escape_debug();
    Reason(match closest(typed, candidates) {
        Some(meant) => format!("unknown {what} \"{echoed}\". Did you mean \"{meant}\"?"),
        None => format!("unknown {what} \"{echoed}\""),
    })
}

#[expect(clippy::too_many_lines, reason = "one match: a branch per command")]
fn read(args: &[String]) -> Result<Invocation, Reason> {
    let (group, verb, rest) = match args {
        [group, verb, rest @ ..] => (group.as_str(), verb.as_str(), rest),
        [group] if group != "holding" => return Err(unknown("command", group, &commands())),
        _ => return Err(Reason("a command is missing".to_string())),
    };
    let command = format!("{group} {verb}");
    match command.as_str() {
        "account list" => {
            let (_, json) = flags(rest, &[])?;
            return Ok(Invocation::Run {
                command: Command::List(Listed::Accounts),
                json,
            });
        }
        "asset list" => {
            let (given, json) = flags(rest, &["--archived"])?;
            return Ok(Invocation::Run {
                command: Command::List(Listed::Assets {
                    archived: given.contains(&"--archived"),
                }),
                json,
            });
        }
        _ => {}
    }
    let allowed: &[&str] = match command.as_str() {
        "holding open" => &[
            "--account",
            "--asset",
            "--quantity",
            "--total-cost",
            "--rate",
            "--date",
        ],
        "holding buy" | "holding sell" => &[
            "--account",
            "--asset",
            "--quantity",
            "--price",
            "--total",
            "--fees",
            "--rate",
            "--date",
            "--note",
        ],
        "account deposit" | "account withdraw" => &["--account", "--amount", "--date", "--note"],
        "holding dividend" => &[
            "--account",
            "--asset",
            "--amount",
            "--currency",
            "--rate",
            "--date",
            "--note",
        ],
        "asset price" => &["--asset", "--price", "--date"],
        "asset add" => &[
            "--name",
            "--reference",
            "--kind",
            "--class",
            "--currency",
            "--isin",
            "--exchange",
            "--risk",
        ],
        _ => return Err(unknown("command", &command, &commands())),
    };
    let mut options = Options::default();
    let mut json = false;
    let mut index = 0;
    while let Some(name) = rest.get(index).map(String::as_str) {
        if name == "--json" {
            json = true;
            index += 1;
            continue;
        }
        if !allowed.contains(&name) {
            let known: Vec<&str> = allowed
                .iter()
                .copied()
                .chain(["--json", "--help"])
                .collect();
            return Err(unknown("option", name, &known));
        }
        let Some(value) = rest.get(index + 1) else {
            return Err(Reason(format!("{name} needs a value")));
        };
        if options.values.iter().any(|(seen, _)| seen == name) {
            return Err(Reason(format!("{name} is given twice")));
        }
        options.values.push((name.to_string(), value.clone()));
        index += 2;
    }
    if command == "asset add" {
        return Ok(Invocation::Run {
            command: Command::Write(Writing::AddAsset(NamedAsset {
                name: options.stated("--name")?,
                reference: options.stated("--reference")?,
                kind: options.kind()?,
                class: options.class(options.kind()?)?,
                currency: options.stated("--currency")?,
                isin: options.get("--isin").map(str::to_string),
                exchange_code: options.get("--exchange").map(str::to_string),
                risk_level: options.risk()?,
                interest_bearing: false,
            })),
            json,
        });
    }
    if command == "asset price" {
        return Ok(Invocation::Run {
            command: Command::Write(Writing::Price(PriceAt {
                asset: options.text("--asset")?,
                date: options.date()?,
                price: options.amount("--price")?,
            })),
            json,
        });
    }
    // CLI-027 / `command-line.md § holding dividend` — cash and a dividend have an amount and no quantity.
    let writing = match command.as_str() {
        "account deposit" | "account withdraw" => {
            let cash = CashAmount {
                account: options.text("--account")?,
                date: options.date()?,
                amount: options.amount("--amount")?,
                note: options.get("--note").map(str::to_string),
            };
            let way = if verb == "deposit" {
                Cash::PaidIn
            } else {
                Cash::TakenOut
            };
            Some(Writing::Cash(cash, way))
        }
        "holding dividend" => Some(Writing::Dividend(DividendAmount {
            account: options.text("--account")?,
            asset: options.text("--asset")?,
            date: options.date()?,
            paid: AmountPaid::new(
                options.amount("--amount")?,
                options.get("--currency").map(str::to_uppercase),
                options.rate()?,
            ),
            note: options.get("--note").map(str::to_string),
        })),
        _ => None,
    };
    if let Some(writing) = writing {
        return Ok(Invocation::Run {
            command: Command::Write(writing),
            json,
        });
    }
    let target = Target {
        account: options.text("--account")?,
        asset: options.text("--asset")?,
        date: options.date()?,
        quantity: options.quantity("--quantity")?,
    };
    let command = match verb {
        "open" => TradeAsked::Open {
            target,
            total_cost: options.amount("--total-cost")?,
            rate: options.rate()?,
        },
        _ => {
            let amount = match (options.get("--price"), options.get("--total")) {
                (Some(_), None) => TradeAmount::Price(options.amount("--price")?),
                (None, Some(_)) => TradeAmount::Total(options.amount("--total")?),
                _ => return Err(Reason("give either --price or --total".to_string())),
            };
            let trade = Trade {
                target,
                amount,
                fees: options.amount_or("--fees", 0)?,
                rate: options.rate()?,
                note: options.get("--note").map(str::to_string),
            };
            if verb == "buy" {
                TradeAsked::Buy(trade)
            } else {
                TradeAsked::Sell(trade)
            }
        }
    };
    Ok(Invocation::Run {
        command: Command::Write(Writing::Record(command)),
        json,
    })
}

/// Reads the options of a command that takes no value: which of `allowed` were given, and
/// whether `--json` was.
fn flags<'a>(rest: &[String], allowed: &[&'a str]) -> Result<(Vec<&'a str>, bool), Reason> {
    let mut given = Vec::new();
    let mut json = false;
    for name in rest.iter().map(String::as_str) {
        if name == "--json" {
            json = true;
        } else if let Some(flag) = allowed.iter().find(|flag| **flag == name) {
            given.push(*flag);
        } else {
            let known: Vec<&str> = allowed
                .iter()
                .copied()
                .chain(["--json", "--help"])
                .collect();
            return Err(unknown("option", name, &known));
        }
    }
    Ok((given, json))
}

#[derive(Default)]
struct Options {
    values: Vec<(String, String)>,
}

impl Options {
    fn get(&self, name: &str) -> Option<&str> {
        self.values
            .iter()
            .find(|(seen, _)| seen == name)
            .map(|(_, value)| value.as_str())
    }

    /// CLI-026 — a text the option must state; whether it may be empty is the core's to judge.
    fn stated(&self, name: &str) -> Result<String, Reason> {
        self.get(name)
            .map(|value| value.trim().to_string())
            .ok_or_else(|| Reason(format!("{name} is missing")))
    }

    fn text(&self, name: &str) -> Result<String, Reason> {
        match self.get(name).map(str::trim) {
            Some(value) if !value.is_empty() => Ok(value.to_string()),
            _ => Err(Reason(format!("{name} is missing"))),
        }
    }

    fn amount(&self, name: &str) -> Result<i64, Reason> {
        let value = self
            .get(name)
            .ok_or_else(|| Reason(format!("{name} is missing")))?;
        // CLI-015 — a comma is never read: the decimals are written after a dot, whatever
        // the system's language. The figure so written is shown only when it is one.
        decimal_to_micro(value).ok_or_else(|| {
            let hint = comma_hint(value).unwrap_or_default();
            Reason(format!("{name} is not a decimal number: \"{value}\"{hint}"))
        })
    }

    /// CLI-015 — a quantity of a non-cash asset, up to eight decimals, as stored. One past
    /// what storage holds reaches the core at its limit, which refuses it (TRX-024C).
    fn quantity(&self, name: &str) -> Result<i64, Reason> {
        let value = self
            .get(name)
            .ok_or_else(|| Reason(format!("{name} is missing")))?;
        match stored_non_cash_quantity(value) {
            Ok(read) => Ok(read),
            Err(FigureTextError::TooLarge) => Ok(i64::MAX),
            Err(FigureTextError::NotAFigure) => {
                let hint = quantity_comma_hint(value).unwrap_or_default();
                Err(Reason(format!(
                    "{name} is not a decimal number: \"{value}\"{hint}"
                )))
            }
        }
    }

    fn amount_or(&self, name: &str, default: i64) -> Result<i64, Reason> {
        match self.get(name) {
            Some(_) => self.amount(name),
            None => Ok(default),
        }
    }

    /// TRX-014 — `--rate` as given: the core says when one is missing.
    fn rate(&self) -> Result<Option<i64>, Reason> {
        self.get("--rate")
            .map(|_| self.amount("--rate"))
            .transpose()
    }

    /// CLI-026 — `--kind` as one of the kinds the core lets a user add an asset of, case
    /// ignored.
    fn kind(&self) -> Result<Option<AssetKind>, Reason> {
        let Some(typed) = self.get("--kind") else {
            return Ok(None);
        };
        let kinds: Vec<AssetKind> = AssetCreationDefaults::current()
            .kinds
            .into_iter()
            .map(|form| form.kind)
            .collect();
        kinds
            .iter()
            .find(|kind| kind.to_string().eq_ignore_ascii_case(typed))
            .copied()
            .map(Some)
            .ok_or_else(|| {
                let names: Vec<String> = kinds.iter().map(ToString::to_string).collect();
                Reason(format!(
                    "--kind is not one of {}: \"{}\"",
                    names.join(", "),
                    typed.escape_debug()
                ))
            })
    }

    /// CLI-026 — `--class` as one of the classes the core lets a user add an asset in, case
    /// ignored; left out, it is the class the core preselects for `kind` (AST-037).
    fn class(&self, kind: Option<AssetKind>) -> Result<AssetClass, Reason> {
        if self.get("--class").is_none() {
            if let Some(class) = kind.and_then(AssetCreationDefaults::class_of) {
                return Ok(class);
            }
        }
        let typed = self.text("--class")?;
        let addable = AssetClass::user_addable();
        addable
            .iter()
            .find(|class| class.to_string().eq_ignore_ascii_case(&typed))
            .cloned()
            .ok_or_else(|| {
                let names: Vec<String> = addable.iter().map(ToString::to_string).collect();
                Reason(format!(
                    "--class is not one of {}: \"{}\"",
                    names.join(", "),
                    typed.escape_debug()
                ))
            })
    }

    /// `--risk` as a whole number; its range is the core's to judge (CLI-012).
    fn risk(&self) -> Result<Option<u8>, Reason> {
        self.get("--risk")
            .map(|value| {
                value.trim().parse::<u8>().map_err(|_| {
                    Reason(format!(
                        "--risk is not a whole number: \"{}\"",
                        value.escape_debug()
                    ))
                })
            })
            .transpose()
    }

    fn date(&self) -> Result<Option<Date>, Reason> {
        match self.get("--date") {
            None => Ok(None),
            Some(value) => parse_iso_date(value)
                .map(Some)
                .ok_or_else(|| Reason(format!("--date is not a date as YYYY-MM-DD: \"{value}\""))),
        }
    }
}

/// CLI-015 — what to write in place of a figure typed with a comma, when replacing the comma
/// by a dot makes it a decimal; `None` for anything else ("1,234.5", "1,2,3", "abc").
fn comma_hint(value: &str) -> Option<String> {
    let dotted = value.replace(',', ".");
    (value.contains(',') && decimal_to_micro(&dotted).is_some())
        .then(|| format!(" — write the decimals after a dot: {dotted}"))
}

/// CLI-015 — the same for a quantity, which carries eight decimals (TRX-024).
fn quantity_comma_hint(value: &str) -> Option<String> {
    let dotted = value.replace(',', ".");
    (value.contains(',') && stored_non_cash_quantity(&dotted).is_ok())
        .then(|| format!(" — write the decimals after a dot: {dotted}"))
}

#[cfg(test)]
#[path = "args_tests.rs"]
mod tests;
