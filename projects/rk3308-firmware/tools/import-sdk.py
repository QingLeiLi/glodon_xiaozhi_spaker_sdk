#!/usr/bin/env python3
"""Import an SDK repo archive separately, with path and disk-budget checks."""
import argparse
import hashlib
import json
from pathlib import Path
import shutil
import tarfile


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('archive', type=Path)
    parser.add_argument('destination', type=Path)
    parser.add_argument('--sha256')
    args = parser.parse_args()
    archive = args.archive.resolve(strict=True)
    destination = args.destination.resolve()
    if destination.exists() and any(destination.iterdir()):
        parser.error('Destination must be absent or empty; existing SDKs are never overwritten')
    digest = hashlib.sha256()
    with archive.open('rb') as stream:
        for chunk in iter(lambda: stream.read(1024 * 1024), b''):
            digest.update(chunk)
    sha = digest.hexdigest()
    if args.sha256 and sha != args.sha256:
        parser.error('Archive SHA256 differs from the pinned baseline')
    print(f'Archive SHA256: {sha}', flush=True)
    destination.mkdir(parents=True, exist_ok=True)
    reserve = 8 * 1024**3
    extracted = 0
    count = 0
    try:
        with tarfile.open(archive, 'r|gz') as source:
            for member in source:
                # data_filter also rejects escaping symlinks/hardlinks and devices.
                clean = tarfile.data_filter(member, str(destination))
                if clean is None:
                    continue
                if not clean.name.startswith('.repo/') and clean.name != '.repo':
                    raise ValueError(f'Unexpected top-level archive entry: {clean.name}')
                if clean.isfile():
                    if shutil.disk_usage(destination).free < clean.size + reserve:
                        raise ValueError('Insufficient free disk space; keep at least 8 GiB free')
                    extracted += clean.size
                source.extract(clean, destination, filter='data')
                count += 1
                if count % 20000 == 0:
                    print(f'Imported {count} entries, {extracted / 1024**3:.2f} GiB', flush=True)
        receipt = {'archive': archive.name, 'sha256': sha, 'entries': count,
                   'uncompressedBytes': extracted, 'authentication': 'local hash; no vendor signature supplied'}
        (destination / 'archive-receipt.json').write_text(json.dumps(receipt, indent=2) + '\n')
        print(json.dumps(receipt), flush=True)
    except Exception:
        print(f'Import incomplete; inspect {destination} before removing or retrying', flush=True)
        raise


if __name__ == '__main__':
    main()
