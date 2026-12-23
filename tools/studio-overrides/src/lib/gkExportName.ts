/** A basename only; keep Unicode names while excluding Windows path/device syntax. */
export function exportBasename(value: string, fallback = "GK-Shot") {
	let name = value
		.replace(/\.(mp4|gif)$/i, "")
		.replace(/[<>:"/\\|?*\u0000-\u001f]/g, "_")
		.trim()
		.slice(0, 120)
		.replace(/[. ]+$/g, "");
	if (!name || /^\.+$/.test(name)) name = fallback;
	if (/^(con|prn|aux|nul|com[1-9]|lpt[1-9])(?:\.|$)/i.test(name)) name = `_${name}`;
	return name;
}
