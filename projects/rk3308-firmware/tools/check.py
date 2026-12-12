#!/usr/bin/env python3
"""Small local preflight; full compilation is deliberately left to Linux CI."""
import hashlib
import json
from pathlib import Path
import re
import subprocess
import tempfile
import py_compile

PROJECT = Path(__file__).resolve().parent.parent
ROOT = PROJECT.parents[1]


def main():
    snapshot = ROOT / 'device-source.lock.json'
    if snapshot.exists():
        for file, expected in json.loads(snapshot.read_text())['files'].items():
            if hashlib.sha256((ROOT / file).read_bytes()).hexdigest() != expected:
                raise ValueError('Device snapshot changed outside its source sync: ' + file)
    lock = json.loads((PROJECT / 'baseline.lock.json').read_text())
    if lock['archiveSha256'] != '46f5ef1a682c1f27a676f0167e57f5e003ced4993d20405881d873a9ecdcdf04':
        raise ValueError('Unexpected baseline archive')
    if len({p['path'] for p in lock['projects']}) != len(lock['projects']):
        raise ValueError('Duplicate manifest component')
    for component in lock['projects']:
        for field in ['commit', 'tree']:
            if not re.fullmatch('[0-9a-f]{40}', component[field]):
                raise ValueError('Unpinned component: ' + component['path'])
    receipt = json.loads((ROOT / '.xiaoai-baseline.json').read_text())
    if receipt['archiveSha256'] != lock['archiveSha256'] or set(receipt['components']) != {p['path'] for p in lock['projects']}:
        raise ValueError('Checked-in source does not match the pinned SDK')
    for item in lock['manifestFiles']:
        if hashlib.sha256((PROJECT / 'source-manifests' / item['path']).read_bytes()).hexdigest() != item['sha256']:
            raise ValueError('Selected source manifest differs: ' + item['path'])
    for item in lock['projects']:
        if not (ROOT / item['path']).is_dir():
            raise ValueError('Missing official source component: ' + item['path'])
    for group in receipt['macOSCaseCollisions']:
        try:
            identities = {(file.stat().st_dev, file.stat().st_ino) for name in group for file in [ROOT / name]}
        except FileNotFoundError as error:
            raise ValueError('Incomplete SDK checkout; use a case-sensitive filesystem') from error
        if len(identities) != len(group):
            raise ValueError('SDK filenames collided; use a case-sensitive filesystem')
    for item in receipt['largeFiles']:
        file = ROOT / item['path']
        expected = next(line.split()[1] for line in item['pointer'].splitlines() if line.startswith('size '))
        if not file.is_file() or file.stat().st_size != int(expected):
            raise ValueError('Missing LFS content; run git lfs pull: ' + item['path'])
    provenance = json.loads((PROJECT / 'board/provenance.json').read_text())
    for item in provenance['loaderSource']['files']:
        if hashlib.sha256((PROJECT / 'loader' / item['name']).read_bytes()).hexdigest() != item['sha256']:
            raise ValueError('Loader input differs: ' + item['name'])
    text = (PROJECT / 'board/parameter-xiaoai.txt').read_text()
    entries = re.findall(r'(0x[0-9a-fA-F]+|-)@(0x[0-9a-fA-F]+)\(([^)]+)\)', text)
    end = 0
    for size, offset, name in entries:
        offset = int(offset, 16)
        if offset < end:
            raise ValueError('Overlapping NAND partitions')
        end = provenance['hardwareEvidence']['flashLogicalSectors'] if size == '-' else offset + int(size, 16)
        if end > provenance['hardwareEvidence']['flashLogicalSectors']:
            raise ValueError('Partition exceeds verified flash size')
    with tempfile.TemporaryDirectory(prefix='rk3308-check-') as temp:
        for file in (PROJECT / 'tools').glob('*.py'):
            py_compile.compile(str(file), cfile=str(Path(temp) / (file.stem + '.pyc')), doraise=True)
    for file in [PROJECT / 'build.sh', *list((PROJECT / 'overlay/etc/init.d').iterdir())]:
        subprocess.run(['sh', '-n', str(file)], check=True)
    subprocess.run(['bash', '-n', str(PROJECT / 'tools/build-linux.sh')], check=True)
    subprocess.run(['node', '--check', str(PROJECT / 'tools/provision.mjs')], check=True)
    print(f"Firmware preflight passed: {len(lock['projects'])} pinned components, kernel {lock['kernelVersion']}, verified loader inputs and partition boundaries")


if __name__ == '__main__':
    main()
