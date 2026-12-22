# Folioneer

[![coverage](https://img.shields.io/codecov/c/github/folioneer/folioneer?label=coverage)](https://codecov.io/gh/folioneer/folioneer)
[![frontend](https://img.shields.io/codecov/c/github/folioneer/folioneer?flag=frontend&label=frontend)](https://codecov.io/gh/folioneer/folioneer?flags=frontend)
[![backend](https://img.shields.io/codecov/c/github/folioneer/folioneer?flag=backend&label=backend)](https://codecov.io/gh/folioneer/folioneer?flags=backend)

Personal portfolio manager for desktop — track your financial assets across multiple accounts, record purchases, monitor positions, and follow your cost basis over time. All data is stored locally on your device.

Built with Tauri 2, React 19, and Rust.

## Quick Start

### Setup (Linux)

The steps below bootstrap a fresh machine end-to-end. Run them in order.

**1. System libraries (Tauri Linux build deps — requires sudo)**

```bash
sudo apt update && sudo apt install -y pkgconf libwebkit2gtk-4.1-dev libgtk-3-dev libsoup-3.0-dev librsvg2-dev libssl-dev libayatana-appindicator3-dev libxdo-dev
```

(On Ubuntu 22.04 and earlier, replace `pkgconf` with `pkg-config`.)

**2. Rust toolchain (user-local)**

```bash
curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --default-toolchain none
. "$HOME/.cargo/env"
rustup toolchain install   # in the repository: installs the version rust-toolchain.toml names
```

**3. `just` task runner + `sqlx-cli`**

```bash
cargo install just
cargo install sqlx-cli --no-default-features --features sqlite
```

**4. Node.js via nvm (user-local)**

```bash
curl -o- https://raw.githubusercontent.com/nvm-sh/nvm/v0.40.1/install.sh | bash
. "$HOME/.nvm/nvm.sh"
nvm install --lts
nvm use --lts
```

**5. Clone and install project deps**

```bash
git clone https://github.com/folioneer/folioneer.git
cd folioneer
npm install
```

**6. Verify**

```bash
just release-check
```

This runs lint + format + typecheck + tests + the build for both backend and frontend. If it goes green, the environment is ready.

(Version requirements: `package.json` and `src-tauri/Cargo.toml`. macOS/Windows: install Rust via https://rustup.rs and Node via https://nodejs.org; system-library step is Linux-only.)

### Development

```bash
./scripts/start-app.sh
```

App opens automatically with hot reload.

### E2E setup (optional — run once)

E2E tests drive the real Tauri app via WebDriver and need two extra binaries that aren't part of the normal Tauri toolchain:

**1. WebKit WebDriver + Xvfb (system, requires sudo)**

```bash
sudo apt install -y webkit2gtk-driver xvfb
```

`webkit2gtk-driver` provides the `WebKitWebDriver` binary that `tauri-driver` proxies to. `xvfb` is only required for headless runs (`npm run test:e2e:ci`); skip it if you only need `npm run test:e2e` against your real display.

**2. tauri-driver (user-local, must match the project's Tauri version)**

```bash
cargo install tauri-driver --version 2.2.0 --locked
```

The version must match the one CI's E2E job installs (phileggel/tauri-ci). Run a fresh `cargo install ... --locked` whenever it changes.

**3. Run the suite**

```bash
npm run test:e2e      # uses your current $DISPLAY
npm run test:e2e:ci   # uses xvfb-run in its own D-Bus session, as CI does
```

Specs live in `e2e/` and follow `docs/e2e-rules.md`. Each spec seeds its own state via IPC (`e2e/helpers/seed.ts`) and tears down via the wdio harness — no shared global fixtures.

### Build

```bash
npm run tauri -- build
```

Output: `src-tauri/target/release/bundle/`

## Code Quality

```bash
python3 scripts/check.py   # Full check (tests, lint, build, types)
npm run test               # Frontend tests only
cd src-tauri && cargo test # Backend tests only
```

## Command line

The installed program records an opening balance, a purchase, a sale, a dividend, a deposit, a withdrawal or a price without opening a window. Close the window first: a command that records refuses while it is open; the lists answer anyway.

```
folioneer holding open --account "PEA" --asset CW8 --quantity 10 --total-cost 4950 [--date 2026-09-28] [--json]
folioneer holding buy  --account "PEA" --asset CW8 --quantity 2 --price 495.10 [--fees 1.99] [--rate 1] [--date …] [--note "…"] [--json]
folioneer holding buy  --account "PEA" --asset CW8 --quantity 2 --total 992.19 [--fees 1.99] …
folioneer holding sell …same options as buy…
folioneer holding dividend --account "PEA" --asset CW8 --amount 12.50 [--rate 1] [--date …] [--note "…"] [--json]
folioneer account deposit  --account "PEA" --amount 1500 [--date …] [--note "…"] [--json]
folioneer account withdraw --account "PEA" --amount 200 …
folioneer account list        # the accounts: what --account takes
folioneer asset list          # the assets: what --asset takes (--archived for the archived ones)
folioneer asset add --name "ASML Holding" --reference ASML --kind Listed --isin NL0010273215 --currency EUR [--exchange XAMS] [--class Stocks]
folioneer asset add --name "Flat in Lyon" --reference LYON --kind Custom --currency EUR   # --kind Listed, Crypto or Custom, or a --class alone
folioneer asset price --asset CW8 --price 512.30 [--date 2025-12-31] [--json]
folioneer --help              # the commands, with examples
folioneer holding buy --help  # one command's options and defaults
```

`--account` is the account's name; `--asset` is the asset's name, its reference or its ISIN, or `REFERENCE@EXCHANGE` (`ASML@XAMS`) when two assets share a reference; case does not matter. Amounts are decimals with a dot: `--price` and a dividend's `--amount` are in the asset's currency; `--total`, `--total-cost`, `--fees` and a deposit's or a withdrawal's `--amount` are in the account's; `--rate` is the exchange rate from the asset's currency to the account's. A command prints one `Recorded:` or `Refused:` line — or one JSON object with `--json` — and exits with 0 when it recorded, 1 when it was refused, 2 when the command itself is wrong — it then prints the mistake, the closest command or option when one was mistyped, and the help to run.

- **Linux** — the program itself: `folioneer holding …` once the `.deb` is installed, or the AppImage's path with the same arguments (`~/Applications/Folioneer.AppImage holding …`).
- **Windows (PowerShell)** — the console program installed beside the main one:
  `& "$env:LOCALAPPDATA\Folioneer\folioneer-cli.exe" holding buy --account "PEA" --asset CW8 --quantity 2 --price 495.10`
  then `$LASTEXITCODE` holds the exit code.
- **WSL** — the same Windows program by its path, working on the Windows portfolio:
  `/mnt/c/Users/<you>/AppData/Local/Folioneer/folioneer-cli.exe holding …`
  (the Linux program run inside WSL keeps a separate portfolio of its own, and refuses while none exists).

## AI Agents (Model Context Protocol)

An AI agent — Claude, Codex, GitHub Copilot — can read the portfolio, an account's transactions, a holding's lots, an asset's price at a date, and the rules behind a holding's figures, add an asset it does not have yet and record opening balances, purchases, sales, dividends, deposits, withdrawals, splits, free shares and prices through the application while it is open, on Linux and on Windows. Nothing answers when Folioneer is closed.

1. In Folioneer, **Settings → Allow AI agents to connect** (off by default).
2. Below the setting, choose your AI agent client and copy what it needs: it already holds the path of Folioneer on this computer. By hand, the bridge is the installed program with `--mcp`; `<path>` stands for the program's full path (`/usr/bin/folioneer` with the `.deb`, the AppImage's own file, `%LOCALAPPDATA%\Folioneer\folioneer.exe` on Windows):
   - **Claude Code**: `claude mcp add --scope user folioneer -- "<path>" --mcp`.
   - **Claude Desktop**: with the Windows installer or the `.deb`, download `Folioneer-<version>.mcpb` from the same release and open it; Claude Desktop installs Folioneer's tools after one confirmation. Otherwise add the block below to `~/.config/Claude/claude_desktop_config.json` (on Windows `%APPDATA%\Claude\claude_desktop_config.json`), then restart it.
   - **Codex**: `codex mcp add folioneer -- "<path>" --mcp`; its editor extension and its application share it.
   - **VS Code with GitHub Copilot**: add the block below to `.copilot/mcp-config.json` in your home folder, with `"type": "stdio"` beside `"command"`.
   - **Another client**: add the block below to its MCP configuration.

     ```json
     {
       "mcpServers": {
         "folioneer": { "command": "<path>", "args": ["--mcp"] }
       }
     }
     ```

     In JSON, a Windows path doubles its backslashes.

3. At the AI agent's first call, Folioneer asks you to allow or refuse the connection. A yes lasts until you click **Disconnect** in the header or close Folioneer.

What an AI agent recorded is marked in the account journal ("Recorded by"). An AI agent can correct or cancel what an AI agent recorded, in this session or an earlier one; for a transaction you typed it can only ask you, one at a time — Folioneer shows it in full and you remove it or refuse. It reads no file.

## Importing a broker's history

An account's history is imported from its broker's CSV export through an import mapper. Folioneer ships built-in presets for some brokers:

- [Interactive Brokers](src-tauri/presets/interactive-brokers.md) — two Flex Queries, Trades and Cash Transactions.
- [Scalable Capital](src-tauri/presets/scalable-capital.md) — the transactions export.

## Documentation

- [Architecture](ARCHITECTURE.md) — system design, bounded contexts, data flow
- [Frontend Rules](docs/frontend-rules.md) — React/TS conventions
- [Backend Rules](docs/backend-rules.md) — Rust/DDD conventions

## License

Copyright (c) 2026 Philippe Eggel.

Folioneer is free software under the **GNU Affero General Public License, version 3 or (at your option) any later version** — see [LICENSE](LICENSE).

Why the AGPL: a tool people trust with their finances should stay open to inspection, and whoever builds on it — including by running it as a service — should publish what they change. The licence applies to everyone but does not bind the copyright holder, who may also offer the code under other terms; outside contributions are closed for now. Everything the application ships is under licences compatible with it (MIT, Apache-2.0, ISC, BSD, Zlib, Unicode, Unlicense, 0BSD, OFL-1.1 for the fonts, and five transitive MPL-2.0 crates); `just licence-check` refuses a dependency that would change that.
