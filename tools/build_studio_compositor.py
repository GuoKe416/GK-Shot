"""Build the customized renderer; never substitute an upstream binary for patched source."""
import hashlib
import os
from pathlib import Path
import shutil
import zipfile

from patch_studio_zoom import patch_studio_zoom

SDK_ASSET = "ffmpeg-n8.1.2-34-g9b6c8969e0-win64-lgpl-shared-8.1.zip"
SDK_SHA = "c222a490dde4e7059f45495deef6bfb98dbcacc2b43df5b607546252037aa95c"


def build_studio_compositor(root: Path, source: Path, fetch, run):
    patch_studio_zoom(source)
    base = root / "target/studio-build"
    archive = base / SDK_ASSET
    cached = root / "target/media-runtime-validation/ffmpeg-source.zip"
    if not archive.exists() and cached.is_file() and hashlib.sha256(cached.read_bytes()).hexdigest() == SDK_SHA:
        shutil.copy2(cached, archive)
    fetch(f"https://github.com/BtbN/FFmpeg-Builds/releases/download/autobuild-2026-07-31-14-10/{SDK_ASSET}", archive, SDK_SHA)
    sdk = source / "crates/thirdparty/ffmpeg-n8.1.2-win64-lgpl-shared"
    stamp = sdk / ".gk-sdk-sha256"
    if not stamp.exists() or stamp.read_text() != SDK_SHA:
        sdk.mkdir(parents=True, exist_ok=True)
        with zipfile.ZipFile(archive) as package:
            prefix = package.namelist()[0]
            for item in package.infolist():
                relative = Path(item.filename.removeprefix(prefix))
                if relative.parts and relative.parts[0] in ("include", "lib") and not item.is_dir():
                    destination = sdk / relative
                    destination.parent.mkdir(parents=True, exist_ok=True)
                    with package.open(item) as src, destination.open("wb") as dst:
                        shutil.copyfileobj(src, dst)
        stamp.write_text(SDK_SHA)
    environment = dict(os.environ)
    clang = Path(environment.get("LIBCLANG_PATH", "C:/Program Files/LLVM/bin"))
    if not (clang / "libclang.dll").is_file():
        clang = base / "build-tools/clang/native"
    if not (clang / "libclang.dll").is_file():
        raise RuntimeError("Native Studio build needs libclang. Install LLVM, set LIBCLANG_PATH, or run: "
                           "python -m pip install --target target/studio-build/build-tools libclang==18.1.1")
    environment["LIBCLANG_PATH"] = str(clang.resolve())
    # The SDK path is explicitly absolute; Cargo config is relative to its .cargo folder.
    environment["FFMPEG_DIR"] = str(sdk.resolve())
    run(["node", "scripts/build-windows-compositor-addon.mjs"], source, environment)
    return source / "electron/native/bin/win32-x64/compositor_view.node"
