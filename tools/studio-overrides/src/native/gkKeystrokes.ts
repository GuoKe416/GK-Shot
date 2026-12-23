import type { AxcutDocument } from "@/lib/ai-edition/schema";
import type { SceneAnnotation } from "./sceneDescription";

export type RecordedKey = { timeMs: number; keys: string[] };
const badges = new Map<string, { src: string; aspect: number }>();
/** Raster plates give the native compositor identical rounded keycaps in preview and export. */
function badge(keys: string[]) {
	if (typeof globalThis.document === "undefined") return null;
	const id = JSON.stringify(keys),
		cached = badges.get(id);
	if (cached) return cached;
	const canvas = globalThis.document.createElement("canvas"),
		ctx = canvas.getContext("2d");
	if (!ctx) return null;
	const font = '600 64px "Segoe UI", sans-serif',
		text = keys.join("  +  ");
	ctx.font = font;
	canvas.width = Math.ceil(ctx.measureText(text).width + 48);
	canvas.height = 112;
	ctx.font = font;
	ctx.textBaseline = "middle";
	ctx.fillStyle = "rgba(21,25,34,.84)";
	ctx.beginPath();
	ctx.roundRect(0, 0, canvas.width, 112, 14);
	ctx.fill();
	ctx.fillStyle = "#F3F4F6";
	ctx.fillText(text, 24, 58);
	if (keys.length > 1) {
		const width = ctx.measureText(keys[0]).width + 20;
		ctx.fillStyle = "rgba(229,231,235,.96)";
		ctx.beginPath();
		ctx.roundRect(12, 10, width, 92, 9);
		ctx.fill();
		ctx.fillStyle = "#202631";
		ctx.fillText(keys[0], 22, 58);
	}
	const value = { src: canvas.toDataURL("image/png"), aspect: canvas.width / canvas.height };
	if (badges.size >= 512) badges.delete(badges.keys().next().value!);
	badges.set(id, value);
	return value;
}
/** Time intervals with a fixed, newest-last list: never more than three, never older than 3s. */
export function keyIntervals(input: RecordedKey[]) {
	const events = input
		.filter((e) => Number.isFinite(e.timeMs) && e.timeMs >= 0 && e.keys.length > 0)
		.sort((a, b) => a.timeMs - b.timeMs);
	const changes = [...new Set(events.flatMap((e) => [e.timeMs, e.timeMs + 3000]))].sort(
		(a, b) => a - b,
	);
	const result: { start: number; end: number; keys: RecordedKey[] }[] = [];
	let from = 0,
		to = 0;
	for (let i = 0; i < changes.length - 1; i++) {
		const start = changes[i],
			end = changes[i + 1];
		while (to < events.length && events[to].timeMs <= start) to++;
		while (from < to && events[from].timeMs + 3000 <= start) from++;
		if (to > from && end > start)
			result.push({ start, end, keys: events.slice(Math.max(from, to - 3), to) });
	}
	return result;
}
/** Keyboard overlays are part of the composed pixels in both preview and export. */
export function keyAnnotations(
	document: AxcutDocument,
	clips: AxcutDocument["timeline"]["clips"],
	aspect: number,
): SceneAnnotation[] {
	const output: SceneAnnotation[] = [];
	clips.forEach((clip, clipIndex) => {
		const asset = document.assets.find((a) => a.id === clip.assetId);
		if (!asset?.keystrokes?.length) return;
		const lo = clip.sourceStartSec * 1000,
			hi = (clip.sourceEndSec ?? asset.durationSec ?? Infinity) * 1000;
		for (const [index, interval] of keyIntervals(asset.keystrokes).entries()) {
			const startSec = Math.max(lo, interval.start) / 1000,
				endSec = Math.min(hi, interval.end) / 1000;
			if (endSec <= startSec) continue;
			interval.keys.forEach((event, row) => {
				const content = event.keys.join("  +  ");
				const plate = badge(event.keys);
				if (plate) {
					const h = 0.052;
					output.push({
						id: `gk-key-${clip.id}-${index}-${row}`,
						kind: "image",
						space: "frame",
						clipIndex,
						startSec,
						endSec,
						x: 0.025,
						y: 0.96 - (interval.keys.length - row) * 0.06,
						w: Math.min(0.94, (h * plate.aspect) / aspect),
						h,
						zIndex: 900000 + row,
						imagePath: plate.src,
					});
					return;
				}
				output.push({
					id: `gk-key-${clip.id}-${index}-${row}`,
					kind: "text",
					space: "frame",
					clipIndex,
					startSec,
					endSec,
					x: 0.025,
					y: 0.96 - (interval.keys.length - row) * 0.056,
					w: Math.min(0.88, Math.max(0.075, (content.length * 0.016) / aspect + 0.025)),
					h: 0.05,
					zIndex: 900000 + row,
					text: {
						content,
						color: "#F3F4F6",
						backgroundColor: "#151922D9",
						fontSizeRel: 0.031,
						fontFamily: "Inter",
						fontWeight: "bold",
						fontStyle: "normal",
						textDecoration: "none",
						textAlign: "left",
						verticalAlign: "center",
						animation: null,
					},
				});
				// The leading key sits on a light keycap, like the desktop indicator.
				if (event.keys.length > 1)
					output.push({
						...output[output.length - 1],
						id: `gk-cap-${clip.id}-${index}-${row}`,
						w: Math.min(0.8, (event.keys[0].length * 0.018) / aspect + 0.02),
						zIndex: 900010 + row,
						text: {
							...output[output.length - 1].text!,
							content: event.keys[0],
							color: "#202631",
							backgroundColor: "#E5E7EBF2",
						},
					});
			});
		}
	});
	return output;
}
