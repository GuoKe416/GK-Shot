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
};
const capture = process.argv.includes("--record");
let app,
	fixture,
	logs = "";
async function wait(predicate, reason, timeout = 45000) {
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
function drive(shouldRecord) {
	const log = (s) => window.ipc.postMessage(JSON.stringify({ log: "QA " + s }));
	const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
	async function until(fn) {
		for (let i = 0; i < 180; i++) {
			if (fn()) return;
			await sleep(125);
		}
		throw Error("Missing UI: " + String(fn));
	}
	async function run() {
		const type = new URLSearchParams(location.search).get("windowType");
		const api = window.electronAPI;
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
					device("autoZoom"),
			);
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
			const doc = (await call("document.get", { projectId })).document;
			doc.project.title = "Rust Studio 验证";
			const saved = await call("document.save", { document: doc });
			if (!saved.success) throw Error("save failed");
			if (
				(await call("document.get", { projectId })).document.project.title !==
				doc.project.title
			)
				throw Error("read after save failed");
			log("project ready");
		}
	}
	run().catch((err) => log("failure " + err));
}
try {
	await fs.cp(path.join(build, "studio"), studio, { recursive: true });
	await fs.appendFile(
		path.join(studio, "service/init.js"),
		`\n;(${drive.toString()})(${capture});\n`,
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
	await command("--gk-pause-recording");
	app = spawn(exe, ["--gk-record"], {
		cwd: studio,
		env,
		windowsHide: true,
		stdio: ["ignore", "ignore", "pipe"],
	});
	app.stderr.setEncoding("utf8");
	app.stderr.on("data", (s) => {
		logs += s;
	});
	await wait(() => logs.includes("QA controls ready"), "Studio settings");
	console.log(
		"PASS recording UI, audio preferences and native shortcut registration",
	);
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
		await command("--gk-toggle-recording");
		await wait(
			() => logs.includes("QA project ready"),
			"preview and project save",
		);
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
	console.log("Test folder:", work);
}
