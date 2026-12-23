// Run the production WebView2 editor in an isolated copy. Inject only the test driver;
// no automation endpoints or test code are added to the distributable application.
import fs from "node:fs/promises";
import path from "node:path";
import assert from "node:assert/strict";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { setTimeout as delay } from "node:timers/promises";
import { fileURLToPath } from "node:url";
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "..");
const build =
	process.env.GK_CHECK_PACKAGE ?? path.join(root, "target/windows-x64");
const work = await fs.mkdtemp(path.join(root, "target/studio-qa-"));
const studio = path.join(work, "studio");
const profile = path.join(work, "profile");
const exe = path.join(studio, "GK-Shot Studio.exe");
const env = {
	...process.env,
	GK_SHOT_STUDIO_DATA_DIR: profile,
	GK_SHOT_LOCALE: "zh-CN",
	GK_SHOT_RECORD_KEYS: "0",
};
const capture = process.argv.includes("--record");
const openIndex = process.argv.indexOf("--open-recording");
const recording = openIndex < 0 ? null : path.resolve(process.argv[openIndex + 1]);
assert.ok(!(capture && recording), "Use either --record or --open-recording");
const autoTranscribe = !process.argv.includes("--no-auto-transcribe");
const traceIpc = process.argv.includes("--trace-ipc");
env.GK_SHOT_STUDIO_TRACE = traceIpc ? "1" : "0";
let app,
	fixture,
	logs = "";
async function wait(predicate, reason, timeout = 90000) {
	const start = Date.now();
	while (!(await predicate())) {
		if (
			logs.includes("QA failure") ||
			Date.now() - start > timeout ||
			app?.exitCode != null
		)
			throw Error(
				reason +
					"\n" +
					logs
						.split("\n")
						.filter((s) => s.includes("QA ") || s.includes("[Studio UI]"))
						.join("\n"),
			);
		await delay(120);
	}
}
async function command(...args) {
	const proc = spawn(exe, args, {
		cwd: studio,
		env,
		stdio: "ignore",
		windowsHide: true,
	});
	const [code] = await once(proc, "exit");
	assert.equal(code, 0);
}
function drive(shouldRecord, autoTranscribe, traceIpc) {
	localStorage.setItem("openscreen_user_preferences", JSON.stringify({autoTranscribe}));
	const log = (s) => window.ipc.postMessage(JSON.stringify({ log: "QA " + s + (traceIpc ? " @" + Date.now() : "") }));
	const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
	async function until(fn) {
		for (let i = 0; i < 480; i++) {
			if (fn()) return;
			await sleep(125);
		}
		throw Error("Missing UI: " + String(fn));
	}
	async function run() {
		const type = new URLSearchParams(location.search).get("windowType");
		const api = window.electronAPI;
		log("driver " + location.search);
		if (traceIpc) {
			new PerformanceObserver(list => { for (const entry of list.getEntries()) if (entry.duration > 100) log("long task " + Math.round(entry.duration) + "ms"); }).observe({type:"longtask", buffered:true});
			const fetchOriginal = window.fetch.bind(window);
			window.fetch = async (...args) => {
				let label = "";
				if (String(args[0]).endsWith("/__invoke") && args[1]?.body instanceof Uint8Array) {
					const bytes = args[1].body;
					const len = new DataView(bytes.buffer, bytes.byteOffset).getUint32(0, true);
					const meta = JSON.parse(new TextDecoder().decode(bytes.subarray(4, 4 + len)));
					label = meta[0] + " " + (meta[1]?.action ?? "");
					if (/readFrame/.test(label)) label = "";
				}
				const started = performance.now();
				if (label) log("IPC start " + label);
				try { return await fetchOriginal(...args); }
				finally { if (label) log("IPC end " + label + " " + Math.round(performance.now()-started) + "ms"); }
			};
			setInterval(() => log("alive " + document.body.innerText.slice(0, 300)), 10000);
		}
		addEventListener("error", e => log("renderer error " + e.message));
		addEventListener("unhandledrejection", e => log("renderer rejection " + String(e.reason)));
		for (const level of ["warn", "error"]) {
			const original = console[level].bind(console);
			console[level] = (...args) => { original(...args); log(level + " " + args.map(a => a?.stack ?? String(a)).join(" ")); };
		}
		if (type === "hud-overlay") {
			let last = "";
			setInterval(() => {
				const s = document
					.querySelector("[data-testid=launch-pause-button]")
					?.getAttribute("aria-label");
				if (s && s !== last) {
					log(s);
					last = s;
				}
			}, 120);
			return;
		}
		if (type !== "editor") return;
		if (location.search.includes("gkMode=rec")) {
			const device = (name) =>
				document.querySelector(`[aria-labelledby$="-${name}"]`);
			await until(
				() =>
					device("systemAudio") &&
					device("microphone") &&
					device("camera") &&
					device("autoZoom") &&
					device("keystrokes"),
			);
			if (!device("keystrokes").parentElement.querySelector("svg.lucide-keyboard"))
				throw Error("keyboard display row is missing its icon");
			await sleep(400);
			device("systemAudio").click();
			await sleep(300);
			if (!(await api.getRecordingPrefs()).systemAudioEnabled)
				throw Error("audio toggle was not saved");
			device("systemAudio").click();
			await sleep(300);
			if ((await api.getRecordingPrefs()).systemAudioEnabled)
				throw Error("audio toggle did not switch off");
			const registration = await api.updateGlobalShortcut({
				key: "k",
				ctrl: true,
				shift: true,
				alt: true,
			});
			if (!registration.success) throw Error("shortcut did not register");
			api.gkWindowControl("maximize");
			await sleep(350);
			api.gkWindowControl("maximize");
			await sleep(350);
			log("controls ready");
			if (shouldRecord) {
				const sources = await api.getSources({
					types: ["window"],
					thumbnailSize: { width: 120, height: 80 },
				});
				const matches = sources.filter(
					(v) => v.name === "GK-Capture-Validation",
				);
				if (matches.length !== 1)
					throw Error("fixture not uniquely identified");
				await api.selectSource(matches[0]);
				if ((await api.getSelectedSource())?.id !== matches[0].id)
					throw Error("source mismatch");
				log("fixture selected");
			}
		} else {
			await until(() => document.querySelector('canvas[data-painted="true"]'));
			log("preview painted " + Date.now());
			const call = async (action, payload) => {
				const r = await api.invokeNativeBridge({
					domain: "aiEdition",
					action,
					payload,
					requestId: crypto.randomUUID(),
				});
				if (!r.ok) throw Error(r.error.message);
				return r.data;
			};
			const projects = await call("document.listProjects");
			const projectId = projects[0].id;
			// A painted preview can precede the asynchronous recording timeline seed.
			// Wait for the saved document too; do not stop the app halfway through import.
			let doc;
			for (let i = 0; i < 80; i++) {
				doc = (await call("document.get", { projectId })).document;
				if (doc.assets.length && doc.timeline.clips.length) break;
				await sleep(125);
			}
            assertDocument(doc);
            // Rename through the actual UI, so the store and background transcription
            // share the same document instead of racing an out-of-band disk write.
            const rename=document.querySelector('header button[aria-label="重命名项目"]');
            if(!rename)throw Error("rename control missing");
            rename.click();
            await until(()=>document.querySelector("header input"));
            const field=document.querySelector("header input");
            Object.getOwnPropertyDescriptor(HTMLInputElement.prototype,"value").set.call(field,"Rust Studio 验证");
            field.dispatchEvent(new Event("input",{bubbles:true}));
            field.dispatchEvent(new Event("change",{bubbles:true}));
            await sleep(100);
            field.dispatchEvent(new KeyboardEvent("keydown",{key:"Enter",bubbles:true}));
            await until(()=>document.querySelector('header button[title="Rust Studio 验证"]'));
            await sleep(1200);
            if((await call("document.get",{projectId})).document.project.title!=="Rust Studio 验证")
                throw Error("UI rename was not persisted");
			log("project ready");
		}
	}
	function assertDocument(doc) {
		if (!doc.assets.length || !doc.timeline.clips.length)
			throw Error("Imported recording has no media or timeline clip");
	}
	run().catch((err) => log("failure " + err));
}
try {
	await fs.cp(path.join(build, "studio"), studio, { recursive: true });
	// A previous QA copy can be used as the baseline for a timing comparison.
	// Keep exactly one driver in that copy.
	const initPath=path.join(studio,"service/init.js");
	const init=await fs.readFile(initPath,"utf8");
	const oldDriver=init.indexOf("\n;(function drive(");
	if(oldDriver>=0) await fs.writeFile(initPath,init.slice(0,oldDriver));
	await fs.appendFile(
		path.join(studio, "service/init.js"),
		`\n;(${drive.toString()})(${capture}, ${autoTranscribe}, ${traceIpc});\n`,
	);
	if (capture) {
		fixture = spawn(
			"powershell.exe",
			[
				"-NoProfile",
				"-ExecutionPolicy",
				"Bypass",
				"-File",
				path.join(root, "tools/fixtures/capture-window.ps1"),
			],
			// The capture source must be visible to the native window picker.
			{ stdio: "ignore", windowsHide: false },
		);
		await delay(2200);
	}
	if (!recording) await command("--gk-pause-recording");
	const openedAt = Date.now();
	app = spawn(exe, recording ? ["--gk-open-recording", recording] : ["--gk-record"], {
		cwd: studio,
		env,
		windowsHide: true,
		stdio: ["ignore", "pipe", "pipe"],
	});
	app.stderr.setEncoding("utf8");
	app.stderr.on("data", (s) => {
		logs += s;
	});
	app.stdout.setEncoding("utf8");
	app.stdout.on("data", (s) => {
		logs += s;
	});
	if (recording) {
		await wait(() => logs.includes("QA project ready"), "fixed recording import and project save");
		const firstFrameMs = Number(logs.match(/QA preview painted (\d+)/)?.[1]) - openedAt;
		console.log("PASS fixed recording, painted preview, populated timeline and project save; first frame:", firstFrameMs, "ms");
		const limitIndex = process.argv.indexOf("--max-startup-ms");
		if (limitIndex >= 0) assert.ok(firstFrameMs < Number(process.argv[limitIndex + 1]), `Editor startup took ${firstFrameMs}ms`);
	} else {
		await wait(() => logs.includes("QA controls ready"), "Studio settings");
		console.log("PASS recording UI, audio preferences and native shortcut registration");
	}
	if (capture) {
		await wait(() => logs.includes("QA fixture selected"), "source selector");
		await command("--gk-toggle-recording");
		await wait(() => logs.includes("QA 暂停录制"), "start");
		await delay(1450);
		await command("--gk-pause-recording");
		await wait(() => logs.includes("QA 继续录制"), "pause");
		await delay(1000);
		await command("--gk-pause-recording");
		await wait(() => logs.split("QA 暂停录制").length >= 3, "resume");
		await delay(1450);
		const stoppedAt = Date.now();
		await command("--gk-toggle-recording");
		await wait(
			() => logs.includes("QA project ready"),
			"preview and project save",
		);
		const paintedAt = Number(logs.match(/QA preview painted (\d+)/)?.[1]);
		console.log("Stop to painted editor:", paintedAt - stoppedAt, "ms");
		const receipts = await fs.readdir(path.join(profile, "gk-history"));
		assert.equal(receipts.length, 1);
		const file = JSON.parse(
			await fs.readFile(path.join(profile, "gk-history", receipts[0]), "utf8"),
		).screenVideoPath;
		assert.ok((await fs.stat(file)).size > 1000);
		await command("--gk-open-recording", file);
		await delay(1750);
		assert.equal(
			(await fs.readdir(path.join(profile, "projects"))).filter((f) =>
				f.endsWith(".openscreen"),
			).length,
			1,
		);
		console.log(
			"PASS start/pause/resume/stop, painted preview, project roundtrip, history without duplicates",
		);
	}
	assert.ok(!logs.includes("QA failure"));
} finally {
	if (fixture && fixture.exitCode === null) fixture.kill();
	if (app && app.exitCode === null) {
		const exit = once(app, "exit");
		app.kill();
		await exit;
	}
	// The service sees the parent close and shuts down, releasing the WebView profile.
	await delay(1100);
	await fs.writeFile(path.join(work, "studio.log"), logs);
	console.log("Test folder:", work);
}
