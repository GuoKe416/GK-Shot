// Electron UI smoke test. CDP clicks target this app only; no global mouse/keyboard input.
import { createRequire } from "node:module";
import fs from "node:fs";
import path from "node:path";
import { fileURLToPath } from "node:url";
const root=path.resolve(path.dirname(fileURLToPath(import.meta.url)),"..");
const source=path.join(root,"target/studio-build/source");
const require=createRequire(path.join(source,"package.json"));
const { _electron:electron, expect }=require("@playwright/test");
const output=path.join(root,"target/studio-validation");
fs.mkdirSync(output,{recursive:true});
const executable=process.env.GK_STUDIO_EXE ?? path.join(root,"dist/studio/GK-Shot Studio.exe");
const environment={...process.env,GK_SHOT_STUDIO_DATA_DIR:path.join(output,"profile"),OPENSCREEN_DISABLE_CONTENT_PROTECTION:"1"};
delete environment.ELECTRON_RUN_AS_NODE;
const app=await electron.launch({executablePath:executable,args:["--gk-record"],env:environment,timeout:60000});
const failures=[];
app.process().stderr?.on("data",b=>fs.appendFileSync(path.join(output,"stderr.log"),b));
try {
 const page=await app.firstWindow({timeout:60000});
 page.on("pageerror",e=>failures.push(e.message));
 await page.waitForLoadState("domcontentloaded");
 await expect(page.getByRole("tab",{name:"录制",exact:true})).toHaveAttribute("aria-selected","true",{timeout:60000});
 console.log("PASS recorder opens in recording mode");
 await page.screenshot({path:path.join(output,"recording.png")});
 console.log("BUTTONS",JSON.stringify(await page.getByRole("button").allTextContents()));
 for(const name of ["系统音频","麦克风","摄像头"]){
  const button=page.getByRole("button",{name,exact:true});
  await expect(button).toBeVisible();
  console.log("DEVICE",name,"disabled",await button.isDisabled(),"pressed",await button.getAttribute("aria-pressed"));
 }
 const system=page.getByRole("button",{name:"系统音频",exact:true});
 await system.click();
 await expect(system).toHaveAttribute("aria-pressed","true");
 const prefs=await page.evaluate(()=>window.electronAPI.getRecordingPrefs());
 if(!prefs.systemAudioEnabled)throw Error("System audio toggle not persisted");
 await system.click();
 await expect(system).toHaveAttribute("aria-pressed","false");
 console.log("PASS independent system-audio toggle persists");
 await expect(page.getByTestId("rec-auto-zoom-button")).toHaveAttribute("aria-pressed","true");
 await page.getByRole("tab",{name:"编辑",exact:true}).click();
 await expect(page.getByRole("tab",{name:"编辑",exact:true})).toHaveAttribute("aria-selected","true");
 await page.screenshot({path:path.join(output,"editor.png")});
 const before=await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows().some(w=>w.isMaximized()));
 await page.getByRole("button",{name:"最大化 / 还原",exact:true}).click();
 await expect.poll(()=>app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows().some(w=>w.isMaximized()))).toBe(!before);
 await page.getByRole("button",{name:"最大化 / 还原",exact:true}).click();
 console.log("PASS custom maximize/restore controls");
 const windows=await app.evaluate(({BrowserWindow})=>BrowserWindow.getAllWindows().map(w=>({title:w.getTitle(),frame:w.getNormalBounds()})));
 console.log("WINDOWS",JSON.stringify(windows));
 console.log("ERRORS",JSON.stringify(failures));
 if(failures.length)throw Error(failures.join("\n"));
 fs.writeFileSync(path.join(output,"smoke.json"),JSON.stringify({status:"passed",windows,failures},null,2));
}finally{
 await app.evaluate(({app})=>app.exit(0)).catch(()=>{});
}
