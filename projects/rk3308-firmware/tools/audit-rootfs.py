#!/usr/bin/env python3
"""Fail firmware publication if product isolation or credential policy regresses."""
from pathlib import Path
import sys
import subprocess


def audit(sdk):
    root = sdk / 'buildroot/output/rockchip_rk3308_xiaoai_release/target'
    config = (root.parent / '.config').read_text().splitlines()
    kernel = (sdk / 'kernel/.config').read_text().splitlines()
    if 'CONFIG_COMPAT=y' not in kernel:
        raise ValueError('Official static ARM32 adbd requires AArch32 kernel compatibility')
    if 'CONFIG_BT_BREDR=y' not in kernel:
        raise ValueError('Bluetooth A2DP requires Classic Bluetooth support')
    for required in ['BR2_PACKAGE_BLUEZ_ALSA', 'BR2_PACKAGE_BLUEZ5_UTILS_CLIENT', 'BR2_PACKAGE_DROPBEAR']:
        if required + '=y' not in config:
            raise ValueError('Missing required runtime package: ' + required)
    for disabled in ['BR2_PACKAGE_PULSEAUDIO', 'BR2_PACKAGE_RKWIFIBT_APP',
                     'BR2_PACKAGE_INPUT_EVENT_DAEMON', 'BR2_TARGET_ENABLE_ROOT_LOGIN']:
        if disabled + '=y' in config:
            raise ValueError('Unexpected enabled service: ' + disabled)
    for name in ['usr/lib/xiaoai/device/xiaoai-device', 'usr/lib/xiaoai/device/alsa.conf',
                 'usr/share/alsa/alsa.conf', 'usr/bin/adbd', 'etc/init.d/S42xiaoai-network', 'etc/init.d/S80xiaoai-device', 'etc/xiaoai-build.json']:
        if not (root / name).is_file():
            raise ValueError('Missing runtime file: ' + name)
    for name in ['lib/modules/hci_uart.ko', 'lib/firmware/rtlbt/rtl8723d_fw',
                 'lib/firmware/rtlbt/rtl8723d_config', 'usr/bin/rtk_hciattach',
                 'usr/bin/wifibt-init.sh']:
        if not (root / name).is_file():
            raise ValueError('Missing RTL8723DS Bluetooth runtime file: ' + name)
    for name in ['bluealsa', 'bluealsa-aplay', 'bluetoothctl']:
        if not any((root / directory / name).is_file() for directory in ['usr/bin', 'usr/sbin']):
            raise ValueError('Missing Bluetooth command: ' + name)
    for name in ['etc/init.d/S40bluetoothd', 'etc/init.d/S41xiaoai-bluealsa',
                 'usr/lib/alsa-lib/libasound_module_pcm_bluealsa.so']:
        if not (root / name).is_file():
            raise ValueError('Missing Bluetooth runtime file: ' + name)
    for name in ['usr/lib/xiaoai/device/device.json', 'userdata/xiaoai/device/device.json',
                 'oem/bin/speaker_app', 'etc/init.d/S99speaker.sh', 'etc/init.d/S98uac2',
                 'etc/profile.d/99-banner.sh']:
        if (root / name).exists():
            raise ValueError('Unexpected product content/credentials: ' + name)
    usb = (root / 'etc/profile.d/usbdevice.sh').read_text()
    if 'adb' not in usb or 'uac2' not in usb:
        raise ValueError('USB functions must include adb and uac2')
    for name, target in [('root/.ssh', '/userdata/xiaoai/ssh'),
                         ('adb_keys', '/userdata/xiaoai/adb/adb_keys')]:
        if not (root / name).is_symlink() or str((root / name).readlink()) != target:
            raise ValueError('Missing persistent credential path: ' + name)
        if (root / target.lstrip('/')).exists():
            raise ValueError('Credentials must be provisioned after flashing: ' + target)
    for name in ['usr/sbin/dropbear', 'etc/init.d/S50dropbear', 'usr/sbin/xiaoai-ssh-password', 'etc/profile.d/adbd.sh']:
        if not (root / name).is_file():
            raise ValueError('Missing maintenance runtime file: ' + name)
    if 'BR2_PACKAGE_ANDROID_ADBD_TCP_PORT=0' not in config or 'BR2_PACKAGE_ANDROID_ADBD_SECURE=y' in config:
        raise ValueError('ADB TCP and credentials must be provisioned at runtime')
    if not (sdk / 'buildroot/package/android-adbd/0009-xiaoai-explicit-authenticated-tcp.patch').is_file():
        raise ValueError('Missing ADB TCP authentication patch')
    adb = (root / 'etc/profile.d/adbd.sh').read_text()
    ssh = (root / 'etc/init.d/S50dropbear').read_text()
    if 'export ADB_SECURE=1' not in adb or '-s /userdata/xiaoai/adb/adb_keys' not in adb:
        raise ValueError('Network ADB must require an enrolled key')
    if 'set -- -s ' not in ssh or 'root:*:' not in (root / 'etc/shadow').read_text():
        raise ValueError('SSH must start with a locked root password until provisioned')
    fstab = (root / 'etc/fstab').read_text().splitlines()
    mounts = {fields[1]: fields[2] for line in fstab if not line.lstrip().startswith('#') and len(fields := line.split()) >= 3}
    for mount in ['/tmp', '/var/log']:
        if mounts.get(mount) not in ['tmpfs', 'ramfs']:
            raise ValueError('Runtime logs must reside in memory: ' + mount)
    if mounts.get('/userdata') != 'ext4':
        raise ValueError('/userdata must use journaled ext4')
    userdata_img = sdk / 'output/firmware/userdata.img'
    userdata_src = sdk / 'device/rockchip/common/extra-parts/xiaoai-userdata/xiaoai'
    for path in ['xiaoai', *('xiaoai/' + str(p.relative_to(userdata_src))
                            for p in userdata_src.rglob('*') if p.is_file())]:
        stat = subprocess.check_output(['debugfs', '-R', 'stat /' + path, str(userdata_img)],
                                       text=True, stderr=subprocess.DEVNULL)
        if not stat.startswith('Inode:'):
            raise ValueError('Missing userdata image entry: /' + path)
    features = subprocess.check_output(['dumpe2fs', '-h', str(userdata_img)], text=True, stderr=subprocess.DEVNULL)
    if 'has_journal' not in features:
        raise ValueError('userdata image has no journal; check its filesystem size')
    print('Rootfs audit passed: private provisioning, one audio owner, USB recovery, RAM runtime')


if __name__ == '__main__':
    audit(Path(sys.argv[1]).resolve(strict=True))
