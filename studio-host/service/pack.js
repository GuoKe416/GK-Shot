// A small binary envelope avoids encoding full-resolution preview frames as JSON arrays.
export function pack(value) {
	const chunks = [];
	let offset = 0;
	// Buffer.toJSON runs *before* a JSON replacer, allocating millions of JS numbers
	// per preview frame. Extract binary values before calling JSON.stringify.
	function encode(raw) {
		if (raw === null || typeof raw !== "object") return raw;
		if (Array.isArray(raw)) return raw.map(encode);
		if (!(ArrayBuffer.isView(raw) || raw instanceof ArrayBuffer)) {
			if (typeof raw.toJSON === "function") return encode(raw.toJSON());
			const mapped = Object.create(null);
			for (const key of Object.keys(raw)) mapped[key] = encode(raw[key]);
			return mapped;
		}
		const bytes =
			raw instanceof ArrayBuffer
				? new Uint8Array(raw)
				: new Uint8Array(raw.buffer, raw.byteOffset, raw.byteLength);
		const ref = {
			gkBytes: offset,
			size: bytes.length,
			type: raw.constructor.name,
		};
		offset += bytes.length;
		chunks.push(bytes);
		return ref;
	}
	const meta = JSON.stringify(encode(value));
	const json = new TextEncoder().encode(meta);
	const result = new Uint8Array(4 + json.length + offset);
	new DataView(result.buffer).setUint32(0, json.length, true);
	result.set(json, 4);
	offset = 4 + json.length;
	for (const chunk of chunks) {
		result.set(chunk, offset);
		offset += chunk.length;
	}
	return result;
}
export function unpack(data) {
	const end = 4 + new DataView(data.buffer, data.byteOffset).getUint32(0, true);
	return JSON.parse(new TextDecoder().decode(data.subarray(4, end)), (_, v) => {
		if (!Number.isInteger(v?.gkBytes) || !Number.isInteger(v.size)) return v;
		const start = end + v.gkBytes;
		if (start < end || v.size < 0 || start + v.size > data.length)
			throw Error("Invalid media packet");
		const bytes = data.subarray(start, start + v.size);
		if (v.type === "ArrayBuffer")
			return bytes.buffer.slice(
				bytes.byteOffset,
				bytes.byteOffset + bytes.length,
			);
		if (v.type === "Float32Array")
			return new Float32Array(
				bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.length),
			);
		return bytes;
	});
}
