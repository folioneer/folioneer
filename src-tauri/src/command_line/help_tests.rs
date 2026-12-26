//! The command line's help pages (CLI-016, CLI-023).

use super::*;

// CLI-016 — the overview: a description, the commands with one line each, examples,
// and where to read a command's options. The program is named as the user types it.
#[test]
fn cli_016_the_overview_lists_the_commands_with_examples() {
    let text = help("folioneer-cli", HelpTopic::Overview);

    assert!(text.starts_with("Record holdings in your Folioneer portfolio from a terminal.\n"));
    assert!(text.contains("\nUsage: folioneer-cli <command> [options]\n"));
    for command in commands() {
        assert!(text.contains(&format!("\n  {command}  ")), "{command}");
    }
    assert_eq!(text.matches("\n  folioneer-cli holding ").count(), 3);
    assert!(text.contains("\n  folioneer-cli asset list\n"));
    assert!(text.contains("Run 'folioneer-cli <command> --help' for a command's options."));
    assert!(text.ends_with(EXIT_CODES));
}

// CLI-016 / CLI-023 — the overview shows a few examples; the example of every command
// is on that command's own page.
#[test]
fn cli_016_every_command_has_a_page_with_its_example() {
    for command in commands() {
        let (group, verb) = command.split_once(' ').expect("a group and a verb");
        let page = help("folioneer", HelpTopic::of(Some(group), Some(verb)));
        let example = page
            .split_once("\nExample:\n  ")
            .and_then(|(_, rest)| rest.lines().next())
            .unwrap_or_default();
        assert!(
            example == format!("folioneer {command}")
                || example.starts_with(&format!("folioneer {command} ")),
            "{command}:\n{page}"
        );
    }
}

// CLI-023 — a command's page shows that command only: its usage, one option per line,
// aligned, with its default, then an example.
#[test]
fn cli_023_a_command_page_shows_one_option_per_line_with_its_default() {
    assert_eq!(
        help("folioneer", HelpTopic::Buy),
        "\
Record a purchase of an asset in an account.

Usage: folioneer holding buy --account <name> --asset <name> --quantity <n>
                             (--price <amount> | --total <amount>) [options]

Required:
  --account <name>      Account name
  --asset <name>        Asset name, reference, ISIN or REF@EXCHANGE
  --quantity <n>        Quantity bought
  --price <amount>      Unit price
  --total <amount>      or, in place of --price: total paid, fees included

Options:
  --fees <amount>       Fees   [default: 0]
  --rate <rate>         Exchange rate, needed when the asset is in another currency
  --date <YYYY-MM-DD>   Date   [default: today]
  --note <text>         Note
  --json                Print the result as JSON
  -h, --help            Show this help

Example:
  folioneer holding buy --account PEA --asset ASML --quantity 1 --price 1236.50

Exit codes: 0 recorded, 1 refused, 2 wrong usage."
    );
}

// CLI-027 / `command-line.md § holding dividend` — a deposit, a withdrawal and a dividend have their pages: an
// amount, no quantity.
#[test]
fn cli_027_cash_and_a_dividend_have_their_own_pages() {
    assert_eq!(
        help("folioneer", HelpTopic::Deposit),
        "\
Record cash paid into an account.

Usage: folioneer account deposit --account <name> --amount <amount> [options]

Required:
  --account <name>      Account name
  --amount <amount>     Amount, in the account's currency

Options:
  --date <YYYY-MM-DD>   Date   [default: today]
  --note <text>         Note
  --json                Print the result as JSON
  -h, --help            Show this help

Example:
  folioneer account deposit --account PEA --amount 1500

Exit codes: 0 recorded, 1 refused, 2 wrong usage."
    );
    let withdraw = help("folioneer", HelpTopic::Withdraw);
    assert!(withdraw.starts_with("Record cash taken out of an account.\n"));
    assert!(!withdraw.contains("--asset"));
    let dividend = help("folioneer", HelpTopic::Dividend);
    assert!(dividend.contains("\n  --amount <amount>     Total net amount received\n"));
    assert!(dividend.contains("\n  --rate <rate>         Exchange rate, needed for an amount in another currency than the account's; none otherwise\n"));
    assert!(dividend.contains("\n  --currency <code>     Currency of the amount, needed when the asset and the account differ: one of the two\n"));
    assert!(!dividend.contains("--quantity"));
    assert_eq!(
        HelpTopic::of(Some("account"), Some("withdraw")),
        HelpTopic::Withdraw
    );
    let price = help("folioneer", HelpTopic::AssetPrice);
    assert!(price.starts_with("Record the price of an asset on a date.\n"));
    assert!(
        price.contains("\n  --price <amount>      Price of one unit, in the asset's currency\n")
    );
    assert!(!price.contains("--account"));
    let overview = help("folioneer", HelpTopic::Overview);
    for line in [
        "\n  asset price        Record the price of an asset on a date\n",
        "\n  holding dividend   Record a dividend\n",
        "\n  account deposit    Record cash paid into an account\n",
        "\n  account withdraw   Record cash taken out of an account\n",
    ] {
        assert!(overview.contains(line), "{line}");
    }
}

// CLI-023 — an opening balance and a sale have their own pages, with their own options.
#[test]
fn cli_023_each_command_has_its_own_page() {
    let open = help("folioneer", HelpTopic::Open);
    assert!(open.contains("\n  --total-cost <amount>   What the position cost in total\n"));
    // CLI-013 / CLI-014 — its rate is an option without a default.
    assert!(open.contains(
        "\n  --rate <rate>           Exchange rate, needed when the asset is in another currency\n"
    ));
    assert!(!open.contains("--price"));
    assert!(!open.contains("--fees"));

    let sell = help("folioneer", HelpTopic::Sell);
    assert!(sell.starts_with("Record a sale of an asset in an account.\n"));
    assert!(sell.contains("Usage: folioneer holding sell --account"));
    assert!(sell.contains("\n  --fees <amount>"));
}

// CLI-023 — a list's page has no required option and exits 0 when it listed.
#[test]
fn cli_023_a_list_page_has_only_options() {
    assert_eq!(
        help("folioneer", HelpTopic::AssetList),
        "\
List the assets: the names and references --asset takes.

Usage: folioneer asset list [options]

Options:
  --archived   Include archived assets
  --json       Print the result as JSON
  -h, --help   Show this help

Example:
  folioneer asset list --archived

Exit codes: 0 listed, 1 refused, 2 wrong usage."
    );
    let accounts = help("folioneer", HelpTopic::AccountList);
    assert!(accounts.contains("\nExample:\n  folioneer account list\n"));
    assert!(!accounts.contains("--archived"));
}

// CLI-023 / CLI-026 — the page of `asset add` names its classes and what the core
// decides when an option is left out.
#[test]
fn cli_026_the_page_of_asset_add_names_its_classes_and_defaults() {
    let page = help("folioneer", HelpTopic::AssetAdd);
    assert!(page.contains(
        "Usage: folioneer asset add --name <name> --reference <ref> --currency <code>\n"
    ));
    assert!(page
        .contains("RealEstate, Stocks, Bonds, ETF, ETP, MutualFunds, DigitalAsset or Derivatives"));
    assert!(page.contains("(--kind <kind> | --class <class>) [options]"));
    assert!(page.contains("Listed (needs --isin), Crypto or Custom"));
    assert!(page.contains("--risk <1-5>        Risk level"));
    assert!(page.contains("[default: its class's]"));
    assert!(page.contains("[default: none]"));
    assert!(page.ends_with("Exit codes: 0 recorded, 1 refused, 2 wrong usage."));
    assert!(
        help("folioneer", HelpTopic::Overview).contains("\n  asset add          Add an asset\n")
    );
}

// CLI-024 — the hint names the page of the command that was mistyped.
#[test]
fn cli_024_a_page_is_read_by_its_own_help_option() {
    assert_eq!(
        HelpTopic::Buy.invocation("folioneer"),
        "folioneer holding buy --help"
    );
    assert_eq!(
        HelpTopic::Overview.invocation("folioneer-cli"),
        "folioneer-cli --help"
    );
    assert_eq!(
        HelpTopic::of(Some("holding"), Some("sell")),
        HelpTopic::Sell
    );
    assert_eq!(
        HelpTopic::of(Some("holding"), Some("move")),
        HelpTopic::Overview
    );
    assert_eq!(HelpTopic::of(None, None), HelpTopic::Overview);
}

// CLI-025 — a name one or two letters away is suggested; anything further is not.
#[test]
fn cli_025_the_closest_name_is_suggested_when_close_enough() {
    assert_eq!(closest("holding buuy", &commands()), Some("holding buy"));
    assert_eq!(closest("holdng sell", &commands()), Some("holding sell"));
    assert_eq!(closest("holding move", &commands()), None);
    assert_eq!(
        closest("--acount", &["--account", "--asset"]),
        Some("--account")
    );
    assert_eq!(closest("--ASML", &["--account", "--asset"]), None);
    assert_eq!(closest("-x", &["--json"]), None);
}
