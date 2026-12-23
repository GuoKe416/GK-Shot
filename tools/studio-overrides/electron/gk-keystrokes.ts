import { spawn, type ChildProcess } from "node:child_process";
import fs from "node:fs/promises";
import { createInterface } from "node:readline";
import { app } from "electron";
import { AppSettingsStore } from "./app-settings";

type KeyEvent = { timeMs: number; keys: string[] };
let child: ChildProcess | null = null;
let finished: Promise<void> = Promise.resolve();
let events: KeyEvent[] = [];
let started = 0;
let pausedAt: number | null = null;
let pausedMs = 0;
let alignmentMs = 0;

export async function startGkKeys(startMs = Date.now()) {
	if (child) return;
	events = [];
	started = startMs;
	pausedMs = 0;
	pausedAt = null;
	alignmentMs = 0;
	if (!process.env.GK_STUDIO_HOST || process.env.GK_SHOT_RECORD_KEYS === "0") return;
	if (
		new AppSettingsStore(app.getPath("userData")).getSnapshot().recording.showKeystrokes === false
	)
		return;
	const proc = spawn(process.env.GK_STUDIO_HOST, ["--gk-keys"], {
		windowsHide: true,
		stdio: ["pipe", "pipe", "pipe"],
	});
	child = proc;
	const onExit = () => proc.kill();
	const cleanup = () => {
		if (child === proc) child = null;
		process.removeListener("exit", onExit);
	};
	finished = new Promise<void>((resolve) => {
		proc.once("exit", () => {
			cleanup();
			resolve();
		});
		proc.once("error", () => {
			cleanup();
			resolve();
		});
	});
	const lines = createInterface({ input: proc.stdout! });
	// Only recording sessions own this process. No key data is collected on the launch page.
	lines.on("line", (line) => {
		try {
			const item = JSON.parse(line);
			if (pausedAt !== null || !Number.isFinite(item.atMs) || !Array.isArray(item.keys)) return;
			if (events.length >= 100000) return;
			events.push({
				timeMs: Math.max(0, item.atMs - started - pausedMs),
				keys: item.keys.slice(0, 5).map(String),
			});
		} catch {
			/* A failed helper cannot interrupt the video capture. */
		}
	});
	proc.stderr?.resume();
	process.once("exit", onExit);
}
export function pauseGkKeys() {
	if (pausedAt === null) pausedAt = Date.now();
}
export function resumeGkKeys() {
	if (pausedAt !== null) {
		pausedMs += Date.now() - pausedAt;
		pausedAt = null;
	}
}
export function alignGkKeys(captureStartMs: number) {
	alignmentMs = Math.max(0, captureStartMs - started);
}
export async function stopGkKeys() {
	const proc = child;
	if (!proc) return;
	proc.stdin?.end("stop\n");
	const timeout = setTimeout(() => proc.kill(), 1500);
	await finished;
	clearTimeout(timeout);
}
export async function writeGkKeys(videoPath: string) {
	await stopGkKeys();
	if (events.length)
		await fs.writeFile(
			`${videoPath}.keys.json`,
			JSON.stringify(
				events
					.filter((e) => e.timeMs >= alignmentMs)
					.map((e) => ({ ...e, timeMs: e.timeMs - alignmentMs })),
			),
			"utf8",
		);
	events = [];
}
