"""Verify composed keyboard overlays, expiration, GIF and speed changes on generated media."""
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile
from PIL import Image, ImageChops

root = Path(__file__).resolve().parents[1]
package = Path(os.environ.get("GK_CHECK_PACKAGE", root / "target/windows-x64")).resolve()
studio = package / "studio"
exe = studio / "GK-Shot Studio.exe"
ffmpeg = studio / "resources/electron/native/bin/win32-x64/ffmpeg-shared.exe"
if not ffmpeg.is_file():
    runtime = json.loads((root / 'media-runtime/ffmpeg-runtime.json').read_text('utf8'))
    cache = Path(os.environ.get('GK_SHOT_RUNTIME_DIR', Path(os.environ['LOCALAPPDATA']) / 'GK-Shot/runtimes'))
    ffmpeg = cache / runtime['id'] / 'ffmpeg-shared.exe'
work = Path(tempfile.mkdtemp(prefix="keys-qa-", dir=root / "target"))
env = {**os.environ, "GK_SHOT_STUDIO_DATA_DIR": str(work / "profile"), "GK_SHOT_RECORD_KEYS": "0"}
video = work / "source.mp4"
subprocess.run([ffmpeg, "-v", "error", "-f", "lavfi", "-i", "color=c=0x182a3c:s=800x450:d=6:r=30",
                "-c:v", "libopenh264", "-b:v", "1M", "-pix_fmt", "yuv420p", video], check=True, timeout=30)
doc = {
    "schemaVersion": 9,
    "project": {"id": "key-validation", "title": "按键显示验证", "createdAt": "2026-12-23T00:00:00.000Z",
                "updatedAt": "2026-12-23T00:00:00.000Z", "primaryAssetId": "source"},
    "assets": [{"id": "source", "kind": "video", "label": "source.mp4", "originalPath": str(video),
                "sizeBytes": video.stat().st_size, "cameraTrack": None, "durationSec": 6,
                "video": {"codec": "h264", "width": 800, "height": 450, "fps": 30},
                "keystrokes": [{"timeMs": i * 500, "keys": keys} for i, keys in enumerate(
                    [["Alt", "Tab"], ["Win", "D"], ["F1"], ["Ctrl", "Shift", "S"]])]}],
    "transcript": None, "transcripts": [],
    "timeline": {"clips": [{"id": "clip", "assetId": "source", "sourceStartSec": 0, "sourceEndSec": 6,
                             "timelineStartSec": 0, "timelineEndSec": 6, "wordRefs": [], "origin": "user", "reason": ""}],
                 "gaps": [], "trimRanges": [], "muteRanges": [], "speedRanges": [], "captionRanges": []},
    "annotations": [], "zoomRanges": [], "audioTracks": [],
    "legacyEditor": {"wallpaper": "#0f1f2d", "padding": 0, "shadowIntensity": 0, "borderRadius": 0,
                     "depthOfField": False, "motionBlurAmount": 0, "aspectRatio": "auto"},
}


def export(name, speed=1, gif=False):
    doc["legacyEditor"]["speedRegions"] = [] if speed == 1 else [{"id": "speed", "startMs": 0, "endMs": 6000, "speed": speed}]
    project = work / (name + ".openscreen")
    project.write_text(json.dumps(doc, ensure_ascii=False), encoding="utf8")
    output = work / (name + (".gif" if gif else ".mp4"))
    args = [exe, "export", project, "--out", output, "--json"]
    args += ["--format", "gif", "--gif-size", "small", "--gif-fps", "15"] if gif else ["--quality", "medium", "--fps", "30"]
    result = subprocess.run(args, cwd=studio, env=env, capture_output=True, timeout=120)
    if result.returncode:
        raise RuntimeError(result.stderr[-2000:].decode("utf8", "replace"))
    assert output.is_file() and output.stat().st_size > 1024
    info = subprocess.run([ffmpeg, "-hide_banner", "-i", output, "-f", "null", "-"], capture_output=True, timeout=30)
    assert info.returncode == 0
    duration = re.search(rb"Duration: (\d+):(\d+):([\d.]+)", info.stderr)
    assert duration
    actual = float(duration[1])*3600 + float(duration[2])*60 + float(duration[3])
    assert abs(actual-6/speed) < 0.15, (name, actual)
    frames = []
    for label, sec in [("active", 2/speed), ("expired", 4.8/speed)]:
        path = work / f"{name}-{label}.png"
        if gif:
            # Optimized GIFs hold an unchanged frame for its duration instead of repeating it.
            with Image.open(output) as animation:
                elapsed = 0
                for index in range(animation.n_frames):
                    animation.seek(index)
                    elapsed += animation.info.get("duration", 0)
                    if elapsed > sec*1000:
                        animation.convert("RGB").save(path)
                        break
        else:
            subprocess.run([ffmpeg, "-v", "error", "-i", output, "-ss", str(sec), "-frames:v", "1", path], check=True, timeout=15)
        frames.append(Image.open(path).convert("RGB"))
    active, expired = frames
    width, height = active.size
    box = (0, round(height*.74), round(width*.65), round(height*.98))
    delta = ImageChops.difference(active.crop(box), expired.crop(box))
    changed = sum(max(p)>25 for p in delta.getdata())
    assert changed > 500, (name, "Keyboard overlays are missing", changed)
    # After the last event + 3s, the lower-left returns to the plain source video.
    patch = expired.crop(box)
    lohi = patch.getextrema()
    assert all(hi-lo < 20 for lo, hi in lohi), (name, "Key overlays did not expire", lohi)
    print(f"PASS {name}: {actual:.2f}s, composed keyboard rows and expiry", flush=True)


export("keyboard")
export("keyboard-2x", speed=2)
export("keyboard-gif", gif=True)
print("Test folder:", work)
