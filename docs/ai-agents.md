# AI agents (Model Context Protocol)

An AI agent — Claude, Codex, GitHub Copilot — can read the portfolio, an account's transactions, a holding's lots, an asset's price at a date, and the rules behind a holding's figures, add an asset it does not have yet and record opening balances, purchases, sales, dividends, deposits, withdrawals, splits, free shares and prices through the application while it is open, on Linux and on Windows. Nothing answers when Folioneer is closed.

1. In Folioneer, **Settings → Allow AI agents to connect** (off by default).
2. Below the setting, choose your AI agent client and copy what it needs: it already holds the path of Folioneer on this computer. By hand, the bridge is the installed program with `--mcp`; `<path>` stands for the program's full path (`/usr/bin/folioneer` with the `.deb`, the AppImage's own file, `%LOCALAPPDATA%\Folioneer\folioneer.exe` on Windows):
   - **Claude Code**: `claude mcp add --scope user folioneer -- "<path>" --mcp`.
   - **Claude Desktop**: with the Windows installer or the `.deb`, download `Folioneer-<version>.mcpb` from the same release (the setting gives its address) and open it; Claude Desktop installs Folioneer's tools after one confirmation. Otherwise add the block below to `~/.config/Claude/claude_desktop_config.json` (on Windows `%APPDATA%\Claude\claude_desktop_config.json`), then restart it.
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
