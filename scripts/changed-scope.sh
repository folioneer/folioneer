#!/usr/bin/env bash
# changed-scope.sh — classify a list of changed paths (stdin, one per line)
# into the local check scope they need, so the git hooks run only what a
# change can affect. Prints exactly one word:
#
#   none      nothing a local check covers (workflows, scripts, hooks, justfile)
#   docs      Markdown only (the hooks run prettier on Markdown whenever any is
#             present, whatever the scope)
#   frontend  src/, e2e/, package.json, the TS/Vite/Biome configs, root web files,
#             the JSON files Biome checks (the root's, .claude/'s)
#   backend   src-tauri/ (except Markdown), the Rust version
#   both      frontend and backend; src/bindings.ts, which a backend test compares with
#             what the core generates
#
# Use:
#   git diff --cached --name-only --diff-filter=ACMR | bash scripts/changed-scope.sh
set -euo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/usage-log.sh"

frontend=0
backend=0
docs=0

while IFS= read -r path; do
    [[ -z "$path" ]] && continue
    case "$path" in
        *.md) docs=1 ;;
        scripts/*|.github/*|.githooks/*|docs/*|screenshots/*) ;;
        src-tauri/*|rust-toolchain.toml) backend=1 ;;
        src/bindings.ts) frontend=1; backend=1 ;;
        src/*|e2e/*|public/*|package.json|package-lock.json|index.html|biome.json|\
        tsconfig*.json|vite.config.*|vitest.config.*|wdio.conf.*|*.css|*.ts|*.tsx|*.js|*.mjs|*.json)
            frontend=1 ;;
        *) ;;
    esac
done

if [[ $frontend == 1 && $backend == 1 ]]; then echo both
elif [[ $frontend == 1 ]]; then echo frontend
elif [[ $backend == 1 ]]; then echo backend
elif [[ $docs == 1 ]]; then echo docs
else echo none
fi
