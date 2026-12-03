"""Inventory the components statically linked into the private libmpv runtime. Standard library only.

The upstream archive ships one DLL without a per-library manifest. This script reads the DLL's
embedded strings and records, for each component, the version string found (with the exact text
as evidence) or that the component is enabled in a recorded build configuration without an
embedded version. It is an evidence-based inventory, not an authoritative SBOM: versions come
from strings the libraries embed themselves, and absent strings are reported as unknown.

    python scripts/native_inventory.py --output verification/m6/native-inventory.json
"""
import argparse
import hashlib
import json
from pathlib import Path
import re

ROOT = Path(__file__).resolve().parent.parent

# (component, license family as commonly published upstream, regex with one version group)
SIGNATURES = [
    ('mpv', 'LGPL-2.1-or-later (built with -Dgpl=false)', r'^mpv v(\d+\.\d+\.\d+)$'),
    ('FFmpeg', 'LGPL-3.0-or-later (--enable-version3, no GPL parts)', r'^FFmpeg version (git-[\w.-]+)$'),
    ('libavcodec', 'LGPL (FFmpeg)', r'^Lavc(\d+\.\d+\.\d+)$'),
    ('libavformat', 'LGPL (FFmpeg)', r'^Lavf(\d+\.\d+\.\d+)$'),
    ('FriBidi', 'LGPL-2.1-or-later', r'FriBidi (\d+\.\d+\.\d+)'),
    ('libpng', 'libpng-2.0', r'^ ?libpng version ([\w.]+)$'),
    ('zlib', 'Zlib', r'^ deflate (\d+\.\d+\.\d+(?:\.\d+)?) Copyright'),
    ('OpenSSL', 'Apache-2.0', r'^OpenSSL (\d+\.\d+\.\d+)'),
    ('libbluray', 'LGPL-2.1-or-later', r'^libbluray version (\d+\.\d+\.\d+)$'),
    ('libudfread', 'LGPL-2.1-or-later', r'^libudfread (\d+\.\d+\.\d+)$'),
    ('libarchive', 'BSD-2-Clause', r'^libarchive (\d+\.\d+\.\w+)$'),
    ('libsoxr', 'LGPL-2.1-or-later', r'^libsoxr-(\d+\.\d+\.\d+)$'),
    ('libvorbis', 'BSD-3-Clause', r'^Xiph\.Org libVorbis (\d+\.\d+\.\d+)$'),
    ('libtheora', 'BSD-3-Clause', r'^Xiph\.Org libtheora (\d+\.\d+\.\d+)'),
    ('libaom', 'BSD-2-Clause', r'^AOMedia Project AV1 Decoder v(\d+\.\d+\.\d+)$'),
    ('glslang', 'BSD-3-Clause and others', r'glslang Khronos\. (\d+\.\d+\.\d+)$'),
    ('LuaJIT', 'MIT', r'^LuaJIT (\d+\.\d+\.\d+)$'),
]
# Enabled in the recorded configurations; no reliable embedded version string.
CONFIG_FLAGS = {
    'mpv': r'-D([\w-]+)=enabled',
    'FFmpeg': r'--enable-(lib[\w-]+|lcms2|vulkan|opencl|amf|ffnvcodec|fontconfig|gmp|lzma|zlib|iconv|schannel|sdl2|vaapi|vapoursynth|lv2)',
}


def strings(data, minimum=4):
    return [m.group().decode('ascii') for m in re.finditer(rb'[\x20-\x7e]{%d,}' % minimum, data)]


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument('--dll', type=Path, default=ROOT / 'runtime/mpv/libmpv-2.dll')
    parser.add_argument('--manifest', type=Path, default=ROOT / 'packaging/mpv-runtime.json')
    parser.add_argument('--output', type=Path, required=True)
    args = parser.parse_args()
    data = args.dll.read_bytes()
    texts = strings(data)
    found = []
    for name, license_family, pattern in SIGNATURES:
        regex = re.compile(pattern)
        match = next((m for m in map(regex.search, texts) if m), None)
        found.append({'component': name, 'version': match.group(1) if match else None,
                      'evidence': match.string.strip()[:160] if match else None,
                      'license_family_upstream': license_family})
    mpv_config = next((t.strip() for t in texts if '-Dlibmpv=true' in t), None)
    ffmpeg_config = max((t for t in texts if t.lstrip('@').startswith('--prefix=/opt/ffbuild')), key=len, default=None)
    enabled = {}
    for label, config in (('mpv', mpv_config), ('FFmpeg', ffmpeg_config)):
        disabled = set(re.findall(r'--disable-([\w-]+)', config or ''))
        enabled[label] = sorted(set(re.findall(CONFIG_FLAGS[label], config or '')) - disabled)
    versioned = {f['component'].lower() for f in found if f['version']}
    unversioned = sorted({flag.removeprefix('lib') for flags in enabled.values() for flag in flags}
                         - {v.removeprefix('lib') for v in versioned})
    manifest = json.loads(args.manifest.read_text(encoding='utf-8'))
    report = {
        'subject': {'file': args.dll.name, 'sha256': hashlib.sha256(data).hexdigest(), 'bytes': len(data),
                    'archive_url': manifest.get('archive_url'), 'archive_sha256': manifest.get('archive_sha256')},
        'method': 'Version strings embedded in the DLL; configurations as embedded by the mpv and FFmpeg builds. '
                  'Not an authoritative SBOM: a component without an embedded version is listed as enabled, '
                  'version unknown.',
        'components_with_versions': found,
        'enabled_without_embedded_version': unversioned,
        'mpv_build_configuration': mpv_config,
        'ffmpeg_configure': ffmpeg_config.lstrip('@') if ffmpeg_config else None,
    }
    args.output.write_text(json.dumps(report, indent=2) + '\n', encoding='utf-8')
    missing = [f['component'] for f in found if not f['version']]
    print(f"{sum(1 for f in found if f['version'])} versions found, {len(unversioned)} enabled without a version"
          + (f"; no match for {', '.join(missing)}" if missing else ''))


if __name__ == '__main__':
    main()
