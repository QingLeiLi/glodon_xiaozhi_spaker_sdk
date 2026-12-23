#!/bin/sh
set -eu

overlay_dir=$(dirname "$0")
target_dir=$1
# Use the BSP's overlay copy flags for ordinary files.
$RK_RSYNC --exclude=/install.sh "$overlay_dir/" "$target_dir/"

# The destination paths exist only on the device after userdata is mounted.
# Create the links after rsync has resolved external overlay symlinks.
mkdir -p "$target_dir/root"
for path in "$target_dir/root/.ssh" "$target_dir/adb_keys"; do
    if [ -e "$path" ] && [ ! -L "$path" ]; then
        echo "Unexpected entry at $path" >&2
        exit 1
    fi
done
ln -sfn /userdata/xiaoai/ssh "$target_dir/root/.ssh"
ln -sfn /userdata/xiaoai/adb/adb_keys "$target_dir/adb_keys"
