"""Collect source revisions and license texts of everything inside the bundled engine DLL.

The engine is built by mpv's CI on an FFmpeg-Builds container image. The archive's own
build-details.md names what mpv's script checked out; the image's recipes pin the rest. This
script reads those pins as text (it runs nothing it downloads), fetches the license files of each
pinned revision and writes packaging/native/components.json and packaging/native/licenses/.

    python scripts/native_licenses.py --recipes <FFmpeg-Builds checkout> --work <empty scratch folder>

Needs git and network access. Run it again whenever packaging/mpv-runtime.json changes.
"""
import argparse
from concurrent.futures import ThreadPoolExecutor
import hashlib
import io
import json
import os
from pathlib import Path
import re
import shutil
import subprocess
import tarfile
import urllib.request

import package_windows

ROOT = Path(__file__).resolve().parent.parent
OUTPUT = ROOT / 'packaging' / 'native'
RECIPES_COMMIT = 'ffcad35d070bd4931eca7d11357d5bf17a106f5a'
# Recipe -> (component, SPDX license as stated by its own files). Every recipe that is enabled
# for win64-lgpl and linked, or whose code can end up in the DLL, is listed.
COMPONENTS = {
    '10-mingw': ('mingw-w64 runtime', 'ZPL-2.1 AND MIT AND LicenseRef-Public-Domain'),
    '10-mingw-std-threads': ('mingw-std-threads', 'BSD-2-Clause'),
    '20-libiconv': ('libiconv', 'LGPL-2.1-or-later'),
    '20-zlib': ('zlib', 'Zlib'),
    '25-fribidi': ('FriBidi', 'LGPL-2.1-or-later'),
    '25-gmp': ('GMP', 'LGPL-3.0-or-later OR GPL-2.0-or-later'),
    '25-libogg': ('libogg', 'BSD-3-Clause'),
    '25-libpng': ('libpng', 'libpng-2.0'),
    '25-libxml2': ('libxml2', 'MIT'),
    '25-openssl': ('OpenSSL', 'Apache-2.0'),
    '25-xz': ('liblzma (XZ Utils)', '0BSD'),
    '45-brotli': ('Brotli', 'MIT'),
    '45-fonts/50-freetype': ('FreeType', 'FTL OR GPL-2.0-or-later'),
    '45-fonts/35-fontconfig': ('Fontconfig', 'HPND-sell-variant AND MIT'),
    '45-fonts/45-harfbuzz': ('HarfBuzz', 'MIT-Modern-Variant'),
    '45-lcms2': ('Little CMS', 'MIT'),
    '45-libsamplerate': ('libsamplerate', 'BSD-2-Clause'),
    '45-libudfread': ('libudfread', 'LGPL-2.1-or-later'),
    '45-libunibreak': ('libunibreak', 'Zlib'),
    '45-libvorbis': ('libvorbis', 'BSD-3-Clause'),
    '45-opencl': ('OpenCL headers and loader', 'Apache-2.0'),
    '45-vmaf': ('VMAF', 'BSD-2-Clause-Patent'),
    '45-xxhash': ('xxHash', 'BSD-2-Clause'),
    '45-zstd': ('Zstandard', 'BSD-3-Clause OR GPL-2.0-only'),
    '47-vulkan/40-vulkan-headers': ('Vulkan headers', 'Apache-2.0 OR MIT'),
    '47-vulkan/45-vulkan-loader': ('Vulkan shim loader', 'MIT'),
    '47-vulkan/50-shaderc': ('shaderc', 'Apache-2.0'),
    '47-vulkan/55-spirv-cross': ('SPIRV-Cross', 'Apache-2.0 OR MIT'),
    '47-vulkan/60-spirv-headers': ('SPIRV-Headers', 'MIT'),
    '50-amf': ('AMF headers', 'MIT'),
    '50-aom': ('libaom', 'BSD-2-Clause'),
    '50-chromaprint': ('Chromaprint', 'MIT AND LGPL-2.1-or-later'),
    '50-dav1d': ('dav1d', 'BSD-2-Clause'),
    '50-ffnvcodec': ('NVIDIA codec headers', 'MIT'),
    '50-gme': ('Game Music Emu', 'LGPL-2.1-or-later'),
    '50-kvazaar': ('Kvazaar', 'BSD-3-Clause'),
    '50-lcevcdec': ('LCEVCdec', 'BSD-3-Clause-Clear'),
    '50-libaribb24': ('aribb24', 'LGPL-3.0-or-later'),
    '50-libaribcaption': ('libaribcaption', 'MIT'),
    '50-libass': ('libass', 'ISC'),
    '50-libbluray': ('libbluray', 'LGPL-2.1-or-later'),
    '50-libcurl/40-libpsl': ('libpsl', 'MIT'),
    '50-libcurl/40-nghttp2': ('nghttp2', 'MIT'),
    '50-libcurl/40-nghttp3': ('nghttp3', 'MIT'),
    '50-libcurl/40-ngtcp2': ('ngtcp2', 'MIT'),
    '50-libcurl/50-libcurl': ('libcurl', 'curl'),
    '50-libjxl/50-libjxl': ('libjxl', 'BSD-3-Clause'),
    '50-libmp3lame': ('LAME', 'LGPL-2.0-or-later'),
    '50-libopus': ('Opus', 'BSD-3-Clause'),
    '50-libplacebo': ('libplacebo', 'LGPL-2.1-or-later'),
    '50-librist/40-mbedtls': ('Mbed TLS', 'Apache-2.0 OR GPL-2.0-or-later'),
    '50-librist/50-librist': ('librist', 'BSD-2-Clause'),
    '50-libssh': ('libssh', 'LGPL-2.1-or-later'),
    '50-libtheora': ('libtheora', 'BSD-3-Clause'),
    '50-libvpx': ('libvpx', 'BSD-3-Clause'),
    '50-libwebp': ('libwebp', 'BSD-3-Clause'),
    '50-libzmq': ('ZeroMQ', 'MPL-2.0'),
    '50-lilv/96-lv2': ('LV2', 'ISC'),
    '50-lilv/96-serd': ('serd', 'ISC'),
    '50-lilv/96-zix': ('zix', 'ISC'),
    '50-lilv/97-sord': ('sord', 'ISC'),
    '50-lilv/98-sratom': ('sratom', 'ISC'),
    '50-lilv/99-lilv': ('lilv', 'ISC'),
    '50-onevpl': ('Intel VPL', 'MIT'),
    '50-openapv': ('OpenAPV', 'BSD-3-Clause'),
    '50-opencore-amr': ('opencore-amr', 'Apache-2.0'),
    '50-openh264': ('OpenH264', 'BSD-2-Clause'),
    '50-openjpeg': ('OpenJPEG', 'BSD-2-Clause'),
    '50-openmpt': ('libopenmpt', 'BSD-3-Clause'),
    '50-sdl': ('SDL 2', 'Zlib'),
    '50-snappy': ('Snappy', 'BSD-3-Clause'),
    '50-soxr': ('libsoxr', 'LGPL-2.1-or-later'),
    '50-srt': ('SRT', 'MPL-2.0'),
    '50-svtav1': ('SVT-AV1', 'BSD-3-Clause-Clear'),
    '50-twolame': ('TwoLAME', 'LGPL-2.1-or-later'),
    '50-uavs3d': ('uavs3d', 'BSD-3-Clause'),
    '50-vaapi/50-libva': ('libva', 'MIT'),
    '50-vapoursynth': ('VapourSynth headers', 'LGPL-2.1-or-later'),
    '50-vvenc': ('VVenC', 'BSD-3-Clause-Clear'),
    '50-zimg': ('zimg', 'WTFPL'),
}
# Checked out by mpv's own build script; revisions come from build-details.md.
CHECKOUTS = {
    '.': ('mpv', 'LGPL-2.1-or-later (built with -Dgpl=false)'),
    'ffmpeg': ('FFmpeg', 'LGPL-3.0-or-later (built with --enable-version3, without --enable-gpl)'),
    'LuaJIT': ('LuaJIT', 'MIT'),
    'libarchive': ('libarchive', 'BSD-2-Clause'),
    'libsixel': ('libsixel', 'MIT'),
    'subrandr': ('subrandr', 'MPL-2.0'),
    'uchardet': ('uchardet', 'MPL-1.1 OR GPL-2.0-or-later OR LGPL-2.1-or-later'),
}
# Sources that components pull in themselves: parent component, path of the pin, and how it is pinned.
NESTED = [
    ('shaderc', 'glslang_revision', 'glslang', 'BSD-3-Clause AND BSD-2-Clause AND MIT AND Apache-2.0 AND GPL-3.0-or-later WITH Bison-exception-2.2',
     'https://github.com/KhronosGroup/glslang.git'),
    ('shaderc', 'spirv_tools_revision', 'SPIRV-Tools', 'Apache-2.0', 'https://github.com/KhronosGroup/SPIRV-Tools.git'),
    ('libjxl', 'third_party/highway', 'Highway', 'Apache-2.0 OR BSD-3-Clause', 'https://github.com/google/highway.git'),
    ('libplacebo', '3rdparty/fast_float', 'fast_float', 'MIT OR Apache-2.0 OR BSL-1.0', 'https://github.com/fastfloat/fast_float.git'),
    ('libplacebo', '3rdparty/glad', 'glad', 'MIT (generated code: public domain or CC0-1.0)', 'https://github.com/Dav1dde/glad.git'),
    ('Mbed TLS', 'tf-psa-crypto', 'TF-PSA-Crypto', 'Apache-2.0 OR GPL-2.0-or-later', 'https://github.com/Mbed-TLS/TF-PSA-Crypto.git'),
]
MUJS = ('https://github.com/ArtifexSoftware/mujs/archive/refs/tags/1.3.8.tar.gz',
        '506d34882f2620a2fdeb6db63dbb7a8ffd98f417689d8f3c84f2feac275e39a9')
GCC = 'refs/tags/releases/gcc-16.2.0'
NAMES = re.compile(r'^(licen[cs]e|copying|copyright|notice|patents|ftl)', re.I)
NOT_TEXT = re.compile(r'\.(py|sh|c|h|cpp|cmake|json|yml|yaml|html|xml|png|in|m4|lua|pl|rs)$', re.I)


def git(folder, *args, **options):
    return subprocess.run(['git', '-C', str(folder), *args], check=True, capture_output=True, **options).stdout


def slug(name):
    return re.sub(r'[^a-z0-9.]+', '-', name.lower()).strip('-')


def recipe_pin(recipes, name):
    text = git(recipes, 'show', f'{RECIPES_COMMIT}:scripts.d/{name}.sh').decode()
    value = lambda key: (re.search(rf'^SCRIPT_{key}="([^"]+)"', text, re.M) or [None, None])[1]
    return value('REPO'), value('COMMIT') or 'r' + value('REV')


def texts(component, work):
    """License files at the pinned revision: the root, a license folder, and freetype-style docs."""
    name, repository, revision = component['name'], component['source'], component['revision']
    if repository.startswith('https://svn.'):
        found = {}
        for file in ('COPYING', 'LICENSE'):
            url = f'{repository}/{file}?p={revision[1:]}'
            with urllib.request.urlopen(url, timeout=60) as answer:
                found[file] = answer.read()
        return found
    if name == 'MuJS':
        with urllib.request.urlopen(repository, timeout=60) as answer:
            data = answer.read()
        assert hashlib.sha256(data).hexdigest() == MUJS[1], 'MuJS archive differs from the engine build'
        with tarfile.open(fileobj=io.BytesIO(data)) as archive:
            return {'COPYING': archive.extractfile('mujs-1.3.8/COPYING').read()}
    folder = work / slug(name)
    folder.mkdir(parents=True)
    git(folder, 'init', '-q')
    git(folder, 'fetch', '-q', '--depth=1', '--filter=blob:none', repository, revision, timeout=300)
    paths = git(folder, 'ls-tree', '-r', '--name-only', '-z', 'FETCH_HEAD').decode('utf-8', 'replace').split('\0')
    chosen = [p for p in paths if NAMES.match(p.rsplit('/', 1)[-1]) and not NOT_TEXT.search(p)
              and (p.count('/') == 0 or (p.count('/') == 1 and re.match(r'(licenses?|docs?|legal)/', p, re.I)))]
    if name == 'GCC runtime libraries':
        chosen = ['COPYING3', 'COPYING.RUNTIME']
    # The promisor remote is needed to read the filtered blobs.
    git(folder, 'remote', 'add', 'origin', repository)
    git(folder, 'config', 'remote.origin.promisor', 'true')
    if name == 'NVIDIA codec headers':  # The notice is only in the headers themselves.
        header = git(folder, 'show', 'FETCH_HEAD:include/ffnvcodec/nvEncodeAPI.h', timeout=300)
        return {'NOTICE': header[:header.index(b'*/') + 2] + b'\n'}
    return {p.replace('/', '-'): git(folder, 'show', f'FETCH_HEAD:{p}', timeout=300) for p in chosen}


def nested_pin(work, parent, pin):
    folder = work / slug(parent)
    if parent == 'shaderc':
        return re.search(rf"'{pin}': '([0-9a-f]{{40}})'", git(folder, 'show', 'FETCH_HEAD:DEPS', timeout=300).decode())[1]
    return git(folder, 'ls-tree', 'FETCH_HEAD', pin).decode().split()[2]


def rust_crates(component, work):
    """Crates linked into subrandr's static library, with their license files. Runs no build script."""
    folder = work / slug(component['name'])
    git(folder, 'checkout', '-q', 'FETCH_HEAD', timeout=300, env={**os.environ, 'GIT_LFS_SKIP_SMUDGE': '1'})
    # The named toolchain keeps the checkout's own toolchain file from installing another one.
    packages = package_windows.cargo_packages(folder, 'x86_64-pc-windows-gnu', 'subrandr',
                                              {**os.environ, 'RUSTUP_TOOLCHAIN': '1.99.1-x86_64-pc-windows-msvc'})
    packages = [p for p in packages if p.get('source')]
    donors = package_windows.donor_texts(packages)
    crates = []
    for package in packages:
        name = f'{package["name"]}-{package["version"]}'
        target = OUTPUT / 'licenses' / 'subrandr-crates' / name
        target.mkdir(parents=True)
        files = [f.name for f in package_windows.license_files(package)]
        for file in package_windows.license_files(package):
            (target / file.name).write_bytes(file.read_bytes().replace(b'\r\n', b'\n'))
        files = files or package_windows.fallback_licenses(package, target, donors)
        crates.append({'name': package['name'], 'version': package['version'], 'license': package.get('license'),
                       'source': package.get('repository'),
                       'license_files': [f'licenses/subrandr-crates/{name}/{f}' for f in files]})
    return sorted(crates, key=lambda c: c['name'])


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--recipes', type=Path, required=True)
    parser.add_argument('--work', type=Path, required=True)
    args = parser.parse_args()
    details = (ROOT / 'runtime' / 'mpv' / 'build-details.md').read_text(encoding='utf-8')
    components = []
    rows = {m[1]: (m[3], m[2]) for m in re.finditer(r'^\| (\S+)\s+\| ([0-9a-f]{40}) \| \S+ \| (\S+)', details, re.M)}
    for path, (name, spdx) in CHECKOUTS.items():
        components.append({'name': name, 'license': spdx, 'source': rows[path][0], 'revision': rows[path][1]})
    components.append({'name': 'MuJS', 'license': 'ISC', 'source': MUJS[0], 'revision': '1.3.8'})
    components.append({'name': 'GCC runtime libraries', 'license': 'GPL-3.0-or-later WITH GCC-exception-3.1',
                       'source': 'https://github.com/gcc-mirror/gcc.git', 'revision': GCC})
    for recipe, (name, spdx) in COMPONENTS.items():
        source, revision = recipe_pin(args.recipes, recipe)
        components.append({'name': name, 'license': spdx, 'source': source, 'revision': revision})
    args.work.mkdir(parents=True, exist_ok=True)

    def collect(component):
        try:
            return texts(component, args.work)
        except (subprocess.SubprocessError, OSError) as error:
            return f'{type(error).__name__}: {getattr(error, "stderr", b"") or error}'

    with ThreadPoolExecutor(8) as pool:
        results = list(pool.map(collect, components))
        inner = [{'name': name, 'license': spdx, 'source': source, 'revision': nested_pin(args.work, parent, pin)}
                 for parent, pin, name, spdx, source in NESTED]
        results += list(pool.map(collect, inner))
        components += inner
    failed = {c['name']: r for c, r in zip(components, results) if isinstance(r, str) or not r}
    for name, reason in failed.items():
        print(f'NO TEXT  {name}: {reason or "no license file found"}')
    if (OUTPUT / 'licenses').exists():
        shutil.rmtree(OUTPUT / 'licenses')
    for component, found in zip(components, results):
        component['license_files'] = []
        if isinstance(found, str):
            continue
        for file, data in sorted(found.items()):
            target = OUTPUT / 'licenses' / slug(component['name']) / (file if '.' in file else file + '.txt')
            target.parent.mkdir(parents=True, exist_ok=True)
            target.write_bytes(data.replace(b'\r\n', b'\n'))
            component['license_files'].append(target.relative_to(OUTPUT).as_posix())
    crates = rust_crates(next(c for c in components if c['name'] == 'subrandr'), args.work)
    failed |= {c['name']: '' for c in crates if not c['license_files']}
    record = {
        'engine': json.loads((ROOT / 'packaging/mpv-runtime.json').read_text(encoding='utf-8'))['version'],
        'recipes': f'https://github.com/BtbN/FFmpeg-Builds/tree/{RECIPES_COMMIT}',
        'components': sorted(components, key=lambda c: c['name'].lower()),
        'subrandr_crates': crates,
    }
    (OUTPUT / 'components.json').write_text(json.dumps(record, indent=2) + '\n', encoding='utf-8', newline='\n')
    print(f'{len(components)} components and {len(crates)} crates; without text: {sorted(failed)}')
    return 1 if failed else 0


if __name__ == '__main__':
    raise SystemExit(main())
