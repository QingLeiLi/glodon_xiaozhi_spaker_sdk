#!/bin/sh
set -eu
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/../.." && pwd -P)
PROJECT=$ROOT/projects/rk3308-firmware
case "${1:---check}" in
  --check) exec python3 "$PROJECT/tools/check.py" ;;
  --provision) shift; exec node "$PROJECT/tools/provision.mjs" "$@" ;;
  --build)
    [ "$(uname -s)" = Linux ] && [ "$(uname -m)" = x86_64 ] || { echo 'Full firmware builds run on x86_64 Linux GitHub Actions.' >&2;exit 1; }
    [ "$(id -u)" != 0 ] || { echo 'Buildroot must run as a normal user.' >&2;exit 1; }
    : "${RK_SDK_DIR:=$ROOT}"
    export RK_SDK_DIR
    exec bash "$PROJECT/tools/build-linux.sh"
    ;;
  *) echo 'Usage: sh projects/rk3308-firmware/build.sh --check|--provision|--build' >&2;exit 2 ;;
esac
