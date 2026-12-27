# Folioneer

**Track your investments on your own computer, and let your AI agent keep them up to date.**

[**Download for Windows or Linux**](https://folioneer.com/#download) · [Website](https://folioneer.com) · [Getting-started guide](https://folioneer.com/guide.html)

![The performance of a portfolio month by month, with its value over time (the demo's invented data)](docs/images/performance.png)

Folioneer brings all your investment accounts together and shows what you have really earned. Your portfolio is stored on your computer: there is no account to create. It is free and open source.

> **Alpha version.** It may contain errors: save a backup regularly, in Settings › Your data.

## What it does for you

- **All your accounts in one place.** Brokerage accounts, pensions, life insurance, in several currencies.
- **What you have really earned.** Your gains and your performance by month and by year, calculated from your transactions.
- **Your history, brought in.** Start from today's positions, or import your broker's CSV file. [Interactive Brokers](src-tauri/presets/interactive-brokers.md) and [Scalable Capital](src-tauri/presets/scalable-capital.md) are ready to use; for another broker, you say once which column is which.
- **Your data stays yours.** Save a backup and restore it whenever you want, or export everything.
- **In English, French and German.**

## With your AI agent, if you want

![Folioneer asks before an AI agent connects](docs/images/agent-request.png)

Give Claude a purchase confirmation: it records the purchase in Folioneer. Ask it a question: it answers with your real figures.

- **You stay in control.** The connection is off by default, and you allow each one.
- **You see what it did.** What it records is marked with its name.
- **Your own entries are protected.** Before changing a transaction you typed, it asks you.

It works with Claude Desktop, Claude Code, Codex, GitHub Copilot and other MCP clients. What the agent reads is sent to the AI service you use. [How to connect it](https://folioneer.com/guide.html#agent) · [every client, in detail](docs/ai-agents.md)

## Install

Windows 10 or 11, and Linux (Ubuntu 24.04 or as recent). The [download page](https://folioneer.com/#download) shows each step, including the warning Windows displays because the installer is not signed yet. There is no macOS version yet.

## Tell us what you think

A problem, a question, an idea: [contact@folioneer.com](mailto:contact@folioneer.com), or **Report a problem** in the application.

## For developers

Built with Tauri 2, React 19 and Rust. [Build it from source](docs/development.md) · [Architecture](ARCHITECTURE.md) · [Command line](docs/command-line.md)

## License

Copyright (c) 2026 Philippe Eggel.

Folioneer is free software under the **GNU Affero General Public License, version 3 or (at your option) any later version** — see [LICENSE](LICENSE).

Why the AGPL: a tool people trust with their finances should stay open to inspection, and whoever builds on it — including by running it as a service — should publish what they change. The licence applies to everyone but does not bind the copyright holder, who may also offer the code under other terms; outside contributions are closed for now. Everything the application ships is under licences compatible with it (MIT, Apache-2.0, ISC, BSD, Zlib, Unicode, Unlicense, 0BSD, OFL-1.1 for the fonts, and five transitive MPL-2.0 crates); `just licence-check` refuses a dependency that would change that.
