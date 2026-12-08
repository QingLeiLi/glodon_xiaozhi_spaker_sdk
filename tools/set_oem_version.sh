#!/bin/sh
# Regenerate /oem/version from the SDK tree that is actually packed.
# Format: IceOS-g<short HEAD commit>
set -e
ROOT=$(CDPATH= cd -- "$(dirname -- "$0")/.." && pwd)
OEM="$ROOT/device/rockchip/common/images/oem/xiaozhi"
REPO=${ICEOS_REPO:-/home/bingqi/new_sdk}
HASH=$(git -C "$REPO" rev-parse --short=9 HEAD 2>/dev/null || echo unknown)
printf 'IceOS-g%s\n' "$HASH" > "$OEM/version"
cat "$OEM/version"