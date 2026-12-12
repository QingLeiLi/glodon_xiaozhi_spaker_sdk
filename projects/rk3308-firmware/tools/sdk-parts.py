#!/usr/bin/env python3
"""Prepare bounded SDK release assets locally; publishing remains a user action."""
import argparse
import hashlib
import json
from pathlib import Path
import shutil

ROOT = Path(__file__).resolve().parents[3]
PROJECT = Path(__file__).resolve().parent.parent


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('archive', type=Path)
    args = parser.parse_args()
    archive = args.archive.resolve(strict=True)
    expected = json.loads((PROJECT / 'baseline.lock.json').read_text())['archiveSha256']
    digest = hashlib.sha256()
    with archive.open('rb') as stream:
        for block in iter(lambda: stream.read(1024 * 1024), b''):
            digest.update(block)
    if digest.hexdigest() != expected:
        parser.error('Archive does not match the locked SDK')
    output = ROOT / 'target/rk3308-sdk-parts'
    if output.exists() and any(output.iterdir()):
        parser.error('SDK parts directory already contains files; use existing verified parts or inspect before replacing')
    if shutil.disk_usage(ROOT).free < archive.stat().st_size + 8 * 1024**3:
        parser.error('Keep at least 8 GiB free after preparing the SDK parts')
    output.mkdir(parents=True, exist_ok=True)
    count = 0
    with archive.open('rb') as source:
        while True:
            block = source.read(1024 * 1024)
            if not block:
                break
            file = output / f'rk3308-sdk.part-{count:03d}'
            with file.open('wb') as part:
                part.write(block)
                remaining = 1024**3 - len(block)
                while remaining:
                    block = source.read(min(1024 * 1024, remaining))
                    if not block:
                        break
                    part.write(block)
                    remaining -= len(block)
            print('Prepared ' + file.name, flush=True)
            count += 1
    print('SDK parts ready; no files have been published. From the xiaoai repository run:')
    print('gh release create sdk-rk3308-rkr8 target/rk3308-sdk-parts/rk3308-sdk.part-* --title "RK3308 reference SDK RKR8" --notes "Pinned reference archive; SHA256 ' + expected + '"')


if __name__ == '__main__':
    main()
