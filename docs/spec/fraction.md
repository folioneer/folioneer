# Business Rules — Fraction (FRA)

## Context

A split, a free-share distribution or a share exchange often entitles a holder to a fraction of a share. The broker delivers the whole shares and sells the fraction for them, paying its cash, often a few days later. Recorded as a dividend it inflates income; recorded as a deposit it reads as money brought in. A Fraction is that sale: the operation brings the whole entitlement in, and the Fraction sells its fractional part, its units and their cost leaving as a sale's and the difference realized (owner, 2026-10-18, #382; 2026-11-29, #525).

A Fraction is an operation of its own: recorded, corrected and removed alone, on the day it was paid. Recorded alongside its split, free shares or exchange, it shares their `operation_group_id`, loose metadata that recording and removing the whole group follow and that constrains nothing else (owner, 2026-11-29, #525). The application computes no tax (owner, 2026-11-14): the fraction and its cash are stored, from which each country's treatment can be computed (#845).

Figures follow TRX-024. Every amount is in the account's currency unless said otherwise.

---

## Entity Definition

### Fraction (new `TransactionType` variant)

| Field                | Business meaning                                                                                                                |
| -------------------- | ------------------------------------------------------------------------------------------------------------------------------- |
| `account_id`         | The account holding the asset.                                                                                                  |
| `asset_id`           | The asset whose fraction was sold — the asset received for an exchange. **Not** a Cash Asset.                                   |
| `date`               | The day the cash was paid.                                                                                                      |
| `quantity`           | The fraction sold: strictly positive, below one share.                                                                          |
| `total_amount`       | The cash credited, in the account's currency; no fees, a rate of one.                                                           |
| `unit_price`         | The cash credited per unit of the fraction, rounded half away from zero, as a sale's from its total (SEL-050).                  |
| `realized_pnl`       | The cash credited minus the cost of the fraction taken (FRA-021).                                                               |
| `operation_group_id` | Optional: shared by the lines of one operation recorded together — a Fraction and its split, free shares or exchange (FRA-012). |
| `note`               | Optional free text.                                                                                                             |

`operation_group_id` is a field of every transaction: none unless the line was recorded as part of a group (FRA-013, FRA-024).

> A Fraction's `exchange_rate` is fixed at one and its `fees` at zero: neither is typed (FRA-010, FRA-030).

---

## Business Rules

### Eligibility and Initiation (010–019)

**FRA-010 — What a Fraction takes (backend)**: A Fraction names an account, an asset — not archived (SEL-037), and not a Cash Asset, rejected as a sale of one is (CSH-062) —, a date within the TRX bounds (TRX-020), the fraction, strictly positive, below one share and within TRX-024C's bounds, the cash credited, strictly positive and within TRX-020's limit on money, and optionally an `operation_group_id` and a note; the unit price it gives stays within TRX-020's bounds. An unknown account, and each figure missing or out of bounds, is rejected with a specific error; an unknown asset is rejected as nothing held (FRA-011).

**FRA-011 — Held on its date (backend)**: The fraction is held in the account on its date, the Fraction itself left out, as a sale's quantity is (SEL-012); otherwise it is rejected with a specific error naming the quantity held. A back-dated Fraction that would leave a later transaction above what is held at its date is rejected as a sale is (SEL-021, SEL-032); so is any later change — a back-dated sale, a smaller purchase, a removed split — that would leave a Fraction above what is held at its date, as for a later sale (SEL-021, SEL-032).

**FRA-012 — A loose group (backend)**: `operation_group_id` groups lines only: a line carries any text or none, an empty text included, a group holds any lines of the account, and nothing is refused because of it.

**FRA-013 — A Fraction joins a group (backend)**: Recorded alone, a Fraction carries the `operation_group_id` it is given, else none — one recorded days after its split joins that split's group when given its id; the other types take a group only when recorded with their Fraction (FRA-024), and a share exchange's cash part a correction adds takes its exchange's (FRA-031).

### Creation (020–029)

**FRA-020 — Cash in, the fraction out (backend)**: Recording a Fraction credits the account's cash with the cash credited on its date (CSH-050) and takes the fraction out of the holding, as a sale does (SEL-021, TRX-030).

**FRA-021 — Its cost and its result (backend)**: The fraction leaves at its cost under the account's method, as a sale's quantity does — at the average price under the weighted average, from the oldest lots first under FIFO (CBM-022) (owner, 2026-11-29); its realized result is the cash credited minus that cost, counted in the holding's realized result as a sale's (SEL-024).

**FRA-022 — In the performance (backend)**: A Fraction counts as a sale does in an account's, a position's and the portfolio's performance (PRF-030, PRF-070, PRF-083, PRF-084, ACD-056, GPF-030, GPF-040).

**FRA-023 — Announced (backend)**: Recording, correcting and removing a Fraction each publish `TransactionUpdated` once; so do recording and removing a group (FRA-024, FRA-041), once for the whole group.

**FRA-024 — A group recorded as one (backend)**: A split, free shares or a share exchange — a spin-off included — given with a fraction — the fraction, the cash credited and, optionally, the day it was paid, the operation's date when none is given — is recorded with its Fraction in one write, every line sharing one new `operation_group_id`, every part of a share exchange included; the Fraction carries no note — none can be given with it. The Fraction is checked as FRA-010 and FRA-011 say (FRA-024B).

**FRA-024A — What the operation brings in (backend)**: Free shares and a share exchange's shares received are given as delivered; the line recorded brings in what was delivered and the fraction — the whole entitlement — and the Fraction sells the fraction of the asset brought in: the distributing asset, the asset received. A split's factor already gives the whole entitlement; its Fraction sells the fraction of the split asset. None may be delivered — the fraction alone is then the entitlement, which the operation's own rules check (FSD-021, SHX-010, SHX-010B) —; a negative quantity delivered is rejected with a specific error. A split's fraction is not checked against what its factor leaves: the broker's statement is the reference.

**FRA-024B — The order of its checks (backend)**: Each line of the group is checked as its own rules say on the history with the lines before it in the group — the operation's lines entered before the Fraction, so that on the same date the Fraction is replayed after them (TRX-036); a Fraction dated before its operation is rejected with a specific error (owner, 2026-11-29).

**FRA-024C — All or nothing (backend)**: One refusal refuses the whole group, with the refusal's own error; nothing is written.

**FRA-025 — Previewed (backend)**: A split, free shares or a share exchange given with a fraction can be previewed before it is recorded, nothing written or published: for a split and free shares, the Fraction alone; for a share exchange, its read (SHX-052) and the Fraction. The Fraction's preview gives its fraction, date, cash credited, cost (FRA-021), realized result and what is held of its asset on its date once it is replayed; the preview is refused as recording the group would be (FRA-024B, FRA-024C).

### Updates and Status Changes (030–039)

**FRA-030 — Corrected on its own (backend)**: Its date, fraction, cash credited and note are corrected through the transactions' modification (TRX-031), checked again as FRA-010 and FRA-011 say on the history without it — an archived asset excepted, as for a sale's correction (SEL-030) —, with the same errors and a sale's replay guards (SEL-032, CSH-080); fees or a rate other than one are rejected with a specific error. A corrected line keeps the `operation_group_id` it was recorded with.

**FRA-031 — Its operation corrected (backend)**: Correcting the operation of a group never changes its Fraction: free shares' quantity and an exchange's shares received are corrected as recorded — the whole entitlement —, a split's factor as it is; a corrected share exchange keeps its parts' group, a cash part the correction adds included (SHX-030). FRA-024B's order is not checked again on a correction of either line.

### Deletion (040–049)

**FRA-040 — Removed on its own (backend)**: Removing a Fraction removes it alone, with a sale's replay guards (SEL-033, CSH-080). Removing another line of its group leaves it in place.

**FRA-041 — A group removed (backend)**: Removing the operation group `operation_group_id` of an account removes, in one write, every line of the account that carries it — the parts of a share exchange as one (SHX-040) —, the replay guards checked once, on the history without every line of the group; a refusal refuses all, nothing removed. An unknown account, and a group no line carries any more, are rejected with a specific error.

### Extensions (050–059)

**FRA-050 — Read with its group (backend)**: Wherever a transaction is read — the account journal, an AI agent's reads, the data export — it gives its `operation_group_id` (#845).

**FRA-051 — Synced and exported (backend)**: The new type and `operation_group_id` are synced in data format version 23 (SYN-038) and written in the data export: the type among its types (EXP-020), `operation_group_id` in the transactions table, the format's version 6 (EXP-031, EXP-032), a Fraction's lots as a sale's (EXP-026); an account import leaves the type not imported (EXP-051).

**FRA-052 — An operation's lines read together (backend)**: In the account journal (TXL-060), a line whose operation group holds several lines of its account gives that operation: how many lines of the account carry its group, whatever the filter, and the type, asset and date of its oldest line, by date then in the order entered, whatever the order shown, and whether its oldest line is a part of a spin-off (SHX-052A), so that a removal can name the whole operation (FRA-041); a line alone, or alone in its group, gives none.

---

## Cross-amendments

Each rule below is amended in its own spec, a sentence naming the Fraction.

- **TRX-031, TRX-034** — a Fraction is corrected and removed as a transaction (FRA-030, FRA-040).
- **SEL-012, SEL-021, SEL-024, SEL-032, SEL-033, ACD-043, TRX-030** — a Fraction takes units as a sale and counts in the holding's realized result (FRA-011, FRA-020, FRA-021).
- **TRF-012, WOF-012, FEE-027, FEE-047, FSD-041, SHX-012, SHX-040, ROC-025** — a later Fraction counts as a sale does (FRA-011).
- **TRX-020, TRX-021** — a Fraction's unit price is in the account's currency, at a rate of one (FRA entity).
- **SPL-010, FSD-021, SHX-010, SHX-010B** — recorded with a Fraction in one group, free shares and the shares received as delivered (FRA-024, FRA-024A).
- **SPL-030, FSD-040, SHX-030** — corrected, the operation keeps its group and never changes its Fraction (FRA-030, FRA-031).
- **SHX-052, SHX-052A** — previewed with its Fraction (FRA-025).
- **CBM-022** — a Fraction takes its units from the oldest lots first (FRA-021).
- **CBM-028, CBM-030, CBM-033, TRF-030, TRF-040, WOF-032** — a Fraction is re-costed on a change of method and left short by no later or removed change, as a sale (FRA-011, FRA-021).
- **AGT-070** — a row gives its `operation_group_id` (FRA-050); TXL-060 too, below.
- **CSH-050, TXL-060** — a Fraction credits cash (FRA-020); TXL-060's rows give its `operation_group_id` and the operation they share (FRA-050, FRA-052).
- **CSH-080** — a Fraction's correction and removal are guarded as a sale's (FRA-030, FRA-040).
- **PRF-030, PRF-070, PRF-083, PRF-084, ACD-056, GPF-030, GPF-040** — a Fraction counts as a sale (FRA-022).
- **SYN-038** — version 23 ships the type and `operation_group_id` (FRA-051).
- **EXP-020, EXP-026, EXP-031, EXP-032, EXP-051** — the type, the column, the lots, version 6, not imported (FRA-051).

---

## Open Questions

- [x] Its own operation, or a part of the event? — Its own, recorded, corrected and removed alone; recorded alongside its operation as an aid, grouped by a loose `operation_group_id` (owner, 2026-11-29, #525).
- [x] Its date? — The day it was paid (owner, 2026-11-29).
- [x] What it does? — It sells the fraction, the operation having brought the whole entitlement in; under FIFO the oldest lots first (owner, 2026-11-29). The US, French and German practices treat it as a sale of the fraction.
- [x] Removing a group? — An explicit removal of the group removes every line carrying it; removing one line removes only it (owner, 2026-11-29).
- [x] Recording a group? — In one coherent write, all or nothing (owner, 2026-11-29: lines are created and removed either one by one or as a coherent block).
- [x] Does a Fraction end an unrecorded-split warning (MKT-231)? — No: the split or the free shares recorded with the whole entitlement do (owner, 2026-11-29).
- [ ] A transfer in a group? — No recording gives a transfer's side a group yet; to settle before one does (TRF-040 removes both sides).
- [x] A Fraction recorded with its operation, dated before it? — Refused; recorded or corrected on its own, any date (owner, 2026-11-29, #525).
- [x] The cash's currency? — The account's, as the broker credits it (agent's choice, #525: the statement's figure, no rate to type).
