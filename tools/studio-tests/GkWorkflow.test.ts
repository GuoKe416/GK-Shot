import { describe, it, expect } from "vitest";
import { exportBasename } from "@/lib/gkExportName";
import { keyIntervals, keyAnnotations } from "@/native/gkKeystrokes";
import { assetSchema } from "@/lib/ai-edition/schema";

describe("export filename", () => {
	it("retains Chinese names and uses only a Windows basename", () => {
		expect(exportBasename("产品演示.mp4")).toBe("产品演示");
		expect(exportBasename("../demo:clip?.gif")).toBe(".._demo_clip_");
		expect(exportBasename("CON.txt")).toBe("_CON.txt");
		expect(exportBasename(" ... ")).toBe("GK-Shot");
	});
});
describe("recorded keyboard display", () => {
	const events = [0, 500, 1000, 1500].map((timeMs, i) => ({
		timeMs,
		keys: [i % 2 ? "Win" : "Alt", i % 2 ? "D" : "Tab"],
	}));
	it("expires every key after 3s and retains only the latest three", () => {
		const intervals = keyIntervals(events);
		expect(intervals.find((i) => i.start === 1500)?.keys.map((e) => e.timeMs)).toEqual([
			500, 1000, 1500,
		]);
		expect(
			intervals.every(
				(i) =>
					i.keys.length <= 3 &&
					i.keys.every((e) => i.start >= e.timeMs && i.end <= e.timeMs + 3000),
			),
		).toBe(true);
		expect(intervals.at(-1)?.end).toBe(4500);
		expect(keyIntervals([])).toEqual([]);
	});
	it("keeps keyboard time attached to the correct source in split/repeated clips", () => {
		const asset = {
			id: "a",
			kind: "video",
			originalPath: "C:/take.mp4",
			label: "take",
			cameraTrack: null,
			keystrokes: events,
			durationSec: 5,
		};
		const clip = {
			id: "c",
			assetId: "a",
			sourceStartSec: 1,
			sourceEndSec: 2,
			timelineStartSec: 10,
			timelineEndSec: 11,
			wordRefs: [],
			origin: "user",
			reason: "",
		};
		const doc = { assets: [asset], timeline: { clips: [clip] } } as unknown as Parameters<
			typeof keyAnnotations
		>[0];
		const output = keyAnnotations(doc, [clip] as typeof doc.timeline.clips, 16 / 9);
		expect(output.length).toBeGreaterThan(0);
		expect(
			output.every(
				(r) => r.startSec >= 1 && r.endSec <= 2 && r.clipIndex === 0 && r.space === "frame",
			),
		).toBe(true);
		expect(output.some((r) => r.text?.content.includes("Alt"))).toBe(true);
	});
	it("makes key telemetry additive in the asset schema", () => {
		const shape = assetSchema;
		const asset = {
			id: "a",
			label: "video",
			originalPath: "C:/video.mp4",
			cameraTrack: null,
			keystrokes: events,
		};
		expect(shape.parse(asset).keystrokes).toEqual(events);
		expect(shape.parse({ ...asset, keystrokes: undefined }).keystrokes).toBeUndefined();
		expect(shape.safeParse({ ...asset, keystrokes: [{ timeMs: -1, keys: ["A"] }] }).success).toBe(
			false,
		);
	});
});
