import { createHash, randomUUID } from "node:crypto";
import fs from "node:fs/promises";
import path from "node:path";
import type { RecordingSession } from "../src/lib/recordingSession";

export type GkCommand = { action: "toggle" | "pause" } | { action: "open"; path: string };

export function parseGkCommand(argv: string[]): GkCommand | null {
	const open = argv.indexOf("--gk-open-recording");
	if (open !== -1) {
		const file = argv[open + 1];
		return file && path.isAbsolute(file) && /\.(mp4|webm|mov|mkv)$/i.test(file)
			? { action: "open", path: path.resolve(file) }
			: null;
	}
	if (argv.includes("--gk-toggle-recording")) return { action: "toggle" };
	if (argv.includes("--gk-pause-recording")) return { action: "pause" };
	return null;
}

/** Separate receipts avoid two processes writing the main application's history.json. */
export async function writeGkRecordingHistory(
	profile: string,
	session: RecordingSession,
): Promise<void> {
	let temporary: string | undefined;
	try {
		const file = path.resolve(session.screenVideoPath);
		const metadata = await fs.stat(file);
		if (!metadata.isFile() || metadata.size === 0) return;
		const folder = path.join(profile, "gk-history");
		await fs.mkdir(folder, { recursive: true });
		const key = process.platform === "win32" ? file.toLowerCase() : file;
		const destination = path.join(folder, `${createHash("sha256").update(key).digest("hex")}.json`);
		temporary = `${destination}.tmp-${randomUUID()}`;
		await fs.writeFile(temporary, JSON.stringify({ ...session, screenVideoPath: file }), "utf8");
		await fs.rename(temporary, destination);
	} catch (error) {
		// Failure to index must never discard a successfully saved recording.
		console.warn("[GK-Shot] Could not update recording history:", error);
	} finally {
		if (temporary) await fs.rm(temporary, { force: true }).catch(() => undefined);
	}
}
