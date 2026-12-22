import { test } from "node:test";
import assert from "node:assert/strict";
import { pack, unpack } from "./pack.js";

test("preview frame, float peaks, and exact byte ranges cross the Studio bridge", () => {
	const source = Buffer.from([9, 1, 2, 3, 4, 8]);
	const frame = source.subarray(1, 5);
	frame.toJSON = () => {
		throw new Error("Preview frames must never be expanded to JSON arrays");
	};
	const data = {
		frame,
		id: 4,
		views: [new Float32Array([0.25, -1.5]), new Uint8Array([63, 42]).buffer],
		name: "云岭",
		empty: null,
	};
	const restored = unpack(pack(data));
	assert.deepEqual(Array.from(restored.frame), [1, 2, 3, 4]);
	assert.deepEqual(restored.views, data.views);
	assert.equal(restored.name, data.name);
	assert.equal(restored.empty, null);
});
test("truncated frame data is rejected", () => {
	const bytes = pack({ data: new Uint8Array(10) });
	assert.throws(
		() => unpack(bytes.subarray(0, bytes.length - 1)),
		/Invalid media packet/,
	);
});
