# An AI agent's connection (MCP)

What an AI agent sends and is answered, tool by tool. The core's behaviour behind each tool
is its spec rule (`docs/spec/agent-connection.md`), named and never restated. A tool takes
no other argument than its own, and one that arrives all the same is ignored (AGT-040). The
tools not described here keep their input and answer in their spec rules until a task moves
them. While the owner looks at the demo, every tool is refused with `DemoOpen`, the first call of an AI agent
that is not connected included: the owner is not asked (DEM-032).

Every tool that records a transaction (AGT-044, AGT-060, AGT-063 to AGT-066) is refused with
`NotRecorded` when what it records cannot be written with its mark: nothing was recorded, and
the AI agent may try again (AGT-049).

## portfolio_summary

AGT-040. Input: none. Answer: `{ "summaries", "total", "holders", "outdated_prices" }` — one
object per account, the portfolio total, the holders the accounts name, and the holdings whose
price is outdated (MKT-209), as many as the total's `outdated_price_count`: each its
`account_id`, `account_name`, `asset_id`, `asset_name`, `currency` (the account's), `value` in
that currency (its cost when no rate converts it) and `price_date` (`YYYY-MM-DD`).

## list_accounts

AGT-040, AGT-102, AGT-076. Answer: one object per account, by name — `name`, `currency`, `country`
(two letters: its own, or the portfolio's, ACC-042), `wrapper` (an identifier, or `null`), `holder` (or `null`), `cost_basis_method` (`WeightedAverage` or `Fifo`, CBM-010) and `management_fees` (`true` or `false`, FEE-075) — the name `add_account` takes — and `archived` (`true` or `false`, ACC-065).

## list_assets

AGT-040. Input: `archived`, `true` to list the archived assets too, optional. Answer: one object per asset, by name — `name`, `reference`, `kind`, `class`, `currency`, `isin` (or `null`), `exchange` (a MIC code, or `null`), `archived` and `interest_bearing` (`true` or `false`, AST-024) — the name `add_asset` takes.

## list_lots

AGT-076, CBM-034. Input: `account`, its name, and `asset`, named as a recording names it
(AGT-044). `MissingArgument`: either missing, empty or not text. `AccountNotFound`,
`AccountAmbiguous`, `AssetNotFound`, `AssetAmbiguous`: a name that matches no account or
asset, or several. `DatabaseError`: a read that fails. Answer: `{ "status": "listed",
"account", "asset", "cost_basis_method", "lots" }` — the account's name, the asset's
reference, the method, and the lots as CBM-034 reads them, each with the fields of the Lot
entity (`docs/spec/cost-basis.md`): `acquired_on`, `quantity`, `cost`, `remaining`, `free`.

## describe_rules

AGT-077. Input: none. Answer: `{ "status": "described", "scope", "rules" }` — `scope` says
what the rules are and that no tax is computed; each rule is `{ "rules", "topic",
"statement", "example" }`: the spec rules it states, a few words, the statement, and an
example — `account_country`, `account_currency`, `asset_currency` (the accounts Example and Other are of that country and currency), `management_fees: true` when the example needs the account's management fees on, left out otherwise — the argument `add_account` takes — the `calls` in order (each `{ "tool",
"arguments" }`) and `answers`: `{ "at", "value" }`, the figure the last call answers at that
JSON pointer.

## add_asset

AGT-064. Input: `name`, `reference` and `currency`; `kind` or `class`, at least one, read
with case ignored — a kind left out is `Crypto` or `Listed` by the class, never `Custom`
(AST-034A); `isin` and `exchange` (a MIC code, case ignored), each optional;
`interest_bearing`, `true` or `false`, optional, `false` when left out.
`MissingArgument`: a name, a reference or a currency missing, empty or not text, or neither
kind nor class. `InvalidArguments`: a kind, a class, an ISIN or an exchange that is not
text, a kind or a class AGT-064 does not allow (`Cash` included), and every bound it sets on
the text, and an `interest_bearing` that is not `true` or `false`. `AssetInvalid`: the asset's
own rules refuse fields (AST-043); the message gives every one of them, each with its code:
`IsinRequired` says to give the ISIN or to state the kind `Custom`. For
example, `interest_bearing` `true` on a crypto asset gives `InterestNotAllowed` (AGT-064A). Answer:
`{ "status": "added", "asset": …, "reference_shared": … }`, the asset as `list_assets`
gives it.

## add_account

AGT-068. Input: `name` and `currency`; `bank`, `country` and `wrapper`, each optional;
`management_fees`, `true` or `false`, optional, `false` when left out.
`MissingArgument`: a name or a currency missing, empty, of spaces only or not text.
`InvalidArguments`: a bank, a country or a wrapper that is not text, every bound AGT-068
sets on the text, and a `management_fees` that is not `true` or `false`. Answer: `{ "status": "created", "account": … }`, the account as
`list_accounts` gives it.

## record_deposit, record_withdrawal

AGT-060. Input: `account`, its name, and `amount`, in the account's currency; `date` and
`note`, each optional; no asset. The refusals are the recording's, among them
`AmountNotPositive`, and `InsufficientCash` for a withdrawal (CSH-031, CSH-080). Answer: as a recording's (AGT-044), its asset `null`.

## record_account_fee

AGT-060, AFE-010, AFE-020. Title: "Record an account fee". Input: as `record_deposit`'s, `note`
saying which fee it is; no asset. The refusals are a withdrawal's. Answer: as a recording's
(AGT-044), its asset `null`.

## record_cash_transfer

AGT-065E to AGT-065H. Title: "Record a cash transfer". Input: `from` and `to`, the sending and
the receiving account's names, and `amount`, in the sending account's currency; `rate`, units
of the receiving account's currency for one of the sending one's, `date` and `note`, each
optional. What is missing or badly written, and an account not found or ambiguous, are refused
as a recording's (AGT-048). The other refusals are the window's (TRF-071 to TRF-073), among
them `TransferToSameAccount`, `AmountNotPositive`, `ExchangeRateNotPositive`,
`TransferRateNotOne`, `InsufficientCash` and `TransferRateMissing` — no rate given and none
stored, the reason asking for one. `SessionLimitReached` (AGT-047): its two sides would not
both fit. Answer:
`{"status": "recorded", "transactions", "from", "from_currency", "to", "to_currency"}` — the
transfer out, then the transfer in, each with its id.

Previewed (AGT-072): `{"status": "previewed", "transactions", "date", "from", "to"}` — the two
sides with no id and no link to a transfer, and each account, `{"account", "currency", "before", "after"}`.

`correct_recording` on either side takes `date`, `note`, `amount` and `rate`, and answers
`{"status": "corrected", "transactions"}`, the two sides; previewed, it is answered as the
transfer is, the sides keeping their ids. `TransferNotFound`: the other side went with its
account (TRF-075A). `cancel_recording` on either side removes both, refused with
`InsufficientCash` when the receiving account's cash would then be short (TRF-075).

## record_dividend

AGT-060. Input: `account` and `asset`, named as AGT-044 says, and `amount`, the total net
amount received; `currency`, the one it is in, the asset's or the account's, needed when they
differ (DIV-029); `rate`, the exchange rate to the account's currency, needed for an amount in
the asset's and refused for one in the account's; `date` and `note`, each optional. The refusals
are the recording's, among them `AssetNotHeld` (DIV-011), `PaymentCurrencyMissing`,
`PaymentCurrencyNeither` and `PaymentTakesNoRate` (DIV-029), `ExchangeRateMissing` (TRX-014) for
an amount in the asset's currency without its rate, and `ExchangeRateNotOne` (DIV-022A) for a rate
other than 1 while the asset and the account share a currency. Answer: as a recording's
(AGT-044). `correct_recording` and `cancel_recording` answer `DividendBeforeHolding` for the
refusals of DIV-040 and DIV-045. `list_transactions` gives a dividend its `dividend_currency`,
`null` for any other type (DIV-030).

## record_return_of_capital

AGT-065I. Input: `account` and `asset`, named as AGT-044 says, and `amount`, the total
received; `currency` and `rate`, as a dividend's (DIV-029); `date` and `note`, each optional. The
refusals are the recording's, among them `ReturnOfCapitalBeforeHolding` (ROC-011) for an asset
never held on its date or before, and those of a dividend's currency and rate (ROC-010). Answer: as
a recording's (AGT-044), its `quantity` the total received. `preview_recording` previews it as
a dividend (AGT-072). `correct_recording` takes its `date`, `note`, `amount`, `currency`
and `rate` (ROC-030); it and `cancel_recording` answer `ReturnOfCapitalBeforeHolding` for the refusals of
ROC-030 and ROC-031.

`list_transactions` gives each return of capital its raw values under `return_of_capital`,
`null` for any other type (AGT-070, ROC-050): `received_currency`, `return_beyond_cost`,
`quantity_held`, `cost_before`, `cost_lowered` and `lots`, each lot with `acquired_on` and
`cost_lowered`.

## record_split, record_free_shares — with a fraction

AGT-063A. Input, beside the tool's own: `fraction`, `{"quantity", "cash", "date"}`, a fraction
sold for cash — `cash` the cash credited in the account's currency, `date` the day it was
paid, the operation's when omitted, never before it; with free shares, `quantity` is then the
shares delivered, the fraction not included, 0 allowed. `InvalidArguments`: `fraction` not
an object. Answer: `{"status": "recorded", "transactions", "account", "currency", "asset"}` —
the operation's line, then the Fraction, each with its `operation_group_id`. Previewed
(AGT-072): `{"status": "previewed", "fraction", "account", "currency", "asset"}`, `fraction`
as `record_share_exchange`'s preview gives it.

## record_fraction

AGT-065D. Title: "Record a fraction sold for cash". Input: `account` and `asset`, named as a
recording names them (AGT-044); `quantity`, the fraction, below one share; `cash`, the cash
credited in the account's currency; `date`, the day it was paid, today when omitted;
`operation_group_id`, the operation it joins, as `list_transactions` gives it, or instead
`operation_id`, the operation it belongs to, named by the id of its line — a split's, free
shares' or a share exchange's received side (FRA-013A), which takes the Fraction's group
(FRA-013B); `note` — all but the first four optional. Answer: `{"status": "recorded", "transaction", "account", "currency", "asset"}`.
Previewed (AGT-072): `{"status": "previewed", "fraction", "account", "currency", "asset"}`,
the operation named given no group (FRA-025A).
`correct_recording` takes a Fraction's `date`, `note`, `quantity` and a `price` or a `total`, its cash; a
new quantity alone leaves the cash as recorded (FRA-030).

## record_share_exchange

AGT-065B, AGT-065C. Title: "Record a share exchange". Input: `account`, `given` and `received`, the
account and the two assets named as a recording names them (AGT-044); `quantity_given` and
`quantity_received`; `cash`, the cash paid in the given asset's currency, and `cash_rate`,
units of the account's currency for one of the given asset's; `value`, the value of one share
received on the date in the received asset's currency, and `value_rate`, units of the
account's currency for one of the received asset's; `date` and `note`; `spin_off`, true for a
spin-off, with `spin_off_percentage`, the percentage of the original's cost the company
published (`25.5`), `quantity_given` then omitted; `fraction`, `{"quantity", "cash", "date"}`,
a fraction of the shares received sold for cash — `cash` the cash credited in the account's
currency, `date` the day it was paid, the exchange's when omitted, never before it —,
`quantity_received` then the shares delivered, the fraction not included — all but `account`,
`given`, `received` and `quantity_received` optional. `InvalidArguments`: `spin_off` not a
boolean, `fraction` not an object; `MissingArgument`: `quantity_given` without `spin_off`. Answer: `{"status": "recorded", "transactions", "account", "currency", "given",
"received"}` — the parts — the given side, the cash part when there is one, and the received side —, then the Fraction when one was given, each a transaction as a recording answers it (AGT-044), with its id and its `operation_group_id` — the parts with their link to the exchange, on the received side `value_received`, on a spin-off's given side `spin_off_percentage`; the Fraction with no link to the exchange —; the account's name and currency; the two assets' references. Previewed (AGT-072): `{"status": "previewed", "transactions", "account", "currency", "given", "received", "date", "before", "after"}` — the parts with no id, no link and no operation group, the account's name and currency, the two assets' references, the date, `fraction` — `{"quantity", "date", "cash", "cost", "realized_pnl", "held_after", "brought_in"}`, the Fraction it would record (FRA-025), `brought_in` the whole entitlement the exchange brings in (FRA-024A), or `null` —, and the account on the exchange's evening without it and with it, a Fraction paid later not yet in it.

## request_transfer_replacement

AGT-090, AGT-091, AGT-096. Title: "Ask to replace transactions you typed with a transfer".
Input: `transactions`, the ids of four transactions as `list_transactions` gives them
(AGT-070), and `rate`, as `record_transfer` reads it (AGT-065A), optional; or the ids of a
withdrawal and a deposit, with no `rate`: they become a cash transfer (AGT-094, AGT-095).
`MissingArgument`: `transactions` missing or not a list of texts. `InvalidArguments`: other
than two or four ids, one of them twice, an id past AGT-048A's bound, or a `rate` with two. `TransactionNotFound`,
`NotTypedByOwner`: as `request_removal` (AGT-080). `NotATransfer`: the four are no transfer,
or the two no cash transfer, the reason naming what they lack. Before asking, the transfer's refusals (TRF-010 to TRF-022)
— among them `ArchivedAsset`, `TransferReceivedAboveSent`, `TransferRateMissing`,
`TransferRateNotOne`, `InsufficientCash` —, `DividendBeforeHolding` (DIV-045),
`ReturnOfCapitalBeforeHolding` (ROC-031) and `DatabaseError`. Answer: `{"status": "replaced", "transfer": …}`, the transfer as TRF-060
reads it, when the owner replaced them; `ReplacementRefused` when the owner refused or the
session ended first; on a yes that replaced nothing, `TransactionChanged`,
`TransactionNotFound`, the code of a refusal checked before asking, or `DatabaseError`; and
`DatabaseError`, its reason saying the transfer was recorded, when it could not be read back.

## replace_with_transfer

AGT-093, AGT-097. Title: "Replace AI agent recordings with a transfer". Input and the refusals
of its shape: `request_transfer_replacement`'s. `NotYourRecording` (AGT-051): an id with no mark, or that no transaction has. `SessionLimitReached` (AGT-047): the session at its limit, or the transfer's parts not all fitting in it. The four and the checks before writing:
`request_transfer_replacement`'s codes. Answer: `{"status": "replaced", "transfer": …}`, the
transfer as TRF-060 reads it. `TransactionChanged`: one of them changed, or the transfer
would move another cost, between the check and the write; `TransactionNotFound`: one removed
in that gap; `DatabaseError`: a write that fails, or, its reason saying the transfer was
recorded, a transfer that could not be read back.

## request_archive_account, request_unarchive_account

AGT-110. Titles: "Ask to archive an account" and "Ask to unarchive an account". Input:
`account`, its name, archived or not. `MissingArgument`: it is missing, empty or not text.
`AccountNotFound`, `AccountAmbiguous`: as for a recording (AGT-043). Refused before asking:
`AccountNotEmpty`, to archive an account that still holds an asset or cash (ACC-060), and
`DatabaseError`. Answered before asking: `{"status": "already_archived", "account": <name>}`,
or `not_archived` for the second tool (ACC-063A). Answer: `{"status": "archived", "account":
<name>}`, or `unarchived`, on the owner's yes; `ArchivingRefused` when the owner refused or the
session ended first; on a yes that could not be done, `AccountNotEmpty`, `AccountNotFound` or
`DatabaseError`.

## get_rate

AGT-103. Input: `from` and `to`, two currency codes, case ignored; `date`, `YYYY-MM-DD`,
optional, today when left out. `MissingArgument`: `from` or `to` missing, empty or not text.
`InvalidCurrency`: a code that is not ISO 4217. `IdentityPair`: two equal codes.
`InvalidDate`: a date that is not a date, not text included, or in the future.
`DatabaseError`: a read that fails. Answer: `{ "status", "from", "to", "date", "rate" }` —
`status` `rated`, or `no_rate` with `rate` `null`; the codes in capitals; the date asked;
`rate`, the rate of that date or the closest earlier one, `{ "date", "rate", "source" }`:
its own date, the rate as decimal text and its source, `Manual`, `Frankfurter`, `Ecb` or
`Agent`.

## record_rate

AGT-104. Input: `from` and `to`, two currency codes, case ignored; `rate`, a figure (text or
a JSON number, AGT-048), `to` per one `from`; `date`, `YYYY-MM-DD`, optional, today when
left out. `MissingArgument`: `from`, `to` or `rate` missing or empty, or `from` or `to` not
text. `InvalidFigure`: a rate that is not a figure. `InvalidArguments`: a date that is not
text. The rate's own refusals (FXR-021–023): `InvalidCurrency` for a code that is not
ISO 4217, `IdentityPair` for two equal codes, `NotPositive` for a rate not above zero,
`RateOutOfRange` past the bound, `DateInFuture`, `InvalidDateFormat`. `SessionLimitReached`
(AGT-047). Answer: `{ "status": "recorded", "from", "to", "rate" }`, the rate as `get_rate`
gives one, its source `Agent`.

## list_rates

AGT-105. Input: `from` and `to`, two currency codes, case ignored; `from_date` and
`to_date`, optional, `YYYY-MM-DD`, both included; `page`, a JSON whole number from 1,
optional, the first when left out. `MissingArgument`, `InvalidCurrency`, `IdentityPair` and
`DatabaseError` as `get_rate`'s. `InvalidDate`: a bound that is not a date, not text
included — a bound in the future, or a start after the end, keeps no rate and is not
refused. `InvalidArguments`: a page that is not a whole number from 1, text of digits
included. Answer: `{ "status": "listed", "from", "to", "total", "page", "pages", "rates" }`
— the rates oldest first, 100 to a page, each as `get_rate` gives one; `pages` 0 when
`total` is 0.

## get_performance

AGT-106. Input: `account`, its name, optional — the portfolio's performance when left out
or `null`; `asset`, named as a recording names it (AGT-044), archived or not, optional;
`year`, a JSON whole number, optional. `AccountNotFound`, `AccountAmbiguous`,
`AssetNotFound`, `AssetAmbiguous`: a name that matches no account or asset, or several.
`InvalidArguments`: an account or an asset that is not text, or empty, or spaces only; a
year that is not a whole number, text of digits included. `DatabaseError`: a read that
fails. Answer: `{ "status": "read", "account", "asset", "currency", "yearly", "monthly",
"lifetime_unavailable" }` — the account's name, or `null` for the portfolio; the asset's
reference, or `null`; the currency the figures are in; the rows newest first, from the current
period or, for an archived account, the one of its latest transaction (PRF-040A), each
`{ "year", "month", "end_value", "previous_value", "cash_flow", "asset_flow", "dividends",
"pnl", "period_over_period", "year_to_date", "since_inception", "since_inception_explained", "at_cost", "annualized_yield" }` —
`month` `null` on a year row; `at_cost`, the names of the assets `end_value` counts at their
cost for want of a recorded price, empty when there is none (PRF-028); `since_inception_explained`, whether its absent percentage has
the cause `lifetime_unavailable` names (PRF-088, PRF-089); each performance `{ "pct", "gain" }`, or `null` where it has no place or no
baseline — `year_to_date` on a year row, `annualized_yield` on a month row or when PRF-038
leaves it absent, a first period's `period_over_period`, a scoped window with nothing held
(PRF-034, PRF-037, PRF-038, PRF-042, PRF-083) — and `pct` alone `null` when it cannot be
computed (PRF-032, PRF-087); `lifetime_unavailable`, `null`, or why the
lifetime metrics are absent: `{ "reason": "ZeroCostOpeningBalance", "account", "asset",
"date" }` — the account's name, the asset's reference and the opening balance's date — or
`{ "reason": "NoInvestedCapital" }`.
