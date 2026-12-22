// @vitest-environment jsdom
import "@testing-library/jest-dom";
import { cleanup, render, screen, waitFor } from "@testing-library/react";
import userEvent from "@testing-library/user-event";
import { useState } from "react";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { TooltipProvider } from "@/components/ui/tooltip";
import { I18nProvider } from "@/contexts/I18nContext";
import {
	deriveCaptionCues,
	getCaptionSettings,
	getCaptionTranslations,
} from "@/lib/ai-edition/captions";
import {
	assetSchema,
	clipSchema,
	createAudioTrack,
	createEmptyDocument,
	transcriptSchema,
} from "@/lib/ai-edition/schema";
import { useProjectStore } from "@/lib/ai-edition/store/projectStore";
import { clearHistory } from "@/lib/ai-edition/store/undoStack";
import { useTimeline } from "@/lib/ai-edition/store/useTimeline";
import { nativeBridgeClient } from "@/native/client";
import { type Facet, FloatingInspector } from "./v4/FloatingInspector";

vi.mock("sonner", () => ({ toast: { success: vi.fn(), error: vi.fn() } }));

function project() {
	const doc = createEmptyDocument({
		projectId: "caption-lifecycle",
		title: "Caption test",
	});
	doc.assets = [
		assetSchema.parse({
			id: "video",
			kind: "video",
			label: "test.mp4",
			originalPath: "/test.mp4",
			durationSec: 12,
			video: { codec: "h264", width: 1280, height: 720, fps: 30 },
		}),
	];
	doc.timeline.clips = [0, 1].map((i) =>
		clipSchema.parse({
			id: `clip_${i}`,
			assetId: "video",
			sourceStartSec: i * 6,
			sourceEndSec: (i + 1) * 6,
			timelineStartSec: i * 6,
			timelineEndSec: (i + 1) * 6,
			origin: "user",
		}),
	);
	doc.transcripts = [
		transcriptSchema.parse({
			assetId: "video",
			language: "en",
			words: [
				{ id: "w1", segmentId: "s1", text: "first", startSec: 1, endSec: 2 },
				{ id: "w2", segmentId: "s2", text: "later", startSec: 7, endSec: 8 },
			],
			segments: [],
		}),
	];
	doc.legacyEditor = {
		speedRegions: [{ id: "speed", startMs: 0, endMs: 2000, speed: 1.5 }],
	};
	doc.assets.push(
		assetSchema.parse({
			id: "sound",
			kind: "audio",
			label: "sound.wav",
			originalPath: "/sound.wav",
			durationSec: 12,
		}),
	);
	doc.audioTracks = [
		{
			...createAudioTrack({ assetId: "sound", durationSec: 12, kind: "music" }),
			id: "audio",
		},
	];
	return doc;
}

function Harness() {
	const [facet, setFacet] = useState<Facet>("transcript");
	const [open, setOpen] = useState(true);
	const doc = useProjectStore((s) => s.document)!;
	const tl = useTimeline();
	return (
		<>
			<button type="button" onClick={() => tl.selectRegion("speed", "speed")}>
				Select region
			</button>
			<button type="button" onClick={() => tl.selectAudioTrack("audio")}>
				Select audio
			</button>
			<FloatingInspector
				facet={facet}
				open={open}
				onFacetChange={(next) => {
					setFacet(next);
					setOpen(true);
				}}
				onToggleOpen={() => setOpen((value) => !value)}
				clips={doc.timeline.clips}
				tl={tl}
				onEditClip={vi.fn()}
				transcriptProps={{
					clips: doc.timeline.clips,
					audioTracks: doc.audioTracks,
					assets: doc.assets,
					transcripts: doc.transcripts,
					trimRanges: [],
					busyAssetIds: [],
					onSeek: vi.fn(),
					onTrimTimelineSpan: vi.fn(),
					onRemoveTrimRanges: vi.fn(),
					onTranscribe: vi.fn(),
					canTranscribe: true,
					isTranscribing: false,
					onSetWordText: vi.fn(),
					onInsertWord: vi.fn(),
					onRemoveWords: vi.fn(),
				}}
			/>
		</>
	);
}

function mount() {
	return render(
		<I18nProvider>
			<TooltipProvider>
				<Harness />
			</TooltipProvider>
		</I18nProvider>,
	);
}

function cues() {
	const doc = useProjectStore.getState().document!;
	return deriveCaptionCues(doc, getCaptionSettings(doc), getCaptionTranslations(doc));
}

beforeEach(() => {
	vi.spyOn(nativeBridgeClient.aiEdition, "save").mockImplementation(async (document) => ({
		success: true,
		document,
	}));
	vi.spyOn(nativeBridgeClient.cursor, "getRecordingData").mockResolvedValue({
		version: 2,
		provider: "native",
		assets: [],
		samples: [],
	});
	const document = project();
	useProjectStore.setState({
		projectId: document.project.id,
		document,
		status: "ready",
		error: null,
		dirty: false,
	});
});

afterEach(() => {
	cleanup();
	useProjectStore.getState().clear();
	clearHistory();
	vi.restoreAllMocks();
});

describe("captions after leaving their settings", () => {
	it("keeps captions on both clips after closing, reopening, hiding and showing again", async () => {
		const user = userEvent.setup();
		mount();
		await user.click(screen.getByRole("button", { name: "Captions" }));
		await user.click(screen.getByRole("button", { name: "Show captions" }));
		await waitFor(() => expect(cues().map((cue) => cue.text)).toEqual(["first", "later"]));
		await user.click(screen.getByRole("button", { name: "Close" }));
		expect(cues()).toHaveLength(2);
		await user.click(screen.getByRole("button", { name: "Captions" }));
		await user.click(screen.getByRole("button", { name: "Show captions" }));
		await waitFor(() => expect(cues()).toEqual([]));
		await user.click(screen.getByRole("button", { name: "Close" }));
		await user.click(screen.getByRole("button", { name: "Captions" }));
		await user.click(screen.getByRole("button", { name: "Show captions" }));
		await waitFor(() => expect(cues()).toHaveLength(2));
	});

	it("returns to the transcript with one click after selecting another region", async () => {
		const user = userEvent.setup();
		mount();
		await user.click(screen.getByRole("button", { name: "Captions" }));
		await user.click(screen.getByRole("button", { name: "Close" }));
		await user.click(screen.getByRole("button", { name: "Select region" }));
		await user.click(screen.getByRole("button", { name: "Transcript" }));
		expect(screen.getByRole("button", { name: "Captions" })).toBeVisible();
		await user.click(screen.getByRole("button", { name: "Captions" }));
		await user.click(screen.getByRole("button", { name: "Show captions" }));
		await waitFor(() => expect(cues()).toHaveLength(2));
	});

	it("returns to caption settings after selecting an audio track", async () => {
		const user = userEvent.setup();
		mount();
		await user.click(screen.getByRole("button", { name: "Captions" }));
		await user.click(screen.getByRole("button", { name: "Close" }));
		await user.click(screen.getByRole("button", { name: "Select audio" }));
		await user.click(screen.getByRole("button", { name: "Transcript" }));
		await user.click(screen.getByRole("button", { name: "Captions" }));
		expect(screen.getByRole("button", { name: "Show captions" })).toBeEnabled();
	});

	it("can reopen caption settings after collapsing the inspector", async () => {
		const user = userEvent.setup();
		mount();
		await user.click(screen.getByRole("button", { name: "Captions" }));
		await user.click(screen.getByRole("button", { name: "Collapse inspector" }));
		await user.click(screen.getByRole("button", { name: "Transcript" }));
		await user.click(screen.getByRole("button", { name: "Captions" }));
		expect(screen.getByRole("button", { name: "Show captions" })).toBeEnabled();
	});
});
