#!/usr/bin/env python3
"""Package controlled DDR-frequency comparisons using the existing SDK merger."""
import configparser
import hashlib
import json
from pathlib import Path
import platform
import subprocess

ROOT = Path(__file__).resolve().parents[1]


def configuration(frequency, destination):
    config = configparser.ConfigParser()
    config.optionxform = str
    config.read(ROOT / 'rkbin/RKBOOT/RK3308MINIALL_SPI_NAND.ini')
    ddr = f'bin/rk33/rk3308_ddr_{frequency}MHz_uart2_m1_v2.07.bin'
    if not (ROOT / 'rkbin' / ddr).is_file():
        raise RuntimeError(f'Missing SDK DDR binary: {ddr}')
    config['CODE471_OPTION']['Path1'] = ddr
    config['LOADER_OPTION']['FlashData'] = ddr
    config['OUTPUT']['PATH'] = str(destination)
    return config


def main():
    if platform.system() != 'Linux' or platform.machine() != 'x86_64':
        raise SystemExit('Run this packager on x86_64 Linux via GitHub Actions.')
    target = ROOT / 'ci-artifacts/diagnostic-loaders'
    target.mkdir(parents=True, exist_ok=True)
    manifest = []
    for frequency in (393, 451, 589):
        name = f'rk3308-ddr{frequency}-v2.07-usb1.39-spiflash1.32.bin'
        config = configuration(frequency, target / name)
        ini = target / f'{frequency}MHz.ini'
        with ini.open('w') as stream:
            config.write(stream, space_around_delimiters=False)
        subprocess.run([str(ROOT / 'rkbin/tools/boot_merger'), str(ini)],
                       cwd=ROOT / 'rkbin', check=True)
        if not (target / name).is_file() or (target / name).stat().st_size == 0:
            raise RuntimeError(f'Loader was not generated: {name}')
        # Section-qualified names avoid overwriting the two Path1 entries.
        inputs = {f'{section}.{key}': config[section][key] for section, key in (
            ('CODE471_OPTION', 'Path1'), ('CODE472_OPTION', 'Path1'),
            ('LOADER_OPTION', 'FlashBoot'))}
        manifest.append({'file': name, 'ddrMHz': frequency,
                         'inputs': {k: {'path': v, 'sha256': hashlib.sha256(
                             (ROOT / 'rkbin' / v).read_bytes()).hexdigest()}
                                    for k, v in inputs.items()},
                         'hardwareVerified': False})
    (target / 'build-info.json').write_text(json.dumps({
        'sourceCommit': subprocess.check_output(
            ['git', 'rev-parse', 'HEAD'], cwd=ROOT, text=True).strip(),
        'loaders': manifest}, indent=2) + '\n')
    (target / 'README.txt').write_text(
        'Diagnostic loaders only: no hardware compatibility has been verified.\n'
        'Use RKDevTool Advanced Function > Boot > Download Boot ONLY.\n'
        'Do NOT use Write Loader, Erase Flash, Download Image or Upgrade.\n'
        'Try 393 MHz first, then 451 MHz; 589 MHz is the SDK baseline.\n'
        'Fully disconnect power (including USB) before every new attempt.\n'
        'On success, read Flash info and record results; stop before any writes.\n'
        'Only DDR frequency changes. USB1.39, SPI-flash1.32 and UART2_M1 stay fixed.\n'
        'If all fail, stop frequency tests: UART DDR logs and USB-level diagnostics\n'
        'are needed; this package does not establish a hardware fault or fix it.\n')
    sums = []
    for path in sorted(target.iterdir()):
        if path.is_file() and path.name != 'SHA256SUMS.txt':
            sums.append(f'{hashlib.sha256(path.read_bytes()).hexdigest()}  {path.name}\n')
    (target / 'SHA256SUMS.txt').write_text(''.join(sums))
    print(f'Diagnostic loader candidates: {target}')


if __name__ == '__main__':
    main()
