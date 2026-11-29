# Business Rules — Cost Basis Method (CBM)

## Context

Each account has a cost basis method: the weighted average (TRX-030), the rule in France and Italy, or first in, first out, the rule in Germany, Spain and Poland, so a user sees the realized gains their broker and tax office see (#395). The method is preselected from the account's country (ADR-025) and changeable, a change recomputing the account's history. Under FIFO a holding is a queue of lots, and what leaves it takes the oldest first. A transfer carries the lots it moves to the receiving account, each with its acquisition date and cost (CBM-024).

---

## Entity Definition

### Account (amended)

| Field               | Business meaning                                                                         |
| ------------------- | ---------------------------------------------------------------------------------------- |
| `cost_basis_method` | How the account sets the cost of the units that leave it: the weighted average, or FIFO. |

### Lot

Under FIFO, the units one transaction brought into a holding, or that a transfer in carried from another account (CBM-024), with their acquisition date and cost. A lot belongs to its holding and is derived from the account's transactions on every replay: none is stored but the lots a transfer's sides carry, and a holding's lots are read as CBM-034 says.

| Field         | Business meaning                                                                                                                                                                                                                                                                |
| ------------- | ------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| `acquired_on` | The date of the transaction that brought the units in; for a lot a transfer in carried, the date the sending account acquired it on; for the one lot of a transfer in from an account under the weighted average or carrying none, the transfer's date (CBM-024 (a), (c), (f)). |
| `quantity`    | The units it brought in, rescaled by the splits since.                                                                                                                                                                                                                          |
| `cost`        | What those units cost when they came in, in the account's currency, fees included.                                                                                                                                                                                              |
| `remaining`   | The units it still holds: none once taken whole, fewer after a fee (CBM-022, CBM-023).                                                                                                                                                                                          |
| `free`        | Whether it came from free shares or interest, whatever its cost (CBM-020).                                                                                                                                                                                                      |

---

## Business Rules

### Eligibility and Initiation (010–019)

**CBM-010 — One method per account (backend)**: Every account has exactly one cost basis method, the weighted average or FIFO; it applies to every holding of the account. Its cash line is not affected: cash is its own unit, at an average price of one (CSH, Holding entity).

**CBM-011 — The method a new account starts with (backend)**: A new account takes the method its country implies (ADR-025): the country of its wrapper when the wrapper belongs to a country's list (ACC-040), otherwise the account's country, its own or the portfolio's (ACC-041). France and Italy imply the weighted average; Germany, Spain and Poland FIFO; every other country the weighted average. A method chosen at creation (CBM-011A) and an account a synced change creates (CBM-012B) are the exceptions.

**CBM-011A — A method chosen at creation (backend)**: A new account takes the method chosen at its creation, whatever its country implies; with none chosen, it takes the one CBM-011 says.

**CBM-012 — Accounts that existed before (backend)**: An account that existed before the method did is on the weighted average, and none of its figures moves.

**CBM-012A — A change from an older device (backend)**: An account change synced from a device that predates the method leaves the account's method as it is (SYN-035).

**CBM-012B — An account an older device created (backend)**: An account a synced change creates takes the method the change carries, and the weighted average when the change predates the method.

**CBM-013 — The method stays put (backend)**: Once an account is created, only a change of method (CBM-030) or a synced change of the account (CBM-012A, CBM-033) changes it: editing its name, bank, currency, country or wrapper leaves it, and so would a change of the portfolio's country (ACC-041).

**CBM-014 — The method a country implies is read (backend)**: For a country (none: the portfolio's) and a wrapper (none, or any of the lists), the method a new account would start with (CBM-011) is read, with the country it comes from: the wrapper's, the account's or the portfolio's. A wrapper the lists do not hold is read as none; a country with no rules of its own, well formed or not, implies the weighted average and is named as given. Reading it changes nothing and cannot fail.

### Creation (020–029)

**CBM-020 — What brings a lot in (backend)**: Under FIFO, each purchase and opening balance brings one lot in, dated the transaction's date, at its `total_amount`; free shares (FSD-022) and interest on an asset line (INT-024) bring one lot in at no cost; a transfer in brings the lots CBM-024 says, and a share exchange's received side those SHX-023 says. A spin-off's received side brings one lot for each lot of the original (SHX-023A).

**CBM-021 — The order of the lots (backend)**: Lots are ordered by acquisition date, then in the order the replay meets them (TRX-036).

**CBM-022 — What leaves takes the oldest lots first (backend)**: Under FIFO: (a) a sale, a write-off (WOF-020), a transfer out (TRF-020) and a share exchange's given side (SHX-020) take their quantity from the oldest lots first; (b) a lot taken whole leaves with its whole cost, a lot taken in part with its cost in proportion to the units taken, rounded down, the rest staying with its units still held; (c) a sale's realized P&L is its `total_amount` minus the cost of the units it took; (d) a write-off's is minus that cost (WOF-021); (e) a transfer out and a share exchange's given side move that cost and realize nothing (TRF-023, SHX-020). A spin-off's given side takes no units: each lot keeps its units and gives a share of its cost (SHX-020A). A Fraction takes its units so (FRA-021).

**CBM-023 — A fee in units shrinks every lot (backend)**: Under FIFO, a management fee taken in units (FEE-023) takes from every lot the same share of its units, each lot keeping its cost; nothing is realized and the holding's cost is unchanged, as under the weighted average (owner, 2026-11-07, on #514). Each lot's units kept are rounded down, and the units that rounding leaves over go to the most recent lot, so the lots add up to the quantity FEE-028 computes.

**CBM-024 — A transfer carries its lots (backend)**: Under FIFO in the receiving account: (a) a transfer in brings the lots its transfer out took from the sending account (CBM-022), oldest first, each with the date it was acquired on, the units taken from it, their cost and whether it came from free shares or interest (CBM-020); (b) each lot's cost is the cost it left with, rounded down, converted at the transfer's rate (TRF-022), rounded down, what those roundings leave over going to the most recent lot, so the lots add up to the cost each side moved; (c) a transfer in from an account under the weighted average brings one lot dated the transfer's date, at the cost moved; (d) the lots take their place among the receiving holding's by their dates (CBM-021) from the transfer's date on: what left the receiving holding before the transfer is unchanged; (e) the lots follow the transfer out's as its cost does (TRF-025): a write in the sending account that changes the lots a transfer out takes rewrites the lots of both sides; (f) a transfer in that carries no lot — recorded before its sides carried lots, or arriving from a computer whose data format carries none — or whose lots do not add up to its quantity and cost, brings one lot dated the transfer's date, at its cost, until the next recording, correction or removal in its sending account re-costs it.

**CBM-025 — A split rescales every lot (backend)**: A split (SPL-020) rescales every lot's quantity by its factor, each keeping its cost. Each lot's rescaled units are rounded down, and the units that rounding leaves over go to the most recent lot, so the lots add up to the quantity SPL-020 computes.

**CBM-026 — The quantity never depends on the method (backend)**: A holding's quantity, and every check on it (SEL-030, FEE-027, SPL-012, SPL-021, WOF-010), is the same under either method.

**CBM-027 — The average price under FIFO (backend)**: Under FIFO, a holding's average price is the cost of its lots divided by its quantity, rounded down. A holding whose quantity reaches zero keeps the average price it had just before (TRX-040, SEL-026).

**CBM-028 — Cost left with no units (backend)**: A cost a holding keeps with no units — a fee that removed every unit (FEE-028), or under FIFO a lot that rounding left with none (CBM-023, CBM-025) — stays in the holding's cost and in its average price (CBM-027). Under the weighted average it is averaged into the units acquired next; under FIFO it leaves in full with the units taken when its lot's turn comes (CBM-022), whether by a sale, a write-off or a transfer out; a fee leaves it in place. A share exchange's given side counts as a transfer out does (SHX-020). A Fraction counts here as a sale does (FRA-021).

### Updates and Status Changes (030–039)

**CBM-030 — Changing the method (backend)**: The owner can change an account's method. (a) The change replays every holding of the account under the new method: every sale's and write-off's realized P&L, every holding's average price and every transfer out's cost are recomputed, and a transfer in that a recomputed transfer out feeds is re-costed as TRF-025 says. (b) The change and what it recomputes are saved together, or nothing is. (c) An unknown account is rejected with a specific error. (d) The change is signaled by `AccountUpdated` and `TransactionUpdated`. A share exchange of the account is re-costed with it (SHX-025). A Fraction's realized result is computed again so, as a sale's (FRA-021).

**CBM-030A — Who changes it (backend)**: An AI agent and the command line cannot change an account's method, nor choose one at creation: an account an AI agent creates takes the one CBM-011 says; no tool or command of theirs offers it.

**CBM-031 — Choosing the method in place (backend)**: Setting an account's method to the one it has changes nothing and is accepted: nothing is recomputed, signaled or published.

**CBM-032 — Figures as of a date (backend)**: Every figure reconstructed as of a date — a holding's average price and realized P&L as of a day (TDI-010), in the account's details as of a past date and in an AI agent's preview (AGT-072) — follows the account's method.

**CBM-033 — The method is synced (backend)**: (a) The method is part of the account, carried to every device of the sync with it (SYN-038). (b) The device that changes it publishes what the change recomputed, its transfers in elsewhere and its share exchanges included (TRF-025, SHX-025). (c) A device that receives the change replays the account's holdings under the new method and takes the recomputed transactions as they were published. (d) A sale or a write-off recorded under the old method on another device and crossing the change is replayed under the new one wherever it lands. (e) A transfer out or a share exchange crossing it keeps the cost and the lots it was published with (SHX-025), as any transfer out a device receives (TRF-025, CBM-024), until a change of that transfer re-costs it. (f) An account change that outranks the change of method (CFR-020) carries the method it holds, and every device replays under the method that wins, so every device ends with the same figures (CFR-013). A Fraction is replayed so, as a sale (FRA-021).

**CBM-034 — A holding's lots are read (backend)**: Under FIFO, a holding's lots are read, oldest first, those taken whole included: each with the date it was acquired on, the units it brought in (rescaled by the splits since, each rescale rounded down), what they cost when they came in, less what a spin-off moved from it (SHX-020A), the units it still holds (none once taken whole, fewer after a fee, CBM-023) and whether it came from free shares or interest, whatever its cost (CBM-020). The account's method is read with them. An unknown account is rejected with a specific error.

**CBM-034A — No lot to read (backend)**: An account under the weighted average has no lot; a holding the account does not have, its cash line included, reads none.

**CBM-034B — An inconsistent history (backend)**: A history a merge left inconsistent is read as it stands (CFR-042): reading the lots refuses nothing.

---

## Open Questions

- [x] Per account or per portfolio? — Per account, preselected from the wrapper's country, changeable (owner, 2026-10-17, #395).
- [x] Other methods? — Weighted average and FIFO only (owner, 2026-10-17, #395).
- [x] The United Kingdom and the United States? — Their own methods (share pooling and 30-day matching; lot identification) are left until planned; until then they take the weighted average (owner, 2026-11-07, on #764).
- [x] A fee in units under FIFO? — Every lot shrinks, keeping its cost (owner, 2026-11-07, on #514).
- [x] A transfer between two accounts? — It carries its lots, one lot at average cost from a weighted-average sending account (owner, 2026-11-07, on #514; #788, CBM-024).
- [x] A transfer recorded before its sides carried lots? — It stays one lot dated the transfer until the next recording, correction or removal in its sending account re-costs it, as a transfer crossing a change does (TRF-025, CBM-024 (f)); no recomputation at launch (agent's choice, 2026-11-15, #788).
- [x] The date of the lot a weighted-average sending account gives? — The transfer's date: the average pools the purchases, so no one date is theirs (owner, 2026-11-15, #788).
