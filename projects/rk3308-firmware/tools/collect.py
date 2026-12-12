#!/usr/bin/env python3
"""Collect a lean RKDevTool test build, or sanitized SDK diagnostic logs."""
import hashlib
import os
import json
from pathlib import Path
import re
import shutil
import subprocess
import sys
from datetime import datetime, timezone

PRODUCT = Path(__file__).resolve().parents[3]
PROJECT = Path(__file__).resolve().parent.parent
ROOT = Path(os.environ['RK_SDK_DIR']).resolve()
DEST = PRODUCT / 'target/rk3308-artifacts'

def scrub(text):
    # Never upload the SDK's .env/.config files; logs may still echo config lines.
    return re.sub(r'(?im)^([^\n]*(?:PASSWORD|PASSWD|TOKEN|SECRET|API_KEY)[\w]*\s*=).*$',
                  r'\1[REDACTED]', text)

def logs():
    target = DEST / 'logs'
    target.mkdir(parents=True, exist_ok=True)
    for base in (ROOT / 'output/sessions', ROOT / 'output/log'):
        if not base.exists():
            continue
        for path in base.rglob('*.log'):
            if not path.is_file() or path.is_symlink():
                continue
            out = target / path.relative_to(ROOT)
            out.parent.mkdir(parents=True, exist_ok=True)
            out.write_text(scrub(path.read_text(errors='replace')))
    for path in target.rglob('*.log'):
        path.write_text(scrub(path.read_text(errors='replace')))
    (target / 'host.txt').write_text(subprocess.check_output(
        ['df', '-h', str(PRODUCT)], text=True))

def firmware():
    source = ROOT / 'output/firmware'
    target = DEST / 'firmware'
    target.mkdir(parents=True, exist_ok=True)
    config = ROOT / 'output/.config'
    if not config.is_file():
        raise RuntimeError('Missing resolved SDK configuration: output/.config')
    misc_enabled = 'RK_MISC=y' in config.read_text().splitlines()
    package = ROOT / 'output/update/package-file'
    if not package.is_file():
        raise RuntimeError('Missing update image package-file')
    # The SDK omits disabled optional images from package-file. Anything it does
    # declare must still exist, even when an SDK option unexpectedly says otherwise.
    packaged = []
    for line in package.read_text().splitlines():
        fields = line.split('#', 1)[0].split()
        if not fields:
            continue
        if len(fields) != 2:
            raise RuntimeError(f'Invalid package-file entry: {line}')
        name = fields[1]
        if name in ('package-file', 'RESERVED'):
            continue
        if Path(name).name != name:
            raise RuntimeError(f'Unexpected package-file image path: {name}')
        packaged.append(name)
    required = ['update.img', 'MiniLoaderAll.bin', 'parameter.txt',
                'uboot.img', 'trust.img', 'boot.img', 'rootfs.img',
                'oem.img', 'userdata.img']
    if misc_enabled:
        required.append('misc.img')
    required = list(dict.fromkeys(required + packaged))
    misc_omitted = not misc_enabled and 'misc.img' not in packaged
    if misc_omitted and (source / 'misc.img').exists():
        # Retain and validate an optional image if the SDK generated one anyway.
        required.append('misc.img')
        misc_omitted = False
    for name in required:
        path = source / name
        if not path.is_file() or path.stat().st_size == 0:
            raise RuntimeError(f'Missing or empty required firmware: {name}')
    parameter = (source / 'parameter.txt').read_text()
    partitions = re.findall(r'(0x[0-9a-fA-F]+)@0x[0-9a-fA-F]+\(([^:)]+)', parameter)
    for sectors, name in partitions:
        image = source / f'{name}.img'
        if name == 'misc' and misc_omitted:
            continue
        if not image.is_file():
            raise RuntimeError(f'Partition image is missing: {name}')
        if image.stat().st_size > int(sectors, 16) * 512:
            raise RuntimeError(f'{image.name} exceeds partition size')
    growth = re.search(r'-@(0x[0-9a-fA-F]+)\(userdata:grow\)', parameter)
    if not growth:
        raise RuntimeError('Missing verified userdata growth partition')
    capacity = (220672 - int(growth[1], 16)) * 512
    if (source / 'userdata.img').stat().st_size > capacity:
        raise RuntimeError('userdata.img exceeds the verified NAND capacity')
    for name in required:
        shutil.copyfile(source / name, target / name)  # Dereference SDK symlinks.
    shutil.copyfile(package, target / 'package-file')
    sha = subprocess.check_output(['git', 'rev-parse', 'HEAD'], cwd=PRODUCT, text=True).strip()
    (target / 'build-info.json').write_text(json.dumps({
        'sourceCommit': sha, 'builtAt': datetime.now(timezone.utc).isoformat(),
        'board': 'rk3308:xiaoai_defconfig',
        'architecture': 'aarch64', 'kernel': json.loads((PROJECT / 'baseline.lock.json').read_text())['kernelVersion'],
        'baselineArchiveSha256': json.loads((PROJECT / 'baseline.lock.json').read_text())['archiveSha256'],
        'rootfs': 'squashfs', 'hardwareVerified': False,
        'loader': {'ddr': '1.30', 'ddrMHz': 589, 'usbplug': '1.27', 'spiflash': '1.32'},
        'usbFunctions': ['adb', 'uac2'], 'usbOwner': 'SDK usbdevice',
        'miscEnabled': misc_enabled, 'miscImageOmitted': misc_omitted,
        'purpose': 'Pinned official SDK with isolated XiaoAI board layer and Device HTTP for MCP/MA; no microphone takeover',
    }, indent=2) + '\n')
    (target / 'READ-ME-FIRST.txt').write_text(
        'RK3308 pinned official SDK + XiaoAI board build. Hardware boot has NOT been verified.\n'
        'update.img is the Rockchip upgrade image; MiniLoaderAll.bin is included.\n'
        'Use RKDevTool only after checking hardware, SPI NAND and partition map.\n'
        'This AArch64 Linux 5.10 layout differs from the original ARMv7 Linux 4.4\n'
        'firmware: rootfs 40 MiB, oem 16 MiB, no recovery partition.\n'
        'misc.img may be absent when RK_MISC is disabled; see build-info.json.\n'
        'Keep the original full flash backup before any manual flashing.\n')
    shutil.copyfile(PROJECT / 'baseline.lock.json', target / 'baseline.lock.json')
    shutil.copyfile(PROJECT / 'board/provenance.json', target / 'board-provenance.json')
    sums = []
    for path in sorted(target.iterdir()):
        if path.name == 'SHA256SUMS.txt':
            continue
        with path.open('rb') as stream:
            digest = hashlib.sha256()
            for block in iter(lambda: stream.read(1024 * 1024), b''):
                digest.update(block)
        sums.append(f'{digest.hexdigest()}  {path.name}\n')
    (target / 'SHA256SUMS.txt').write_text(''.join(sums))
    print(f'Validated firmware collected in {target}')

if __name__ == '__main__':
    if len(sys.argv) != 2 or sys.argv[1] not in ('logs', 'firmware'):
        raise SystemExit('Usage: python3 ci/collect.py firmware|logs')
    {'logs': logs, 'firmware': firmware}[sys.argv[1]]()
