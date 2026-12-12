#!/usr/bin/env python3
"""Export pinned official component trees, never the archive's moving HEADs."""
import argparse
import json
import os
from pathlib import Path
import subprocess


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('sdk', type=Path)
    parser.add_argument('destination', type=Path)
    parser.add_argument('--lock', type=Path, default=Path(__file__).resolve().parent.parent / 'baseline.lock.json')
    parser.add_argument('--components', nargs='+')
    args = parser.parse_args()
    sdk = args.sdk.resolve(strict=True)
    destination = args.destination.resolve()
    lock = json.loads(args.lock.read_text())
    receipt = json.loads((sdk / 'archive-receipt.json').read_text())
    if receipt['sha256'] != lock['archiveSha256']:
        parser.error('SDK archive does not match the pinned baseline')
    if destination.exists() and any(destination.iterdir()):
        parser.error('Destination must be absent or empty')
    destination.mkdir(parents=True, exist_ok=True)
    selected = set(args.components or [p['path'] for p in lock['projects']])
    known = {p['path'] for p in lock['projects']}
    if selected - known:
        parser.error('Unknown components: ' + ', '.join(sorted(selected - known)))
    for component in sorted(lock['projects'], key=lambda p: (p['path'].count('/'), p['path'])):
        path = component['path']
        if path not in selected:
            continue
        target = destination / path
        target.mkdir(parents=True, exist_ok=True)
        gitdir = sdk / '.repo/projects' / (path + '.git')
        tree = subprocess.check_output(['git', '--git-dir=' + str(gitdir), 'rev-parse', component['commit'] + '^{tree}'], text=True).strip()
        if tree != component['tree']:
            raise ValueError('Component tree mismatch: ' + path)
        print('Exporting ' + path + ' @ ' + component['commit'], flush=True)
        source = subprocess.Popen(['git', '--git-dir=' + str(gitdir), 'archive', component['commit']], stdout=subprocess.PIPE)
        result = subprocess.run(['tar', '-xf', '-', '-C', str(target)], stdin=source.stdout)
        source.stdout.close()
        code = source.wait()
        if code or result.returncode:
            raise RuntimeError('Export failed: ' + path)
    for entry in lock['links']:
        if entry['project'] not in selected:
            continue
        source = destination / entry['project'] / entry['src']
        target = destination / entry['dest']
        target.parent.mkdir(parents=True, exist_ok=True)
        if entry['type'] == 'linkfile':
            target.symlink_to(os.path.relpath(source, target.parent))
        else:
            if not source.is_file():
                raise ValueError('Missing copied source: ' + str(source))
            import shutil
            shutil.copyfile(source, target)
    (destination / '.xiaoai-baseline.json').write_text(json.dumps({'archiveSha256': lock['archiveSha256'], 'components': sorted(selected)}, indent=2) + '\n')


if __name__ == '__main__':
    main()
