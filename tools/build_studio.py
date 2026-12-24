"""Build the branded Studio from pinned MIT source and matching upstream native helpers.

The Rust desktop host uses the system WebView2 runtime. The pinned installer supplies
only the native media libraries and their notices, not a browser or desktop shell.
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

# Update existing source caches as well as fresh builds.
from patch_studio_captions import patch_studio_captions
patch_studio_captions(source)
from patch_studio_workflow import patch_studio_workflow
patch_studio_workflow(source)

version = (root / "Cargo.toml").read_text(encoding="utf-8").split('version = "', 1)[1].split('"', 1)[0]
for name in ("package.json", "package-lock.json"):
    package_file = source / name
    package = json.loads(package_file.read_text(encoding="utf-8"))
    if package["version"] != version:
        package["version"] = version
        if name == "package-lock.json":
            package["packages"][""]["version"] = version
        package_file.write_text(json.dumps(package, ensure_ascii=False, indent=2) + "\n", encoding="utf-8")

environment={**os.environ,"HUSKY":"0","ELECTRON_SKIP_BINARY_DOWNLOAD":"1"}
if not (source/"node_modules/typescript").exists():
    run(["npm.cmd","ci","--ignore-scripts","--no-audit","--no-fund"],source,environment)
host = root / "studio-host"
tools = base / "host-tools"
tools.mkdir(exist_ok=True)
locked = tools / "package-lock.json"
tools_changed = not locked.is_file() or locked.read_bytes() != (host / "package-lock.json").read_bytes()
for filename in ("package.json", "package-lock.json"):
    shutil.copy2(host / filename, tools / filename)
node = tools / "node_modules/node-win-x64/bin/node.exe"
node_digest = "923a41f268ab49ede2e3363fbdd9e790609e385c6f3ca880b4ee9a56a8133e5a"
if tools_changed or not node.exists() or not (tools / "node_modules/pngjs").exists():
    run(["npm.cmd", "ci", "--ignore-scripts", "--no-audit", "--no-fund"], tools)
if hashlib.sha256(node.read_bytes()).hexdigest() != node_digest:
    raise RuntimeError("Node does not match the pinned Windows distribution")
node_license = base / "NODE-LICENSE.txt"
fetch("https://raw.githubusercontent.com/nodejs/node/v22.22.1/LICENSE", node_license,
      "c738ae413cf561f174e34f6961f8ca458aae2369a73640dda6234c629b98bcc4")
seven = tools / "node_modules/7zip-bin/win/x64/7za.exe"
if not (installer/"resources/electron/native/bin/win32-x64/wgc-capture.exe").exists():
    run([seven,"x",base/"upstream-2.5.0.exe",f"-o{installer}","-y"])

from build_studio_compositor import SDK_SHA, build_studio_compositor
compositor = build_studio_compositor(root, source, fetch, run)

# Route recordings through the host's private range reader, including legacy projects.
media = source / "src/components/video-editor/projectPersistence.ts"
text = media.read_text(encoding="utf-8")
if "gk.localhost" not in text:
    to = "export function toFileUrl(filePath: string): string {"
    back = "export function fromFileUrl(fileUrl: string): string {"
    assert text.count(to) == text.count(back) == 1
    text = text.replace(to, to + '\n\tif (typeof location !== "undefined" && location.hostname === "gk.localhost" && !/^(https?|blob|data):/.test(filePath)) return `${location.origin}/__media?file=${encodeURIComponent(filePath)}`;')
    text = text.replace(back, back + '\n\tif (fileUrl.startsWith("https://gk.localhost/__media?")) return new URL(fileUrl).searchParams.get("file") ?? fileUrl;')
    media.write_text(text, encoding="utf-8", newline="\n")

# Keep the recording notes entry and caption icons in sync in existing build caches.
topbar = source / "src/components/ai-edition/v4/EditorTopBar.tsx"
text = topbar.read_text(encoding="utf-8")
if "gk-open-note" not in text:
    anchor = '<div className={styles.windowButtons}>'
    assert text.count(anchor) == 1
    text = 'import { StickyNote as GkNote, Minus as GkMinus, Square as GkSquare, X as GkClose } from "lucide-react";\n' + text
    text = text.replace(anchor, anchor + """
                {mode === "rec" && <button type="button" title={window.electronAPI?.gkLocale === "en" ? "Recording notes" : "录屏便签"}
                    aria-label={window.electronAPI?.gkLocale === "en" ? "Recording notes" : "录屏便签"}
                    onClick={() => (window as Window & {ipc?: {postMessage: (s: string) => void}}).ipc?.postMessage("gk-open-note")}>
                    <GkNote size={17} />
                </button>}""")
    for glyph, icon in [("−", "GkMinus"), ("□", "GkSquare"), ("×", "GkClose")]:
        text = text.replace(f">{glyph}</button>", f"><{icon} size={{15}} /></button>")
    topbar.write_text(text, encoding="utf-8", newline="\n")
css = topbar.with_name("EditorShellV4.module.css")
text = css.read_text(encoding="utf-8")
if ".windowButtons button svg" not in text:
    css.write_text(text + "\n.windowButtons button svg { display:block; margin:auto; }\n", encoding="utf-8", newline="\n")

vite = (source / "vite.config.ts").read_text(encoding="utf-8")
start = vite.index("plugins: [")
end = vite.index("\n\tresolve: {", start)
vite = vite[:start] + 'base: "./",\n\tplugins: [react()],' + vite[end:]
vite = vite.replace('import electron from "vite-plugin-electron/simple";', '')
(source / "vite.gk.ts").write_text(vite, encoding="utf-8")
web = base / "web"
if "--package-built" not in sys.argv:
    run(["node", "node_modules/vite/bin/vite.js", "build", "--config", "vite.gk.ts", "--outDir", web, "--emptyOutDir"], source)
run(["cargo", "build", "--release", "--locked", "--manifest-path", host / "Cargo.toml", "--target-dir", root / "target/studio-host"])
output = root / "target/windows-x64/studio"
run(["node", host / "bundle.mjs", output])
(output / "runtime").mkdir(exist_ok=True)
shutil.copy2(node, output / "runtime/node.exe")
shutil.copy2(node_license, output / "runtime/LICENSE.txt")
for dep in ("pngjs", "jpeg-js"):
    shutil.copy2(tools / f"node_modules/{dep}/LICENSE", output / f"service/{dep}-LICENSE.txt")
shutil.copy2(root / "target/studio-host/release/gk-studio.exe", output / "GK-Shot Studio.exe")
for name in ("index.html", "assets", "sounds", "wasm", "openscreen.png", "rec-button.png", "gk-shot.ico", "fonts", "wallpapers", "mediapipe", "cursors"):
    src = web / name
    dst = output / "dist" / name
    dst.parent.mkdir(exist_ok=True)
    if src.is_dir():
        # Asset names include a content hash. Old chunks must not accumulate in the release.
        if name == "assets" and dst.is_dir():
            for asset in dst.iterdir():
                if asset.is_file() and not (src / asset.name).exists():
                    asset.unlink()
        shutil.copytree(src, dst, dirs_exist_ok=True)
    else:
        shutil.copy2(src, dst)
resources = output / "resources"
resources.mkdir(exist_ok=True)
for name in ("LICENSE", "THIRD-PARTY-NOTICES.md", "THIRD-PARTY-LICENSES.txt"):
    shutil.copy2(installer / "resources" / name, resources / name)
native = installer / "resources/electron/native/bin/win32-x64"
shutil.copytree(native, resources / "electron/native/bin/win32-x64", dirs_exist_ok=True)
shutil.copy2(compositor, resources / "electron/native/bin/win32-x64/compositor_view.node")
manifest={"upstreamTag":tag,"upstreamCommit":commit,"installerSHA256":installer_sha,
          "sourceArchiveSHA256":source_digest,"nativeSHA256":{p.name:hashlib.sha256(p.read_bytes()).hexdigest() for p in native.iterdir() if p.is_file()}}
manifest["nativeSHA256"]["compositor_view.node"] = hashlib.sha256(compositor.read_bytes()).hexdigest()
manifest["customCompositor"] = {
    "camera": "centered-follow-v1", "ffmpegSdkSHA256": SDK_SHA,
    "cursorSourceSHA256": hashlib.sha256((source / "crates/compositor/src/cursor.rs").read_bytes()).hexdigest(),
}
manifest.update(host="Rust/WebView2", nodeSHA256=node_digest)
(output/"resources/GK-STUDIO-BUILD.json").write_text(json.dumps(manifest,indent=2),encoding="utf-8")
print("Built",output/"GK-Shot Studio.exe",flush=True)
