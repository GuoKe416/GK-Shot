"""Measure the packaged native auto camera in live preview and encoded video.

Uses a generated grid clip in an isolated directory, never records the desktop.
"""
import json
import os
from pathlib import Path
import subprocess
import tempfile

from PIL import Image, ImageDraw

ROOT = Path(__file__).resolve().parents[1]
package = Path(os.environ.get("GK_CHECK_PACKAGE", ROOT / "target/windows-x64")).resolve()
studio = package / "studio"
runtime = json.loads((ROOT / "media-runtime/ffmpeg-runtime.json").read_text("utf8"))
cache = Path(os.environ.get("GK_SHOT_RUNTIME_DIR", Path(os.environ["LOCALAPPDATA"]) / "GK-Shot/runtimes"))
ffmpeg = cache / runtime["id"] / "ffmpeg-shared.exe"
if not ffmpeg.exists():
    ffmpeg = studio / "resources/electron/native/bin/win32-x64/ffmpeg-shared.exe"
work = Path(tempfile.mkdtemp(prefix="zoom-qa-", dir=ROOT / "target"))
video = work / "grid.mp4"
image = Image.new("RGB", (800, 450), (30, 40, 70))
draw = ImageDraw.Draw(image)
for x in range(0, 800, 40):
    draw.line((x, 0, x, 449), fill=(70, 80, 110))
for y in range(0, 450, 30):
    draw.line((0, y, 799, y), fill=(70, 80, 110))
draw.rectangle((474, 174, 486, 186), fill=(20, 245, 50))  # 0.60, 0.40
draw.rectangle((778, 426, 790, 438), fill=(245, 30, 230))  # 0.98, 0.96
image.save(work / "grid.png")
subprocess.run([ffmpeg, "-v", "error", "-loop", "1", "-i", work / "grid.png", "-t", "6",
                "-r", "30", "-c:v", "libopenh264", "-b:v", "2M", "-pix_fmt", "yuv420p", video],
               check=True, timeout=45)
samples = []
for i in range(181):
    target = (.5, .5) if i < 21 else ((.6, .4) if i < 96 else (.98, .96))
    samples.append({"timeMs": i*1000/30, "cx": target[0], "cy": target[1], "visible": True})
Path(str(video) + ".cursor.json").write_text(json.dumps({"samples": samples}), encoding="utf8")

driver = work / "driver.cjs"
driver.write_text(r'''
const fs = require("node:fs");
const path = require("node:path");
const [studio, work, pngPackage] = process.argv.slice(2);
const addon = require(path.join(studio,"resources/electron/native/bin/win32-x64/compositor_view.node"));
const {PNG} = require(pngPackage);
const video = path.join(work,"grid.mp4");
const clip = {screenPath:video,webcamPath:"",sourceStartSec:0,sourceEndSec:6,webcamOffsetSec:0,hasAudio:false};
const scene = {
  clips:[clip], layout:{preset:"no-webcam",webcamSize:1,webcamShape:"rectangle",webcamMirror:false,
    webcamPosition:null,webcamReactiveZoom:false,screenRect:{x:0,y:0,width:1,height:1}},
  effects:{padding:0,blur:false,shadow:0,roundnessFrac:0,motionBlur:0},
  background:{kind:"color",color:"#ff0000"},
  zoomRegions:[{id:"auto",startSec:.3,endSec:5.8,scale:2,focusX:.5,focusY:.5,focusMode:"auto",rotation:null,clipIndex:0}],
  cursor:{show:false,size:1,smoothing:0,motionBlur:0,clickBounce:0,clipToBounds:false,theme:"default"},
  cropByClip:[],output:{width:800,height:450,fps:30},
};
const sleep = ms=>new Promise(resolve=>setTimeout(resolve,ms));
(async()=>{
  const id=addon.createView({x:0,y:0,width:800,height:450},video,"",video+".cursor.json");
  try {
    addon.setPlaying(id,false); addon.setScene(id,JSON.stringify(scene));
    for (const [name,time] of [["center",2.5],["edge",5],["center-seek",2.5]]) {
      addon.presentTime(id,time);
      let packet;
      for(let i=0;i<400;i++) {
        await sleep(50); const next=addon.readFrame(id,0);
        if(next && Math.abs(next.sourceTimeSec-time)<.05) {packet=next;break;}
      }
      if(!packet) throw Error("preview seek timed out: "+name);
      const png=new PNG({width:packet.width,height:packet.height}); png.data=packet.data;
      fs.writeFileSync(path.join(work,"preview-"+name+".png"),PNG.sync.write(png));
    }
  } finally {addon.destroyView(id);}
  await addon.exportMulti([clip],path.join(work,"zoom.mp4"),JSON.stringify(scene),{width:800,height:450,fps:30,codec:"h264",bitrate:2000000});
  console.log("PASS native live seek and MP4 export");
})().catch(error=>{console.error(error);process.exitCode=1;});
''', encoding="utf8")
env = {**os.environ, "PATH": str(ffmpeg.parent) + os.pathsep + os.environ["PATH"],
       "GK_SHOT_STUDIO_DATA_DIR": str(work / "profile")}
result = subprocess.run([studio / "runtime/node.exe", driver, studio, work,
                         ROOT / "target/studio-build/host-tools/node_modules/pngjs"],
                        cwd=studio, env=env, capture_output=True, timeout=180)
(work / "native.log").write_bytes(result.stdout + result.stderr)
if result.returncode:
    raise RuntimeError(result.stderr[-4000:].decode("utf8", "replace"))
for name, sec in [("center", 2.5), ("edge", 5)]:
    subprocess.run([ffmpeg, "-v", "error", "-i", work / "zoom.mp4", "-ss", str(sec),
                    "-frames:v", "1", work / f"export-{name}.png"], check=True, timeout=30)
subprocess.run([ffmpeg, "-v", "error", "-xerror", "-i", work / "zoom.mp4", "-f", "null", "-"],
               check=True, timeout=30)


def marker_center(file, color):
    with Image.open(file) as image:
        image = image.convert("RGB")
        pixels = image.load()
        points = []
        for y in range(image.height):
            for x in range(image.width):
                r, g, b = pixels[x, y]
                matches = (g > 180 and r < 100 and b < 130) if color == "green" else (r > 180 and b > 170 and g < 110)
                if matches:
                    points.append((x,y))
        assert len(points) > 150, (file, "missing marker")
        # Red outside the source would indicate that the camera exposed empty canvas.
        assert sum(r>170 and g<65 and b<65 for r,g,b in image.getdata()) < 12, file
        return tuple(sum(p[i] for p in points)/len(points) for i in (0,1))


for name, color, expected in [("center", "green", (400,225)), ("edge", "magenta", (768,414))]:
    centers = [marker_center(work / f"{mode}-{name}.png",color) for mode in ("preview","export")]
    for center in centers:
        assert all(abs(a-b)<4 for a,b in zip(center,expected)), (name, center, expected, work)
    assert all(abs(a-b)<2 for a,b in zip(*centers)), ("preview/export mismatch", centers)
    print(f"PASS {name}: preview {centers[0]}, export {centers[1]}", flush=True)
assert marker_center(work / "preview-center-seek.png", "green") == marker_center(work / "preview-center.png", "green")
print("Test folder:", work)
