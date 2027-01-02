#!/usr/bin/env bash
# e2e.sh — the E2E suite under xvfb, the one way CI (`npm run test:e2e:ci`) and `just e2e`
# start it. Given spec files, it runs those only.
#
# Use: just e2e [spec…]     (or: bash scripts/e2e.sh [spec…])
#
# wdio is called directly: through `npm run`, a --spec reaches npm and not the runner.
#
# The suite has a bus and a runtime folder of its own: the services that bus starts (the
# desktop portal among them) put their sockets and mounts in XDG_RUNTIME_DIR, and in the
# session's they take the place of the desktop's.
#
# Its data, settings and cache are its own too: in the session's, the window would write its
# preferences over the installed application's, which FOLIONEER_E2E_DATA_DIR does not move.
#
# No `-e`: the suite's exit code is kept, and the folder is removed after a failure too.
set -uo pipefail
. "$(dirname "${BASH_SOURCE[0]}")/usage-log.sh"
cd "$(dirname "${BASH_SOURCE[0]}")/.." || exit 1

runtime=$(mktemp -d "${TMPDIR:-/tmp}/folioneer-e2e-XXXXXX") || exit 1

# The document portal and gvfs mount the user's files in it: what is still mounted is unmounted,
# never deleted through (`--one-file-system`).
on_exit() {
    local mounted
    while read -r mounted; do
        fusermount3 -u -z "$mounted"
    done < <(findmnt -rno TARGET | grep -F "$runtime/")
    rm -rf --one-file-system "$runtime"
}

args=()
for spec in "$@"; do
    args+=(--spec "$spec")
done
env -u WAYLAND_DISPLAY GDK_BACKEND=x11 XDG_RUNTIME_DIR="$runtime" \
    XDG_DATA_HOME="$runtime/data" XDG_CONFIG_HOME="$runtime/config" XDG_CACHE_HOME="$runtime/cache" \
    dbus-run-session -- \
    xvfb-run --auto-servernum npx wdio run wdio.conf.ts "${args[@]}"
