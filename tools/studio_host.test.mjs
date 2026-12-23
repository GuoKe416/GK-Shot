import assert from "node:assert/strict";
import fs from "node:fs";
import vm from "node:vm";
import { test } from "node:test";

// Exercise the real browser fallback used when native CSS drag regions are off.
const source = fs.readFileSync(new URL("../studio-host/service/web.js", import.meta.url), "utf8")
	.replace(/^import .*;\r?\n/, "")
	.replaceAll("export const ", "const ");
function setup() {
	const handlers = new Map(), messages = [];
	vm.runInNewContext(source, {
		window: {
			ipc: { postMessage: (s) => messages.push(JSON.parse(s)) },
			addEventListener: (type, fn) => handlers.set(type, fn),
		},
		GK_ENV: { locale: "zh-CN", os: "10" },
		location: { origin: "https://gk.localhost" },
		document: { documentElement: {} },
		getComputedStyle: (el) => ({ getPropertyValue: () => el.region ?? "" }),
	});
	return { handlers, messages };
}
function element(tagName, parentElement = null, region = "", interactive = false) {
	return { tagName, parentElement, region,
		closest(selector) {
			if (selector === "header") return tagName === "HEADER" ? this : parentElement?.closest(selector);
			return interactive ? this : parentElement?.closest(selector);
		},
	};
}
test("blank titlebar starts one native drag, including its text descendants", () => {
	const { handlers, messages } = setup();
	handlers.get("mousedown")({ button: 0, target: element("SPAN", element("HEADER", null, "drag")) });
	assert.deepEqual(messages, [{ drag: true }]);
});
test("titlebar controls and their SVG paths stay clickable", () => {
	const { handlers, messages } = setup();
	const header = element("HEADER", null, "drag");
	for (const tag of ["BUTTON", "INPUT", "SELECT", "A"]) {
		const target = element("PATH", element("SVG", element(tag, header, "no-drag", true)));
		handlers.get("mousedown")({ button: 0, target });
	}
	assert.equal(messages.length, 0);
});
test("no-drag regions and secondary clicks never move the window", () => {
	const { handlers, messages } = setup();
	handlers.get("mousedown")({ button: 0, target: element("DIV", element("HEADER", null, "drag"), "no-drag") });
	handlers.get("mousedown")({ button: 2, target: element("HEADER", null, "drag") });
	assert.equal(messages.length, 0);
});
test("double-clicking the titlebar toggles maximize through the existing bridge", () => {
	const { handlers, messages } = setup();
	handlers.get("dblclick")({ target: element("HEADER", null, "drag") });
	assert.deepEqual(messages, [{ channel: "gk-window-control", args: ["maximize"] }]);
});
