// @vitest-environment jsdom
import "@testing-library/jest-dom";
import { cleanup, fireEvent, render, screen } from "@testing-library/react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { GkNotesChrome } from "@/components/launch/GkNotesChrome";
import { migrateGkNote } from "@/components/launch/gkNoteMigration";
import { GkTranscriptionTask } from "@/components/ai-edition/GkTranscriptionTask";
import type { AssetTranscriptionView } from "@/lib/ai-edition/transcription/status";

const task = vi.hoisted(() => ({
	views: {} as Record<string, AssetTranscriptionView>,
	cancel: vi.fn(),
}));
vi.mock("@/lib/ai-edition/store/transcriptionStore", () => ({
	useAssetTranscriptions: () => task.views,
	cancelAssetTranscription: task.cancel,
}));
vi.mock("@/contexts/I18nContext", () => ({ useScopedT: () => (key: string) => key }));

beforeEach(() => {
	localStorage.clear();
	Object.assign(window, { electronAPI: { gkLocale: "zh-CN" }, ipc: { postMessage: vi.fn() } });
	task.views = {};
	task.cancel.mockClear();
});
afterEach(() => {
	cleanup();
	vi.unstubAllGlobals();
});

describe("recording notes", () => {
	it("commits a typed opacity without clamping each digit", () => {
		render(<GkNotesChrome />);
		const field = screen.getByRole("spinbutton", { name: "窗口透明度 (%)" });
		fireEvent.change(field, { target: { value: "6" } });
		fireEvent.change(field, { target: { value: "65" } });
		expect(localStorage.getItem("gk-note-opacity")).toBeNull();
		fireEvent.blur(field);
		expect(localStorage.getItem("gk-note-opacity")).toBe("65");
		expect(screen.getByRole("slider")).toHaveValue("65");
		expect(
			(window as unknown as { ipc: { postMessage: ReturnType<typeof vi.fn> } }).ipc.postMessage,
		).toHaveBeenCalledWith("opacity:65");
	});
	it("preserves an existing native note and migrates Markdown only once", async () => {
		localStorage.setItem("draft", "# 原便签\n\n**内容**");
		await migrateGkNote();
		expect(localStorage.getItem("notes")).toContain("<h1>原便签</h1>");
		expect(localStorage.getItem("notes")).toContain("<strong>内容</strong>");
		localStorage.setItem("notes", "<p>Edited</p>");
		await migrateGkNote();
		expect(localStorage.getItem("notes")).toBe("<p>Edited</p>");
		expect(localStorage.getItem("draft")).toContain("原便签");
	});
	it("embeds the old local image blob without loading external images", async () => {
		const closed = vi.fn();
		const blob = new Blob([Uint8Array.of(137, 80, 78, 71)], { type: "image/png" });
		const db = {
			objectStoreNames: { contains: () => true },
			close: closed,
			transaction: () => ({
				objectStore: () => ({
					get: () => {
						const req = { result: blob, onsuccess: null as null | (() => void) };
						queueMicrotask(() => req.onsuccess?.());
						return req;
					},
				}),
			}),
		};
		vi.stubGlobal("indexedDB", {
			open: vi.fn(() => {
				const req = { result: db, onsuccess: null as null | (() => void) };
				queueMicrotask(() => req.onsuccess?.());
				return req;
			}),
		});
		localStorage.setItem(
			"draft",
			"![local](image-abcd-1234)\n\n![external](https://example.com/p.png)",
		);
		await migrateGkNote();
		expect(localStorage.getItem("notes")).toContain("data:image/png;base64,iVBORw==");
		expect(localStorage.getItem("notes")).not.toContain("https://example.com");
		expect(closed).toHaveBeenCalledOnce();
	});
});

describe("background transcription indicator", () => {
	it("keeps showing real progress after dismissing details and never cancels", () => {
		task.views = {
			a: {
				assetId: "a",
				status: "running",
				phase: "transcribing",
				progress: { completedSec: 25, totalSec: 100 },
			},
		};
		const { rerender } = render(<GkTranscriptionTask />);
		fireEvent.click(screen.getByRole("button"));
		expect(screen.getByRole("progressbar")).toHaveAttribute("value", "0.25");
		fireEvent.click(screen.getByRole("button", { name: "后台执行" }));
		expect(screen.queryByRole("progressbar")).toBeNull();
		task.views = { a: { ...task.views.a, progress: { completedSec: 75, totalSec: 100 } } };
		rerender(<GkTranscriptionTask />);
		expect(screen.getByRole("button")).toHaveTextContent("75%");
		fireEvent.click(screen.getByRole("button"));
		expect(screen.getByRole("progressbar")).toHaveAttribute("value", "0.75");
		expect(task.cancel).not.toHaveBeenCalled();
		task.views = { a: { assetId: "a", status: "ready" } };
		rerender(<GkTranscriptionTask />);
		expect(screen.queryByRole("button")).toBeNull();
	});
});
