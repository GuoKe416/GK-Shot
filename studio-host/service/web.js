import { pack, unpack } from "./pack.js";
const listeners = new Map();
const dropPaths = new Map();
const host = (data) => window.ipc.postMessage(JSON.stringify(data));
export const processInfo = {
	platform: "win32",
	argv: [
		"--asset-base-url=" + location.origin + "/",
		"--gk-locale=" + GK_ENV.locale,
	],
	getSystemVersion: () => GK_ENV.os,
};
export const contextBridge = {
	exposeInMainWorld(name, value) {
		Object.defineProperty(window, name, { value: Object.freeze(value) });
	},
};
export const sharedTexture = null;
export const webUtils = {
	getPathForFile(file) {
		return dropPaths.get(file.name) || "";
	},
};
export const ipcRenderer = {
	async invoke(channel, ...args) {
		const res = await fetch("/__invoke", {
			method: "POST",
			body: pack([channel, ...args]),
		});
		if (!res.ok) throw Error(await res.text());
		const { error, value } = unpack(new Uint8Array(await res.arrayBuffer()));
		if (error) throw Error(error);
		return value;
	},
	send(channel, ...args) {
		host({ channel, args });
	},
	on(key, listener) {
		const set = listeners.get(key) ?? new Set();
		set.add(listener);
		listeners.set(key, set);
		return this;
	},
	once(key, listener) {
		const cb = (...args) => {
			this.removeListener(key, cb);
			listener(...args);
		};
		return this.on(key, cb);
	},
	removeListener(key, listener) {
		listeners.get(key)?.delete(listener);
		return this;
	},
	off(key, listener) {
		return this.removeListener(key, listener);
	},
	removeAllListeners(key) {
		listeners.delete(key);
	},
};
window.__gkEvent = (key, ...args) => {
	if (key === "gk-files") {
		dropPaths.clear();
		for (const file of args[0]) dropPaths.set(file.split(/[\\/]/).pop(), file);
		return;
	}
	for (const l of [...(listeners.get(key) ?? [])]) l({}, ...args);
};
window.addEventListener("error", (e) =>
	host({ log: e.message + " " + e.filename + ":" + e.lineno }),
);
window.addEventListener("unhandledrejection", (e) =>
	host({ log: String(e.reason?.stack ?? e.reason).slice(0, 1400) }),
);
window.addEventListener("mousedown", (e) => {
	if (
		e.button !== 0 ||
		e.target.closest(
			"button,input,textarea,a,[role=button],[role=tab],select,[contenteditable=true]",
		)
	)
		return;
	for (
		let n = e.target;
		n && n !== document.documentElement;
		n = n.parentElement
	) {
		const mode = getComputedStyle(n).getPropertyValue("-webkit-app-region");
		if (mode === "no-drag") return;
		if (mode === "drag" || n.tagName === "HEADER") {
			host({ drag: true });
			break;
		}
	}
});
window.addEventListener("dblclick", (e) => {
	if (
		e.target.closest("header") &&
		!e.target.closest("button,input,a,[role=tab]")
	)
		ipcRenderer.send("gk-window-control", "maximize");
});

// Keep the native File menu accelerators even with a frameless WebView window.
window.addEventListener("keydown", (event) => {
	if (!(event.ctrlKey && !event.altKey && !event.metaKey)) return;
	const key = event.key.toLowerCase();
	if (
		key === "s" &&
		event.shiftKey &&
		!document.querySelector('[aria-modal="true"]')
	) {
		event.preventDefault();
		window.__gkEvent(
			event.shiftKey ? "menu-save-project-as" : "menu-save-project",
		);
	}
});
