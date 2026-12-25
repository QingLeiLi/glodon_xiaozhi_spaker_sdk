#!/usr/bin/env python3
"""Apply the small board/product layer to an exported, pinned official SDK."""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import subprocess

ROOT = Path(__file__).resolve().parents[3]
PROJECT = Path(__file__).resolve().parent.parent


def copy(source, target, mode=None):
    target.parent.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(source, target)
    if mode is not None:
        target.chmod(mode)


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('sdk', type=Path)
    parser.add_argument('--binary', type=Path, required=True)
    parser.add_argument('--userdata-settings', type=Path, default=PROJECT / 'board/userdata.env',
                        help='Override the board settings used to provision userdata.img')
    args = parser.parse_args()
    sdk = args.sdk.resolve(strict=True)
    baseline = json.loads((PROJECT / 'baseline.lock.json').read_text())
    receipt = json.loads((sdk / '.xiaoai-baseline.json').read_text())
    if receipt['archiveSha256'] != baseline['archiveSha256']:
        parser.error('Refusing to patch a different or unverified SDK baseline')
    subprocess.run(['python3', str(ROOT / 'scripts/check-elf.py'), str(args.binary)], check=True)
    board = PROJECT / 'board'
    chip = sdk / 'device/rockchip/.chips/rk3308'
    if (chip / 'xiaoai_defconfig').exists():
        parser.error('Board layer already applied; use a fresh official export')
    for file in ['xiaoai_defconfig', 'parameter-xiaoai.txt']:
        copy(board / file, chip / file)
    copy(board / 'rk3308-xiaoai.dts', sdk / 'kernel/arch/arm64/boot/dts/rockchip/rk3308-xiaoai.dts')
    copy(board / 'rk3308_xiaoai.config', sdk / 'kernel/arch/arm64/configs/rk3308_xiaoai.config')
    copy(board / 'rockchip_rk3308_xiaoai_release_defconfig', sdk / 'buildroot/configs/rockchip_rk3308_xiaoai_release_defconfig')
    userdata = sdk / 'device/rockchip/common/extra-parts/xiaoai-userdata/xiaoai'
    userdata.mkdir(parents=True, mode=0o700)
    subprocess.run(['node', str(PROJECT / 'tools/provision.mjs'),
                    '--settings', str(args.userdata_settings.resolve(strict=True)),
                    '--output', str(userdata)], check=True)
    # Seed the same files that Dropbear and the USB password tool use.
    ssh = userdata / 'ssh'
    ssh.mkdir(mode=0o700)
    for name in ('root-password', 'authorized_keys'):
        copy(board / 'userdata-ssh' / name, ssh / name, 0o600)
    # BlueZ default storage is outside the writable userdata partition.
    bluez = sdk / 'buildroot/package/bluez5_utils/bluez5_utils.mk'
    recipe = bluez.read_text()
    if recipe.count('--localstatedir=/data\n') != 1:
        raise ValueError('Expected official BlueZ local state directory')
    bluez.write_text(recipe.replace('--localstatedir=/data\n', '--localstatedir=/userdata/xiaoai\n'))
    copy(board / 'android-adbd-explicit-authenticated-tcp.patch',
         sdk / 'buildroot/package/android-adbd/0009-xiaoai-explicit-authenticated-tcp.patch')
    # The single-RTL8723DS BSP path builds the UART module but only ships
    # the Wi-Fi module. wifibt-init.sh loads hci_uart from the flat module path.
    wifibt = sdk / 'device/rockchip/common/scripts/post-wifibt.sh'
    recipe = wifibt.read_text()
    rtl = '\tif [[ "$RK_WIFIBT_MODULES" =~ "RTL" ]];then\n\t\techo "Copy RTL file to rootfs"\n'
    if recipe.count(rtl) != 1:
        raise ValueError('Expected BSP Realtek module installation block')
    install_uart = ('\t\tif [[ "$RK_WIFIBT_MODULES" = "RTL8723DS" ]]; then\n'
                    '\t\t\tcp "$RKWIFIBT_DIR/drivers/bluetooth_uart_driver/hci_uart.ko" "$TARGET_DIR/lib/modules/"\n'
                    '\t\tfi\n')
    wifibt.write_text(recipe.replace(rtl, rtl + install_uart))
    copy(board / 'RK3308MINIALL_XIAOAI_DDR130.ini', sdk / 'rkbin/RKBOOT/RK3308MINIALL_XIAOAI_DDR130.ini')
    provenance = json.loads((board / 'provenance.json').read_text())
    for entry in provenance['loaderSource']['files']:
        source = PROJECT / 'loader' / entry['name']
        if hashlib.sha256(source.read_bytes()).hexdigest() != entry['sha256']:
            raise ValueError('Compatibility loader hash mismatch')
        copy(source, sdk / 'rkbin/bin/rk33' / entry['name'])
    # The supplied manifest still points to an obsolete Buildroot location.
    # Keep the official component tree unchanged; fix only the top-level link.
    env = sdk / 'envsetup.sh'
    if env.is_symlink():
        env.unlink()
    elif env.exists():
        raise ValueError('Refusing to replace a regular envsetup.sh')
    env.symlink_to('buildroot/envsetup.sh')
    # Register only this DTB in addition to the official kernel Makefile.
    makefile = sdk / 'kernel/arch/arm64/boot/dts/rockchip/Makefile'
    with makefile.open('a') as stream:
        stream.write('\ndtb-$(CONFIG_ARCH_ROCKCHIP) += rk3308-xiaoai.dtb\n')
    overlay = chip / 'overlays/xiaoai'
    shutil.copytree(PROJECT / 'overlay', overlay)
    service = overlay / 'usr/lib/xiaoai/device'
    service.mkdir(parents=True)
    copy(args.binary, service / 'xiaoai-device', 0o755)
    for name, source in [('service.sh', ROOT / 'projects/xiaoai-device/service.sh'),
                         ('runtime.sh', ROOT / 'projects/shared/runtime.sh'),
                         ('alsa.conf', ROOT / 'projects/xiaoai-device/profiles/rk3308-alsa.conf')]:
        copy(source, service / name, 0o644 if name.endswith('.conf') else 0o755)
    hashes = ''.join(hashlib.sha256((service / file).read_bytes()).hexdigest() + '  ' + file + '\n'
                     for file in ['xiaoai-device', 'service.sh', 'runtime.sh', 'alsa.conf'])
    (service / 'SHA256SUMS').write_text(hashes)
    source_record = ROOT / 'device-source.lock.json'
    device_origin = json.loads(source_record.read_text())['originCommit'] if source_record.exists() else subprocess.check_output(['git','-C',str(ROOT),'rev-parse','HEAD'],text=True).strip()
    info = overlay / 'etc/xiaoai-build.json'
    info.write_text(json.dumps({'baselineArchiveSha256': baseline['archiveSha256'], 'kernelVersion': baseline['kernelVersion'],
                              'deviceBinarySha256': hashlib.sha256(args.binary.read_bytes()).hexdigest(),
                              'productGitCommit': subprocess.check_output(['git', '-C', str(ROOT), 'rev-parse', 'HEAD'], text=True).strip(),
                              'deviceSourceCommit': device_origin,
                              'credentialProvisioning': 'preprovisioned userdata image'}, indent=2) + '\n')
    print('Applied board layer; no personal SDK application or credentials imported')


if __name__ == '__main__':
    main()
