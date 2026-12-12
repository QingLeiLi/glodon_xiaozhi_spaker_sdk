#!/usr/bin/env python3
"""Fetch one SDK archive or ordered HTTPS parts without echoing private URLs."""
import hashlib
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
from urllib.parse import urlsplit

PROJECT = Path(__file__).resolve().parent.parent
ROOT = PROJECT.parents[1]


def main():
    urls = [line.strip() for line in os.environ.get('SDK_DOWNLOAD_URLS', '').splitlines() if line.strip()]
    for url in urls:
        parsed = urlsplit(url)
        if parsed.scheme != 'https' or not parsed.hostname or parsed.username or parsed.password:
            raise SystemExit('Only HTTPS SDK URLs without embedded usernames/passwords are accepted')
    destination = ROOT / 'target/rk3308-sdk.repo.tar.gz'
    destination.parent.mkdir(exist_ok=True)
    part = destination.with_suffix('.part')
    if not urls:
        tag = os.environ.get('SDK_RELEASE_TAG') or 'sdk-rk3308-rkr8'
        repository = os.environ.get('GITHUB_REPOSITORY', '')
        if not repository or not tag or tag.startswith('-'):
            raise SystemExit('Set SDK URL(s), or select a valid SDK release tag in this repository')
        parts = ROOT / 'target/rk3308-sdk-download-parts'
        parts.mkdir(exist_ok=False)
        result = subprocess.run(['gh', 'release', 'download', tag, '--repo', repository,
                                 '--pattern', 'rk3308-sdk.part-*', '--dir', str(parts)])
        if result.returncode:
            raise SystemExit('SDK release is unavailable; publish the prepared SDK parts or configure RK3308_SDK_URLS')
        files = sorted(parts.glob('rk3308-sdk.part-*'))
        if not files:
            raise SystemExit('SDK release contains no source archive parts')
        with destination.open('wb') as output:
            for index, file in enumerate(files):
                if file.name != f'rk3308-sdk.part-{index:03d}':
                    raise ValueError('SDK release parts are missing or unordered')
                with file.open('rb') as source:
                    shutil.copyfileobj(source, output, length=1024 * 1024)
                file.unlink()
        parts.rmdir()
    try:
        with destination.open('ab' if not urls else 'wb') as output:
            for index, url in enumerate(urls):
                result = subprocess.run(['curl', '--fail', '--silent', '--show-error', '--location',
                                         '--proto', '=https', '--proto-redir', '=https', '--retry', '3',
                                         '--connect-timeout', '30', '--max-time', '7200', '-o', str(part), url],
                                        stdout=subprocess.DEVNULL, stderr=subprocess.PIPE)
                if result.returncode:
                    raise RuntimeError(f'SDK part {index + 1} download failed; inspect URL access/expiry (private URL omitted)')
                with part.open('rb') as source:
                    shutil.copyfileobj(source, output, length=1024 * 1024)
                part.unlink()
                print(f'Downloaded SDK part {index + 1}/{len(urls)}', flush=True)
        with destination.open('rb') as source:
            digest = hashlib.sha256()
            for chunk in iter(lambda: source.read(1024 * 1024), b''):
                digest.update(chunk)
            actual = digest.hexdigest()
        expected = json.loads((PROJECT / 'baseline.lock.json').read_text())['archiveSha256']
        if actual != expected:
            raise ValueError('SDK archive SHA256 mismatch; no source will be imported')
        print('SDK archive SHA256 verified: ' + actual)
    finally:
        part.unlink(missing_ok=True)


if __name__ == '__main__':
    main()
