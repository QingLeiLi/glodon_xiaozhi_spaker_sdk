#!/bin/sh
# BusyBox-compatible helpers. Source from service.sh/native.sh; no persistent writes.
RUNTIME_ROOT=${XIAOAI_RUNTIME_ROOT:-/tmp/xiaoai}
LOG_MAX_BYTES=${XIAOAI_LOG_MAX_BYTES:-262144}
LOG_FILES=${XIAOAI_LOG_FILES:-3}
RUNTIME_MOUNTS=${XIAOAI_PROC_MOUNTS:-/proc/mounts}

runtime_memory_check() {
    rt_existing=$RUNTIME_ROOT
    while [ ! -d "$rt_existing" ]; do rt_existing=$(dirname -- "$rt_existing"); done
    rt_base=$(CDPATH= cd "$rt_existing" && pwd -P) || return 1
    rt_type=$(awk -v path="$rt_base" '
      $2 == "/" || path == $2 || index(path, $2 "/") == 1 { if (length($2)>best) {best=length($2); type=$3} }
      END {print type}' "$RUNTIME_MOUNTS") || return 1
    case "$rt_type" in tmpfs|ramfs) ;; *) echo 'ERROR: runtime/log storage must be a memory filesystem (tmpfs/ramfs).' >&2;return 1;;esac
}
runtime_log_check() {
    case "$LOG_MAX_BYTES:$LOG_FILES" in *[!0-9:]*|:*|*:) echo 'Invalid log limits.' >&2;return 1;;esac
    [ "$LOG_MAX_BYTES" -ge 4096 ] && [ "$LOG_MAX_BYTES" -le 1048576 ] && [ "$LOG_FILES" -ge 1 ] && [ "$LOG_FILES" -le 5 ] || { echo 'Invalid log limits.' >&2;return 1; }
    printf x | tail -c 1 >/dev/null || { echo 'tail -c is required for log rotation.' >&2;return 1; }
}
runtime_prepare() {
    [ ! -L "$RUNTIME_ROOT" ] || { echo 'ERROR: runtime root must not be a symlink.' >&2;return 1; }
    [ ! -L "$RUNTIME_ROOT/device" ] && [ ! -L "$RUNTIME_ROOT/audio" ] || { echo 'ERROR: project runtime directories must not be symlinks.' >&2;return 1; }
    mkdir -p "$RUNTIME_ROOT/device" "$RUNTIME_ROOT/audio" || return 1
    chmod 700 "$RUNTIME_ROOT" "$RUNTIME_ROOT/device" "$RUNTIME_ROOT/audio"
}
# copy-truncate keeps append-mode descriptors valid, including native subprocess stderr.
# Rotation is polled every two seconds; a burst can briefly exceed the threshold.
runtime_rotate() {
    case "$LOG_MAX_BYTES:$LOG_FILES" in *[!0-9:]*|:*) return 1;;esac
    [ "$LOG_MAX_BYTES" -ge 4096 ] && [ "$LOG_FILES" -ge 1 ] && [ "$LOG_FILES" -le 5 ] || return 1
    rt_log=$1
    [ -f "$rt_log" ] && [ ! -L "$rt_log" ] || return 0
    rt_extra=$LOG_FILES
    while [ "$rt_extra" -le 5 ]; do
        [ ! -f "$rt_log.$rt_extra" ] || rm -f "$rt_log.$rt_extra"
        rt_extra=$((rt_extra + 1))
    done
    rt_size=$(wc -c < "$rt_log") || return 1
    [ "$rt_size" -gt "$LOG_MAX_BYTES" ] || return 0
    (
    mkdir "$rt_log.rotate.lock" 2>/dev/null || exit 0
    trap 'rm -f "$rt_log.next"; rmdir "$rt_log.rotate.lock" 2>/dev/null || true' EXIT
    trap 'exit 130' INT
    trap 'exit 143' TERM
    rt_n=$((LOG_FILES - 1))
    while [ "$rt_n" -gt 1 ]; do
        rt_previous=$((rt_n - 1))
        [ ! -f "$rt_log.$rt_previous" ] || mv "$rt_log.$rt_previous" "$rt_log.$rt_n" || exit 1
        rt_n=$rt_previous
    done
    if [ "$LOG_FILES" -gt 1 ]; then
        if ! tail -c "$LOG_MAX_BYTES" "$rt_log" > "$rt_log.next" || ! mv "$rt_log.next" "$rt_log.1"; then
            exit 1
        fi
    fi
    : > "$rt_log"
    )
}
runtime_ticks() { sed 's/.*) //' "/proc/$1/stat" 2>/dev/null | awk '{print $20}'; }
runtime_watch() {
    rt_pid=$1;rt_ticks=$2;shift 2
    trap '' HUP
    trap 'exit 0' INT TERM
    while :; do
        for rt_file in "$@"; do runtime_rotate "$rt_file" || true; done
        kill -0 "$rt_pid" 2>/dev/null && [ "$(runtime_ticks "$rt_pid")" = "$rt_ticks" ] || break
        sleep 2
    done
}
runtime_watch_start() {
    rt_owner=$1;shift
    rt_start=$(runtime_ticks "$rt_owner")
    [ -n "$rt_start" ] || return 1
    (
        trap - EXIT INT TERM
        trap '' HUP
        runtime_watch "$rt_owner" "$rt_start" "$@"
    ) </dev/null >/dev/null 2>&1 &
}
