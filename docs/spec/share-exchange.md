# Business Rules — Share Exchange (SHX)

## Context

A merger or an acquisition exchanges the shares of one asset for another's. Recorded as a sale and a purchase, it shows a gain or a loss that was never realized and breaks the cost basis. A share exchange moves the cost basis of the shares given up to the shares received and realizes nothing, but on a cash part paid with the exchange, which takes its share of the cost (owner, 2026-10-18, #382). A spin-off is an exchange that keeps the asset given up: another company's shares are distributed to its holders, and the percentage of its cost the company published moves to them (owner, 2026-10-18, #382; #524). In its rules "the original" is the asset given up, which a spin-off keeps.

The application computes no tax (owner, 2026-11-14): it stores the exchange's raw values — what was given, what was received, the cash paid and the value of the shares received — from which each country's treatment can be computed (#845), and applies one convention to its own figures (owner, 2026-11-15, #520). The core is #847; the window, then the agent connection, then the command line follow (owner, 2026-10-11).

Figures follow TRX-024. Every amount is in the account's currency unless said otherwise. In this spec "an exchange" is a share exchange, never a trading venue (Exchange, AST). "The cash part" is the third part of an exchange; "the cash paid" is its amount.

---

## Entity Definition

### Share exchange given, share exchange received, share exchange cash (new `TransactionType` variants)

An exchange is stored as its parts within one account, linked as a transfer's are (TRF): a given side on the asset given up, a received side on the asset received, and, when cash is paid with the exchange, a cash part on the asset given up. No part carries fees.

| Field                 | Business meaning                                                                                                                                                                                                                                                                      |
| --------------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `transaction_type`    | The given side, the received side or the cash part.                                                                                                                                                                                                                                   |
| `account_id`          | The account holding both assets; the same on every part.                                                                                                                                                                                                                              |
| `asset_id`            | The asset given up on the given side and the cash part; the asset received on the received side. **Not** a Cash Asset.                                                                                                                                                                |
| `date`                | The day of the exchange, the same on every part.                                                                                                                                                                                                                                      |
| `quantity`            | The quantity given up on the given side — none on a spin-off's, which is what marks a spin-off —, the quantity received on the received side; none on the cash part.                                                                                                                  |
| `total_amount`        | The cost given up on the given side (SHX-020); the cost the shares received keep on the received side (SHX-022); the cash credited on the cash part (SHX-021). On a spin-off's given side, the cost moved (SHX-020A).                                                                 |
| `unit_price`          | On the two sides, their cost per unit, rounded down, as a transfer's sides (TRF-022); on the cash part, the cash paid, in the given asset's currency; none on a spin-off's given side.                                                                                                |
| `exchange_rate`       | On the cash part, the rate from the given asset's currency to the account's; on the received side, the rate of `value_received` to the account's currency; one on the given side.                                                                                                     |
| `value_received`      | On the received side only: the value of one share received on the exchange's date, in the received asset's currency (SHX-011), or none.                                                                                                                                               |
| `realized_pnl`        | On the cash part only: the cash credited minus its share of the cost (SHX-021). None on the two sides.                                                                                                                                                                                |
| `share_exchange_id`   | The exchange the part belongs to, shared by its parts; no other transaction carries one.                                                                                                                                                                                              |
| `spin_off_percentage` | On a spin-off's given side only: the percentage of the original's cost the company published (SHX-010B), or none when none was given; none on every other part.                                                                                                                       |
| `carried_lots`        | Under FIFO, on the given side the lots it took, and on the received side those lots as the shares received keep them (SHX-023). On a spin-off, the given side holds each lot with the units it holds — none taken — and the cost it gave, and the received side the lots of SHX-023A. |
| `note`                | Optional free text, the same on every part.                                                                                                                                                                                                                                           |

### The raw values of an exchange

What the exchange stores and gives, whatever convention computes from them (#845): `quantity_given`, `cost_given` (the given side's `total_amount`), `quantity_received`, `cash_paid` (the cash part's `unit_price`, in the given asset's currency, with its rate), `value_received` (per share, in the received asset's currency, with its rate), and for a spin-off `spin_off_percentage` (SHX-010B). The application's own figures — the cash part's share of the cost, its realized result, the cost the shares received keep — are computed from them (SHX-021, SHX-022).

---

## Business Rules

### Eligibility and Initiation (010–019)

**SHX-010 — What an exchange takes (backend)**: An exchange names an account, an asset given up and an asset received — two different assets, neither a Cash Asset, neither archived (SEL-037) —, a quantity given and a quantity received, both strictly positive and within TRX-024C's bounds, a date within the TRX bounds (TRX-020), and optionally the cash paid, strictly positive and within TRX-020's limit on money, in the given asset's currency, with the rate to the account's, within TRX-020's bounds — one between the same currencies, any other rate refused (TRF-022), else the one given, never a stored rate (as ROC-010) —, and a note. An unknown account or asset, and each argument missing or out of bounds, is rejected with a specific error. A spin-off's percentage given to it is rejected with a specific error (SHX-010B). An exchange given with a fraction takes the shares received as delivered and is recorded with its Fraction (FRA-024, FRA-024A).

**SHX-010A — A cash paid that does not stand (backend)**: A cash paid that converts to nothing is rejected with a specific error (DIV-022, ROC-010), and so is one whose cash credited passes TRX-020's limit on money, one in another currency with no rate given, and a rate of the cash paid named without cash paid.

**SHX-010B — What a spin-off takes (backend)**: A spin-off names an account, the original and the asset received — the two assets as SHX-010 names them, with its errors —, a quantity received strictly positive and within TRX-024C's bounds, a date within the TRX bounds (TRX-020), optionally the percentage of the original's cost the company published, strictly above 0 and at most 100 with at most four decimals, optionally the value of one share received with its rate as an exchange takes them (SHX-011, SHX-011A), and a note. It gives up no quantity and has no cash part. An unknown account, each argument missing or out of bounds, a quantity given or a cash part given to a spin-off, and a percentage given to an exchange that gives up shares, are each rejected with a specific error. Without a percentage the shares received cost nothing (owner, 2026-10-18, #382). A spin-off given with a fraction takes the shares received as delivered and is recorded with its Fraction (FRA-024, FRA-024A).

**SHX-011 — The value of the shares received (backend)**: An exchange carries the value of one share received on its date, strictly positive and within TRX-020's bounds, in the received asset's currency, with its rate to the account's, within TRX-020's bounds: between the same currencies one, any other refused (TRF-022); otherwise the one given, else the most recent stored rate on or before the date, as a price is valued (FXR-035). Without a value, the received side's rate is one, and a rate given for a value there is none of is rejected with a specific error. A value given with no rate, given or stored, is rejected with a specific error. An exchange with a cash part and no value, given or recorded (SHX-011A), is rejected with a specific error. Without a cash part a missing value stays none: it computes no cost and no realized result (SHX-024), and the parts' flows take the received side's cost instead (SHX-027).

**SHX-011A — The value by default (backend)**: When no value is given it is the received asset's price recorded on the exchange's date, if any (owner, 2026-11-15); a price of another date is not taken. Without a cash part, a price in another currency with no stored rate on or before the date leaves the value none: nothing was typed to refuse.

**SHX-011B — A value that converts to nothing (backend)**: An exchange whose value of the shares received — the `value` of SHX-021, the value of one share times the quantity received converted at its rate — converts to nothing is rejected with a specific error, with or without a cash part, whether the value was given or taken by default (SHX-011A).

**SHX-012 — Held on its date (backend)**: The quantity given is held in the account on the exchange's date, the exchange itself left out; otherwise the exchange is rejected with a specific error naming the quantity held (SEL-012). An exchange that would leave a later sale, write-off, management fee, transfer out or exchange of the given asset above what is held at its own date is rejected; likewise a sale, write-off, management fee, transfer out, exchange or opening balance recorded, corrected or cancelled is rejected when the replay would then leave a later given side above what is held at its date (TRF-012). A Fraction counts here as a sale does (FRA-011).

**SHX-012A — The original held on a spin-off's date (backend)**: The original is held in the account on a spin-off's date, the spin-off itself left out; otherwise the spin-off is rejected with a specific error. A sale, write-off, management fee, transfer out, exchange or opening balance recorded, corrected or cancelled is rejected when the replay would then leave the original not held at a later spin-off's date (as SHX-012).

### Creation (020–029)

**SHX-020 — The given side (backend)**: Recording an exchange, atomically — nothing persists on a refusal: the given side takes the quantity given out of the given holding at its cost under the account's method — the average price at its place in the replay times the quantity, rounded down, under the weighted average; the oldest lots first under FIFO (CBM-022). That cost is the cost given up. It moves no cash and realizes nothing; leaving nothing held, it closes the given position as a sale does (TRF-024, ACD-043).

**SHX-021 — The cash part (backend)**: With cash paid, a third part is recorded on the asset given up. It credits the account's cash with `cash = floor(cash paid × rate)`; with `value = floor(floor(value per share × quantity received) × its rate)`, as a purchase's total is rounded (TRX-026), it takes `floor(cost given up × cash ÷ (cash + value))` as its share of the cost; its realized result is `cash − that share`, a figure of its own, counted in the given holding's realized result as a sale's is (SEL-024, ACD-043). It moves neither the given holding's quantity nor its cost: the given side took the whole cost given up.

**SHX-022 — The received side (backend)**: The received side adds the quantity received to the received holding at the cost given up minus the cash part's share of it (SHX-021) — zero when the shares given up cost nothing. It moves no cash and realizes nothing. From its date the received asset is held (DIV-011).

**SHX-020A — A spin-off's given side (backend)**: A spin-off's given side takes no quantity from the original and, atomically, takes as the cost moved `floor(cost × percentage ÷ 100)` of the original's cost at its place in the replay; none without a percentage. Under FIFO each lot of the original gives `floor(its cost × percentage ÷ 100)` and keeps its units, and what the cost moved leaves over is taken from the most recent lot, a lot's cost stopping at 0 and the rest taken from the next most recent. Each lot's cost, as its holding's lots are read (CBM-034), falls with it. It realizes nothing and moves no cash.

**SHX-022A — A spin-off's received side (backend)**: A spin-off's received side adds the quantity received to the asset received at the cost moved (SHX-020A). It moves no cash and realizes nothing. From its date the asset received is held (DIV-011).

**SHX-023 — The lots under FIFO (backend)**: Under FIFO, the received holding gets the lots the given side took (CBM-022), each keeping the date it was acquired on and whether it came at no cost (CBM-020) (owner, 2026-11-15): each lot's units are `floor(its units × quantity received ÷ quantity given)` and its cost `floor(its cost × cost received ÷ cost given up)` — the cost received being the received side's (SHX-022) — 0 when the cost given up is 0 —, what the roundings leave over going to the most recent lot, so the lots add up to the received side's quantity and cost. They take their place among the received holding's lots by their dates (CBM-021), from the exchange's date on: what left the received holding before the exchange is unchanged (as CBM-024 (d)).

**SHX-023A — The lots a spin-off brings under FIFO (backend)**: Under FIFO the asset received gets one lot for each lot of the original, each keeping the date it was acquired on and whether it came at no cost (CBM-020), with `floor(its units × quantity received ÷ quantity held)` units and the cost that lot gave (SHX-020A); what the roundings leave over goes to the most recent lot, so the lots add up to the quantity received and the cost moved. They take their place among the asset received's lots by their dates, from the spin-off's date on (as SHX-023, CBM-021).

**SHX-024 — Without a cash part (backend)**: An exchange without cash paid has no third part: the shares received keep the whole cost given up, and nothing is realized.

**SHX-025 — Its figures follow the given holding (backend)**: The cost given up is the given holding's at the exchange's place at every moment: a recording, a correction or a removal in the account, a change of method (CBM-030) and a re-costed transfer in of the given asset (TRF-025) that change it rewrite the given side, the cash part's share and realized result, and the received side and its lots, in the same write; a later transfer out or exchange of the received asset follows in turn, as a transfer's cost follows its sending account (TRF-025). An exchange applied from another computer is taken as it arrives, as published (SYN-021). When two computers' changes cross — a given side re-costed on one, a write to its account landing from the other — the exchange keeps the figures it arrived with until the next write in its account re-costs it, as a transfer does (TRF-025).

**SHX-026 — In the account's performance (backend)**: In an account's performance an exchange is no flow: value moves between two of its holdings, and the cash part into its cash as a sale's proceeds do (PRF-030, PRF-070).

**SHX-027 — In the position's performance (backend)**: In a position's performance (ACD-056, PRF-083) the given side is an outflow of the given position and the received side an inflow of the received position, each at the value of the shares received on the date converted at its rate — the received side's cost when there is none —, and the cash part an outflow of the given position at the cash credited. The value applies in the windowed and the lifetime metrics alike, an opening balance's cost (PRF-086) not, and so in the portfolio's asset-scoped read (GPF-030, GPF-040).

**SHX-028 — In the portfolio's performance (backend)**: In the portfolio's performance read across all accounts (GPF-030, GPF-040) an exchange is no flow; its cash part's realized result counts as a sale's.

**SHX-029 — Recorded as one operation (backend)**: Recording an exchange gives back its parts and publishes `TransactionUpdated` once; so do its correction, its cancellation and a write that re-costs it (SHX-025), as a transfer's (TRF-029).

**SHX-029A — A spin-off otherwise as an exchange (backend)**: A spin-off's value of the shares received (SHX-011 to SHX-011B), its figures following the original (SHX-025), its performance (SHX-026 to SHX-028 — the given side an outflow of the original's position at the value of the shares received, as an exchange's) and its recording as one (SHX-029) are an exchange's, its checks being SHX-010B's and SHX-012A's where an exchange's are SHX-010's and SHX-012's. Its cost and lots are SHX-020A's, SHX-022A's and SHX-023A's in place of SHX-020 to SHX-024 — it has no cash part, so SHX-021 never applies. Every other rule of an exchange applies to a spin-off, SHX-031 and SHX-051 included.

### Updates and Status Changes (030–039)

**SHX-030 — Corrected as one (backend)**: An exchange's date, quantities, cash paid and its rate, value and its rate, and note are corrected as one operation, checked again as SHX-010 to SHX-012 say on the history without it, with the same errors; a date moved with no value given reads the price of the new date again (SHX-011A). A correction keeps each part's identity, adds the cash part a correction gives and removes the one it takes away. It is refused when it would leave a later transaction of the received asset above what is held at its date (SEL-032, TRF-030), a dividend of the received asset before any holding (DIV-045), or a later withdrawal or purchase short of cash (CSH-080). An unknown exchange is rejected with a specific error. Corrected, every part keeps the exchange's `operation_group_id`, a cash part added included, and its Fraction is not changed (FRA-031).

**SHX-030A — A spin-off corrected (backend)**: A spin-off's date, quantity received, percentage — set, changed or removed —, value and its rate, and note are corrected as one, as SHX-030 corrects an exchange, checked again as SHX-010B and SHX-012A say on the history without it, with the same errors.

**SHX-030B — Never into the other kind (backend)**: A correction that would give a spin-off a quantity given or a cash part, or take an exchange's quantity given away, is rejected with a specific error.

**SHX-031 — Not corrected by its parts (backend)**: A part of an exchange is not corrected through the transactions' modification (TRX-031): it is rejected with a specific error naming the exchange as what to correct (TRF-031).

### Deletion (040–049)

**SHX-040 — Cancelled as one (backend)**: Cancelling any part cancels the exchange, every part; it is refused when it would leave a later transaction of the received asset above what is held at its date (SEL-032, TRF-040), a dividend of the received asset before any holding (DIV-045), or a later withdrawal or purchase short of cash (CSH-080). An unknown exchange is rejected with a specific error. A Fraction counts here as a sale does (FRA-011).

**SHX-040A — A spin-off cancelled (backend)**: A spin-off is cancelled as one, as SHX-040 cancels an exchange, with the same refusals.

### Extensions (050–059)

**SHX-050 — Read as one, and its raw values (backend)**: An exchange is read as one from its identity: its account, its two assets, its quantities, the cost given up, the cost the shares received keep, the cash paid with its rate, the cash credited, the cash part's share of the cost and its realized result (SHX-021), the value of the shares received with its rate, and its date and note (as TRF-060). Each row of an account journal that is a part of an exchange carries the asset on its other side — the asset received on the given side and the cash part, the asset given up on the received side (as TRF-062). Wherever a transaction is read — the account journal, an AI agent's reads, the data export — an exchange's parts give its raw values (#845).

**SHX-051 — Synced as its parts (backend)**: An exchange is synced as its parts, the new types, `value_received` and `share_exchange_id` in data format version 21 (SYN-038). Two computers correcting one exchange at once are resolved as a transfer's parts are (CFR-012, TRF-032).

**SHX-052 — Previewed as one (backend)**: An exchange that has not been recorded is read as recording it would make it: its account, its two assets, its date and note, its quantities, the cost given up, the cost the shares received keep, the cash paid with its rate, the cash credited, the cash part's share of the cost and its realized result (SHX-021), and the value of the shares received with its rate — a value taken by default (SHX-011A) read as the value used, each rate as the rate used: the one given, one within a currency, or the stored one (SHX-010, SHX-011) —, not its lots. Its identity is made for the preview and never stored. It is checked as a recording is (SHX-010 to SHX-012), refused with the same errors, and writes and publishes nothing. With a fraction, the preview gives the Fraction it would record (FRA-025).

**SHX-052A — A spin-off read and previewed (backend)**: A spin-off is read as one (SHX-050) and previewed (SHX-052) as an exchange is, checked as SHX-010B and SHX-012A say; its read and its preview carry its percentage, and its quantity given none. Each row of an account journal that is a part of a spin-off says so, on both its parts (as SHX-050). With a fraction, a spin-off's preview gives the Fraction too (FRA-025).

**SHX-053 — A spin-off synced and exported (backend)**: `spin_off_percentage` is synced with the given side in data format version 22 (SYN-038). It is written in the data export's transactions table, the format's version 5 (EXP-031, EXP-032); the lots of a spin-off's given side are written as an exchange's given side's, each with no units taken and the cost it gave (EXP-026).

---

## Cross-amendments

The rules below are amended by the core's pull requests, each in its own spec, as the behaviour ships: #957 records and cancels an exchange, refuses a part's correction alone and syncs it; #958 corrects it and counts it in the performance figures; #961 reads its parts with their other asset and raw values in the journal and the lists; #960 exports it; #522 lets an AI agent record it and tells it its convention. Until then a rule describes the application as it is.

- **TRX-020, TRX-021** — the cash part has no quantity; the received side's cost can be zero; the sides' unit price is a cost per unit in the account's currency and the cash part's the cash paid in the given asset's currency (SHX-010, SHX-021, SHX-022).
- **TRX-031** — a part of an exchange is corrected as the exchange (SHX-031).
- **TRX-034** — deleting a part of an exchange removes the whole exchange (SHX-040).
- **CBM-020, CBM-022 (a) (e), CBM-030** — the given side takes lots as a transfer out does; the received side brings the lots SHX-023 says; a change of method re-costs an exchange (SHX-025).
- **SEL-032, TRF-012, TRF-030, TRF-040, WOF-012, WOF-032, FEE-027, FEE-047, FSD-041** — a removal that would leave a later given side short is refused (SHX-012), or the original not held at a later spin-off's date (SHX-012A).
- **SEL-024, ACD-043** — a holding's realized result counts its exchanges' cash parts; a given side that leaves nothing held closes the position (SHX-020, SHX-021).
- **DIV-011, DIV-045** — the received side is a way an asset comes to be held (SHX-022).
- **TXL-060, CSH-050** — the cash part credits cash (SHX-021).
- **PRF-030, PRF-070, PRF-071, PRF-083, PRF-084, ACD-056, GPF-030, GPF-040** — an exchange is no flow of the account or the portfolio; its parts are flows of their positions (SHX-026 to SHX-028).
- **EXP-020, EXP-022, EXP-026, EXP-026A, EXP-031, EXP-032, EXP-051** — the export's types and columns gain the parts and their raw values, and its lots the given side's (SHX-050); #960.
- **SYN-038** — version 21 ships the exchange's types, `value_received` and `share_exchange_id` (SHX-051).
- **SYN-038** — version 22 ships `spin_off_percentage` (SHX-053).
- **EXP-020, EXP-026, EXP-026A, EXP-031, EXP-032** — the transactions table gains `spin_off_percentage`, the format's version is 5, and a spin-off's given side's lots carry no units taken and the cost each gave (SHX-053).
- **CBM-020, CBM-022 (a), CBM-034** — a spin-off's given side lowers each lot's cost, as its lots are read, and keeps its units; the asset received gets the lots SHX-023A says (SHX-020A, SHX-023A).
- **ROC-025, CBM-028, CBM-033** — a given side counts as a transfer out does, and a change of method re-costs an exchange (SHX-020, SHX-025).
- **TXL-060's journal rows** — a part's row names the asset on its other side, as a transfer's names its other account, and says whether it is a part of a spin-off (SHX-050, SHX-052A, TRF-062).
- **AGT-046, AGT-050, AGT-072, AGT-077, AGT-080** — an AI agent previews a share exchange as its parts and its account before and after, not as SHX-052's read as one (#521), and records one (AGT-065B), never corrects a part alone nor asks to remove one, and the rules it is told name its convention.

---

## Open Questions

- [x] The cash part: a gain realized on that part alone, or a reduction of the cost basis? — It takes its share of the cost; the difference is a realized result on its own line (owner, 2026-10-18, #382).
- [x] How is that share computed? — `cost × cash ÷ (cash + value of the shares received)`, the value stored with the exchange — by default the received asset's price recorded that day; the application applies only this convention, and each country's treatment is computed from the raw values (owner, 2026-11-15, #520).
- [x] The cash paid's currency? — The given asset's, with its rate to the account's, as a dividend; cash paid in another currency is entered converted, at a rate of one (owner, 2026-11-15, #520).
- [x] One transaction on two assets, or linked transactions? — Linked lines, one in each asset's journal, corrected and cancelled together, as a transfer (owner, 2026-10-18, #382).
- [x] The lots under FIFO? — The shares received keep the lots of the shares given up, each with its acquisition date (owner, 2026-11-15, #520 — the US and German practice); each lot's cost falls by the cash part's share in proportion to its cost (agent's choice, #520: the share is of the whole cost).
- [ ] A fraction of a share the exchange leaves, paid in cash ("cash for a fraction", owner 2026-10-18): a kind of its own, recorded with the exchange — its spec comes with its slice of #382.
- [x] A distribution of another company's shares (a spin-off, owner 2026-10-18): recorded with the exchange's form, the original kept, the percentage of its cost the company published moved; without one, the shares received cost nothing (owner, 2026-10-18, #382; SHX-010B to SHX-053, #524). Under FIFO the lots received keep the original lots' dates, as an exchange's do (agent's choice, #524: the US and German practice, and SHX-023's).
