use super::*;
use crate::context::account::AmountPaid;
use crate::shared::domain::iso_date::day;

const MICRO: i64 = 1_000_000;

fn args(line: &str) -> Vec<String> {
    line.split_whitespace().map(str::to_string).collect()
}

fn run(line: &str) -> TradeAsked {
    match parse(&args(line)).expect("valid") {
        Invocation::Run {
            command: Command::Write(Writing::Record(recording)),
            ..
        } => recording,
        other => panic!("not a recording: {other:?}"),
    }
}

fn dividend(line: &str) -> DividendAmount {
    match parse(&args(line)).expect("valid") {
        Invocation::Run {
            command: Command::Write(Writing::Dividend(dividend)),
            ..
        } => dividend,
        other => panic!("not a dividend: {other:?}"),
    }
}

// CLI-010 — an opening balance reads its quantity and total cost; the date defaults.
#[test]
fn cli_010_reads_an_opening_balance() {
    assert_eq!(
        run("holding open --account PEA --asset CW8 --quantity 10 --total-cost 4950.5"),
        TradeAsked::Open {
            target: Target {
                account: "PEA".to_string(),
                asset: "CW8".to_string(),
                date: None,
                quantity: 10 * crate::shared::domain::quantity::QUANTITY_UNIT as i64,
            },
            total_cost: 4_950_500_000,
            rate: None,
        }
    );
}

// CLI-029 — a price reads its asset, its figure and its date; no account.
#[test]
fn cli_029_reads_a_price() {
    let price = |line: &str| match parse(&args(line)).expect("valid") {
        Invocation::Run {
            command: Command::Write(Writing::Price(price)),
            json,
        } => (price, json),
        other => panic!("not a price: {other:?}"),
    };
    assert_eq!(
        price("asset price --asset CW8 --price 512.30 --date 2025-12-31 --json"),
        (
            PriceAt {
                asset: "CW8".to_string(),
                date: Some(day("2025-12-31")),
                price: 512_300_000,
            },
            true
        )
    );
    assert_eq!(price("asset price --asset CW8 --price 1").0.date, None);
    let refused = |line: &str| parse(&args(line)).expect_err("usage error").message;
    assert_eq!(refused("asset price --asset CW8"), "--price is missing");
    assert_eq!(
        refused("asset price --asset CW8 --price 1 --account PEA"),
        "unknown option \"--account\""
    );
}

// CLI-027 — a deposit and a withdrawal read an account and an amount; no asset, no
// quantity.
#[test]
fn cli_027_reads_a_deposit_and_a_withdrawal() {
    let cash = |line: &str| match parse(&args(line)).expect("valid") {
        Invocation::Run {
            command: Command::Write(Writing::Cash(cash, way)),
            ..
        } => (cash, way),
        other => panic!("not cash: {other:?}"),
    };
    assert_eq!(
        cash("account deposit --account PEA --amount 1500.5"),
        (
            CashAmount {
                account: "PEA".to_string(),
                date: None,
                amount: 1_500_500_000,
                note: None,
            },
            Cash::PaidIn
        )
    );
    assert_eq!(
        cash("account withdraw --account PEA --amount 200 --date 2019-12-31 --note x --json"),
        (
            CashAmount {
                account: "PEA".to_string(),
                date: Some(day("2019-12-31")),
                amount: 200 * MICRO,
                note: Some("x".to_string()),
            },
            Cash::TakenOut
        )
    );
    let refused = |line: &str| parse(&args(line)).expect_err("usage error").message;
    assert_eq!(
        refused("account deposit --account PEA"),
        "--amount is missing"
    );
    assert_eq!(
        refused("account deposit --account PEA --amount 1 --asset CW8"),
        "unknown option \"--asset\""
    );
}

// `command-line.md § holding dividend` — a dividend reads its account, its asset and its amount; a rate
// not given stays so (CLI-014).
#[test]
fn cli_028_reads_a_dividend() {
    assert_eq!(
        dividend("holding dividend --account PEA --asset CW8 --amount 31.9"),
        DividendAmount {
            account: "PEA".to_string(),
            asset: "CW8".to_string(),
            date: None,
            paid: AmountPaid::new(31_900_000, None, None),
            note: None,
        }
    );
    let dated = dividend(
        "holding dividend --account PEA --asset CW8 --amount 10 --currency usd --rate 0.92 --date 2020-06-01",
    );
    // DIV-029 — the currency of the amount, whatever its letters' case.
    let in_dollars = AmountPaid::new(10_000_000, Some("USD".to_string()), Some(920_000));
    assert_eq!(dated.paid, in_dollars);
    assert_eq!(dated.date, Some(day("2020-06-01")));
    assert_eq!(
        parse(&args(
            "holding dividend --account PEA --asset CW8 --amount 1 --quantity 2"
        ))
        .expect_err("usage error")
        .message,
        "unknown option \"--quantity\""
    );
}

// CLI-010 — a purchase by price takes the defaults; a sale by total keeps its options.
#[test]
fn cli_010_reads_a_purchase_and_a_sale() {
    let TradeAsked::Buy(buy) =
        run("holding buy --account PEA --asset CW8 --quantity 2 --price 495.10")
    else {
        panic!("buy");
    };
    assert_eq!(buy.amount, TradeAmount::Price(495_100_000));
    assert_eq!((buy.fees, buy.rate, buy.note), (0, None, None));

    let TradeAsked::Sell(sell) = run(
        "holding sell --account PEA --asset CW8 --quantity 1 --total 980 --fees 1.99 --rate 1.1 --date 2026-09-28 --note x --json",
    ) else {
        panic!("sell");
    };
    assert_eq!(sell.amount, TradeAmount::Total(980 * MICRO));
    assert_eq!((sell.fees, sell.rate), (1_990_000, Some(1_100_000)));
    assert_eq!(sell.target.date, Some(day("2026-09-28")));
    assert_eq!(sell.note.as_deref(), Some("x"));
    assert!(matches!(
        parse(&args(
            "holding sell --account A --asset B --quantity 1 --total 1 --json"
        )),
        Ok(Invocation::Run { json: true, .. })
    ));
}

// CLI-018 / CLI-019 — the list commands take no value: `--json`, and `--archived` for assets.
#[test]
fn cli_018_reads_the_list_commands() {
    let read = |line: &str| parse(&args(line)).expect("valid");
    assert_eq!(
        read("account list"),
        Invocation::Run {
            command: Command::List(Listed::Accounts),
            json: false
        }
    );
    assert_eq!(
        read("asset list --json"),
        Invocation::Run {
            command: Command::List(Listed::Assets { archived: false }),
            json: true
        }
    );
    assert_eq!(
        read("asset list --archived"),
        Invocation::Run {
            command: Command::List(Listed::Assets { archived: true }),
            json: false
        }
    );
    assert_eq!(
        read("asset list --help"),
        Invocation::Help(HelpTopic::AssetList)
    );
}

// CLI-026 — `asset add` reads its four required options, the class with case ignored,
// and leaves out what the core decides.
#[test]
fn cli_026_reads_an_asset_to_add() {
    let read = |line: &str| parse(&args(line));
    assert_eq!(
        read("asset add --name ASML --reference asml --class stocks --currency EUR --json"),
        Ok(Invocation::Run {
            command: Command::Write(Writing::AddAsset(NamedAsset {
                name: "ASML".to_string(),
                reference: "asml".to_string(),
                kind: None,
                class: AssetClass::Stocks,
                currency: "EUR".to_string(),
                isin: None,
                exchange_code: None,
                risk_level: None,
                interest_bearing: false,
            })),
            json: true,
        })
    );
    let Ok(Invocation::Run {
        command: Command::Write(Writing::AddAsset(full)),
        ..
    }) = read(
        "asset add --name A --reference B --class ETF --currency USD --isin US0378331005 --exchange xnas --risk 3",
    ) else {
        panic!("asset add");
    };
    assert_eq!(full.isin.as_deref(), Some("US0378331005"));
    assert_eq!(full.exchange_code.as_deref(), Some("xnas"));
    assert_eq!(full.risk_level, Some(3));

    let named = |line: &str| match read(line) {
        Ok(Invocation::Run {
            command: Command::Write(Writing::AddAsset(named)),
            ..
        }) => named,
        other => panic!("asset add: {other:?}"),
    };
    let crypto = named("asset add --name Bitcoin --reference BTC --kind crypto --currency EUR");
    assert_eq!(
        (crypto.kind, crypto.class),
        (Some(AssetKind::Crypto), AssetClass::DigitalAsset)
    );
    let custom = named("asset add --name Flat --reference FLAT --kind CUSTOM --currency EUR");
    assert_eq!(custom.class, AssetClass::RealEstate);
    let both = named("asset add --name A --reference B --kind Custom --class Bonds --currency EUR");
    assert_eq!(
        (both.kind, both.class),
        (Some(AssetKind::Custom), AssetClass::Bonds)
    );

    // An empty text is stated: the core refuses it with the other fields (AST-043).
    let mut blank = args("asset add --class ETF --name");
    blank.extend([String::new(), "--reference".to_string(), " ".to_string()]);
    blank.extend(["--currency".to_string(), String::new()]);
    assert!(
        matches!(
            parse(&blank),
            Ok(Invocation::Run { command: Command::Write(Writing::AddAsset(empty)), .. })
                if [&empty.name, &empty.reference, &empty.currency].iter().all(|text| text.is_empty())
        ),
        "{:?}",
        parse(&blank)
    );

    let reason = |line: &str| read(line).expect_err("usage error").message;
    assert_eq!(
        reason("asset add --reference B --class ETF --currency USD"),
        "--name is missing"
    );
    assert_eq!(
        reason("asset add --name A --reference B --currency USD"),
        "--class is missing"
    );
    assert_eq!(
        reason("asset add --name A --reference B --kind Cash --currency USD"),
        "--kind is not one of Listed, Crypto, Custom: \"Cash\""
    );
    assert_eq!(
        reason("asset add --name A --reference B --class Cash --currency USD"),
        "--class is not one of RealEstate, Stocks, Bonds, ETF, ETP, MutualFunds, DigitalAsset, Derivatives: \"Cash\""
    );
    assert_eq!(
        reason("asset add --name A --reference B --class ETF --currency USD --risk high"),
        "--risk is not a whole number: \"high\""
    );
    assert_eq!(
        read("asset add --name A --reference B --class ETF --currency USD --quantity 1")
            .expect_err("usage error")
            .topic,
        HelpTopic::AssetAdd
    );
}

// CLI-016 — `--help` or `-h` anywhere asks for help: the page of the command it comes
// with, the overview when it comes with none.
#[test]
fn cli_016_help_is_the_page_of_its_command() {
    let page = |line: &str| parse(&args(line));
    assert_eq!(
        page("holding buy --help"),
        Ok(Invocation::Help(HelpTopic::Buy))
    );
    assert_eq!(
        page("holding -h sell --account A"),
        Ok(Invocation::Help(HelpTopic::Sell))
    );
    assert_eq!(
        page("holding open -h"),
        Ok(Invocation::Help(HelpTopic::Open))
    );
    assert_eq!(
        page("holding --help"),
        Ok(Invocation::Help(HelpTopic::Overview))
    );
    assert_eq!(page("--help"), Ok(Invocation::Help(HelpTopic::Overview)));
    assert_eq!(page("-h"), Ok(Invocation::Help(HelpTopic::Overview)));
}

// CLI-024 — a usage error points at the page of the command it was typed for.
#[test]
fn cli_024_a_usage_error_names_the_page_to_read() {
    let topic = |line: &str| parse(&args(line)).expect_err("usage error").topic;
    assert_eq!(topic("holding buy --account A"), HelpTopic::Buy);
    assert_eq!(topic("holding open --price 1"), HelpTopic::Open);
    assert_eq!(topic("holding move"), HelpTopic::Overview);
    assert_eq!(topic(""), HelpTopic::Overview);
}

// CLI-025 — a mistyped command or option is answered with the closest one.
#[test]
fn cli_025_a_mistyped_name_is_answered_with_the_closest() {
    let reason = |line: &str| parse(&args(line)).expect_err("usage error").message;
    assert_eq!(
        reason("holding buuy"),
        "unknown command \"holding buuy\". Did you mean \"holding buy\"?"
    );
    assert_eq!(
        reason("holdin sell --account A"),
        "unknown command \"holdin sell\". Did you mean \"holding sell\"?"
    );
    assert_eq!(
        reason("holding buy --acount A"),
        "unknown option \"--acount\". Did you mean \"--account\"?"
    );
    assert_eq!(
        reason("holding buy --account A --jsn"),
        "unknown option \"--jsn\". Did you mean \"--json\"?"
    );
    assert_eq!(reason("holding buy --ASML"), "unknown option \"--ASML\"");
    // Several as close: the first in the page's order.
    assert_eq!(
        reason("holding buy --nate x"),
        "unknown option \"--nate\". Did you mean \"--rate\"?"
    );
}

// CLI-022 — a wrong command line is a usage error naming what is wrong.
#[test]
fn cli_022_a_wrong_command_line_is_a_usage_error() {
    let reason = |line: &str| parse(&args(line)).expect_err("usage error").message;
    assert_eq!(reason(""), "a command is missing");
    assert_eq!(reason("account show"), "unknown command \"account show\"");
    assert_eq!(
        reason("account list --archived"),
        "unknown option \"--archived\""
    );
    assert_eq!(
        reason("asset list --archivd"),
        "unknown option \"--archivd\". Did you mean \"--archived\"?"
    );
    assert_eq!(reason("holding move"), "unknown command \"holding move\"");
    assert_eq!(
        reason("holding open --account A --asset B --quantity 1 --price 2"),
        "unknown option \"--price\""
    );
    assert_eq!(
        reason("holding buy --account A --asset B --quantity 1"),
        "give either --price or --total"
    );
    assert_eq!(
        reason("holding buy --account A --asset B --quantity 1 --price 1 --total 2"),
        "give either --price or --total"
    );
    assert_eq!(
        reason("holding buy --asset B --quantity 1 --price 1"),
        "--account is missing"
    );
    assert_eq!(
        reason("holding buy --account A --asset B --quantity 1,5 --price 1"),
        "--quantity is not a decimal number: \"1,5\" — write the decimals after a dot: 1.5"
    );
    assert_eq!(
        reason("holding buy --account A --asset B --quantity 0,00000001 --price 1"),
        "--quantity is not a decimal number: \"0,00000001\" — write the decimals after a dot: 0.00000001"
    );
    // CLI-015 — the hint shows a figure only when it is one: not for a comma used
    // between thousands, several commas, or no comma at all.
    for typed in ["abc", "1,234.5", "1,2,3", "0.000000001"] {
        assert_eq!(
            reason(&format!(
                "holding buy --account A --asset B --quantity {typed} --price 1"
            )),
            format!("--quantity is not a decimal number: \"{typed}\"")
        );
    }
    assert_eq!(
        reason("holding buy --account A --asset B --quantity 1 --price 1 --date 28/09/2026"),
        "--date is not a date as YYYY-MM-DD: \"28/09/2026\""
    );
    assert_eq!(
        reason("holding buy --account A --asset B --quantity"),
        "--quantity needs a value"
    );
    assert_eq!(
        reason("holding buy --account A --account C --asset B --quantity 1 --price 1"),
        "--account is given twice"
    );
}

// CLI-010 — decimals with a dot, up to six places; a minus is kept for the core to refuse.
#[test]
fn cli_010_decimals_become_micro_units() {
    assert_eq!(decimal_to_micro("1"), Some(MICRO));
    assert_eq!(decimal_to_micro("0.000001"), Some(1));
    assert_eq!(decimal_to_micro(".5"), Some(500_000));
    assert_eq!(decimal_to_micro("-2"), Some(-2 * MICRO));
    assert_eq!(decimal_to_micro("1.0000001"), None);
    assert_eq!(decimal_to_micro("1e3"), None);
    assert_eq!(decimal_to_micro(""), None);
    assert_eq!(decimal_to_micro("99999999999999"), None);
}
