#!/usr/bin/env bash
set -euo pipefail
[[ $(uname -s) == Linux && $(uname -m) == x86_64 ]] || {
    echo 'This SDK requires an x86_64 Linux build host.' >&2; exit 1;
}
[[ $EUID -ne 0 ]] || { echo 'Build as a regular user, not root.' >&2; exit 1; }
# Only reclaim these preinstalled tools on an ephemeral GitHub-hosted runner.
if [[ ${GITHUB_ACTIONS:-} == true && ${RUNNER_ENVIRONMENT:-} == github-hosted ]]; then
    sudo rm -rf /usr/local/lib/android /usr/share/dotnet /opt/ghc /usr/local/.ghcup
fi
sudo apt-get update
sudo apt-get install -y --no-install-recommends \
    build-essential gcc-multilib g++-multilib git git-lfs rsync cpio unzip zip \
    xz-utils wget curl ca-certificates file bc bison flex cmake ninja-build \
    patch gettext pkg-config automake autoconf libtool libssl-dev libncurses-dev \
    zlib1g-dev libc6-dev-i386 python3 python3-pip python3-setuptools python3-dev \
    libelf-dev device-tree-compiler u-boot-tools fakeroot e2fsprogs dosfstools \
    mtools parted expect expect-dev bsdextrautils uuid-dev liblz4-tool lzop \
    swig texinfo libgmp-dev libmpc-dev libmpfr-dev
if grep -wq metadata_csum_seed /etc/mke2fs.conf; then
    echo 'Incompatible e2fsprogs config; use the pinned Ubuntu 22.04 image.' >&2
    exit 1
fi
mkdir -p buildroot/dl ci-artifacts/logs
available_kb=$(df -Pk . | awk 'END {print $4}')
(( available_kb >= 25 * 1024 * 1024 )) || {
    echo 'At least 25 GiB free space is needed before compilation.' >&2; df -h .; exit 1;
}
df -h .
free -h
