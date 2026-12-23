"""Apply the GK-Shot Studio source customizations to the pinned upstream tree.

Run on a clean OpenScreen v2.5.0 tree. Native capture/compositor code stays unchanged.
"""
import json
import re
import shutil
import sys
from pathlib import Path

root = Path(__file__).resolve().parents[1]
source = Path(sys.argv[1]).resolve() if len(sys.argv) > 1 else root / "target/studio-build/source"
marker = source / ".gk-customized"
if marker.exists():
    raise SystemExit("Already customized; use a fresh upstream source tree to reapply.")

def edit(name, callback):
    path = source / name
    original = path.read_text(encoding="utf-8")
    changed = callback(original)
    path.write_text(changed, encoding="utf-8", newline="\n")

package = json.loads((source / "package.json").read_text(encoding="utf-8"))
package.update(name="gk-shot-studio", productName="GK-Shot Studio", version="0.2.2",
               description="GK-Shot recording and video editing studio", author="GuoKe")
(source / "package.json").write_text(json.dumps(package,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
lock = json.loads((source / "package-lock.json").read_text(encoding="utf-8"))
lock.update(name=package["name"], version=package["version"])
lock["packages"][""].update(name=package["name"], version=package["version"])
(source / "package-lock.json").write_text(json.dumps(lock,ensure_ascii=False,indent=2)+"\n",encoding="utf-8")
# The original copyright, licence, repository and third-party notices are retained.
edit("electron/about.ts", lambda s: s.replace('PRODUCT_NAME = "OpenScreen"', 'PRODUCT_NAME = "GK-Shot Studio"'))

for path in (source / "src/i18n/locales").rglob("*.json"):
    s = path.read_text(encoding="utf-8")
    path.write_text(s.replace("OpenScreen", "GK-Shot Studio").replace("Openscreen", "GK-Shot Studio"),encoding="utf-8")
for path in (source / "src/components").rglob("*.tsx"):
    s = path.read_text(encoding="utf-8")
    path.write_text(s.replace("OpenScreen", "GK-Shot Studio").replace("Openscreen", "GK-Shot Studio"),encoding="utf-8")
edit("index.html",lambda s:s.replace("OpenScreen", "GK-Shot Studio").replace("Openscreen", "GK-Shot Studio").replace("<title>openscreen</title>","<title>GK-Shot Studio</title>"))
edit("src/contexts/I18nContext.tsx",lambda s:s.replace('\treturn DEFAULT_LOCALE;\n}', '\treturn window.electronAPI?.gkLocale ?? DEFAULT_LOCALE;\n}'))
for path in ["src/assets/openscreen-mark.png", "public/openscreen.png"]:
    shutil.copyfile(root / "assets/gk-shot.png",source / path)
shutil.copyfile(root / "assets/gk-shot.ico",source / "public/gk-shot.ico")

def main_patch(s):
    before = 'const __dirname = path.dirname(fileURLToPath(import.meta.url));'
    s = s.replace(before, '''// GK-Shot has its own profile and never participates in upstream analytics/updates.
app.setName("GK-Shot Studio");
app.setPath("userData", process.env.GK_SHOT_STUDIO_DATA_DIR ?? process.env.ELECTRON_USER_DATA_DIR ?? path.join(app.getPath("appData"), "GK-Shot Studio"));
process.env.DO_NOT_TRACK = "1";
const gkRecordMode = process.argv.includes("--gk-record");
const UPSTREAM_SERVICES_ENABLED = false;
''' + before)
    s = s.replace('app.on("second-instance", () => {\n\t\tshowMainWindow();\n\t});', '''app.on("second-instance", (_event, argv) => {
		if (mainWindow && !mainWindow.isDestroyed() && isEditorWindow(mainWindow)) {
			mainWindow.webContents.send("gk-mode", argv.includes("--gk-record") ? "rec" : "edit");
			bringToFront(mainWindow);
		} else {
			showMainWindow();
		}
	});''')
    s = s.replace('return offersUpdateCheck(getInstallChannel(), {','return UPSTREAM_SERVICES_ENABLED && offersUpdateCheck(getInstallChannel(), {')
    s = s.replace('return !platformOwnsUpdates(getInstallChannel());','return UPSTREAM_SERVICES_ENABLED && !platformOwnsUpdates(getInstallChannel());')
    s = s.replace('\tstartBackgroundUpdateTimer();\n\trunUsagePing();\n\tsetInterval(runUsagePing, USAGE_PING_INTERVAL_MS).unref();', '\tif (UPSTREAM_SERVICES_ENABLED) {\n\t\tstartBackgroundUpdateTimer();\n\t\trunUsagePing();\n\t\tsetInterval(runUsagePing, USAGE_PING_INTERVAL_MS).unref();\n\t}')
    s = s.replace('function createEditorWindowWrapper() {','function createEditorWindowWrapper(query: Record<string, string> = {}) {')
    s = s.replace('mainWindow = createEditorWindow();','mainWindow = createEditorWindow(query);')
    last = s.rfind('\tcreateWindow();')
    assert last > 0
    s = s[:last]+s[last:].replace('\tcreateWindow();','\tcreateEditorWindowWrapper({ gkMode: gkRecordMode ? "rec" : "edit" });',1)
    # Only the requesting editor controls its own window; close keeps the unsaved-project guard.
    at = '\t// Deliberately no updater touch here:'
    s = s.replace(at, '''	ipcMain.on("gk-window-control", (event, action: string) => {
		const window = BrowserWindow.fromWebContents(event.sender);
		if (!window || window.isDestroyed()) return;
		if (action === "minimize") window.minimize();
		if (action === "maximize") window.isMaximized() ? window.unmaximize() : window.maximize();
		if (action === "close") window.close();
	});

''' + at)
    s = s.replace('offer: offersStarPrompt(', 'offer: UPSTREAM_SERVICES_ENABLED && offersStarPrompt(')
    return s

edit("electron/main.ts",main_patch)

def windows_patch(s):
    s = s.replace('title: "OpenScreen', 'title: "GK-Shot Studio')
    s = s.replace('additionalArguments: [ASSET_BASE_URL_ARG]', 'additionalArguments: [ASSET_BASE_URL_ARG, `--gk-locale=${process.env.GK_SHOT_LOCALE ?? "zh-CN"}`]')
    s = s.replace('titleBarStyle: "hidden",', 'frame: false,\n\t\ttitleBarStyle: "hidden",',1)
    start = s.index('\t\t...(isMac',s.index('export function createEditorWindow'))
    end = s.index('\t\ttransparent: false,',start)
    s = s[:start]+s[end:]
    return s

edit("electron/windows.ts",windows_patch)
edit("electron/preload.ts",lambda s:s.replace('\tsetTitleBarOverlay: (color:', '''	gkLocale: process.argv.find((arg) => arg.startsWith("--gk-locale="))?.slice("--gk-locale=".length),
	gkWindowControl: (action: "minimize" | "maximize" | "close") => ipcRenderer.send("gk-window-control", action),
	onGkMode: (callback: (mode: "edit" | "rec") => void) => {
		const listener = (_event: Electron.IpcRendererEvent, mode: "edit" | "rec") => callback(mode);
		ipcRenderer.on("gk-mode", listener);
		return () => ipcRenderer.removeListener("gk-mode", listener);
	},
	setTitleBarOverlay: (color:'''))
edit("electron/electron-env.d.ts",lambda s:s.replace('\t\tsetTitleBarOverlay:', '''		gkLocale?: string;
		gkWindowControl?: (action: "minimize" | "maximize" | "close") => void;
		onGkMode?: (callback: (mode: "edit" | "rec") => void) => () => void;
		setTitleBarOverlay:'''))

edit("src/components/ai-edition/NewEditorShell.tsx",lambda s:s.replace('const [mode, setMode] = useState<EditorMode>("edit");', '''const [mode, setMode] = useState<EditorMode>(() =>
		new URLSearchParams(window.location.search).get("gkMode") === "rec" ? "rec" : "edit",
	);
	useEffect(() => window.electronAPI?.onGkMode?.(setMode), []);'''))

def topbar_patch(s):
    return s.replace('\t\t</header>', '''			<div className={styles.windowButtons}>
				<button type="button" aria-label="最小化" title="最小化" onClick={() => window.electronAPI?.gkWindowControl?.("minimize")}>−</button>
				<button type="button" aria-label="最大化 / 还原" title="最大化 / 还原" onClick={() => window.electronAPI?.gkWindowControl?.("maximize")}>□</button>
				<button type="button" aria-label="关闭" title="关闭" onClick={() => window.electronAPI?.gkWindowControl?.("close")}>×</button>
			</div>
		</header>''',1)
edit("src/components/ai-edition/v4/EditorTopBar.tsx",topbar_patch)
edit("src/components/ai-edition/v4/EditorShellV4.module.css",lambda s:s+'''
/* GK-Shot custom caption controls replace the platform overlay. */
.topbar { padding-right: 0; --topbar-project-w: 130px; --topbar-gap: 10px; }
.windowButtons { display:flex; height:100%; align-items:center; flex-shrink:0; margin-left:4px; }
.windowButtons button { width:42px; height:42px; border:0; border-radius:7px; background:transparent; color:var(--muted); font:20px system-ui; cursor:pointer; }
.windowButtons button:hover { background:var(--surface-2); color:var(--fg); }
.windowButtons button:last-child:hover { background:#e5484d; color:white; }
''')

# Shared indigo accent; retain the editor's semantic red for recording and cuts.
edit("src/styles/design-tokens.css",lambda s:s.replace('#10b981','#3b6df6').replace('#059669','#2856d8').replace('16, 185, 129','59, 109, 246').replace('#04221a','#ffffff'))
from customize_recording import customize_recording
customize_recording(source)
marker.write_text("OpenScreen v2.5.0 → GK-Shot Studio 0.2.2\n",encoding="utf-8")
print("Customized",source)
