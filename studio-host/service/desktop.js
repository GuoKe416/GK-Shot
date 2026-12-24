import { EventEmitter } from "node:events";
import { execFileSync, spawn } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import os from "node:os";

import { pack, unpack } from "./pack.js";
import jpeg from "jpeg-js";
import { PNG } from "pngjs";
const root = path.dirname(process.env.GK_STUDIO_HOST),
	dist = path.join(root, "dist");
const profile =
	process.env.GK_SHOT_STUDIO_DATA_DIR ??
	path.join(process.env.APPDATA, "GK-Shot Studio");
const dirs = {
	userData: profile,
	appData: process.env.APPDATA,
	temp: os.tmpdir(),
	home: os.homedir(),
	logs: path.join(profile, "logs"),
	sessionData: profile,
	exe: process.env.GK_STUDIO_HOST,
};
for (const k of [
	"desktop",
	"documents",
	"downloads",
	"pictures",
	"videos",
	"music",
])
	dirs[k] = path.join(os.homedir(), k[0].toUpperCase() + k.slice(1));
const channel = globalThis.gkChannel;
const pending = new Map(),
	windows = new Map();
let sequence = 1,
	activeTray,
	focused,
	canRead = () => false;
export function allowMedia(fn) {
	canRead = fn;
}
function send(msg, data) {
	const json = Buffer.from(JSON.stringify(msg));
	const header = Buffer.alloc(8);
	header.writeUInt32LE(json.length);
	header.writeUInt32LE(data?.length ?? 0, 4);
	channel.cork();
	channel.write(header);
	channel.write(json);
	if (data?.length) channel.write(data);
	channel.uncork();
}
function ask(op, opts) {
	return new Promise((resolve, reject) => {
		const id = sequence++;
		pending.set(id, { resolve, reject });
		send({ op, id, ...opts });
	});
}
function preventable() {
	return {
		defaultPrevented: false,
		preventDefault() {
			this.defaultPrevented = true;
		},
	};
}
let closing = false;
export const app = Object.assign(new EventEmitter(), {
	name: "GK-Shot Studio",
	isPackaged: true,
	getAppPath: () => root,
	getName() {
		return this.name;
	},
	setName(n) {
		this.name = n;
	},
	getVersion: () => __GK_SHOT_VERSION__,
	getPath: (k) => dirs[k] ?? profile,
	setPath(k, v) {
		dirs[k] = v;
	},
	setAppLogsPath(v) {
		if (v) dirs.logs = v;
	},
	getLocale: () => process.env.GK_SHOT_LOCALE ?? "zh-CN",
	commandLine: {
		hasSwitch: () => false,
		appendSwitch() {},
		removeSwitch() {},
		getSwitchValue: () => "",
	},
	requestSingleInstanceLock: () => true,
	whenReady: () => Promise.resolve(),
	isReady: () => true,
	exit(code = 0) {
		process.exit(code);
	},
	quit() {
		if (closing) return;
		const ev = preventable();
		this.emit("before-quit", ev);
		if (ev.defaultPrevented) return;
		closing = true;
		this.emit("will-quit", ev);
		setTimeout(() => process.exit(0), 50);
	},
	getGPUFeatureStatus: () => ({ gpu_compositing: "disabled_readback" }),
	setAboutPanelOptions(o) {
		this.about = o;
	},
	showAboutPanel() {
		void dialog.showMessageBox({
			message: this.name,
			detail: "GuoKe · " + this.getVersion(),
		});
	},
});
class Ipc extends EventEmitter {
	handlers = new Map();
	handle(key, fn) {
		if (this.handlers.has(key)) throw Error("Duplicate handler " + key);
		this.handlers.set(key, fn);
	}
	removeHandler(k) {
		this.handlers.delete(k);
	}
}
export const ipcMain = new Ipc();
export const webContents = { fromFrame: (f) => windows.get(f.id)?.webContents };
export const sharedTexture = null;
class Contents extends EventEmitter {
	constructor(win) {
		super();
		this.id = win.id;
		this.owner = win;
		this.loading = true;
		this.ipc = new Ipc();
		this.mainFrame = { id: this.id };
	}
	getURL() {
		return this.owner.url ?? "";
	}
	isLoading() {
		return this.loading;
	}
	isDestroyed() {
		return this.owner.dead;
	}
	send(key, ...args) {
		if (!this.isDestroyed())
			this.owner.script(
				`window.__gkEvent?.(...${JSON.stringify([key, ...args])})`,
			);
	}
	insertCSS(css) {
		this.owner.script(
			`{let st=document.createElement('style');st.textContent=${JSON.stringify(css)};document.head.appendChild(st)}`,
		);
		return Promise.resolve("style");
	}
	setWindowOpenHandler(handler) {
		this.windowOpenHandler = handler;
	}
	executeJavaScript(source) {
		return new Promise((resolve, reject) => {
			const id = sequence++;
			pending.set(id, { resolve, reject });
			this.owner.script(
				`Promise.resolve().then(()=>(${source})).then(result=>ipc.postMessage(JSON.stringify({evalId:${id},result})),e=>ipc.postMessage(JSON.stringify({evalId:${id},error:String(e)})))`,
			);
		});
	}
}
export class BrowserWindow extends EventEmitter {
	static getAllWindows() {
		return [...windows.values()];
	}
	static fromWebContents(w) {
		return w?.owner ?? null;
	}
	static getFocusedWindow() {
		return focused ?? null;
	}
	constructor(opts = {}) {
		super();
		this.id = sequence++;
		this.opts = opts;
		this.webContents = new Contents(this);
		this.dead = false;
		this.visible = opts.show !== false;
		this.top = !!opts.alwaysOnTop;
		this.max = false;
		this.min = false;
		this.handle = 0;
		this.queue = [];
		this.bounds = {
			x: opts.x ?? 0,
			y: opts.y ?? 0,
			width: opts.width ?? 960,
			height: opts.height ?? 640,
		};
		this.normal = this.bounds;
		windows.set(this.id, this);
		app.emit("browser-window-created", {}, this);
	}
	hiddenSource(file) {
		this.hiddenMedia = file;
		return `https://gk.localhost/__media?file=${encodeURIComponent(file)}`;
	}
	loadFile(_, options = {}) {
		return this.open("index.html?" + new URLSearchParams(options.query ?? {}));
	}
	loadURL(url) {
		if (url === "about:blank") return this.open("blank.html");
		throw Error("External window navigation is not allowed");
	}
	open(route) {
		this.url = "https://gk.localhost/" + route;
		this.webContents.mainFrame.url = this.url;
		send({
			op: "create",
			id: this.id,
			opts: this.opts,
			system: os.release(),
			route,
		});
		for (const msg of this.queue) send(msg);
		this.queue = null;
		if (this.visible) this.show();
		return new Promise((ok) => this.webContents.once("did-finish-load", ok));
	}
	do(op, value, extra = {}) {
		if (this.dead) return;
		const msg = { op, id: this.id, value, ...extra };
		if (this.queue) this.queue.push(msg);
		else send(msg);
	}
	script(js) {
		this.do("script", null, { js });
	}
	getNativeWindowHandle() {
		let b = Buffer.alloc(8);
		b.writeBigUInt64LE(BigInt(this.handle));
		return b;
	}
	getMediaSourceId() {
		return `window:${this.handle}:0`;
	}
	show() {
		this.visible = true;
		this.do("visible", true, { focus: true });
		this.emit("show");
	}
	showInactive() {
		this.visible = true;
		this.do("visible", true, { focus: false });
		this.emit("show");
	}
	hide() {
		this.visible = false;
		this.do("visible", false);
		this.emit("hide");
	}
	focus() {
		this.do("focus");
	}
	isFocused() {
		return focused === this;
	}
	isDestroyed() {
		return this.dead;
	}
	isVisible() {
		return this.visible && !this.dead;
	}
	isMaximized() {
		return this.max;
	}
	isMinimized() {
		return this.min;
	}
	isFullScreen() {
		return false;
	}
	isAlwaysOnTop() {
		return this.top;
	}
	maximize() {
		this.max = true;
		this.do("maximize", true);
		this.emit("maximize");
	}
	unmaximize() {
		this.max = false;
		this.do("maximize", false);
		this.emit("unmaximize");
	}
	minimize() {
		this.min = true;
		this.do("minimize", true);
		this.emit("minimize");
	}
	restore() {
		this.min = false;
		this.do("minimize", false);
		this.emit("restore");
	}
	getBounds() {
		return this.bounds;
	}
	getNormalBounds() {
		return this.normal;
	}
	getPosition() {
		return [this.bounds.x, this.bounds.y];
	}
	getContentSize() {
		return [this.bounds.width, this.bounds.height];
	}
	getSize() {
		return this.getContentSize();
	}
	setBounds(b) {
		this.bounds = { ...this.bounds, ...b };
		this.do("bounds", null, { bounds: this.bounds });
	}
	setSize(width, height) {
		this.setBounds({ width, height });
	}
	setPosition(x, y) {
		this.setBounds({ x, y });
	}
	setResizable(v) {
		this.do("resizable", v);
	}
	setAlwaysOnTop(v) {
		this.top = v;
		this.do("top", v);
	}
	setContentProtection(v) {
		this.do("protect", v);
	}
	setIgnoreMouseEvents(v) {
		this.do("ignore", v);
	}
	setAutoHideMenuBar() {}
	setTitleBarOverlay() {}
	close() {
		if (this.dead) return;
		let e = preventable();
		this.emit("close", e);
		if (!e.defaultPrevented) this.destroy();
	}
	destroy() {
		if (this.dead) return;
		this.do("destroy");
		this.dead = true;
		windows.delete(this.id);
		this.webContents.emit("destroyed");
		if (focused === this) focused = null;
		setImmediate(() => {
			this.emit("closed");
			if (!windows.size) app.emit("window-all-closed");
		});
	}
}
let displays = JSON.parse(process.env.GK_DISPLAYS),
	cursor = { x: 0, y: 0 };
function nearest(p, units = "bounds") {
	const dist = (m) => {
		const b = m[units];
		return Math.hypot(
			Math.max(b.x - p.x, 0, p.x - b.x - b.width + 1),
			Math.max(b.y - p.y, 0, p.y - b.y - b.height + 1),
		);
	};
	return [...displays].sort((a, b) => dist(a) - dist(b))[0];
}
export const screen = Object.assign(new EventEmitter(), {
	getAllDisplays: () => displays,
	getPrimaryDisplay: () => displays[0],
	getDisplayNearestPoint: (p) => nearest(p),
	getDisplayMatching: (b) =>
		nearest({ x: b.x + b.width / 2, y: b.y + b.height / 2 }),
	getCursorScreenPoint: () => cursor,
	screenToDipPoint(p) {
		const d = nearest(p, "physical"),
			a = d.physical;
		return {
			x: d.bounds.x + Math.round((p.x - a.x) / d.scaleFactor),
			y: d.bounds.y + Math.round((p.y - a.y) / d.scaleFactor),
		};
	},
	dipToScreenRect(_, r) {
		const d = nearest(r);
		const s = d.scaleFactor;
		return {
			x: d.physical.x + Math.round((r.x - d.bounds.x) * s),
			y: d.physical.y + Math.round((r.y - d.bounds.y) * s),
			width: Math.round(r.width * s),
			height: Math.round(r.height * s),
		};
	},
});
export const desktopCapturer = {
	async getSources(o) {
		const rows = await ask("sources", { options: o });
		return rows.map((s) => ({
			...s,
			thumbnail: s.thumbnail ? { toDataURL: () => s.thumbnail } : null,
			appIcon: null,
		}));
	},
};
export const dialog = Object.fromEntries(
	["Open", "Save", "Message"].map((n) => [
		"show" + n + (n === "Message" ? "Box" : "Dialog"),
		(...args) => ask("dialog", { type: n.toLowerCase(), options: args.at(-1) }),
	]),
);
export const clipboard = {
	writeText: (text) => send({ op: "clipboard", text }),
};
export const powerSaveBlocker = {
	start() {
		send({ op: "inhibit", value: true });
		return 1;
	},
	stop() {
		send({ op: "inhibit", value: false });
	},
};
export const Menu = {
	buildFromTemplate: (items) => ({ items }),
	setApplicationMenu(menu) {
		this.menu = menu;
	},
};
export class Tray extends EventEmitter {
	constructor(image) {
		super();
		activeTray = this;
		this.image = image;
	}
	setImage(v) {
		this.image = v;
	}
	setToolTip(t) {
		this.tip = t;
	}
	setContextMenu(m) {
		this.menu = m;
		send({
			op: "tray",
			tip: this.tip,
			items: m.items.map((i) => i.label ?? null),
		});
	}
	destroy() {
		activeTray = null;
	}
}
export const net = { fetch: (...args) => fetch(...args) };
export const session = {
	defaultSession: {
		setPermissionRequestHandler(fn) {
			this.request = fn;
		},
		setPermissionCheckHandler(fn) {
			this.check = fn;
		},
		setDisplayMediaRequestHandler(fn) {
			this.display = fn;
		},
	},
};
export const systemPreferences = {
	getMediaAccessStatus: () => "not-determined",
	askForMediaAccess: async () => false,
};
export const safeStorage = {
	isEncryptionAvailable: () => true,
	encryptString: (s) =>
		execFileSync(process.env.GK_STUDIO_HOST, ["--protect"], {
			input: Buffer.from(s),
			windowsHide: true,
		}),
	decryptString: (b) =>
		execFileSync(process.env.GK_STUDIO_HOST, ["--unprotect"], {
			input: b,
			windowsHide: true,
		}).toString("utf8"),
};
function open(args) {
	return new Promise((resolve, reject) => {
		const p = spawn("explorer.exe", args, {
			windowsHide: true,
			stdio: "ignore",
		});
		p.once("error", reject);
		p.once("spawn", () => {
			p.unref();
			resolve("");
		});
	});
}
export const shell = {
	openExternal: (url) => {
		if (!/^(https?:\/\/|mailto:)/i.test(url)) throw Error("Invalid URL");
		return open([url]);
	},
	showItemInFolder: (file) => ask("reveal", { file }),
	openPath: (file) => open([file]),
	trashItem: (file) => ask("trash", { file }),
};
let hotkey;
export const globalShortcut = {
	async register(key, callback) {
		const ok = await ask("hotkey", { key });
		if (ok) hotkey = callback;
		return ok;
	},
	unregisterAll() {
		hotkey = null;
	},
};
const swap = (b) => {
	const x = Buffer.from(b);
	for (let i = 0; i < x.length; i += 4) {
		const tmp = x[i];
		x[i] = x[i + 2];
		x[i + 2] = tmp;
	}
	return x;
};
function bitmap({ data, width, height }) {
	return {
		isEmpty: () => !width || !height,
		getSize: () => ({ width, height }),
		toBitmap: () => swap(data),
		toJPEG: (quality) => jpeg.encode({ data, width, height }, quality).data,
		toDataURL: () =>
			`data:image/png;base64,${PNG.sync.write({ data, width, height }).toString("base64")}`,
		resize({
			width: w,
			height: h = Math.max(1, Math.round((height * w) / width)),
		}) {
			return this.sample(0, 0, width, height, w, h);
		},
		crop(r) {
			return this.sample(r.x, r.y, r.width, r.height, r.width, r.height);
		},
		sample(x, y, sw, sh, w, h) {
			const b = Buffer.alloc(w * h * 4);
			for (let i = 0; i < h; i++)
				for (let j = 0; j < w; j++) {
					const p =
						((y + Math.floor((i * sh) / h)) * width +
							x +
							Math.floor((j * sw) / w)) *
						4;
					b.writeUInt32LE(data.readUInt32LE(p), (i * w + j) * 4);
				}
			return bitmap({ data: b, width: w, height: h });
		},
	};
}
export const nativeImage = {
	createFromBitmap: (b, d) => bitmap({ ...d, data: swap(b) }),
	createFromBuffer: (b) =>
		bitmap(b[0] === 137 ? PNG.sync.read(b) : jpeg.decode(b)),
	createFromPath(file) {
		return this.createFromBuffer(fs.readFileSync(file));
	},
};
const types = {
	".html": "text/html; charset=utf-8",
	".css": "text/css",
	".js": "application/javascript",
	".mjs": "application/javascript",
	".svg": "image/svg+xml",
	".png": "image/png",
	".jpg": "image/jpeg",
	".jpeg": "image/jpeg",
	".gif": "image/gif",
	".ico": "image/x-icon",
	".webp": "image/webp",
	".woff2": "font/woff2",
	".ttf": "font/ttf",
	".otf": "font/otf",
	".json": "application/json",
	".wasm": "application/wasm",
	".mp4": "video/mp4",
	".m4v": "video/mp4",
	".webm": "video/webm",
	".wav": "audio/wav",
	".mp3": "audio/mpeg",
	".m4a": "audio/mp4",
	".aac": "audio/aac",
	".mov": "video/quicktime",
	".ogg": "audio/ogg",
	".flac": "audio/flac",
	".mkv": "video/x-matroska",
	".avi": "video/x-msvideo",
	".ts": "video/mp2t",
	".flv": "video/x-flv",
	".wmv": "video/x-ms-wmv",
	".opus": "audio/ogg",
	".oga": "audio/ogg",
};
function ipcEvent(w) {
	return {
		sender: w.webContents,
		senderFrame: w.webContents.mainFrame,
		reply: (...a) => w.webContents.send(...a),
	};
}
async function resource(m, body) {
	const reply = (status, data = Buffer.alloc(0), headers = {}) =>
		send(
			{
				reply: m.request,
				status,
				headers: {
					"Cache-Control": "no-store",
					"Content-Length": String(data.length),
					...headers,
				},
			},
			data,
		);
	try {
		const w = windows.get(m.id);
		if (!w) return reply(410);
		const url = new URL(m.url, "https://gk.localhost/");
		const route = url.pathname;
		if (route === "/__invoke" && m.method === "POST") {
			const [key, ...args] = unpack(body);
			const started = performance.now();
			const fn =
				w.webContents.ipc.handlers.get(key) ?? ipcMain.handlers.get(key);
			try {
				if (!fn) throw Error(`Unsupported Studio command: ${key}`);
				const result = await fn(ipcEvent(w), ...args);
				return reply(200, pack({ value: result }), {
					"Content-Type": "application/octet-stream",
				});
			} catch (e) {
				console.error("Studio request failed:", key, e.message);
				return reply(200, pack({ error: e.message }), {
					"Content-Type": "application/octet-stream",
				});
			} finally {
				const elapsed = performance.now()-started;
				if(process.env.GK_SHOT_STUDIO_TRACE === "1" && elapsed>100)
					console.error("[Studio timing]",key,args[0]?.action ?? "",Math.round(elapsed)+"ms");
			}
		}
		if (m.method !== "GET" && m.method !== "HEAD") return reply(405);
		if (route === "/blank.html")
			return reply(200, Buffer.from("<!doctype html><body></body>"), {
				"Content-Type": "text/html",
			});
		const media = route === "/__media";
		let file;
		if (media) {
			file = url.searchParams.get("file");
			if (
				!file ||
				!path.isAbsolute(file) ||
				(!canRead(file) && file !== w.hiddenMedia) ||
				!/^\.(mp4|mov|m4v|webm|mkv|avi|wmv|flv|ts|mp3|m4a|aac|wav|ogg|oga|opus|flac|png|jpg|jpeg|gif|webp)$/i.test(
					path.extname(file),
				)
			)
				return reply(403);
		} else {
			const leaf = decodeURIComponent(route.slice(1));
			if (
				!leaf ||
				leaf.includes("..") ||
				leaf.includes("\\") ||
				leaf.includes(":")
			)
				return reply(403);
			file = path.resolve(dist, leaf);
			if (!file.startsWith(dist + path.sep)) return reply(403);
		}
		const stat = await fs.promises.stat(file);
		if (!stat.isFile()) return reply(404);
		const headers = {
			// Vite hashes these filenames; other routes (especially media and IPC)
			// stay private/no-store. Reopening the editor can reuse its JS/fonts.
			...(route.startsWith("/assets/") ? {"Cache-Control":"private, max-age=31536000, immutable"} : {}),
			"Content-Type":
				types[path.extname(file).toLowerCase()] ?? "application/octet-stream",
			"Accept-Ranges": "bytes",
			"X-Content-Type-Options": "nosniff",
		};
		if (route === "/index.html")
			headers["Content-Security-Policy"] =
				"default-src 'self'; script-src 'self' 'unsafe-inline' 'wasm-unsafe-eval'; style-src 'self' 'unsafe-inline'; img-src 'self' data: blob:; font-src 'self' data: blob:; media-src 'self' blob: data:; worker-src 'self' blob:; connect-src 'self' blob: data:; frame-src 'none'; object-src 'none'; base-uri 'none'";
		let start = 0,
			end = stat.size - 1,
			status = 200;
		if (m.range) {
			const range = /^bytes=(\d*)-(\d*)$/.exec(m.range);
			if (!range) return reply(416);
			if (range[1]) {
				start = Number(range[1]);
				if (range[2]) end = Math.min(Number(range[2]), end);
			} else start = Math.max(0, stat.size - Number(range[2]));
			if (start > end)
				return reply(416, undefined, {
					"Content-Range": `bytes */${stat.size}`,
				});
			end = Math.min(end, start + 4 * 1024 * 1024 - 1);
			status = 206;
			headers["Content-Range"] = `bytes ${start}-${end}/${stat.size}`;
		}
		headers["Content-Length"] = String(end - start + 1);
		if (m.method === "HEAD") return reply(status, undefined, headers);
		if (end - start >= 512 * 1024 * 1024) return reply(413);
		const fd = await fs.promises.open(file, "r");
		try {
			const buf = Buffer.allocUnsafe(end - start + 1);
			let pos = 0;
			while (pos < buf.length) {
				const { bytesRead } = await fd.read(
					buf,
					pos,
					buf.length - pos,
					start + pos,
				);
				if (!bytesRead) throw Error("Unexpected end of media");
				pos += bytesRead;
			}
			return reply(status, buf, headers);
		} finally {
			await fd.close();
		}
	} catch (e) {
		if (e.code !== "ENOENT") console.warn("[studio resource]", e.message);
		reply(e.code === "ENOENT" ? 404 : 500);
	}
}
function handle(m, body) {
	const w = windows.get(m.id);
	switch (m.op) {
		case "resource":
			void resource(m, body);
			break;
		case "answer": {
			const q = pending.get(m.id);
			pending.delete(m.id);
			if (m.error) q?.reject(Error(m.error));
			else q?.resolve(m.result);
			break;
		}
		case "activation":
			app.emit("second-instance", {}, m.args, process.cwd());
			break;
		case "handle":
			if (w) w.handle = m.hwnd;
			break;
		case "focus":
			if (w) {
				if (m.value) focused = w;
				else if (focused === w) focused = null;
				w.emit(m.value ? "focus" : "blur");
			}
			break;
		case "bounds":
			if (w) {
				let p = screen.screenToDipPoint(m);
				w.bounds = { ...p, width: m.width, height: m.height };
				w.max = m.maximized;
				if (!w.max) w.normal = w.bounds;
				w.emit("resized");
				w.emit("moved");
			}
			break;
		case "close":
			w?.close();
			break;
		case "loaded":
			if (w) {
				w.webContents.loading = false;
				w.webContents.emit("dom-ready");
				w.webContents.emit("did-finish-load");
				w.emit("ready-to-show");
			}
			break;
		case "displays":
			displays = m.data;
			screen.emit("display-metrics-changed");
			break;
		case "cursor":
			cursor = screen.screenToDipPoint(m);
			break;
		case "tray":
			if (m.item === "click") activeTray?.emit("click");
			else {
				let item = activeTray?.menu.items[Number(m.item)];
				item?.click?.(item);
			}
			break;
		case "hotkey":
			hotkey?.();
			break;
		case "drop":
			w?.webContents.send("gk-files", m.paths);
			break;
		case "web":
			if (w) {
				const v = m.data;
				if (v.log) {
					console.error("[Studio UI]", v.log);
					return;
				}
				if (v.drag) {
					send({ op: "drag", id: m.id });
					return;
				}
				if (v.evalId) {
					handle({
						op: "answer",
						id: v.evalId,
						result: v.result,
						error: v.error,
					});
					return;
				}
				if (typeof v.channel === "string" && Array.isArray(v.args)) {
					const ev = ipcEvent(w);
					w.webContents.ipc.emit(v.channel, ev, ...v.args);
					ipcMain.emit(v.channel, ev, ...v.args);
				}
			}
			break;
		case "fatal":
			console.error("Studio host failed", m.error);
			process.exit(1);
	}
}
// The only client is the Rust parent. A fixed header followed by JSON and optional bytes.
let buf = Buffer.alloc(0),
	frame,
	used = 0;
channel.on("data", (chunk) => {
	let off = 0;
	while (off < chunk.length) {
		if (!frame) {
			let len = Math.min(chunk.length - off, 8 - buf.length);
			buf = Buffer.concat([buf, chunk.subarray(off, off + len)]);
			off += len;
			if (buf.length < 8) break;
			let a = buf.readUInt32LE(),
				b = buf.readUInt32LE(4);
			if (a > 32 * 1024 * 1024 || b > 512 * 1024 * 1024)
				throw Error("Oversize Studio packet");
			frame = { a, bytes: Buffer.allocUnsafe(a + b) };
			buf = Buffer.alloc(0);
			used = 0;
		}
		const n = Math.min(chunk.length - off, frame.bytes.length - used);
		chunk.copy(frame.bytes, used, off, off + n);
		off += n;
		used += n;
		if (used === frame.bytes.length) {
			const { bytes, a } = frame;
			frame = null;
			try {
				handle(JSON.parse(bytes.subarray(0, a).toString()), bytes.subarray(a));
			} catch (e) {
				console.error("Studio event", e);
			}
		}
	}
});
