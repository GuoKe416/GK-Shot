"""Stage the standard package; FFmpeg is prepared by the Rust runtime downloader."""
import json
from pathlib import Path
import shutil
import sys

root = Path(__file__).resolve().parents[1]
source, destination = (Path(arg).resolve() for arg in sys.argv[1:3])
# This script owns precisely this generated subtree. Never remove an arbitrary caller path.
assert destination == (root / 'target/package-tree').resolve()
assert source == (root / 'target/windows-x64').resolve() and source.is_dir()
manifest = json.loads((root / 'media-runtime/ffmpeg-runtime.json').read_text('utf8'))
native = Path('studio/resources/electron/native/bin/win32-x64')
excluded = {native / item['name'] for item in manifest['files']}
if destination.exists():
    shutil.rmtree(destination)
for file in source.rglob('*'):
    relative = file.relative_to(source)
    if file.is_file() and relative not in excluded:
        target = destination / relative
        target.parent.mkdir(parents=True, exist_ok=True)
        shutil.copy2(file, target)
build_manifest = destination / 'studio/resources/GK-STUDIO-BUILD.json'
build = json.loads(build_manifest.read_text('utf8'))
build['downloadedNativeSHA256'] = {item['name']: item['sha256'] for item in manifest['files']}
build['nativeSHA256'] = {name: digest for name, digest in build['nativeSHA256'].items()
                         if name not in build['downloadedNativeSHA256']}
build['videoRuntime'] = manifest['id']
build['videoRuntimeSources'] = [manifest['url'], *manifest.get('fallback_urls', [])]
build_manifest.write_text(json.dumps(build, indent=2) + '\n', encoding='utf8')
notices = destination / 'studio/resources/THIRD-PARTY-NOTICES.md'
text = notices.read_text('utf8')
start, end = text.index('## FFmpeg — shared libraries'), text.index('## web-demuxer')
section = '''## FFmpeg — downloaded shared libraries (Windows x64)

- **Components**: FFmpeg 8.1.2 CLI and its seven shared DLLs. These files are not
  included in this standard package. They are downloaded only after confirmation
  when recording or video editing is requested.
- **License**: GNU Lesser General Public License v3.0 or later. This LGPL build
  enables version 3, disables GPL/nonfree features, and uses shared FFmpeg DLLs.
- **Build and corresponding source**: KarinJS/FFmpeg-Builds, tag `v8.1.2`, dated
  2026-07-23: <https://github.com/KarinJS/FFmpeg-Builds/tree/v8.1.2>.
  FFmpeg source: <https://github.com/FFmpeg/FFmpeg/tree/n8.1.2>.
- **Download**: npmmirror is preferred; the same release asset on GitHub is the
  fallback. The archive and individual file hashes are pinned in
  `media-runtime/ffmpeg-runtime.json` in the GK-Shot source repository.
- **Installation**: `%LOCALAPPDATA%/GK-Shot/runtimes/`. The complete GK-Shot source
  and build instructions are available at <https://github.com/GuoKe416/GK-Shot>;
  its runtime manifest can be rebuilt with replacement-library hashes.

'''
notices.write_text(text[:start] + section + text[end:], encoding='utf8')
assert all(not (destination / file).exists() for file in excluded)
print(f'Staged {destination}; FFmpeg downloads on request ({manifest["archive_bytes"]:,} bytes), domestic mirror first.')
