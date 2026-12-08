#!/bin/sh
# Xiaozhi speaker: keep one speaker_app alive with backoff.
DAEMON=/oem/bin/speaker_app
PIDFILE=/tmp/speaker_supervisor.pid
LOGFILE=/userdata/speaker_app.log

start() {
    [ -x "$DAEMON" ] || return 1
    cd /oem || return 1
    export LD_LIBRARY_PATH=/userdata/lib:/usr/lib:/oem/lib
    setsid sh -c '
        delay=2
        while true; do
            started=$(date +%s)
            /oem/bin/speaker_app >>/userdata/speaker_app.log 2>&1
            rc=$?
            ran=$(( $(date +%s) - started ))
            echo "supervisor: speaker_app exited rc=$rc after ${ran}s" >>/userdata/speaker_app.log
            [ "$ran" -gt 60 ] && delay=2
            sleep "$delay"
            delay=$((delay * 2))
            [ "$delay" -gt 30 ] && delay=30
        done
    ' </dev/null >/dev/null 2>&1 &
    echo $! > "$PIDFILE"
}

stop() {
    if [ -f "$PIDFILE" ]; then
        kill "$(cat "$PIDFILE")" 2>/dev/null
        rm -f "$PIDFILE"
    fi
    killall speaker_app 2>/dev/null
}

case "$1" in
    start) start ;;
    stop) stop ;;
    restart) stop; sleep 1; start ;;
esac