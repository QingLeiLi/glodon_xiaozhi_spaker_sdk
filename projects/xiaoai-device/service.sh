#!/bin/sh
# BusyBox /bin/sh deployment entry. Run with: sh service.sh start
set -eu
umask 077
PATH=/usr/sbin:/usr/bin:/sbin:/bin:${PATH:-}
export PATH
HOME_DIR=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
BIN=$HOME_DIR/xiaoai-device
CONFIG=${XIAOAI_DEVICE_CONFIG:-$HOME_DIR/device.json}
# Package-local ALSA configuration leaves the firmware configuration intact.
if [ -r "$HOME_DIR/alsa.conf" ]; then
  ALSA_CONFIG_PATH=$HOME_DIR/alsa.conf
  export ALSA_CONFIG_PATH
fi
RUNTIME_HELPER=$HOME_DIR/runtime.sh
[ -r "$RUNTIME_HELPER" ] || RUNTIME_HELPER=$HOME_DIR/../shared/runtime.sh
if [ -r "$RUNTIME_HELPER" ]; then . "$RUNTIME_HELPER"; fi
RUNTIME_ROOT=${RUNTIME_ROOT:-/tmp/xiaoai}
RUNTIME=$RUNTIME_ROOT/device
SOCKET=$RUNTIME/control.sock
PID_FILE=$RUNTIME/service.pid
LOG=$RUNTIME/service.log
LOCK=$RUNTIME/deploy.lock

say() { printf '%s\n' "$*"; }
die() { say "ERROR: $*" >&2; exit 1; }
usage() {
  say 'Usage: sh service.sh [start|stop|restart|status|inspect|check|logs|info|doctor|capabilities|call|autostart enable|disable|status]'
  say '  call reads a control JSON from stdin.'
  say "  Config: $CONFIG"
  say '  Credentials and listen address are fixed in device.json by the root build.'
}
runtime() {
  [ ! -L "$RUNTIME" ] || die "$RUNTIME must not be a symlink"
  mkdir -p "$RUNTIME"
  chmod 700 "$RUNTIME"
}
lock() {
  [ ! -d $RUNTIME_ROOT/upload.lock ] || die 'An upload is replacing a service; retry when it finishes.'
  runtime
  mkdir "$LOCK" 2>/dev/null || die "Another deployment command owns $LOCK; inspect its owner file before removing a stale lock."
  printf '%s\n' "$$" > "$LOCK/owner"
  trap 'rm -f "$LOCK/owner"; rmdir "$LOCK" 2>/dev/null || true' EXIT
  trap 'exit 130' INT
  trap 'exit 143' TERM
  [ ! -d "$RUNTIME_ROOT/upload.lock" ] || die 'An upload is replacing a service.'
}
ticks() {
  # Remove the parenthesized comm field, which can contain spaces.
  sed 's/.*) //' "/proc/$1/stat" 2>/dev/null | awk '{print $20}'
}
load_pid() {
  [ -f "$PID_FILE" ] || return 1
  read -r service_pid service_ticks < "$PID_FILE" || return 1
  case "$service_pid:$service_ticks" in *[!0-9:]*|:*|*:) return 1 ;; esac
  [ "$service_pid" -gt 1 ] || return 1
}
arguments_match() {
  [ -r "/proc/$service_pid/cmdline" ] || return 1
  [ "$(tr '\000' '\n' < "/proc/$service_pid/cmdline")" = "$(printf '%s\n' "$BIN" --socket "$SOCKET" serve --config "$CONFIG")" ]
}
matches() {
  kill -0 "$service_pid" 2>/dev/null || return 1
  [ "$(ticks "$service_pid")" = "$service_ticks" ] || return 1
  # Atomic replacement can unlink the old ELF while it is still running.
  # Accept only this exact deleted path, with the original start time and all
  # managed arguments. Other directories, PID reuse and different configs fail.
  process_exe=$(readlink "/proc/$service_pid/exe" 2>/dev/null) || return 1
  case "$process_exe" in "$BIN"|"$BIN (deleted)") ;; *) return 1 ;; esac
  arguments_match
}
inspect() {
  say "PID file: $PID_FILE"
  load_pid || { say 'No valid managed PID record.'; return 1; }
  say "PID: $service_pid"
  say "Recorded start ticks: $service_ticks"
  say "Current start ticks: $(ticks "$service_pid")"
  say "Expected executable: $BIN"
  say "Actual executable: $(readlink "/proc/$service_pid/exe" 2>/dev/null || true)"
  if arguments_match; then say 'Managed arguments: match'; else say 'Managed arguments: differ or unavailable'; fi
  if matches; then say 'Identity: matches'; else say 'Identity: differs; no signal sent'; return 1; fi
}

check() {
  [ "$(id -u)" = 0 ] || die 'Run as root on the speaker.'
  [ "$(uname -s)" = Linux ] || die 'This package runs on the speaker Linux system, not on the development computer.'
  case "$(uname -m)" in arm*|aarch64) ;; *) die 'Expected ARM Linux userspace.' ;; esac
  missing=0
  for cmd in awk cat chmod head mkdir mktemp mv readlink rm rmdir sed sha256sum sleep tail tr wc; do
    if ! command -v "$cmd" >/dev/null 2>&1; then say "MISSING deployment command: $cmd"; missing=1; fi
  done
  [ "$missing" = 0 ] || die 'Install/provide the missing deployment requirements listed above.'
  [ -f "$BIN" ] && [ ! -L "$BIN" ] || die "Missing regular binary: $BIN"
  [ -s "$CONFIG" ] && [ ! -L "$CONFIG" ] || die "Missing regular config: $CONFIG"
  (cd "$HOME_DIR" && sha256sum -c SHA256SUMS) || die 'Binary checksum mismatch; upload the complete package again.'
  [ -r "$RUNTIME_HELPER" ] || die 'Missing runtime.sh'
  runtime_memory_check || exit 1
  runtime_log_check || exit 1
  for file in "$BIN" "$HOME_DIR/service.sh"; do [ -x "$file" ] || chmod 755 "$file"; done
  if [ "$(uname -m)" != aarch64 ]; then
    [ -e /lib/ld-linux-armhf.so.3 ] || die 'Missing /lib/ld-linux-armhf.so.3; this ELF requires ARM hard-float glibc userspace.'
  fi
  "$BIN" --version || die 'ELF cannot run; check GLIBC/loader errors above and upload permissions/mount options.'
  say "Kernel: $(uname -r); architecture: $(uname -m)"
  required_commands='mphelper amixer aplay ubus miplayer killall pidof /usr/sbin/tts_play.sh /bin/show_led /bin/shut_led'
  if [ -r "$HOME_DIR/alsa.conf" ]; then
    [ -r /usr/share/alsa/alsa.conf ] || die 'Missing ALSA base configuration: /usr/share/alsa/alsa.conf'
    required_commands='amixer aplay dd'
    for cmd in $required_commands; do command -v "$cmd" >/dev/null 2>&1 || die "Missing ALSA command: $cmd"; done
  fi
  say 'Device commands (profile determines supported capabilities):'
  for cmd in $required_commands; do
    if command -v "$cmd" >/dev/null 2>&1; then say "  OK      $cmd"; else say "  MISSING $cmd"; fi
  done
  [ -d /proc/asound ] || say 'WARNING: /proc/asound is missing; verify ALSA before PCM playback.'
  say "Config: $CONFIG; HTTP listen/token are loaded by the binary."
  say 'Native backend; optional capabilities still require real hardware testing.'
}
stop() {
  if [ ! -e "$PID_FILE" ]; then say 'Not managed by this directory (no PID file).'; return; fi
  load_pid || die 'Invalid PID file; inspect it manually.'
  if ! kill -0 "$service_pid" 2>/dev/null; then rm -f "$PID_FILE"; say 'Removed exited service PID.'; return; fi
  if ! matches; then
    inspect || true
    die 'PID identity differs; refusing to stop another process. Check the executable path, start ticks and managed arguments above.'
  fi
  kill -TERM "$service_pid"
  n=0
  while matches; do
    n=$((n + 1))
    [ "$n" -lt 15 ] || die 'Service has not exited after 15 seconds; inspect logs. No forced kill was sent.'
    sleep 1
  done
  rm -f "$PID_FILE"
  say 'Stopped.'
}
launch_background() {
  # Same shell-native HUP handling used by the existing audio launcher.
  # exec retains $! as the actual ELF PID for identity checks and stop.
  (
    trap - EXIT INT TERM
    trap '' HUP
    exec "$BIN" --socket "$SOCKET" serve --config "$CONFIG"
  ) >> "$LOG" 2>&1 < /dev/null &
  service_pid=$!
}
start() {
  if [ -e "$PID_FILE" ]; then
    load_pid || die 'Invalid PID file; inspect it manually.'
    if matches; then say "Already running (PID $service_pid). Use restart after config changes."; return; fi
    if kill -0 "$service_pid" 2>/dev/null; then die 'PID identity differs; refusing to start until the old deployment is inspected.'; fi
    rm -f "$PID_FILE"
  fi
  check
  if [ -r "$HOME_DIR/alsa.conf" ]; then
    # The first open creates our software controls. Initialize only missing
    # controls; subsequent starts must preserve the user's current volume.
    if ! amixer -c 0 sget 'Xiaoai Master' >/dev/null 2>&1; then
      dd if=/dev/zero of="$RUNTIME/silence.pcm" bs=19200 count=1 2>/dev/null
      aplay -q -D default -t raw -f S16_LE -r 48000 -c 2 "$RUNTIME/silence.pcm" || die 'ALSA initialization failed; stop the old speaker_app and inspect hardware routing.'
      rm -f "$RUNTIME/silence.pcm"
      amixer -c 0 sset 'Xiaoai Master' 30% >/dev/null || die 'Master mixer initialization failed'
      amixer -c 0 sset 'Xiaoai Music' 100% >/dev/null || die 'Music mixer initialization failed'
    fi
  fi
  runtime_prepare
  runtime_rotate "$LOG"
  [ ! -L "$LOG" ] || die 'Log must not be a symlink.'
  launch_background
  service_ticks=$(ticks "$service_pid")
  if [ -z "$service_ticks" ]; then wait "$service_pid" 2>/dev/null || true; tail -n 40 "$LOG"; die 'Service exited before PID registration.'; fi
  printf '%s %s\n' "$service_pid" "$service_ticks" > "$PID_FILE"
  runtime_watch_start "$service_pid" "$LOG"
  n=0
  while [ "$n" -lt 10 ]; do
    if ! kill -0 "$service_pid" 2>/dev/null; then rm -f "$PID_FILE"; tail -n 40 "$LOG"; die 'Service exited; inspect the error above (config, port or socket conflict).'; fi
    # The background shell may not have exec'd the ELF on the first iteration.
    if matches && [ -S "$SOCKET" ] && "$BIN" --socket "$SOCKET" info > "$RUNTIME/info.json" 2>/dev/null; then
      # Ensure the new process did not exit while another service answered.
      sleep 1
      if matches; then
        say "Started (PID $service_pid); HTTP settings loaded from device.json"
        say "Local socket: $SOCKET"

        say "Log: $LOG"
        cat "$RUNTIME/info.json"
        return
      fi
    fi
    n=$((n + 1)); sleep 1
  done
  stop
  tail -n 40 "$LOG"
  die 'Startup readiness timed out.'
}

case "${1:-help}" in
  autostart) [ "$#" -eq 2 ] || { usage; exit 2; }; exec sh "$HOME_DIR/boot.sh" "$2" ;;
  check) check ;;
  start) lock; start ;;
  stop) lock; stop ;;
  restart) lock; stop; start ;;
  status)
    if load_pid && matches; then say "Running (PID $service_pid)"; "$BIN" --socket "$SOCKET" info
    else say 'Not running from this directory (or PID identity differs).'; exit 1; fi ;;
  inspect) inspect ;;
  logs) [ -f "$LOG" ] || die 'No service log.'; tail -n 100 -f "$LOG" ;;
  info|doctor|capabilities|call) "$BIN" --socket "$SOCKET" "$1" ;;
  help|--help|-h) usage ;;
  *) usage; exit 2 ;;
esac
