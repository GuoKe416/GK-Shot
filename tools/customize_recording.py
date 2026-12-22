"""Recording controls and main-window history integration for the pinned Studio source."""
import shutil
import sys
from pathlib import Path


def customize_recording(source):
    source = Path(source)

    def edit(name, before, after, count=1):
        path = source / name
        text = path.read_text(encoding="utf-8")
        assert text.count(before) == count, f"Unexpected source in {name}: {before[:90]}"
        path.write_text(text.replace(before, after), encoding="utf-8", newline="\n")

    overrides = Path(__file__).parent / "studio-overrides"
    for file in overrides.rglob("*"):
        if file.is_file():
            destination = source / file.relative_to(overrides)
            destination.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(file, destination)

    edit("electron/main.ts", 'import path from "node:path";', '''import path from "node:path";
import { parseGkCommand, type GkCommand } from "./gk-integration";''')
    edit("electron/main.ts", 'const gkRecordMode = process.argv.includes("--gk-record");', '''let gkPendingCommand = parseGkCommand(process.argv);
const gkHistoryRequests = new Set<string>();
if (gkPendingCommand?.action === "open") gkHistoryRequests.add(gkPendingCommand.path);
const gkRecordMode = process.argv.includes("--gk-record") || gkPendingCommand?.action === "toggle";''')
    edit("electron/main.ts", 'const hasSingleInstanceLock = cliCommand ? false : app.requestSingleInstanceLock();', '''const hasSingleInstanceLock = cliCommand ? false : app.requestSingleInstanceLock();
// Pause while idle must not create a window or start a recording.
if (hasSingleInstanceLock && gkPendingCommand?.action === "pause") app.exit(0);''')
    edit("electron/main.ts", '''app.on("second-instance", (_event, argv) => {
		if (mainWindow''', '''app.on("second-instance", (_event, argv) => {
		const command = parseGkCommand(argv);
		if (command) {
			// Repeated keys during the countdown must not launch another capture.
			if (recordingStartPending) return;
			if (command.action === "pause" && !isRecording) return;
			if (command.action === "open" && isRecording) {
				showMainWindow();
				return;
			}
			gkPendingCommand = command;
			if (command.action === "open") gkHistoryRequests.add(command.path);
			if (command.action === "open" && mainWindow && !mainWindow.isDestroyed() && !isEditorWindow(mainWindow)) {
				createEditorWindowWrapper({ gkMode: "edit" });
			}
			if (!mainWindow || mainWindow.isDestroyed()) showMainWindow();
			mainWindow?.webContents.send("gk-command-ready");
			if (command.action === "open" && mainWindow) bringToFront(mainWindow);
			return;
		}
		if (mainWindow''')
    edit("electron/main.ts", 'const { mcpController, mcpAppChannel } = registerIpcHandlers(', 'const { mcpController, mcpAppChannel, openRecordingFromHistory } = registerIpcHandlers(')
    edit("electron/main.ts", '\t// Native STT (whisper.cpp + forced alignment)', '''	ipcMain.handle("gk-take-command", (event): GkCommand | null => {
		if (!mainWindow || event.sender !== mainWindow.webContents) return null;
		const command = gkPendingCommand;
		gkPendingCommand = null;
		return command;
	});
	ipcMain.handle("gk-open-history-recording", async (event, file: string) => {
		if (!mainWindow || event.sender !== mainWindow.webContents ||
			!gkHistoryRequests.delete(file) || isRecording || recordingStartPending) {
			return { success: false, error: "Recording is busy or the history request expired" };
		}
		try { return await openRecordingFromHistory(file); }
		catch (error) { return { success: false, error: String(error) }; }
	});

	// Native STT (whisper.cpp + forced alignment)''')
    edit("electron/preload.ts", '\tgkLocale:', '''	onGkCommand: (callback: (command: import("./gk-integration").GkCommand) => void) => {
		let active = true;
		const pull = () => {
			void ipcRenderer.invoke("gk-take-command").then((command) => {
				if (active && command) callback(command);
			}).catch((error) => console.warn("[GK-Shot] Recording command failed:", error));
		};
		ipcRenderer.on("gk-command-ready", pull);
		pull();
		return () => { active = false; ipcRenderer.removeListener("gk-command-ready", pull); };
	},
	gkOpenRecording: (file: string) => ipcRenderer.invoke("gk-open-history-recording", file),
	gkLocale:''')
    edit("electron/electron-env.d.ts", '\t\tgkLocale?:', '''		onGkCommand?: (callback: (command: import("./gk-integration").GkCommand) => void) => () => void;
		gkOpenRecording?: (file: string) => Promise<{ success: boolean; projectId?: string; error?: string }>;
		gkLocale?:''')

    edit("electron/ipc/handlers.ts", 'import path from "node:path";', '''import path from "node:path";
import { writeGkRecordingHistory } from "../gk-integration";''')
    # Finalized native captures and streamed browser recordings, including late webcam attachment.
    for session, count in [("session", 3), ("session_", 1)]:
        before = f'await fs.writeFile(sessionManifestPath, JSON.stringify({session}, null, 2), "utf-8");'
        edit("electron/ipc/handlers.ts", before, before + f'\n\t\tawait writeGkRecordingHistory(app.getPath("userData"), {session});', count)
    edit("electron/ipc/handlers.ts", '\t\t\tawait registerRecordingMediaLinks(screenVideoPath, { cursorCaptureMode });', '''			await writeGkRecordingHistory(app.getPath("userData"), session);
			await registerRecordingMediaLinks(screenVideoPath, { cursorCaptureMode });''')
    edit("electron/ipc/handlers.ts", '\t// `openscreen mcp` serves the same tools', '''	async function openRecordingFromHistory(file: string) {
		const approved = await approveReadableVideoPath(file);
		if (!approved) return { success: false, error: "录屏文件不存在或无法读取" };
		const documents = await aiEditionDocuments.readAllProjects();
		documents.sort((a, b) => b.project.updatedAt.localeCompare(a.project.updatedAt));
		const existing = documents.find((doc) => doc.assets.some((asset) =>
			asset.originalPath && normalizePath(asset.originalPath) === normalizePath(approved)));
		if (existing) return { success: true, projectId: existing.project.id };
		await setCurrentVideoPath(approved);
		return { success: true };
	}

	// `openscreen mcp` serves the same tools''')
    edit("electron/ipc/handlers.ts", '\t\tmcpController,\n\t\tmcpAppChannel:', '\t\tmcpController,\n\t\topenRecordingFromHistory,\n\t\tmcpAppChannel:')

    edit("src/components/ai-edition/NewEditorShell.tsx", '\t// Auto-load project recording session on mount\n', '\tconst gkInitReady = useRef<Promise<void>>(Promise.resolve());\n\t// Auto-load project recording session on mount\n')
    edit("src/components/ai-edition/NewEditorShell.tsx", '\t\tinitRef.current = true;\n\t\tvoid (async () => {', '\t\tinitRef.current = true;\n\t\tgkInitReady.current = (async () => {')
    edit("src/components/ai-edition/NewEditorShell.tsx", '\tconst handleExport = useCallback(() => {', '''	const gkCommandHandler = useRef<(command: import("../../../electron/gk-integration").GkCommand) => void>(() => undefined);
	gkCommandHandler.current = (command) => {
		if (isModalOpen()) return;
		if (command.action === "toggle") { void handleNewRecording(); return; }
		if (command.action !== "open") return;
		void (async () => {
			if ((await promptUnsaved("open")) === "cancel") return;
			try {
				const result = await window.electronAPI?.gkOpenRecording?.(command.path);
				if (!result?.success) throw new Error(result?.error ?? "无法打开录屏");
				if (result.projectId) await loadProject(result.projectId);
				else await importPendingRecording((warning) => toast.warning(warning));
				setMode("edit");
			} catch (error) { toast.error(String(error)); }
		})();
	};
	// Subscribe once: a re-render must not consume and then lose a queued command.
	useEffect(() => {
		let active = true;
		let cleanup: (() => void) | undefined;
		void gkInitReady.current.finally(() => {
			if (active) cleanup = window.electronAPI?.onGkCommand?.((command) => gkCommandHandler.current(command));
		});
		return () => { active = false; cleanup?.(); };
	}, []);

	const handleExport = useCallback(() => {''')
    edit("src/components/launch/LaunchWindow.tsx", '\tconst sendHudOverlayHide = useCallback(() => {', '''	const gkHudCommandHandler = useRef<(command: import("../../../electron/gk-integration").GkCommand) => void>(() => undefined);
	gkHudCommandHandler.current = (command) => {
		if (saving) return;
		if (command.action === "toggle") handleRecordButtonClickRef.current();
		if (command.action === "pause" && canPauseRecording) togglePaused();
	};
	useEffect(() => window.electronAPI?.onGkCommand?.((command) => gkHudCommandHandler.current(command)), []);

	const sendHudOverlayHide = useCallback(() => {''')
    # Make the native app's hotkey settings discoverable from the recording screen.
    edit("src/components/ai-edition/v4/RecStage.tsx", '<p className={styles.recActionsHint}>{t("rec.startRecordingHint")}</p>', '''<p className={styles.recActionsHint}>{t("rec.startRecordingHint")}</p>
			<p className={styles.recActionsHint}>{window.electronAPI?.gkLocale === "zh-CN"
				? "开始 / 停止、暂停 / 继续录屏的全局快捷键，可在 GK-Shot 主窗口 → 快捷键 中修改。"
				: "Change recording and pause/resume hotkeys in the GK-Shot main window → Hotkeys."}</p>''')


if __name__ == "__main__":
    customize_recording(Path(sys.argv[1]))
