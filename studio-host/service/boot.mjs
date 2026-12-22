// The dedicated JS service keeps the existing project, compositor and transcription engines.
// Only the Rust host owns native windows and user input. No HTTP server is exposed.
import { createConnection } from "node:net";
import { once } from "node:events";
import { fileURLToPath } from "node:url";
import path from "node:path";
import os from "node:os";
const parent = createConnection({
	host: "127.0.0.1",
	port: Number(process.env.GK_STUDIO_PORT),
});
await once(parent, "connect");
parent.setNoDelay(true);
parent.write(process.env.GK_STUDIO_HANDSHAKE);
delete process.env.GK_STUDIO_PORT;
delete process.env.GK_STUDIO_HANDSHAKE;
const root = path.dirname(path.dirname(fileURLToPath(import.meta.url)));
process.resourcesPath = path.join(root, "resources");
process.getSystemVersion = () => os.release();
process.argv.splice(0, 2, process.env.GK_STUDIO_HOST);
process.env.OPENSCREEN_PREVIEW_READBACK = "1";
process.env.VITE_PUBLIC = path.join(root, "dist");
delete process.env.VITE_DEV_SERVER_URL;
process.env.PATH =
	path.join(process.resourcesPath, "electron/native/bin/win32-x64") +
	path.delimiter +
	process.env.PATH;
globalThis.gkChannel = parent;
parent.on("close", () => process.exit(0));
try {
	await import("./service.mjs");
} catch (e) {
	console.error(e);
	process.exit(1);
}
