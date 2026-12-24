"""Verify the single Windows package. With --record, capture only a generated test window."""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import sys
import tempfile
import time

root = Path(__file__).resolve().parents[1]
package = Path(os.environ.get('GK_CHECK_PACKAGE', root / 'target/windows-x64')).resolve()
studio = package / 'studio'
exe = studio / 'GK-Shot Studio.exe'
media = studio / 'resources/electron/native/bin/win32-x64'
manifest = json.loads((studio / 'resources/GK-STUDIO-BUILD.json').read_text('utf8'))
runtime_cache = Path(os.environ.get('GK_SHOT_RUNTIME_DIR', Path(os.environ['LOCALAPPDATA']) / 'GK-Shot/runtimes'))
downloaded_media = runtime_cache / manifest.get('videoRuntime', '')
ffmpeg = media / 'ffmpeg-shared.exe'
if not ffmpeg.is_file():
    ffmpeg = downloaded_media / 'ffmpeg-shared.exe'


def sha(path):
    return hashlib.sha256(path.read_bytes()).hexdigest()


def verify():
    assert manifest['host'] == 'Rust/WebView2'
    assert sha(studio / 'runtime/node.exe') == manifest['nodeSHA256']
    for filename, expected in manifest['nativeSHA256'].items():
        assert sha(media / filename) == expected, filename
    if manifest.get('downloadedNativeSHA256'):
        subprocess.run([package / 'GK-Shot.exe', '--prepare-video-components'], check=True, timeout=300)
        for filename, expected in manifest['downloadedNativeSHA256'].items():
            assert not (media / filename).exists(), filename
            assert sha(downloaded_media / filename) == expected, filename
    for file in ['GK-Shot.exe', 'ocr/RapidOCR-json.exe', 'studio/service/init.js',
                 'studio/service/service.mjs', 'studio/dist/index.html', 'studio/runtime/LICENSE.txt']:
        assert (package / file).is_file(), file
    for filename in ['electron.exe', 'app.asar', 'chrome.dll', 'chrome_100_percent.pak', 'resources.pak']:
        assert not list(studio.rglob(filename)), filename
    result = subprocess.run([package / 'GK-Shot.exe', '--version'], capture_output=True, timeout=15, check=True)
    version = re.search(r'^version = "([^"]+)"$', (root / 'Cargo.toml').read_text('utf8'), re.M)[1]
    assert result.stdout.strip() == f'GK-Shot {version}'.encode(), 'Main application version mismatch'
    service_version = re.search(rb'getVersion:\(\)=>"([^"]+)"', (studio / 'service/service.mjs').read_bytes())
    assert service_version and service_version[1].decode() == version, 'Studio service version mismatch'
    with tempfile.TemporaryDirectory(prefix='gk-studio-') as profile:
        env = {**os.environ, 'GK_SHOT_STUDIO_DATA_DIR':profile, 'GK_SHOT_LOCALE':'zh-CN'}
        result = subprocess.run([exe, 'help'], cwd=studio, env=env, capture_output=True, timeout=30, check=True)
        assert b'export' in result.stdout + result.stderr
    print('PASS: Rust host, services, bundled/downloaded native media libraries and CLI.')


def record():
    qa = Path(tempfile.mkdtemp(prefix='record-', dir=root / 'target'))
    env = {**os.environ, 'GK_SHOT_STUDIO_DATA_DIR':str(qa / 'profile'), 'GK_SHOT_LOCALE':'zh-CN', 'GK_SHOT_RECORD_KEYS':'0'}

    def invoke(*args):
        result = subprocess.run([exe, *args, '--json'], cwd=studio, env=env, capture_output=True, timeout=120)
        if result.returncode != 0:
            raise RuntimeError(result.stderr[-1000:].decode('utf8', 'replace'))
        events = [json.loads(line) for line in result.stdout.splitlines() if line.startswith(b'{')]
        assert any(e.get('event') == 'done' and e.get('success') for e in events)

    fixture = subprocess.Popen(['powershell.exe', '-NoProfile', '-ExecutionPolicy', 'Bypass', '-File',
                                root / 'tools/fixtures/capture-window.ps1', '-LifetimeSeconds', '90'],
                               creationflags=subprocess.CREATE_NO_WINDOW)
    project = qa / 'capture.openscreen'
    try:
        time.sleep(2)
        invoke('record', '--window', 'GK-Capture-Validation', '--duration', '5', '--project', project)
    finally:
        if fixture.poll() is None:
            fixture.terminate()
            fixture.wait(timeout=8)
    payload = json.loads(project.read_text('utf8'))
    video = Path(payload['media']['screenVideoPath'])
    assert video.stat().st_size > 1024 and Path(str(video)+'.cursor.json').is_file()
    receipts = list((qa / 'profile/gk-history').glob('*.json'))
    assert len(receipts) == 1 and Path(json.loads(receipts[0].read_text('utf8'))['screenVideoPath']) == video
    payload['editor']['zoomRegions'] = [{'id':'check','startMs':700,'endMs':3600,'depth':2,
        'customScale':1.8,'focus':{'cx':0.5,'cy':0.5},'source':'manual'}]
    project.write_text(json.dumps(payload),encoding='utf8')
    invoke('export',project,'--out',qa/'test.mp4','--quality','medium','--fps','30')
    invoke('export',project,'--out',qa/'test.gif','--format','gif','--gif-size','small','--gif-fps','15')
    for dest in [qa/'test.mp4',qa/'test.gif']:
        assert dest.stat().st_size > 1024
        subprocess.run([ffmpeg,'-v','error','-xerror','-i',dest,'-f','null','-'],check=True,timeout=60)
    print('PASS: window recording, cursor, history, zoomed MP4 / GIF decoding:',qa)


if __name__ == '__main__':
    verify()
    if '--record' in sys.argv:
        record()
