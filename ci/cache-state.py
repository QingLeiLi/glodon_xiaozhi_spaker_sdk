#!/usr/bin/env python3
"""Report downloaded source size; save a new snapshot only when content changes."""
import hashlib
import os
from pathlib import Path


def inspect(directory):
    digest = hashlib.sha256()
    count = size = 0
    if directory.is_dir():
        for path in sorted(directory.rglob('*')):
            # Locks are not source data and their creation must not force new snapshots.
            if path.is_symlink() or not path.is_file() or path.name.endswith('.lock'):
                continue
            count += 1
            size += path.stat().st_size
            digest.update(path.relative_to(directory).as_posix().encode() + b'\0')
            file_digest = hashlib.sha256()
            with path.open('rb') as stream:
                for block in iter(lambda: stream.read(1024 * 1024), b''):
                    file_digest.update(block)
            digest.update(file_digest.digest())
    return count, size, digest.hexdigest()


def main():
    directory = Path(os.environ.get('BR2_DL_DIR', 'buildroot/dl'))
    count, size, fingerprint = inspect(directory)
    prefix = os.environ['CACHE_PREFIX']
    if not prefix.startswith('rk3308-downloads-v2-'):
        raise SystemExit('Missing or unexpected download cache key')
    key = f'{prefix}-{fingerprint}'
    matched = os.environ.get('CACHE_MATCHED_KEY', '')
    save = count > 0 and key != matched
    report = (f'Buildroot downloads: {count} files, {size} bytes '
              f'({size / 1024**3:.2f} GiB); '
              f'cache snapshot: {"save" if save else "unchanged or empty"}')
    print(report)
    with open(os.environ['GITHUB_OUTPUT'], 'a') as output:
        output.write(f'key={key}\nsave={str(save).lower()}\n')
    summary = os.environ.get('GITHUB_STEP_SUMMARY')
    if summary:
        with open(summary, 'a') as output:
            output.write(report + '\n')


if __name__ == '__main__':
    main()
