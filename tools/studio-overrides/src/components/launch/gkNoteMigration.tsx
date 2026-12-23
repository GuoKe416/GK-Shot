import { renderToStaticMarkup } from "react-dom/server";
import ReactMarkdown from "react-markdown";
import remarkGfm from "remark-gfm";

/** Keep the old Markdown draft and image store intact; migrate once before Tiptap mounts. */
export async function migrateGkNote() {
	if (localStorage.getItem("notes") || !localStorage.getItem("draft")) return;
	const draft = localStorage.getItem("draft")!;
	const images = new Map<string, string>();
	const ids = [...new Set([...draft.matchAll(/\bimage-[0-9a-f-]+\b/g)].map((m) => m[0]))];
	if (ids.length) {
		const db = await new Promise<IDBDatabase>((resolve, reject) => {
			const r = indexedDB.open("GK-Shot Notes", 1);
			r.onsuccess = () => resolve(r.result);
			r.onerror = () => reject(r.error);
		});
		try {
			for (const id of ids) {
				if (!db.objectStoreNames.contains("images")) break;
				const blob = await new Promise<Blob | undefined>((resolve, reject) => {
					const r = db.transaction("images").objectStore("images").get(id);
					r.onsuccess = () => resolve(r.result);
					r.onerror = () => reject(r.error);
				});
				if (blob)
					images.set(
						id,
						await new Promise<string>((resolve, reject) => {
							const r = new FileReader();
							r.onload = () => resolve(String(r.result));
							r.onerror = () => reject(r.error);
							r.readAsDataURL(blob);
						}),
					);
			}
		} finally {
			db.close();
		}
	}
	const html = renderToStaticMarkup(
		<ReactMarkdown
			remarkPlugins={[remarkGfm]}
			urlTransform={(url) => images.get(url) ?? (/^(https?:|data:|blob:)/.test(url) ? "" : url)}
		>
			{draft}
		</ReactMarkdown>,
	);
	localStorage.setItem("notes", html);
}
