#!/bin/sh
# Interactive login banner for SSH and `adb shell` (PTY only).
# Non-interactive commands such as `adb shell ls` do not source /etc/profile.
[ -n "$PS1" ] || return 0

if [ -r /etc/banner-logo.ansi ]; then
    cat /etc/banner-logo.ansi
fi
printf '\n\033[1;36mDeveloper:Ice_Bingqi冰奇\033[0m\n\n'