import { Node, mergeAttributes } from "@tiptap/core";
import { Plugin } from "@tiptap/pm/state";
import { GripHorizontal, Minus, PinOff } from "lucide-react";
import { useState } from "react";

function post(action: string) {
	(window as Window & { ipc?: { postMessage: (s: string) => void } }).ipc?.postMessage(action);
}
export const GkNoteImage = Node.create({
	name: "image",
	group: "block",
	atom: true,
	draggable: true,
	addAttributes: () => ({ src: { default: null }, alt: { default: "" } }),
	parseHTML: () => [{ tag: "img[src]" }],
	renderHTML: ({ HTMLAttributes }) => ["img", mergeAttributes(HTMLAttributes)],
	addProseMirrorPlugins() {
		const editor = this.editor;
		return [
			new Plugin({
				props: {
					handlePaste: (_view, event) => {
						const files = Array.from(event.clipboardData?.files ?? []).filter((f) =>
							/^image\/(png|jpeg|webp|gif)$/.test(f.type),
						);
						if (!files.length) return false;
						event.preventDefault();
						for (const file of files) {
							const reader = new FileReader();
							reader.onload = () => {
								if (!editor.isDestroyed)
									editor
										.chain()
										.focus()
										.insertContent({ type: "image", attrs: { src: reader.result, alt: file.name } })
										.run();
							};
							reader.readAsDataURL(file);
						}
						return true;
					},
				},
			}),
		];
	},
});
export function GkNotesChrome() {
	const en = window.electronAPI?.gkLocale === "en";
	const [opacity, setOpacity] = useState(() =>
		Math.max(20, Math.min(100, Number(localStorage.getItem("gk-note-opacity")) || 100)),
	);
	const [draft, setDraft] = useState(String(opacity));
	const update = (v: number) => {
		const value = Math.round(Math.max(20, Math.min(100, Number.isFinite(v) ? v : opacity)));
		setOpacity(value);
		setDraft(String(value));
		localStorage.setItem("gk-note-opacity", String(value));
		post(`opacity:${value}`);
	};
	return (
		<header className="gk-note-chrome">
			<span
				className="gk-note-drag"
				onPointerDown={(e) => {
					if (e.button === 0) post("drag");
				}}
			>
				<GripHorizontal size={15} />
				<span>{en ? "Recording notes" : "录屏笔记"}</span>
			</span>
			<label title={en ? "Window opacity" : "窗口透明度"} className="gk-note-alpha">
				<input
					aria-label={en ? "Window opacity" : "窗口透明度"}
					type="range"
					min="20"
					max="100"
					value={opacity}
					onChange={(e) => update(Number(e.target.value))}
				/>
				<input
					aria-label={en ? "Window opacity (%)" : "窗口透明度 (%)"}
					type="number"
					min="20"
					max="100"
					value={draft}
					onChange={(e) => setDraft(e.target.value)}
					onBlur={() => update(draft.trim() ? Number(draft) : opacity)}
					onKeyDown={(e) => {
						if (e.key === "Enter") e.currentTarget.blur();
					}}
				/>
				<span>%</span>
			</label>
			<button type="button" title={en ? "Minimize" : "最小化"} onClick={() => post("minimize")}>
				<Minus size={14} />
			</button>
			<button type="button" title={en ? "Remove pin" : "移除钉住"} onClick={() => post("close")}>
				<PinOff size={14} />
			</button>
		</header>
	);
}
