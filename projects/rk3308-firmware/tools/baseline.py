#!/usr/bin/env python3
"""Resolve the archive's selected manifest to immutable component commits."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import subprocess
import xml.etree.ElementTree as ET


def git(sdk, path, *args):
    return subprocess.check_output(['git', '--git-dir=' + str(sdk / '.repo/projects' / (path + '.git')), *args], text=True).strip()


def resolve(sdk):
    base = (sdk / '.repo/manifests').resolve()
    projects = []
    files = []
    links = []
    visited = set()
    def visit(path):
        path = path.resolve(strict=True)
        if not path.is_relative_to(base) or path in visited:
            raise ValueError('Manifest include escapes the archive or forms a cycle')
        visited.add(path)
        content = path.read_bytes()
        files.append({'path': str(path.relative_to(base)), 'sha256': hashlib.sha256(content).hexdigest()})
        root = ET.fromstring(content)
        for entry in root:
            if entry.tag == 'include':
                visit(base / entry.attrib['name'])
            elif entry.tag == 'project':
                item = dict(entry.attrib)
                component = item.get('path', item['name']).rstrip('/')
                revision = item['revision']
                resolved = revision if revision.startswith('refs/') else 'refs/remotes/' + item.get('remote', 'rk') + '/' + revision
                commit = git(sdk, component, 'rev-parse', resolved + '^{commit}')
                tree = git(sdk, component, 'rev-parse', commit + '^{tree}')
                projects.append({'path': component, 'name': item['name'], 'revision': revision, 'commit': commit, 'tree': tree})
                for link in entry:
                    if link.tag in ('linkfile', 'copyfile'):
                        links.append({'project': component, 'type': link.tag, **link.attrib})
    manifest = ET.fromstring((sdk / '.repo/manifest.xml').read_bytes())
    for entry in manifest.findall('include'):
        visit(base / entry.attrib['name'])
    paths = [p['path'] for p in projects]
    if len(paths) != len(set(paths)):
        raise ValueError('Duplicate component paths in manifest')
    kernel = next(p for p in projects if p['path'] == 'kernel')
    makefile = git(sdk, 'kernel', 'show', kernel['commit'] + ':Makefile')
    version = '.'.join(re.search(r'^' + key + r'\s*=\s*(\d+)', makefile, re.M)[1] for key in ('VERSION', 'PATCHLEVEL', 'SUBLEVEL'))
    receipt = json.loads((sdk / 'archive-receipt.json').read_text())
    return {'schemaVersion': 1, 'archive': receipt['archive'], 'archiveSha256': receipt['sha256'],
            'release': 'rk3308-linux-5.10-gen-rkr8', 'kernelVersion': version,
            'manifestFiles': sorted(files, key=lambda p: p['path']),
            'projects': sorted(projects, key=lambda p: p['path']), 'links': links,
            'authentication': receipt['authentication']}


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('sdk', type=Path)
    parser.add_argument('output', type=Path)
    args = parser.parse_args()
    result = resolve(args.sdk.resolve())
    args.output.parent.mkdir(parents=True, exist_ok=True)
    args.output.write_text(json.dumps(result, indent=2, ensure_ascii=False) + '\n')
    print(f"Locked {len(result['projects'])} components; kernel {result['kernelVersion']}")


if __name__ == '__main__':
    main()
