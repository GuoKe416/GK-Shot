"""Small, repeatable changes to the pinned Studio, for cached and clean builds alike."""
from pathlib import Path
import shutil
import sys

ROOT = Path(__file__).resolve().parent

def edit(source, path, marker, before, after):
    path=source/path
    text=path.read_text(encoding="utf-8")
    if marker in text: return
    if text.count(before)!=1: raise RuntimeError(f"Expected one workflow anchor in {path}: {before[:100]}")
    path.write_text(text.replace(before,after),encoding="utf-8",newline="\n")

def patch_studio_workflow(source):
    shutil.copy2(ROOT/"studio-tests/GkWorkflow.test.ts",source/"src/native/GkWorkflow.test.ts")
    shutil.copy2(ROOT/"studio-tests/GkWorkspace.test.tsx",source/"src/native/GkWorkspace.test.tsx")
    for path in ["electron/gk-keystrokes.ts", "src/native/gkKeystrokes.ts", "src/lib/gkExportName.ts",
                 "src/components/launch/GkNotesChrome.tsx", "src/components/launch/gkNoteMigration.tsx",
                 "src/components/ai-edition/GkTranscriptionTask.tsx"]:
        dest=source/path
        dest.parent.mkdir(parents=True,exist_ok=True)
        shutil.copy2(ROOT/"studio-overrides"/path,dest)
    handlers="electron/ipc/handlers.ts"
    transcription="src/lib/ai-edition/store/transcriptionStore.ts"
    edit(source,transcription,'import { useProjectStore, waitForDocumentSaves }',
         'import { useProjectStore } from "./projectStore";',
         'import { useProjectStore, waitForDocumentSaves } from "./projectStore";')
    edit(source,transcription,'// GK await the recording seed before remembering a background verdict.',
         '\tif (!isPermanentFailure(failure.kind)) return;\n\tconst project = useProjectStore.getState();',
         '\tif (!isPermanentFailure(failure.kind)) return;\n\t// GK await the recording seed before remembering a background verdict.\n\tif ((await waitForDocumentSaves()) !== "idle") return;\n\tconst project = useProjectStore.getState();')
    edit(source,transcription,'// GK background transcripts must preserve an in-flight recording seed.',
         '\t\t// The user may have switched projects while whisper was working',
         '\t\t// GK background transcripts must preserve an in-flight recording seed.\n\t\tif ((await waitForDocumentSaves()) !== "idle" || controller.signal.aborted || !isCurrentRun(assetId, runId)) {\n\t\t\tdropJob(assetId, runId);\n\t\t\treturn;\n\t\t}\n\t\t// The user may have switched projects while whisper was working')
    edit(source,"src/lib/ai-edition/store/transcriptionStore.test.ts",'waits for the recording seed before saving background transcription',
         '\tit("remembers a no-audio verdict on the asset and never retries it by itself", async () => {', '''
    it.each(["no-audio", "speech"])("waits for the recording seed before saving background transcription: %s", async (outcome) => {
        const { insertAssetClip } = await import("../document/timeline");
        const { documentSchema } = await import("../schema");
        const doc = documentSchema.parse(makeDoc(["asset_1"]));
        loadDocument(doc);
        const transcription = deferred();
        transcribeMocks.transcribeAsset.mockImplementation(async () => {
            await transcription.promise;
            if (outcome === "no-audio") throw new Error("No audio track found in this video.");
            return transcriptFor("asset_1");
        });
        useTranscriptionStore.getState().sync(doc);
        const writing = deferred();
        bridgeMocks.save.mockImplementationOnce(async (document: AxcutDocument) => {
            await writing.promise;
            return { success: true, document };
        });
        const seeded = insertAssetClip(doc, 0, {
            id: "recording-clip", assetId: "asset_1", sourceStartSec: 0, sourceEndSec: 6,
            origin: "system", reason: "Auto-imported recording",
        });
        const seedSave = useProjectStore.getState().saveDocument(seeded, { history: false });
        transcription.release();
        try {
            for (let i = 0; i < 10; i++) await Promise.resolve();
            expect(bridgeMocks.save).toHaveBeenCalledTimes(1);
        } finally {
            writing.release();
            await seedSave;
            await whenTranscriptionIdle();
        }
        const saved = useProjectStore.getState().document!;
        expect(saved.timeline.clips).toHaveLength(1);
        expect(saved.timeline.clips[0].id).toBe("recording-clip");
        if (outcome === "no-audio") expect(saved.assets[0].transcriptionFailure?.kind).toBe("no-audio");
        else expect(saved.transcripts).toHaveLength(1);
    });

    it("remembers a no-audio verdict on the asset and never retries it by itself", async () => {''')
    startup_test=source/"electron/recording/GkStartup.test.ts"
    shutil.copy2(ROOT/"studio-tests/GkStartup.test.ts",startup_test)
    shutil.copy2(ROOT/"fixtures/recording/windows-paused.mp4.gz",startup_test.with_name("gk-windows-paused.mp4.gz"))
    service="electron/native-bridge/services/compositorViewService.ts"
    edit(source,service,'private gkBackend: CompositorBackend | undefined;',
         '\tprivate loadAttempted = false;', '\tprivate loadAttempted = false;\n\tprivate gkBackend: CompositorBackend | undefined;')
    edit(source,service,'// GK backend capability is stable for this service lifetime.',
         '\tprobeBackend(): CompositorBackend {\n\t\tconst addon = this.ensureAddon();',
         '\tprobeBackend(): CompositorBackend {\n\t\t// GK backend capability is stable for this service lifetime.\n\t\tif (this.gkBackend !== undefined) return this.gkBackend;\n\t\tconst addon = this.ensureAddon();')
    edit(source,service,'return (this.gkBackend = addon.probeBackend());',
         '\t\t\treturn addon.probeBackend();','\t\t\treturn (this.gkBackend = addon.probeBackend());')
    # WGC writes MP4 sample tables too. Reuse the read-only bounded MP4 inspector;
    # importing via a hidden <video> otherwise waits for metadata on a cold WebView.
    edit(source,handlers,'// GK read MP4 sample tables',
         '\t\t\tconst session: RecordingSession = webcamVideoPath\n\t\t\t\t? { screenVideoPath, webcamVideoPath, createdAt: recordingId, cursorCaptureMode }\n\t\t\t\t: { screenVideoPath, createdAt: recordingId, cursorCaptureMode };',
         '''            // GK read MP4 sample tables; duration excludes pauses and encoder warmup.
            const inspection = await inspectNativeMacCapture(screenVideoPath);
            const screenDurationMs = inspection.ok && Number.isFinite(inspection.durationSec) && inspection.durationSec > 0
                ? inspection.durationSec * 1000 : undefined;
            const session: RecordingSession = {
                screenVideoPath, ...(webcamVideoPath ? {webcamVideoPath} : {}),
                createdAt: recordingId, cursorCaptureMode,
                ...(screenDurationMs !== undefined ? {screenDurationMs} : {}),
            };''')
    for file in [handlers,"electron/app-settings.ts","src/components/ai-edition/v4/RecStage.tsx"]:
        edit(source,file,'showKeystrokes?: boolean;', '\tautoZoomEnabled: boolean;', '\tautoZoomEnabled: boolean;\n\tshowKeystrokes?: boolean;')
        edit(source,file,'showKeystrokes: true,', '\tautoZoomEnabled: true,', '\tautoZoomEnabled: true,\n\tshowKeystrokes: true,')
    edit(source,"electron/app-settings.ts",'showKeystrokes: bool(', '\t\tautoZoomEnabled: bool(raw.autoZoomEnabled, DEFAULT_RECORDING_PREFERENCES.autoZoomEnabled),',
         '\t\tautoZoomEnabled: bool(raw.autoZoomEnabled, DEFAULT_RECORDING_PREFERENCES.autoZoomEnabled),\n\t\tshowKeystrokes: bool(raw.showKeystrokes, true),')
    edit(source,"electron/ipc/recordingPrefs.test.ts",'showKeystrokes: true,','\tautoZoomEnabled: true,','\tautoZoomEnabled: true,\n\tshowKeystrokes: true,')
    edit(source,"electron/ipc/recordingPrefs.test.ts",'first.set({ showKeystrokes: false });','\t\tconst restarted = start();','\t\tfirst.set({ showKeystrokes: false });\n\t\texpect(start().get().showKeystrokes).toBe(false);\n\t\tfirst.set({ showKeystrokes: true });\n\t\tconst restarted = start();')
    edit(source,"src/components/ai-edition/v4/RecStage.tsx",'\tKeyboard,','\tLayoutGrid,','\tKeyboard,\n\tLayoutGrid,')
    edit(source,"src/components/ai-edition/v4/RecStage.tsx",'data-testid="rec-show-keys"','\t\t\t\t\t{/* Auto-zoom places zooms', '''                    <div className={styles.recRow}>
                        <div id={rowLabelId("keystrokes")} className={styles.recRowLabel}><Keyboard size={15} aria-hidden="true" />{window.electronAPI?.gkLocale === "en" ? "Show keystrokes" : "显示键盘按键"}</div>
                        <button type="button" data-testid="rec-show-keys" className={`${styles.recToggleBtn}${prefs.showKeystrokes !== false ? ` ${styles.on}` : ""}`}
                            aria-labelledby={rowLabelId("keystrokes")} aria-pressed={prefs.showKeystrokes !== false} title={window.electronAPI?.gkLocale === "en" ? "Bottom left · 3 seconds · latest 3" : "视频左下角 · 保留 3 秒 · 最近 3 条"}
                            onClick={()=>updatePrefs({showKeystrokes:prefs.showKeystrokes === false})}>
                            {prefs.showKeystrokes !== false ? t("rec.on") : t("rec.off")}
                        </button>
                    </div>
                    {/* Auto-zoom places zooms''')
    p=source/"src/components/ai-edition/v4/RecStage.tsx"
    text=p.read_text(encoding="utf-8")
    text=text.replace('<div className={styles.recRowLabel}>{window.electronAPI?.gkLocale === "en" ? "Show keystrokes"', '<div id={rowLabelId("keystrokes")} className={styles.recRowLabel}><Keyboard size={15} aria-hidden="true" />{window.electronAPI?.gkLocale === "en" ? "Show keystrokes"')
    text=text.replace('aria-pressed={prefs.showKeystrokes !== false} title=', 'aria-labelledby={rowLabelId("keystrokes")} aria-pressed={prefs.showKeystrokes !== false} title=') if 'aria-labelledby={rowLabelId("keystrokes")}' not in text else text
    p.write_text(text,encoding="utf-8",newline="\n")
    edit(source,handlers,'from "../gk-keystrokes";', 'async function startCursorRecording(recordingId?: number) {',
         'async function startCursorRecording(recordingId?: number) {\n\tawait startGkKeys(recordingId);')
    path=source/handlers
    text=path.read_text(encoding="utf-8")
    if 'from "../gk-keystrokes";' not in text:
        path.write_text('import {startGkKeys, stopGkKeys, writeGkKeys, pauseGkKeys, resumeGkKeys, alignGkKeys} from "../gk-keystrokes";\n'+text,encoding="utf-8",newline="\n")
    # Upgrade an earlier cached application of this patch.
    text=path.read_text(encoding="utf-8")
    path.write_text(text.replace('resumeGkKeys} from','resumeGkKeys, alignGkKeys} from'),encoding="utf-8",newline="\n")
    edit(source,handlers,'async function stopCursorRecording() {\n\tawait stopGkKeys();',
         'async function stopCursorRecording() {','async function stopCursorRecording() {\n\tawait stopGkKeys();')
    edit(source,handlers,'await writeGkKeys(videoPath);', 'async function writePendingCursorTelemetry(videoPath: string) {',
         'async function writePendingCursorTelemetry(videoPath: string) {\n\tawait writeGkKeys(videoPath);')
    # Baked-in cursor mode also needs the keys; the cursor sampler is optional.
    edit(source,handlers,'await startGkKeys(cursorStartTimeMs);','const cursorStartTimeMs = Date.now();\n\t\t\t\tif (cursorCaptureMode',
         'const cursorStartTimeMs = Date.now();\n\t\t\t\tawait startGkKeys(cursorStartTimeMs);\n\t\t\t\tif (cursorCaptureMode')
    edit(source,handlers,'pauseGkKeys();','nativeWindowsPauseStartedAtMs = Date.now();', 'nativeWindowsPauseStartedAtMs = Date.now();\n\t\t\tpauseGkKeys();')
    edit(source,handlers,'resumeGkKeys();','completeNativeWindowsCursorPauseRange();\n\t\t\tnativeWindowsIsPaused = false;',
         'completeNativeWindowsCursorPauseRange();\n\t\t\tresumeGkKeys();\n\t\t\tnativeWindowsIsPaused = false;')
    edit(source,handlers,'alignGkKeys(captureStartedAtMs);','const captureStartedAtMs = Date.now();','const captureStartedAtMs = Date.now();\n\t\t\t\talignGkKeys(captureStartedAtMs);')
    edit(source,handlers,'await writeGkKeys(screenVideoPath);','\t\t\tlet webcamVideoPath: string | undefined;\n\t\t\tif (preferredWebcamPath)',
         '\t\t\tawait writeGkKeys(screenVideoPath);\n\t\t\tlet webcamVideoPath: string | undefined;\n\t\t\tif (preferredWebcamPath)')
    schema="src/lib/ai-edition/schema/index.ts"
    edit(source,schema,'keystrokes: z.array(', 'export const assetSchema = z.object({', '''export const assetSchema = z.object({
    keystrokes: z.array(z.object({timeMs:z.number().nonnegative(),keys:z.array(z.string().max(32)).min(1).max(5)})).max(100000).optional(),''')
    service="electron/ai-edition/document-service.ts"
    edit(source,service,'// GK recording key sidecar','\t\treturn this.saveProject(documentWithAsset(doc, asset));', '''        // GK recording key sidecar: store it on the asset so project copies are self-contained.
        try {
            const keyPath = `${absolutePath}.keys.json`;
            if ((await fs.stat(keyPath)).size <= 16000000) {
                const raw = JSON.parse(await fs.readFile(keyPath,"utf8"));
                const parsed = assetSchema.shape.keystrokes.safeParse(raw);
                if (parsed.success) asset.keystrokes = parsed.data;
            }
        } catch { /* An imported video normally has no keyboard telemetry. */ }
        return this.saveProject(documentWithAsset(doc, asset));''')
    p=source/service
    if 'import { assetSchema }' not in p.read_text(encoding="utf-8"):
        p.write_text('import { assetSchema } from "../../src/lib/ai-edition/schema";\n'+p.read_text(encoding="utf-8"),encoding="utf-8",newline="\n")
    edit(source,service,'// GK keys for legacy/imported projects','\t\t// AFTER the relink, so what is granted is the path the renderer will actually ask for.', '''        // GK keys for legacy/imported projects; later saves embed the data on each asset.
        await Promise.all(document.assets.map(async asset => {
            if(asset.keystrokes) return;
            try {
                const keyPath=`${asset.originalPath}.keys.json`;
                if((await fs.stat(keyPath)).size>16000000) return;
                const parsed=assetSchema.shape.keystrokes.safeParse(JSON.parse(await fs.readFile(keyPath,"utf8")));
                if(parsed.success) asset.keystrokes=parsed.data;
            } catch { /* No sidecar for ordinary imported media. */ }
        }));
        // AFTER the relink, so what is granted is the path the renderer will actually ask for.''')
    scene="src/native/sceneDescription.ts"
    p=source/scene
    if 'import { keyAnnotations }' not in p.read_text(encoding="utf-8"):
        p.write_text('import { keyAnnotations } from "./gkKeystrokes";\n'+p.read_text(encoding="utf-8"),encoding="utf-8",newline="\n")
    edit(source,scene,'.concat(keyAnnotations(', '\t\t\t// Ascending zIndex so the compositor paints in order without sorting per frame.',
         '\t\t\t.concat(keyAnnotations(document, visibleClips, captionAspect))\n\t\t\t// Ascending zIndex so the compositor paints in order without sorting per frame.')
    edit(source,scene,'.map<SceneAnnotation>', 'annotations: projectedAnnotations\n\t\t\t.map((region)', 'annotations: projectedAnnotations\n\t\t\t.map<SceneAnnotation>((region)')
    # Decode first: a silent recording must not cold-start the GPU speech model.
    edit(source,"electron/stt/index.ts",'// GK decode before speech initialization',
         '\t\tawait this.init();\n\t\tif (this.cancelEpoch !== epoch) throw cancelledError();\n\n\t\tthis.alignersFailed.clear();',
         '\t\t// GK decode before speech initialization; no-audio imports stay responsive.\n\t\tconst samples = req.samples ?? (await this.extract(req));\n\t\tif (this.cancelEpoch !== epoch) throw cancelledError();\n\t\tawait this.init();\n\t\tif (this.cancelEpoch !== epoch) throw cancelledError();\n\n\t\tthis.alignersFailed.clear();')
    p=source/"electron/stt/index.ts"
    s=p.read_text(encoding="utf-8")
    # Only the earlier declaration is needed after moving extraction above init.
    old='\t\tconst samples = req.samples ?? (await this.extract(req));'
    first=s.index(old)
    second=s.find(old,first+len(old))
    if second>=0: s=s[:second]+s[second:].replace(old+'\n','',1)
    p.write_text(s,encoding="utf-8",newline="\n")
    edit(source,"electron/stt/index.test.ts",'vi.mock("./extractAudio"',
         'vi.mock("./modelManager", () => ({',
         'vi.mock("./extractAudio", () => ({ extractMono16kPcm: vi.fn() }));\n\nvi.mock("./modelManager", () => ({')
    edit(source,"electron/stt/index.test.ts",'silent imports do not download models',
         '\tit("init() forwards model + transcribe phases to the sink", async () => {', '''
    it("silent imports do not download models or start the speech engine", async () => {
        const { extractMono16kPcm } = await import("./extractAudio");
        const { ensureModels } = await import("./modelManager");
        const before = vi.mocked(ensureModels).mock.calls.length;
        vi.mocked(extractMono16kPcm).mockRejectedValueOnce(new Error("No decodable audio"));
        await expect(new SttManager().transcribe({sourcePath:"silent.mp4"})).rejects.toThrow("No decodable audio");
        expect(vi.mocked(ensureModels).mock.calls.length).toBe(before);
        expect(fakeWhisperServer.start).not.toHaveBeenCalled();
        expect(fakeWhisperServer.transcribe).not.toHaveBeenCalled();
    });

    it("cancellation during audio extraction never starts the speech engine", async () => {
        const { extractMono16kPcm } = await import("./extractAudio");
        const mgr = new SttManager();
        vi.mocked(extractMono16kPcm).mockImplementationOnce(async () => {
            mgr.cancel();
            return new Float32Array(16000);
        });
        await expect(mgr.transcribe({sourcePath:"cancelled.mp4"})).rejects.toMatchObject({name:"AbortError"});
        expect(fakeWhisperServer.start).not.toHaveBeenCalled();
        expect(fakeWhisperServer.transcribe).not.toHaveBeenCalled();
    });

\tit("init() forwards model + transcribe phases to the sink", async () => {''')
    export="src/components/ai-edition/ExportDialog.tsx"
    p=source/export
    if 'import { exportBasename }' not in p.read_text(encoding="utf-8"):
        p.write_text('import { exportBasename } from "@/lib/gkExportName";\n'+p.read_text(encoding="utf-8"),encoding="utf-8",newline="\n")
    edit(source,export,'const [exportName, setExportName]', '\tconst [format, setFormat]', '\tconst [exportName, setExportName] = useState("");\n\tconst [format, setFormat]')
    edit(source,export,'setExportName(""); }, [document?.project.id]', '\tconst [exportName, setExportName] = useState("");', '\tconst [exportName, setExportName] = useState("");\n\tuseEffect(() => { setExportName(""); }, [document?.project.id]);')
    edit(source,export,'const safeName = exportBasename', '''		const safeName = (document.project.title || "GK-Shot Studio")
			.replace(/[^a-z0-9-_]+/gi, "_")
			.replace(/^_+|_+$/g, "")
			.slice(0, 60);''', '\t\tconst safeName = exportBasename(exportName || document.project.title || "GK-Shot");')
    edit(source,export,'aria-label="导出文件名"','<div style={{ display: "flex", flexDirection: "column", gap: 18 }}>','''<div style={{ display: "flex", flexDirection: "column", gap: 18 }}>
                <label style={{display:"grid",gap:8,fontSize:13}}>
                    {window.electronAPI?.gkLocale === "en" ? "File name" : "导出文件名"}
                    <div style={{display:"flex",alignItems:"center",gap:8}}>
                        <input aria-label="导出文件名" value={exportName} disabled={isBusy}
                            placeholder={document?.project.title || "GK-Shot"} onChange={e=>setExportName(e.target.value)}
                            style={{flex:1,minWidth:0,padding:"9px 12px",border:"1px solid var(--border)",borderRadius:8,background:"var(--surface)",color:"var(--fg)"}} />
                        <span>.{format}</span>
                    </div>
                </label>''')
    inspector="src/components/ai-edition/v4/FloatingInspector.tsx"
    edit(source,inspector,'aria-label={ts("speed.customPlaybackSpeed")}','\t\t\t\t\tinputMode="decimal"\n\t\t\t\t\tplaceholder={`${region.speed}×`}',
         '\t\t\t\t\tinputMode="decimal"\n\t\t\t\t\taria-label={ts("speed.customPlaybackSpeed")}\n\t\t\t\t\ttitle={`0.25× – ${MAX_PLAYBACK_SPEED}× · Enter`}\n\t\t\t\t\tplaceholder={`${region.speed}×`}')
    p=source/inspector
    p.write_text(p.read_text(encoding="utf-8").replace('title="0.25× – 100× · Enter"','title={`0.25× – ${MAX_PLAYBACK_SPEED}× · Enter`}'),encoding="utf-8",newline="\n")
    topbar="src/components/ai-edition/v4/EditorTopBar.tsx"
    p=source/topbar
    if 'import { GkTranscriptionTask }' not in p.read_text(encoding="utf-8"):
        p.write_text('import { GkTranscriptionTask } from "../GkTranscriptionTask";\n'+p.read_text(encoding="utf-8"),encoding="utf-8",newline="\n")
    edit(source,topbar,'<GkTranscriptionTask />','\t\t\t<StylePresetsMenu />','\t\t\t<StylePresetsMenu />\n\t\t\t<GkTranscriptionTask />')
    notes="src/components/launch/NotesWindow.tsx"
    p=source/notes
    if 'import { GkNoteImage' not in p.read_text(encoding="utf-8"):
        p.write_text('import { GkNoteImage, GkNotesChrome } from "./GkNotesChrome";\n'+p.read_text(encoding="utf-8"),encoding="utf-8",newline="\n")
    edit(source,notes,'extensions: [StarterKit, GkNoteImage]','extensions: [StarterKit]','extensions: [StarterKit, GkNoteImage]')
    edit(source,notes,'className="gk-notes"','<div className="flex h-screen w-screen flex-col overflow-hidden bg-white px-6 pb-4 pt-3 gap-4">',
         '<div className="gk-notes">\n            <GkNotesChrome />')
    css=source/"src/components/launch/NotesWindow.css"
    text=css.read_text(encoding="utf-8")
    if '.gk-note-chrome' not in text:
        css.write_text(text+'''
.gk-notes{height:100vh;display:flex;flex-direction:column;gap:10px;padding:0 16px 16px;background:#fffcf4;border:1px solid #e5e3d9;border-radius:12px;overflow:hidden}
.gk-note-chrome{height:36px;display:flex;align-items:center;gap:4px;flex-shrink:0;margin:0 -10px 0 -4px;color:#686b73;font-size:11px;user-select:none}
.gk-note-drag{display:flex;align-items:center;gap:6px;flex:1;min-width:70px;cursor:grab}
.gk-note-chrome button{width:24px;height:24px;display:grid;place-items:center;border:0;background:transparent;border-radius:5px;color:inherit;cursor:pointer}
.gk-note-chrome button:hover{background:#e9e6dc;color:#24272d}
.gk-note-alpha{display:flex;align-items:center;gap:2px;font-size:11px}
.gk-note-alpha input[type=range]{width:54px;height:12px;accent-color:#687ab4}
.gk-note-alpha input[type=number]{width:33px;text-align:right;border:0;background:transparent;appearance:textfield}
.gk-note-alpha input::-webkit-inner-spin-button{appearance:none}
.gk-notes>.shrink-0{overflow-x:auto;justify-content:flex-start}
.gk-notes .tiptap img{max-width:100%;height:auto;border-radius:6px}
.gk-notes .tiptap{scrollbar-width:thin}
''',encoding="utf-8",newline="\n")
    text=css.read_text(encoding="utf-8")
    if '.gk-note-alpha input::-webkit-slider-thumb' not in text:
        css.write_text(text+'''
.gk-note-alpha input[type=range]{appearance:none;background:transparent}
.gk-note-alpha input::-webkit-slider-runnable-track{height:3px;background:#d8d9df;border-radius:3px}
.gk-note-alpha input::-webkit-slider-thumb{appearance:none;width:10px;height:10px;margin-top:-3.5px;border-radius:50%;background:#687ab4}
''',encoding="utf-8",newline="\n")
    main="src/main.tsx"
    p=source/main
    if 'migrateGkNote' not in p.read_text(encoding="utf-8"):
        text='import { migrateGkNote } from "./components/launch/gkNoteMigration";\n'+p.read_text(encoding="utf-8")
        text=text.replace('ReactDOM.createRoot(document.getElementById("root")!).render(', 'async function mountGkApp() {\nif(showNotes) await migrateGkNote().catch(console.error);\nReactDOM.createRoot(document.getElementById("root")!).render(')
        text+='\n}\nvoid mountGkApp();\n'
        p.write_text(text,encoding="utf-8",newline="\n")

if __name__=="__main__": patch_studio_workflow(Path(sys.argv[1]))
