#!/usr/bin/env bash
set -euo pipefail
cd "$(dirname "$0")/.."
[[ $(uname -s) == Linux && $(uname -m) == x86_64 ]] || {
    echo 'Run this on x86_64 Linux (GitHub Actions), not macOS.' >&2; exit 1;
}
[[ $EUID -ne 0 ]] || { echo 'Buildroot must not run as root.' >&2; exit 1; }
mkdir -p ci-artifacts/logs
# Reuse the SDK entry point and all its board/loader/rootfs/package recipes.
# Each pipeline preserves the SDK exit status, while keeping a full build log.
./build.sh rk3308:glodon_xiaozhi_speaker_defconfig 2>&1 | tee ci-artifacts/logs/configure.log
./build.sh all 2>&1 | tee ci-artifacts/logs/build.log
# The board normally enables RK_UPDATE; fail explicitly if packaging is disabled.
test -s output/firmware/update.img
