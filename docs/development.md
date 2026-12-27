# Build Folioneer from source

[![coverage](https://img.shields.io/codecov/c/github/folioneer/folioneer?label=coverage)](https://codecov.io/gh/folioneer/folioneer)
[![frontend](https://img.shields.io/codecov/c/github/folioneer/folioneer?flag=frontend&label=frontend)](https://codecov.io/gh/folioneer/folioneer?flags=frontend)
[![backend](https://img.shields.io/codecov/c/github/folioneer/folioneer?flag=backend&label=backend)](https://codecov.io/gh/folioneer/folioneer?flags=backend)

## Setup (Linux)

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

## Development

```bash
./scripts/start-app.sh
```

App opens automatically with hot reload.

## E2E setup (optional — run once)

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

## Build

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

## Documentation

- [Architecture](../ARCHITECTURE.md) — system design, bounded contexts, data flow
- [Frontend rules](frontend-rules.md) — React/TS conventions
- [Backend rules](backend-rules.md) — Rust/DDD conventions
