#!/usr/bin/env python3
"""Package original-matched DDR diagnostics; never connect to or write a device."""
import argparse
import configparser
import hashlib
import json
from pathlib import Path
import platform
import subprocess

ROOT = Path(__file__).resolve().parents[1]


def configuration(usb_version, destination):
    config = configparser.ConfigParser()
    config.optionxform = str
    config.read(ROOT / 'rkbin/RKBOOT/RK3308MINIALL_SPI_NAND.ini')
    ddr = '../ci/loader-inputs/rk3308_ddr_589MHz_uart2_m1_v1.30.bin'
    usb = ('../ci/loader-inputs/rk3308_usbplug_v1.27.bin' if usb_version == '1.27'
           else 'bin/rk33/rk3308_usbplug_v1.39.bin')
    config['CODE471_OPTION']['Path1'] = ddr
    config['LOADER_OPTION']['FlashData'] = ddr
    config['CODE472_OPTION']['Path1'] = usb
    config['OUTPUT']['PATH'] = str(destination)
    return config


def verify_inputs():
    provenance = json.loads((ROOT / 'ci/loader-inputs/provenance.json').read_text())
    for name, info in provenance['files'].items():
        path = ROOT / 'ci/loader-inputs' / name
        if hashlib.sha256(path.read_bytes()).hexdigest() != info['sha256']:
            raise RuntimeError(f'Official historical input checksum mismatch: {name}')
    return provenance


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--merger', type=Path, help='Explicit native SDK merger executable')
    parser.add_argument('--output', type=Path,
                        default=ROOT / 'ci-artifacts/diagnostic-loaders')
    args = parser.parse_args()
    if args.merger is None and (platform.system() != 'Linux' or platform.machine() != 'x86_64'):
        raise SystemExit('Use Linux Actions, or --merger with a native SDK packer.')
    merger = (args.merger or ROOT / 'rkbin/tools/boot_merger').resolve()
    provenance = verify_inputs()
    target = args.output.resolve()
    target.mkdir(parents=True, exist_ok=True)
    manifest = []
    for index, usb_version in enumerate(('1.27', '1.39'), 1):
        name = f'{index:02d}-original-ddr130-usb{usb_version.replace(".", "")}.bin'
        config = configuration(usb_version, target / name)
        ini = target / f'{name[:-4]}.ini'
        with ini.open('w') as stream:
            config.write(stream, space_around_delimiters=False)
        subprocess.run([str(merger), str(ini)], cwd=ROOT / 'rkbin', check=True)
        if not (target / name).is_file() or (target / name).stat().st_size == 0:
            raise RuntimeError(f'Loader was not generated: {name}')
        inputs = {f'{section}.{key}': config[section][key] for section, key in (
            ('CODE471_OPTION', 'Path1'), ('CODE472_OPTION', 'Path1'),
            ('LOADER_OPTION', 'FlashBoot'))}
        manifest.append({'file': name, 'ddrMHz': 589, 'ddrVersion': '1.30',
                         'usbVersion': usb_version,
                         'inputs': {k: {'path': v, 'sha256': hashlib.sha256(
                             (ROOT / 'rkbin' / v).read_bytes()).hexdigest()}
                                    for k, v in inputs.items()},
                         'hardwareVerified': False})
    (target / 'build-info.json').write_text(json.dumps({
        'sourceCommit': subprocess.check_output(
            ['git', 'rev-parse', 'HEAD'], cwd=ROOT, text=True).strip(),
        'packerSha256': hashlib.sha256(merger.read_bytes()).hexdigest(),
        'historicalInputs': provenance, 'loaders': manifest}, indent=2) + '\n')
    (target / 'README.txt').write_text(
        'Test 01-original-ddr130-usb127.bin first.\n'
        'If it fails, fully disconnect ALL power and try 02-original-ddr130-usb139.bin.\n'
        'Use RKDevTool Advanced Function > Boot > Download Boot ONLY.\n'
        'Do NOT use Write Loader, Erase Flash, Download Image or Upgrade.\n'
        'If download succeeds, read Flash info, save the log and STOP before writes.\n'
        'DDR V1.30 (589 MHz UART2_M1) matches 10210 bytes of the original backup exactly.\n'
        'USB V1.27 is an official contemporary version, NOT extracted from the backup.\n'
        'USB V1.39 is the existing SDK version; only USB differs between candidates.\n'
        'FlashBoot remains SDK SPI-flash V1.32. These are NOT full stock recovery images.\n'
        'Hardware operation has NOT been verified. No UART or voltage changes.\n')
    sums = []
    for path in sorted(target.iterdir()):
        if path.is_file() and path.name != 'SHA256SUMS.txt':
            sums.append(f'{hashlib.sha256(path.read_bytes()).hexdigest()}  {path.name}\n')
    (target / 'SHA256SUMS.txt').write_text(''.join(sums))
    print(f'Diagnostic loader candidates: {target}')


if __name__ == '__main__':
    main()
