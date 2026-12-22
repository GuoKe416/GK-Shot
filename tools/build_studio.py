"""Build the branded Studio from pinned MIT source and matching upstream native helpers.

Requires Python, Node/npm and network access on first build. No upstream Electron archive
is modified: electron-builder packages our compiled sources using the official Electron SDK.
"""
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
import hashlib
import json
import os
import shutil
import subprocess
import sys
import urllib.request
import zipfile

root = Path(__file__).resolve().parents[1]
base = root / "target/studio-build"
source = base / "source"
installer = base / "installer"
base.mkdir(parents=True,exist_ok=True)
tag = "v2.5.0"
commit = "3da34992a33dfa6392370dc31619cc252c1e3386"
installer_sha = "86b5ccda1f05824b6d34da515f3f343e52472f962a9e9474f6200889f437c29d"

def run(args,cwd=root,env=None):
    subprocess.run([str(x) for x in args],cwd=cwd,env=env,check=True)

def fetch(url,path,sha=None):
    if not path.exists():
        temporary = path.with_suffix(path.suffix+".download")
        with urllib.request.urlopen(url,timeout=120) as response, temporary.open("wb") as output:
            shutil.copyfileobj(response,output)
        temporary.replace(path)
    digest=hashlib.sha256(path.read_bytes()).hexdigest()
    if sha and digest != sha:
        raise RuntimeError(f"Unexpected checksum for {path.name}: {digest}")
    return digest

with ThreadPoolExecutor(2) as pool:
    native_download=pool.submit(fetch,f"https://github.com/getopenscreen/openscreen/releases/download/{tag}/Openscreen.Setup.2.5.0-x64.exe",base/"upstream-2.5.0.exe",installer_sha)
    source_download=pool.submit(fetch,f"https://api.github.com/repos/getopenscreen/openscreen/zipball/{tag}",base/"upstream-source.zip","afc3c902ee251f96342852048c3902aba76866e57d99db54261f7ad5b7d88e0d")
    native_download.result()
    source_digest=source_download.result()

if not source.exists():
    with zipfile.ZipFile(base/"upstream-source.zip") as archive:
        prefix=archive.namelist()[0].split("/")[0]
        if not prefix.endswith(commit[:7]):
            raise RuntimeError(f"Unexpected upstream revision {prefix}")
        archive.extractall(base)
    (base/prefix).rename(source)

if not (source/".gk-customized").exists():
    run([sys.executable,root/"tools/customize_studio.py",source])

environment={**os.environ,"HUSKY":"0","ELECTRON_SKIP_BINARY_DOWNLOAD":"1"}
if not (source/"node_modules/typescript").exists():
    run(["npm.cmd","ci","--ignore-scripts","--no-audit","--no-fund"],source,environment)
if not (source/"node_modules/electron/dist/electron.exe").exists():
    environment.pop("ELECTRON_SKIP_BINARY_DOWNLOAD",None)
    run(["node","node_modules/electron/install.js"],source,environment)

seven = base/"tools/node_modules/7zip-bin/win/x64/7za.exe"
if not seven.exists():
    run(["npm.cmd","install","--prefix",base/"tools","--ignore-scripts","--no-audit","--no-fund","7zip-bin"])
if not (installer/"resources/electron/native/bin/win32-x64/wgc-capture.exe").exists():
    run([seven,"x",base/"upstream-2.5.0.exe",f"-o{installer}","-y"])

native=installer/"resources/electron/native/bin/win32-x64"
development_native=source/"electron/native/bin/win32-x64"
shutil.copytree(native,development_native,dirs_exist_ok=True)
if "--package-built" not in sys.argv:
    run(["npm.cmd","run","build-vite"],source)

extra=[{"from":str(installer/"resources"/name),"to":name} for name in
       ["LICENSE","THIRD-PARTY-NOTICES.md","THIRD-PARTY-LICENSES.txt","electron","fonts","cursors","wallpapers","mediapipe"]]
config={
    "appId":"com.gk-shot.studio", "productName":"GK-Shot Studio", "asar":True,
    "copyright":"© 2026 GuoKe; © 2025-2026 OpenScreen contributors — MIT License",
    "npmRebuild":False, "publish":None,
    "directories":{"output":str(base/"package"),"buildResources":"build"},
    "files":["dist","dist-electron","package.json","!dist/demo.gif","!dist/preview*.png",
             "!dist/wallpapers/**","!dist/fonts/**","!dist/cursors/**","!dist/mediapipe/**","!node_modules/**"],
    "extraResources":extra,
    "win":{"icon":str(root/"assets/gk-shot.ico"),"target":"dir","executableName":"GK-Shot Studio"},
}
(source/"gk-builder.json").write_text(json.dumps(config,indent=2),encoding="utf-8")
run(["npx.cmd","electron-builder","--win","--x64","--dir","--config","gk-builder.json","--publish","never"],source)
output=root/"dist/studio"
shutil.copytree(base/"package/win-unpacked",output,dirs_exist_ok=True)
manifest={"upstreamTag":tag,"upstreamCommit":commit,"installerSHA256":installer_sha,
          "sourceArchiveSHA256":source_digest,"nativeSHA256":{p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in native.iterdir() if p.is_file()}}
(output/"resources/GK-STUDIO-BUILD.json").write_text(json.dumps(manifest,indent=2),encoding="utf-8")
print("Built",output/"GK-Shot Studio.exe",flush=True)
