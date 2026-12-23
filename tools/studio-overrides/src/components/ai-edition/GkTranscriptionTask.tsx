import { useState } from "react";
import { useAssetTranscriptions } from "@/lib/ai-edition/store/transcriptionStore";
import { firstBusyView, progressFraction } from "@/lib/ai-edition/transcription/status";
import { TranscriptionStatusDot, useTranscriptionLabel } from "./TranscriptionStatus";

/** Stays mounted with the shell: dismissing the details never cancels the transcription. */
export function GkTranscriptionTask() {
	const views = useAssetTranscriptions();
	const label = useTranscriptionLabel();
	const [expanded, setExpanded] = useState(false);
	const busy = Object.values(views).filter((v) => v.status === "running" || v.status === "queued");
	const current = firstBusyView(busy);
	const en = window.electronAPI?.gkLocale === "en";
	if (!current) return null;
	const fraction =
		current.phase === "loading-model" && (current.totalBytes ?? 0) > 0
			? (current.downloadedBytes ?? 0) / current.totalBytes!
			: progressFraction(current.progress);
	const text =
		current.phase === "extracting-audio"
			? en
				? "Extracting audio…"
				: "正在提取音频…"
			: label(current);
	return (
		<div style={{ position: "relative", marginLeft: "auto", fontSize: 12 }}>
			<button
				type="button"
				onClick={() => setExpanded(!expanded)}
				aria-expanded={expanded}
				title={
					en
						? "Transcribing in background. Continue editing or minimize the window."
						: "转录正在后台执行，可继续剪辑或最小化窗口"
				}
				style={{
					display: "flex",
					alignItems: "center",
					gap: 7,
					border: 0,
					borderRadius: 8,
					padding: "6px 10px",
					color: "var(--fg)",
					background: "var(--surface-2)",
					cursor: "pointer",
				}}
			>
				<TranscriptionStatusDot view={current} />
				<span>{text}</span>
				{busy.length > 1 && <span>+{busy.length - 1}</span>}
			</button>
			{expanded && (
				<div
					role="status"
					style={{
						position: "absolute",
						right: 0,
						top: 36,
						width: 280,
						padding: 14,
						borderRadius: 12,
						zIndex: 500,
						background: "var(--surface)",
						border: "1px solid var(--border)",
						boxShadow: "0 8px 28px #0003",
					}}
				>
					<div style={{ marginBottom: 10 }}>{text}</div>
					{fraction !== null && (
						<progress
							aria-label={en ? "Transcription progress" : "转录进度"}
							max={1}
							value={Math.max(0, Math.min(1, fraction))}
							style={{ width: "100%", accentColor: "var(--brand)" }}
						/>
					)}
					<p style={{ color: "var(--muted)", margin: "10px 0" }}>
						{en
							? "Runs in the background while you edit. Keep the editor open."
							: "后台处理中，可继续剪辑或最小化。请保持编辑器运行。"}
					</p>
					<button
						type="button"
						onClick={() => setExpanded(false)}
						style={{
							border: 0,
							background: "var(--brand)",
							color: "white",
							padding: "6px 10px",
							borderRadius: 6,
						}}
					>
						{en ? "Continue in background" : "后台执行"}
					</button>
				</div>
			)}
		</div>
	);
}
