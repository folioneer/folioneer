# Architecture

Folioneer is a single-user Tauri 2 desktop app: React 19 + TypeScript on the frontend, Rust + SQLite on the backend, Specta-generated bindings for IPC, DDD for backend layering.

This file is a **map** — where code lives and what each place holds. Rules live in the rules docs, decisions in the ADRs; [`docs/README.md`](docs/README.md) says which document holds what.

## Stack

| Layer         | Tech                                                                                           |
| ------------- | ---------------------------------------------------------------------------------------------- |
| Desktop shell | Tauri 2 (single executable)                                                                    |
| Frontend      | React 19 + TypeScript, Zustand store, react-i18next                                            |
| Backend       | Rust, tokio, SQLite via sqlx (compile-time checked queries, offline cache in `.sqlx/`)         |
| IPC           | `src/bindings.ts`, generated from Rust by Specta (`just generate-types`, never edited by hand) |

## Backend (`src-tauri/src/`)

```
context/{bc}/        bounded contexts: account/, asset/ (older layout: domain/, repository/, service.rs)
                     currency/, account_import/, profile/, fee_schedule/ (the recurring fee of a holding, its periods and
                     the cursor of those already charged) (gold layout: application/, domain/, infrastructure/) — each with
                     api.rs (its Tauri commands), headless_api.rs (account/, asset/ and currency/: the entry
                     of the agent and the command line, B50), error.rs, mod.rs (its public surface)
context/account/     service.rs (what the service is built from, its saves and its events) and service/, one file
                     for each part it serves: account_life, queries, trade, income, return_of_capital, split, write_off, fraction,
                     share_exchange, management_fee, account_fee, cash_recording, transfer, cash_transfer,
                     transfer_replacement, correction, recording_batch, agent_marks, account_archiving,
                     profile_access; beside it, holding_note_service.rs and split_mark_service.rs;
                     domain/recording/ (one recording, and several tried in order on an account in memory)
context/account/domain/country/  what differs by country (ADR-025): one file per country behind `CountryRules`
use_cases/{theme}/{name}/  cross-context orchestrators, grouped by theme (B49): orchestrator.rs, api.rs, headless_api.rs (the
                     agent's and the command line's entry, B50), error.rs, mod.rs; transaction/ holds cash/ (deposit and withdrawal),
                     income/ (a dividend, interest), return_of_capital/ (capital an asset pays back, recorded and corrected), write_off/ (a quantity lost without proceeds),
                     management_fee/ (a one-off fee taken in units), fee_schedule/ (a holding's schedule, once
                     its account allows it), fee_generation/ (the fees a schedule owes), account_fee/, transfer/, share_exchange/,
                     trade/ (an opening balance, a purchase, a sale), split/ (a stock split, free shares), fraction/ (a fraction sold for cash, alone), correction/ (a recorded transaction corrected or removed, whoever asks), listing/ (the transactions and the lots read by name) and shared/ (the refusals, the figures as decimal text,
                     the preview's account as of a date, the agent's mark, the fraction sent with an operation);
                     market_data/ holds the price and rate fetches, backfills and readings, and shared/
                     (price movement, fetch scope, the chosen External provider, the fetch log and failures);
                     portfolio/ holds the accounts, assets and profiles created, chosen, read, edited, archived and
                     deleted, the first steps, and shared/ (the account summaries,
                     the outdated prices);
                     performance/ holds the performance of an account and of the whole portfolio;
                     files/ holds the account import (which finds the rows the account already holds), the data export, the backup and its restore;
                     support/ holds the problem report and the update checker
use_cases/shared/    what use cases share (Global Value, the cross-account performance, the entry by name and its lookup)
core/                legacy shared bucket: db.rs, portfolio_copy.rs (the copy at each change of version),
                     portfolio_store.rs (the portfolio saved and replaced whole), portfolio_candidate.rs (what may
                     replace it, checked apart), portfolio_folder.rs (the copies kept around it),
                     unopened_portfolio.rs (a portfolio too recent, replaced before it is open), start_failure.rs
                     (what stopped the portfolio from opening, its step and the kind of its error), way_back.rs
                     (the versions left, the failed update and the restore still to tell),
                     event_bus/ (Event enum), logger.rs, log_lines.rs (the log a problem report reads),
                     specta_builder.rs (the command registry), cash.rs
shared/              gold shared code: domain/ (amount.rs, quantity.rs; name.rs, whether two names are one, and their order; profile_id.rs, the default profile's),
                     infrastructure/ (app_directories, container, e2e_run, http, link_opener, program_path, scheduler/, uow,
                     window_lock)
lib.rs               the crate root: modules, the headless entry, tracing — the application core
app/                 the Tauri shell (feature `app`, B46): run.rs wires services, use cases and
                     dispatchers into the window; price_fetching.rs, its price-fetching paths;
                     demo_guard.rs, the demo's invoke guard; beside it, app_folders.rs, the
                     folders of its run, and refused_start.rs, a start whose portfolio could not
                     be opened
command_line/        the command line (CLI): an interface beside the shell, calling the same use cases without a window
demo/                the demo (DEM, ADR-026): its datasets, one per country, its read-only database, the switch (`in_portfolio!`)
                     every read command goes through, and the guard listing what runs while it is open
                     — a composition root for the demo's database: it builds the contexts and use cases over
                     it, and their `api.rs` name it back only for the switch, read once as a command starts
agent_connection/    the agent connection (AGT, ADR-023): the `--mcp` bridge, which holds no data, the local channel,
                     the owner's consent and the tools the running application serves to an agent
../cli/main.rs       `folioneer-cli`, the command line as a console program (installed beside the main one on Windows)
extensions.rs        the one file a build differs by: external data sources, the price providers offered (ADR-024) and update channel (ADR-020)
main.rs              entry point; `--scheduled-fetch` runs the daily download, `holding …` a command (CLI), `--mcp` the
                     agent bridge (AGT), all without a window
```

A context that needs what another keeps declares a port in its domain and the composition root (`shared/infrastructure/container.rs`) answers it: `account` reads the portfolio's country, which `currency` keeps beside the reference currency, through `PortfolioCountrySource`, answered by `PortfolioCountryFromSettings`.

## Frontend (`src/`)

```
bindings.ts          generated Tauri bindings
features/{name}/     one folder per feature: gateway.ts (the only caller of commands.*), sub-feature
                     folders (component + hook + test), shared/ (presenter, validation)
features/shell/      composition root: layout chrome and the modal mounts other features open
ui/                  M3 design primitives (Button, Field, Modal, Layout)
lib/                 cross-feature plumbing (legacy bucket; new code goes to infra/, F0)
i18n/                react-i18next config and locales (fr default, en fallback)
```

Data flow: component → hook → gateway → Tauri command (`api.rs`) → use case or service → repository → SQLite. While the demo is open, a read command runs on the demo's services instead, and every command its guard does not list is refused before it runs (ADR-026). Every write from the window publishes an event (`core/event_bus/event.rs`) — the headless starts (scheduled download, command line) publish none; the store listener in `src/lib/store.ts` re-fetches the affected slice.

## Elsewhere

- `e2e/` — WebDriver specs against the real app (`docs/e2e-rules.md`).
- `scripts/` — the harness, the architecture and rule-home checks, release and merge tooling.
- `src-tauri/migrations/` — SQLite migrations; `src-tauri/tests/` — integration tests and the golden portfolio.

Update this map when a top-level folder appears or moves; not for a new feature, command or use case.
