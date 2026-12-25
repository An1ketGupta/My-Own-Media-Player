"""Assemble the Windows x64 release bundle, portable ZIP and NSIS installer. Windows only.

Output (under .build/package/<version>/):
  Velour/                 the bundle described in docs/releasing.md
  Velour-<v>-x64.zip      portable archive of that bundle
  Velour-<v>-x64-setup.exe  per-user installer built from the same files (needs makensis)
  SHA256SUMS.txt             checksums of the distributed archive/installer

The bundle contains only the release executable, the pinned engine DLL and its acquisition receipt,
license texts gathered from the resolved dependency graph, generated notices, build metadata and the
user README. It refuses to package an engine whose files do not match the receipt.
Standard library only; runs `cargo` and `makensis` without a shell.
"""
import argparse
import hashlib
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import sys
import zipfile

ROOT = Path(__file__).resolve().parent.parent
PRODUCT = 'Velour'
TARGET = 'x86_64-pc-windows-msvc'
LICENSE_NAMES = ('license', 'licence', 'copying', 'notice', 'unlicense', 'copyright', 'authors')
MAKENSIS = [Path(os.environ.get('ProgramFiles(x86)', r'C:\Program Files (x86)')) / 'NSIS' / 'makensis.exe',
            Path(os.environ.get('ProgramFiles', r'C:\Program Files')) / 'NSIS' / 'makensis.exe']


def sha256(path):
    digest = hashlib.sha256()
    with open(path, 'rb') as handle:
        for block in iter(lambda: handle.read(1 << 20), b''):
            digest.update(block)
    return digest.hexdigest()


def run(*args, **kwargs):
    return subprocess.run(list(args), check=True, capture_output=True, text=True, cwd=ROOT, **kwargs).stdout


def cargo_packages(folder=ROOT, target=TARGET, root_name=None, environment=None):
    """Packages in the normal (shipped) dependency graph for the Windows target, root first."""
    metadata = json.loads(subprocess.run(
        ['cargo', 'metadata', '--format-version', '1', '--locked', '--filter-platform', target], check=True,
        capture_output=True, encoding='utf-8', cwd=folder, env=environment).stdout)
    packages = {p['id']: p for p in metadata['packages']}
    nodes = {n['id']: n for n in metadata['resolve']['nodes']}
    root = metadata['resolve']['root']
    if root_name:
        root = next(p['id'] for p in metadata['packages'] if p['name'] == root_name and not p['source'])
    seen, stack = [], [root]
    while stack:
        current = stack.pop()
        if current in seen:
            continue
        seen.append(current)
        for dependency in nodes[current]['deps']:
            # Only normal dependencies are linked into the executable; build/dev ones are not shipped.
            if any(kind['kind'] is None for kind in dependency['dep_kinds']):
                stack.append(dependency['pkg'])
    return [packages[i] for i in seen]


def license_files(package):
    directory = Path(package['manifest_path']).parent
    found = []
    for entry in sorted(directory.iterdir()):
        stem = entry.name.lower()
        if entry.is_file() and any(stem.startswith(name) for name in LICENSE_NAMES):
            found.append(entry)
    for sub in ('LICENSES', 'licenses'):
        if (directory / sub).is_dir():
            found += sorted(p for p in (directory / sub).iterdir() if p.is_file())
    # License texts kept beside bundled assets, e.g. epaint_default_fonts/fonts/OFL.txt.
    for sub in sorted(p for p in directory.iterdir() if p.is_dir() and p.name not in ('src', 'LICENSES', 'licenses')):
        for entry in sorted(sub.glob('*.txt')):
            head = entry.read_text(encoding='utf-8', errors='replace')[:3000].lower()
            if 'license' in head or 'licence' in head:
                found.append(entry)
    if package.get('license_file'):
        explicit = directory / package['license_file']
        if explicit.is_file() and explicit not in found:
            found.append(explicit)
    return found


MIT_TEXT = """MIT License

Copyright (c) {holders}

Permission is hereby granted, free of charge, to any person obtaining a copy
of this software and associated documentation files (the "Software"), to deal
in the Software without restriction, including without limitation the rights
to use, copy, modify, merge, publish, distribute, sublicense, and/or sell
copies of the Software, and to permit persons to whom the Software is
furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all
copies or substantial portions of the Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE
AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING FROM,
OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE
SOFTWARE.
"""


def donor_texts(packages):
    """Unmodified Apache-2.0 and BSL-1.0 texts taken from crates in the same graph."""
    texts = {}
    for package in packages:
        for file in license_files(package):
            head = file.read_text(encoding='utf-8', errors='replace')
            if 'Apache-2.0' not in texts and 'Apache License' in head[:200] and 'Version 2.0' in head[:400]:
                texts['Apache-2.0'] = head
            if 'BSL-1.0' not in texts and head.startswith('Boost Software License - Version 1.0'):
                texts['BSL-1.0'] = head
    return texts


def fallback_licenses(package, target, donors):
    """For a crate published without license files, write the texts its SPDX expression names."""
    expression = package.get('license') or ''
    holders = ', '.join(a.split('<')[0].strip() for a in package.get('authors') or []) or f'the {package["name"]} authors'
    written = []
    for spdx in ('MIT', 'Apache-2.0', 'BSL-1.0'):
        if spdx not in expression.replace('(', ' ').replace(')', ' ').split():
            continue
        text = MIT_TEXT.format(holders=holders) if spdx == 'MIT' else donors.get(spdx)
        if text:
            name = f'LICENSE-{spdx}.txt'
            note = (f'{package["name"]} {package["version"]} was published without license files. Its Cargo '
                    f'metadata declares "{expression}". The {spdx} text below is the standard text'
                    + (f' with the crate authors ({holders}) as copyright holders.' if spdx == 'MIT' else '.') + '\n\n')
            (target / name).write_text(note + text, encoding='utf-8')
            written.append(name)
    return written


def ffmpeg_configuration(library):
    """The FFmpeg configure line embedded in the engine DLL, if present."""
    data = library.read_bytes()
    start = data.find(b'--prefix=/opt/ffbuild')
    if start < 0:
        return None
    end = data.find(b'\0', start)
    return data[start:end].decode('ascii', errors='replace')


def embedded_versions(library):
    """Version strings that statically linked components embed in the engine DLL."""
    data = library.read_bytes()
    versions = {}
    for label, pattern in (('libbluray', rb'libbluray version ([0-9][0-9.]*)'),
                           ('libarchive', rb'libarchive ([0-9][0-9a-z.]*)\x00'),
                           ('LuaJIT', rb'LuaJIT ([0-9][0-9.]*)')):
        match = re.search(pattern, data)
        if match:
            versions[label] = match.group(1).decode('ascii')
    return versions


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--skip-build', action='store_true', help='package the existing release build')
    parser.add_argument('--no-installer', action='store_true')
    parser.add_argument('--allow-dirty', action='store_true', help='record and allow uncommitted changes')
    parser.add_argument('--output', type=Path, help='folder to replace (default: .build/package/<version>)')
    args = parser.parse_args()
    assert os.name == 'nt', 'Windows packaging only'

    # The [package] version is the first `version = "..."` line in Cargo.toml.
    version = re.search(r'^version = "([^"]+)"', (ROOT / 'Cargo.toml').read_text(encoding='utf-8'), re.M).group(1)
    status = run('git', 'status', '--porcelain')
    if status.strip() and not args.allow_dirty:
        sys.exit('Working tree has uncommitted changes; commit first or pass --allow-dirty.')
    if not args.skip_build:
        subprocess.run(['cargo', 'build', '--release', '--locked'], check=True, cwd=ROOT)

    output = (args.output or ROOT / '.build' / 'package' / version).resolve()
    if output.exists():
        shutil.rmtree(output)
    bundle = output / PRODUCT
    (bundle / 'runtime' / 'mpv').mkdir(parents=True)
    (bundle / 'licenses' / 'rust').mkdir(parents=True)

    executable = ROOT / 'target' / 'release' / 'velour.exe'
    shutil.copy2(executable, bundle / 'velour.exe')

    # Engine: only the receipt-listed files, verified against the receipt before copying.
    runtime = ROOT / 'runtime' / 'mpv'
    receipt = json.loads((runtime / 'acquisition.json').read_text(encoding='utf-8-sig'))
    engine_files = []
    for entry in receipt['files']:
        source = runtime / entry['path']
        if sha256(source) != entry['sha256'] or source.stat().st_size != entry['size']:
            sys.exit(f'Engine file {entry["path"]} does not match its acquisition receipt.')
        shutil.copy2(source, bundle / 'runtime' / 'mpv' / entry['path'])
        engine_files.append(entry)
    shutil.copy2(runtime / 'acquisition.json', bundle / 'runtime' / 'mpv' / 'acquisition.json')
    library = runtime / receipt['library_relative_path']

    # Licenses: the project, the engine, the UI fonts and every shipped Rust crate.
    licenses = bundle / 'licenses'
    shutil.copy2(ROOT / 'LICENSE', licenses / 'Velour-GPL-3.0-or-later.txt')
    shutil.copy2(runtime / 'LICENSE.LGPL', licenses / 'mpv-libmpv-LGPL-3.0.txt')
    for font_notice in sorted((ROOT / 'packaging' / 'fonts').glob('*.txt')):
        shutil.copy2(font_notice, licenses / f'font-{font_notice.name}')
    configuration = ffmpeg_configuration(library)
    (licenses / 'ffmpeg-build-configuration.txt').write_text(
        (configuration or 'Not found in the engine library.') + '\n', encoding='utf-8')

    # Everything inside the engine DLL; scripts/native_licenses.py wrote these for this engine version.
    mpv = json.loads((ROOT / 'packaging' / 'mpv-runtime.json').read_text(encoding='utf-8'))
    engine_parts = json.loads((ROOT / 'packaging' / 'native' / 'components.json').read_text(encoding='utf-8'))
    if engine_parts['engine'] != mpv['version'] or receipt['archive_sha256'] != mpv['archive_sha256']:
        sys.exit('packaging/native describes another engine version; run scripts/native_licenses.py.')
    shutil.copytree(ROOT / 'packaging' / 'native' / 'licenses', licenses / 'engine')
    shutil.copy2(ROOT / 'packaging' / 'native' / 'components.json', licenses / 'engine' / 'components.json')
    shutil.copy2(runtime / 'build-details.md', licenses / 'engine' / 'build-details.md')

    crates = []
    shipped = [p for p in cargo_packages() if p['name'] != 'media-player']
    donors = donor_texts(shipped)
    for package in shipped:
        files = license_files(package)
        target = licenses / 'rust' / f'{package["name"]}-{package["version"]}'
        target.mkdir()
        for file in files:
            shutil.copy2(file, target / file.name)
        names = [f.name for f in files]
        generated = [] if names else fallback_licenses(package, target, donors)
        crates.append({'name': package['name'], 'version': package['version'], 'license': package.get('license'),
                       'source': package.get('source'), 'repository': package.get('repository'),
                       'license_files': names + generated, 'generated_from_spdx': generated})
    missing = [c for c in crates if not c['license_files']]

    commit = run('git', 'rev-parse', 'HEAD').strip()
    native = {'mpv': mpv['version'], 'archive_url': mpv['archive_url'], 'archive_sha256': mpv['archive_sha256'],
              'source_url': mpv['source_url'], 'files': engine_files,
              'ffmpeg_configure_detected': configuration is not None, 'embedded_versions': embedded_versions(library)}
    build_info = {
        'product': PRODUCT, 'version': version, 'target': TARGET,
        'commit': commit, 'dirty': bool(status.strip()), 'dirty_paths': status.split('\n') if status.strip() else [],
        'rustc': run('rustc', '-V').strip(), 'cargo': run('cargo', '-V').strip(),
        'cargo_lock_sha256': sha256(ROOT / 'Cargo.lock'), 'profile': 'release',
        'executable_sha256': sha256(bundle / 'velour.exe'), 'native_runtime': native,
        'rust_crates': len(crates), 'rust_crates_without_license_files': [c['name'] for c in missing],
        'license': 'GPL-3.0-or-later',
        # Builds without packaging/opensubtitles-key.txt leave online subtitles out.
        'online_subtitles': (ROOT / 'packaging' / 'opensubtitles-key.txt').is_file(),
    }
    (bundle / 'BUILD_INFO.json').write_text(json.dumps(build_info, indent=2) + '\n', encoding='utf-8')
    (licenses / 'rust-crates.json').write_text(json.dumps(crates, indent=2) + '\n', encoding='utf-8')

    lines = [f'{PRODUCT} {version} third-party notices', '=' * 40, '',
             f'{PRODUCT} is free software under the GNU General Public License, version 3 or (at your option)',
             'any later version. See licenses/Velour-GPL-3.0-or-later.txt.',
             f'Corresponding source: https://github.com/An1ketGupta/Velour-Open_Source_Media_Player/tree/{commit}', '',
             'Playback engine', '---------------',
             f'libmpv {mpv["version"]} ({receipt["library_relative_path"]}), unmodified upstream binary:',
             f'  {mpv["archive_url"]}', f'  archive SHA-256 {mpv["archive_sha256"]}',
             f'  source: {mpv["source_url"]}',
             'Upstream builds this variant with -Dgpl=false against an LGPL FFmpeg build (configure line in',
             'licenses/ffmpeg-build-configuration.txt; --enable-version3 makes it LGPL-3.0-or-later). The DLL',
             'statically contains FFmpeg and the libraries listed below. License:',
             'licenses/mpv-libmpv-LGPL-3.0.txt. You may replace runtime/mpv/libmpv-2.dll with a compatible build',
             'of your own. Each entry names the license, the exact revision and where its source is; the license',
             'texts are in the folder of the same name in licenses/engine/. Build scripts:',
             f'  {engine_parts["recipes"]}', f'  {mpv["build_workflow_url"]}', '',
             *(f'  {c["name"]}: {c["license"]}\n    {c["source"]} at {c["revision"]}' for c in engine_parts['components']),
             '', 'The subtitle renderer subrandr contains these Rust crates (licenses/engine/subrandr-crates/):',
             *(f'  {c["name"]} {c["version"]}: {c["license"]}' for c in engine_parts['subrandr_crates']),
             '', 'Fonts', '-----', 'Ubuntu Light, Hack and egui\'s icon subset are embedded via egui; their',
             'licenses are in licenses/font-*.txt.', '', 'Rust crates', '-----------',
             'The executable statically links these crates; their license texts are in licenses/rust/.', '']
    for crate in sorted(crates, key=lambda c: c['name']):
        lines.append(f'  {crate["name"]} {crate["version"]}: {crate["license"] or "see license files"}')
    (bundle / 'THIRD_PARTY_NOTICES.txt').write_text('\n'.join(lines) + '\n', encoding='utf-8')
    readme = (ROOT / 'packaging' / 'README.txt').read_text(encoding='utf-8').replace('{version}', version)
    (bundle / 'README.txt').write_text(readme, encoding='utf-8')

    artifacts = []
    archive = output / f'{PRODUCT}-{version}-x64.zip'
    with zipfile.ZipFile(archive, 'w', zipfile.ZIP_DEFLATED, compresslevel=9,
                         strict_timestamps=False) as handle:  # registry files can predate 1980
        for path in sorted(bundle.rglob('*')):
            if path.is_file():
                handle.write(path, Path(PRODUCT) / path.relative_to(bundle))
    artifacts.append(archive)

    if not args.no_installer:
        makensis = next((p for p in MAKENSIS if p.is_file()), None)
        if makensis is None:
            sys.exit('makensis.exe was not found; install NSIS or pass --no-installer.')
        installer = output / f'{PRODUCT}-{version}-x64-setup.exe'
        numeric = version.split('-')[0]
        subprocess.run([str(makensis), '/V2', '/INPUTCHARSET', 'UTF8', f'/DVERSION={version}',
                        f'/DVERSION_NUMERIC={numeric}.0', f'/DSOURCE_DIR={bundle}', f'/DOUTFILE={installer}',
                        f'/DICON={ROOT / "packaging" / "icon" / "velour.ico"}',
                        str(ROOT / 'packaging' / 'installer' / 'velour.nsi')], check=True)
        artifacts.append(installer)

    sums = ''.join(f'{sha256(a)}  {a.name}\n' for a in artifacts)
    (output / 'SHA256SUMS.txt').write_bytes(sums.encode('utf-8'))  # LF endings, for sha256sum -c
    print(sums, end='')
    print(f'Bundle: {bundle}')
    if missing:
        print('Crates without license files: ' + ', '.join(c['name'] for c in missing))


if __name__ == '__main__':
    main()
