import fs from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { describe, expect, it } from "vitest";
import { parseGkCommand, writeGkRecordingHistory } from "./gk-integration";

describe("GK-Shot recording integration", () => {
	it("parses recording controls and a Unicode history path without a shell", () => {
		expect(parseGkCommand(["app", "--gk-toggle-recording"])).toEqual({ action: "toggle" });
		expect(parseGkCommand(["app", "--gk-pause-recording"])).toEqual({ action: "pause" });
		const file = path.resolve("录屏 folder", "test.mp4");
		expect(parseGkCommand(["app", "--gk-open-recording", file])).toEqual({
			action: "open",
			path: file,
		});
		for (const value of ["relative.mp4", path.resolve("test.txt"), "--gk-toggle-recording"]) {
			expect(parseGkCommand(["--gk-open-recording", value])).toBeNull();
		}
		expect(parseGkCommand(["--gk-edit"])).toBeNull();
	});

	it("retains recordings from custom folders and updates one receipt per file", async () => {
		const root = await fs.mkdtemp(path.join(os.tmpdir(), "gk-history-"));
		try {
			const file = path.join(root, "自定义 录屏.mp4");
			await fs.writeFile(file, "fixture");
			const profile = path.join(root, "profile");
			const session = { screenVideoPath: file, createdAt: 1797912000000 };
			await writeGkRecordingHistory(profile, session);
			await writeGkRecordingHistory(profile, { ...session, screenDurationMs: 5123 });
			const receipts = await fs.readdir(path.join(profile, "gk-history"));
			expect(receipts).toHaveLength(1);
			expect(
				JSON.parse(await fs.readFile(path.join(profile, "gk-history", receipts[0]), "utf8")),
			).toEqual({ ...session, screenDurationMs: 5123 });
		} finally {
			await fs.rm(root, { recursive: true, force: true });
		}
	});
});
