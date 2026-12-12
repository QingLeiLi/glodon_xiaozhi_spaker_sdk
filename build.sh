#!/bin/sh
set -eu
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")" && pwd -P)
case "${1:-firmware}" in
  firmware) [ "$#" -eq 0 ] || shift; exec sh "$ROOT/projects/rk3308-firmware/build.sh" "$@" ;;
  device) shift; exec sh "$ROOT/scripts/build-rust.sh" device rk3308 ;;
  *) echo 'Usage: sh build.sh firmware --check|--provision|--sdk-parts ARCHIVE|--build, or device' >&2;exit 2 ;;
esac
