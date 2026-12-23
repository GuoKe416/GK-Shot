import fs from "node:fs/promises";
import os from "node:os";
import path from "node:path";
import { gunzipSync } from "node:zlib";
import { describe, expect, it, vi } from "vitest";
import { CompositorViewService } from "../native-bridge/services/compositorViewService";
import type { CompositorViewAddon } from "../native/compositor-view/addon";
import { inspectNativeMacCapture } from "./nativeMacCaptureSalvage";

describe("GK recording handoff", () => {
    it("reads video sample duration of a paused Windows take without decoding its media", async () => {
        const dir=await fs.mkdtemp(path.join(os.tmpdir(),"gk-mp4-"));
        try {
            const file=path.join(dir,"Windows pause.mp4");
            const fixture=await fs.readFile(path.join(__dirname,"gk-windows-paused.mp4.gz"));
            await fs.writeFile(file,gunzipSync(fixture));
            const result=await inspectNativeMacCapture(file);
            expect(result.ok).toBe(true);
            if(!result.ok) throw Error(result.reason);
            expect(result.durationSec).toBeCloseTo(3.3676666666666666,5);
            expect(result.validBytes).toBe(result.fileBytes);
            expect(result.videoSamples).toBeGreaterThan(60);
        } finally { await fs.rm(dir,{recursive:true,force:true}); }
    });
    it("probes GPU capability once when the recording window hands over to a new editor", () => {
        const probeBackend=vi.fn(()=>"hardware" as const);
        const service=new CompositorViewService({addon:{probeBackend} as unknown as CompositorViewAddon});
        expect(service.probeBackend()).toBe("hardware");
        expect(service.probeBackend()).toBe("hardware");
        expect(probeBackend).toHaveBeenCalledTimes(1);
    });
    it("can retry a failed capability query", () => {
        const probeBackend=vi.fn().mockImplementationOnce(()=>{throw Error("unavailable");}).mockReturnValue("cpu");
        const service=new CompositorViewService({addon:{probeBackend} as unknown as CompositorViewAddon});
        const warning=vi.spyOn(console,"warn").mockImplementation(()=>{});
        try {
            expect(service.probeBackend()).toBe("none");
            expect(service.probeBackend()).toBe("cpu");
            expect(service.probeBackend()).toBe("cpu");
            expect(probeBackend).toHaveBeenCalledTimes(2);
        } finally { warning.mockRestore(); }
    });
});
