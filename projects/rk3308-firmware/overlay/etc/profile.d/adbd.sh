# Sourced by the BSP USB manager each time it starts adbd.
[ ! -x /bin/bash ] || export ADBD_SHELL=/bin/bash
unset ADB_TCP_PORT ADB_SECURE PERSIST_ADB_TCP_PORT
if [ -s /userdata/xiaoai/adb/adb_keys ] &&
   awk '$2 == "/userdata" {mounted=1} END {exit !mounted}' /proc/mounts; then
    export ADB_SECURE=1
    export ADB_TCP_PORT=5555
fi
