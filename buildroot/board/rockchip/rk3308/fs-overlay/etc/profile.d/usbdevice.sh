#!/bin/sh

# The env variables below can be overridden

# Create both functions before binding USB; do not add UAC2 from a second script.
export USB_FUNCS="adb uac2"
export UMS_FILE=/userdata/ums_shared.img
export UMS_SIZE=256M
export UMS_FSTYPE=vfat
export UMS_MOUNT=0
export UMS_MOUNTPOINT=/mnt/ums
export UMS_RO=0
