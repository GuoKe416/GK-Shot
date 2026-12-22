// The WebView2 test driver uses the real recorder in an isolated profile.
process.argv.push("--record");
await import("./studio_smoke.mjs");
