#!/usr/bin/env bash
set -euo pipefail
PRODUCT=$(cd "$(dirname "$0")/../../.." && pwd -P)
ARTIFACTS=$PRODUCT/target/rk3308-artifacts
mkdir -p "$ARTIFACTS/logs"
cd "$RK_SDK_DIR"
# Use the official SDK's build entry and board hooks. No parallel image packer.
./build.sh rk3308:xiaoai_defconfig 2>&1 | tee "$ARTIFACTS/logs/configure.log"
# Inspect the resolved config before starting a multi-hour build.
grep -qx 'RK_KERNEL_DTS_NAME="rk3308-xiaoai"' output/.config
grep -qx 'RK_UBOOT_INI="RK3308MINIALL_XIAOAI_DDR130.ini"' output/.config
grep -qx 'RK_ROOTFS_TYPE="squashfs"' output/.config
./build.sh all 2>&1 | tee "$ARTIFACTS/logs/build.log"
python3 "$PRODUCT/projects/rk3308-firmware/tools/audit-rootfs.py" "$RK_SDK_DIR"
python3 "$PRODUCT/projects/rk3308-firmware/tools/collect.py" firmware
