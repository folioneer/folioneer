# run-log.sh — sourced by a script after usage-log.sh: its whole output in a log of its own.
#
# Use:   . "$(dirname "${BASH_SOURCE[0]}")/run-log.sh"
#        run_log_start <folder>
# From then on everything the script prints goes to the screen and to
# <folder>/<UTC time>-<pid>.log, however the script was started; a failed run's log is
# renamed `…-failed.log` when it exits. Each run writes its own file, so the next run never
# replaces it; only the newest RUN_LOGS_KEPT (default 10) are kept.
#
# It defines `on_exit` (usage-log.sh calls it): a script with its own calls `run_log_end`
# from it.

run_log_start() {
    _run_log_folder=$1
    mkdir -p "$_run_log_folder"
    # Microseconds: two runs in one second still sort by their start (`date +%N` is GNU-only).
    _run_log="$_run_log_folder/$(python3 -c 'import datetime as d; print(d.datetime.now(d.timezone.utc).strftime("%Y%m%dT%H%M%S.%fZ"))')-$$.log"
    exec > >(tee "$_run_log") 2>&1
    _run_log_tee=$!
    echo "log: $_run_log"
}

run_log_end() {
    [ -n "${_run_log:-}" ] || return 0
    # The output closed, tee ends: the log is whole before it is renamed or counted.
    exec >/dev/null 2>&1
    wait "$_run_log_tee" 2>/dev/null || true
    if [ "${_usage_log_code:-0}" -ne 0 ]; then
        mv -f "$_run_log" "${_run_log%.log}-failed.log"
    fi
    # The names start with the time: in name order, the oldest first.
    local kept=${RUN_LOGS_KEPT:-10} logs
    logs=("$_run_log_folder"/*.log)
    local surplus=$((${#logs[@]} - kept)) i
    for ((i = 0; i < surplus; i++)); do rm -f "${logs[i]}"; done
}

on_exit() { run_log_end; }
