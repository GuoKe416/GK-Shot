"""Exercise the shipped native notes view in an isolated copy/profile, without global input."""
import ctypes as c
from ctypes import wintypes as w
import os
from pathlib import Path
import shutil
import subprocess
import tempfile
import time

root = Path(__file__).resolve().parents[1]
work = Path(tempfile.mkdtemp(prefix="notes-qa-", dir=root / "target"))
source = root / "target/windows-x64/studio"
shutil.copy2(source / "GK-Shot Studio.exe", work)
shutil.copytree(source / "dist", work / "dist")
driver = r'''
localStorage.setItem("notes", "<h2>GK-NOTES-VALIDATION</h2><p>录屏笔记与图片粘贴验证</p>");
(async () => {
    const sleep = ms => new Promise(resolve => setTimeout(resolve, ms));
    async function until(test) {
        for(let i=0;i<200;i++) { if(test())return; await sleep(50); }
        throw Error("Notes UI did not become ready");
    }
    try {
        await until(()=>document.querySelector(".tiptap")?.textContent.includes("GK-NOTES-VALIDATION"));
        if(!document.querySelector('button[title="移除钉住"] svg'))throw Error("Remove pin icon missing");
        const canvas=document.createElement("canvas");canvas.width=32;canvas.height=16;
        const ctx=canvas.getContext("2d");ctx.fillStyle="#65D5B0";ctx.fillRect(0,0,32,16);
        const blob=await new Promise(resolve=>canvas.toBlob(resolve,"image/png"));
        const transfer=new DataTransfer();transfer.items.add(new File([blob],"fixture.png",{type:"image/png"}));
        const editor=document.querySelector(".tiptap");editor.focus();
        editor.dispatchEvent(new ClipboardEvent("paste",{clipboardData:transfer,bubbles:true,cancelable:true}));
        await until(()=>document.querySelector('.tiptap img[src^="data:image/png"]') && localStorage.getItem("notes")?.includes("data:image/png"));
        const field=document.querySelector('input[aria-label="窗口透明度 (%)"]');
        field.focus();Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,"value").set.call(field,"65");
        field.dispatchEvent(new Event("input",{bubbles:true}));await sleep(80);field.blur();
        await until(()=>localStorage.getItem("gk-note-opacity")==="65");
    } catch(error) { console.error(error);window.ipc.postMessage("opacity:20"); }
})();
'''
(work / "dist/gk-notes-validation.js").write_text(driver, encoding="utf8")
index = work / "dist/index.html"
index.write_text(index.read_text("utf8").replace("</head>", '<script src="/gk-notes-validation.js"></script></head>'), encoding="utf8")

user = c.WinDLL("user32", use_last_error=True)
callback = c.WINFUNCTYPE(w.BOOL, w.HWND, w.LPARAM)
user.EnumWindows.argtypes = [callback, w.LPARAM]
user.GetWindowThreadProcessId.argtypes = [w.HWND, c.POINTER(w.DWORD)]
user.GetWindowDisplayAffinity.argtypes = [w.HWND, c.POINTER(w.DWORD)]
user.GetLayeredWindowAttributes.argtypes = [w.HWND, c.POINTER(w.DWORD), c.POINTER(w.BYTE), c.POINTER(w.DWORD)]
user.PostMessageW.argtypes = [w.HWND, w.UINT, w.WPARAM, w.LPARAM]
env = {**os.environ, "GK_SHOT_STUDIO_DATA_DIR": str(work / "profile"), "GK_SHOT_LOCALE": "zh-CN"}
proc = subprocess.Popen([work / "GK-Shot Studio.exe", "--gk-note"], env=env, creationflags=subprocess.CREATE_NO_WINDOW)
handle = None
try:
    for _ in range(160):
        handles = []
        @callback
        def visit(hwnd, _param):
            pid = w.DWORD()
            user.GetWindowThreadProcessId(hwnd, c.byref(pid))
            if pid.value == proc.pid:
                handles.append(hwnd)
            return True
        user.EnumWindows(visit, 0)
        for hwnd in handles:
            affinity, color, alpha, flags = w.DWORD(), w.DWORD(), w.BYTE(), w.DWORD()
            if user.GetWindowDisplayAffinity(hwnd, c.byref(affinity)) and affinity.value == 0x11:
                handle = hwnd
                if user.GetLayeredWindowAttributes(hwnd, c.byref(color), c.byref(alpha), c.byref(flags)):
                    if alpha.value == 51:
                        raise RuntimeError("Native notes driver failed; inspect isolated profile: " + str(work))
                    if alpha.value == 166:
                        assert flags.value & 2
                        print("PASS native notes loading, rich text, pasted image persistence, 65% window opacity and WDA_EXCLUDEFROMCAPTURE")
                        print("Test folder:", work)
                        break
        else:
            if proc.poll() is not None:
                raise RuntimeError("Notes host exited before validation")
            time.sleep(0.125)
            continue
        break
    else:
        raise RuntimeError("Native notes did not reach the validated state: " + str(work))
finally:
    if handle:
        user.PostMessageW(handle, 0x10, 0, 0)
    try:
        proc.wait(timeout=5)
    except subprocess.TimeoutExpired:
        proc.terminate()
        proc.wait(timeout=5)
