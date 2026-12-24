import path from "node:path";
import fs from "node:fs";
import { createRequire } from "node:module";
import { fileURLToPath } from "node:url";
const root = path.resolve(path.dirname(fileURLToPath(import.meta.url)), ".."),
	source = path.join(root, "target/studio-build/source"),
	here = path.join(root, "studio-host/service");
const require = createRequire(path.join(source, "package.json"));
const esbuild = require("esbuild");
const version = fs.readFileSync(path.join(root, "Cargo.toml"), "utf8")
	.match(/^version = "([^"]+)"$/m)?.[1];
if (!version) throw Error("Missing GK-Shot package version");
const dest = path.resolve(process.argv[2]);
const out = path.join(dest, "service");
fs.mkdirSync(out, { recursive: true });
const host = path.join(here, "desktop.js");
const replace = (text, before, after) => {
	if (!text.includes(before)) throw Error("Missing upstream anchor: " + before);
	return text.replace(before, after);
};
const plugin = {
	name: "gk-native-shell",
	setup(build) {
		build.onLoad({ filter: /electron[\\/]star-prompt\.ts$/ }, (args) => ({
			loader: "ts",
			contents: replace(
				fs.readFileSync(args.path, "utf8"),
				'export const REPO_URL = "https://github.com/getopenscreen/openscreen";',
				'export const REPO_URL = "https://github.com/GuoKe416/GK-Shot";',
			),
		}));
		// The old shell and DPAPI do not share a storage format. Keep pre-upgrade
		// files intact if a provider or MCP server is configured in the new host.
		build.onLoad(
			{ filter: /[\\/](llm-config-store|mcp-settings-store)\.ts$/ },
			(args) => ({
				loader: "ts",
				contents: fs
					.readFileSync(args.path, "utf8")
					.replace('"llm-credentials.enc"', '"llm-credentials.dpapi"')
					.replace('"mcp-token.enc"', '"mcp-token.dpapi"'),
			}),
		);
		build.onLoad({ filter: /electron[\\/]globalShortcut\.ts$/ }, (args) => {
			const s = fs.readFileSync(args.path, "utf8");
			return {
				loader: "ts",
				contents:
					s.slice(0, s.indexOf("let currentAccelerator")) +
					`
  export const isGlobalShortcutAvailable=()=>true;
  export async function registerOpenAppShortcut(binding:ShortcutBinding, fn:()=>void){return globalShortcut.register(bindingToAccelerator(binding),fn)}
  export async function loadAndRegisterGlobalShortcut(fn:()=>void){const saved=await fs.readFile(SHORTCUTS_FILE,'utf8').then(JSON.parse).catch(()=>null);return registerOpenAppShortcut(saved?.openApp??DEFAULT_OPEN_APP_BINDING,fn)}
  export function unregisterAllGlobalShortcuts(){globalShortcut.unregisterAll()}`,
			};
		});
		build.onLoad({ filter: /electron[\\/]main\.ts$/ }, (args) => {
			let s = fs.readFileSync(args.path, "utf8");
			s = replace(
				s,
				'"update-global-shortcut", (_, binding: ShortcutBinding)',
				'"update-global-shortcut", async (_, binding: ShortcutBinding)',
			);
			s = replace(
				s,
				"const success = registerOpenAppShortcut(",
				"const success = await registerOpenAppShortcut(",
			);
			return { loader: "ts", contents: s };
		});
		build.onLoad(
			{ filter: /electron[\\/]mcp[\\/]hidden-video\.ts$/ },
			(args) => {
				let s = fs.readFileSync(args.path, "utf8");
				s = replace(
					s,
					"pathToFileURL(videoPath).href",
					"win.hiddenSource(videoPath)",
				);
				s = replace(
					s,
					"pathToFileURL(gifPath).href",
					"win.hiddenSource(gifPath)",
				);
				s = replace(
					s,
					"await win.loadURL(url);",
					`await win.loadURL("about:blank");`,
				);
				return { loader: "ts", contents: s };
			},
		);
		build.onLoad({ filter: /electron[\\/]cli[\\/]cliMain\.ts$/ }, (args) => ({
			loader: "ts",
			contents: fs
				.readFileSync(args.path, "utf8")
				.replace(
					"executablePath: process.execPath",
					"executablePath: process.env.GK_STUDIO_HOST",
				),
		}));
		build.onLoad({ filter: /electron[\\/]ipc[\\/]handlers\.ts$/ }, (args) => {
			let s = fs.readFileSync(args.path, "utf8");
			s = replace(
				s,
				"const approvedPaths = new Set<string>();",
				`import { allowMedia } from "electron";\nconst approvedPaths = new Set<string>();\nallowMedia((file:string)=>isPathAllowed(file)||path.resolve(file).startsWith(PREVIEW_AUDIO_DIR+path.sep)||path.resolve(file).startsWith(CLICK_SOUND_DIR+path.sep));\nif (process.argv[1] === "export") {const audio = process.argv.indexOf("--audio"); if (audio > 0 && process.argv[audio+1]) approveFilePath(process.argv[audio+1]);}`,
			);
			return { contents: s, loader: "ts" };
		});
		build.onLoad({ filter: /electron[\\/]preload\.ts$/ }, (args) => ({
			contents:
				`import {processInfo as process} from "electron";\n` +
				fs.readFileSync(args.path, "utf8"),
			loader: "ts",
		}));
	},
};
await esbuild.build({
	entryPoints: [path.join(source, "electron/main.ts")],
	bundle: true,
	format: "esm",
	platform: "node",
	target: "node22",
	minify: true,
	define: { __GK_SHOT_VERSION__: JSON.stringify(version) },
	legalComments: "eof",
	outfile: path.join(out, "service.mjs"),
	nodePaths: [path.join(root, "target/studio-build/host-tools/node_modules")],
	alias: { electron: host, "@": path.join(source, "src") },
	external: ["electron-updater"],
	banner: {
		js: `import{createRequire as __gkRequire}from'node:module';const require=__gkRequire(import.meta.url);`,
	},
	plugins: [plugin],
});
await esbuild.build({
	entryPoints: [path.join(source, "electron/preload.ts")],
	bundle: true,
	format: "iife",
	platform: "browser",
	target: "chrome120",
	minify: true,
	outfile: path.join(out, "init.js"),
	alias: { electron: path.join(here, "web.js") },
	plugins: [plugin],
});
fs.copyFileSync(path.join(here, "boot.mjs"), path.join(out, "boot.mjs"));
// Notes reuse the pinned Studio's Vite route and its Tiptap/teleprompter UI.
fs.rmSync(path.join(out, "notes.js"), {force:true});
