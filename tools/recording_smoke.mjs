// Real capture of our own fixture only. Controls use the app's command-line bridge.
import { createRequire } from "node:module";
import { spawn } from "node:child_process";
import { once } from "node:events";
import fs from "node:fs/promises";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { setTimeout as delay } from "node:timers/promises";
const root=path.resolve(path.dirname(fileURLToPath(import.meta.url)),"..");
const require=createRequire(path.join(root,"target/studio-build/source/package.json"));
const {_electron:electron,expect}=require("@playwright/test");
const output=path.join(root,"target/recording-validation",String(Date.now()));
const profile=path.join(output,"profile");
await fs.mkdir(profile,{recursive:true});
const executable=process.env.GK_STUDIO_EXE??path.join(root,"dist/studio/GK-Shot Studio.exe");
const env={...process.env,GK_SHOT_STUDIO_DATA_DIR:profile,GK_SHOT_LOCALE:"zh-CN",OPENSCREEN_DISABLE_CONTENT_PROTECTION:"1"};
delete env.ELECTRON_RUN_AS_NODE;
const failures=[];
let app,fixture;
function launchCommand(args){
 const child=spawn(executable,args,{env,stdio:"ignore",windowsHide:true});
 return once(child,"exit").then(([code])=>{if(code!==0)throw Error(`Command exited ${code}`);});
}
async function currentPage(kind){
 let page;
 await expect.poll(()=>{
  page=app.windows().find(p=>!p.isClosed()&&(kind==="editor"?p.url().includes("windowType=editor"):p.url().includes("windowType=screen")));
  return Boolean(page);
 },{timeout:60000}).toBe(true);
 return page;
}
async function launch(args){
 app=await electron.launch({executablePath:executable,args,env,timeout:60000});
 app.on("window",p=>p.on("pageerror",e=>failures.push(e.message)));
 app.process().stderr?.on("data",b=>fs.appendFile(path.join(output,"stderr.log"),b).catch(()=>{}));
 return app;
}
async function projectFiles(){
 return (await fs.readdir(path.join(profile,"projects")).catch(()=>[])).filter(n=>n.endsWith(".openscreen"));
}
try{
 await launchCommand(["--gk-pause-recording"]);
 console.log("PASS pause while idle exits without opening a window");
 await launch(["--gk-record"]);
 let page=await currentPage("editor");
 await expect(page.getByRole("tab",{name:"录制",exact:true})).toHaveAttribute("aria-selected","true",{timeout:60000});
 await page.evaluate(()=>window.electronAPI.setRecordingPrefs({micEnabled:false,camEnabled:false,systemAudioEnabled:false}));
 fixture=spawn("powershell.exe",["-NoProfile","-ExecutionPolicy","Bypass","-File",path.join(root,"tools/fixtures/capture-window.ps1")],{stdio:"ignore",windowsHide:false});
 await expect.poll(()=>page.evaluate(async()=>{
  const sources=await window.electronAPI.getSources({types:["window"],thumbnailSize:{width:0,height:0}});
  const source=sources.find(s=>s.name==="GK-Capture-Validation");
  if(!source)return false;
  await window.electronAPI.selectSource(source);
  return true;
 }),{timeout:30000}).toBe(true);
 await launchCommand(["--gk-toggle-recording"]);
 let hud;
 await expect.poll(async()=>{
  for(const window of app.windows()){
   if(window.isClosed())continue;
   if(await window.getByTestId("launch-pause-button").count()){hud=window;return true;}
  }
  return false;
 },{timeout:60000}).toBe(true);
 await expect(hud.getByTestId("launch-pause-button")).toBeEnabled({timeout:30000});
 await delay(1700);
 await launchCommand(["--gk-pause-recording"]);
 await expect(hud.getByTestId("launch-pause-button")).toHaveAttribute("aria-label","继续录制");
 await delay(1100);
 await launchCommand(["--gk-pause-recording"]);
 await expect(hud.getByTestId("launch-pause-button")).toHaveAttribute("aria-label","暂停录制");
 await delay(1700);
 await launchCommand(["--gk-toggle-recording"]);
 console.log("PASS start, pause, resume and stop through recording control commands");
 let receipts=[];
 await expect.poll(async()=>{
  receipts=(await fs.readdir(path.join(profile,"gk-history")).catch(()=>[])).filter(n=>n.endsWith(".json"));
  return receipts.length;
 },{timeout:60000}).toBe(1);
 const receipt=JSON.parse(await fs.readFile(path.join(profile,"gk-history",receipts[0]),"utf8"));
 const metadata=await fs.stat(receipt.screenVideoPath);
 expect(metadata.size).toBeGreaterThan(1000);
 page=await currentPage("editor");
 await expect.poll(async()=>page.locator("video").evaluateAll(videos=>videos.some(v=>v.readyState>=1)),{timeout:60000}).toBe(true);
 await expect.poll(async()=>(await projectFiles()).length,{timeout:30000}).toBe(1);
 const projectsBefore=await projectFiles();
 await page.screenshot({path:path.join(output,"recorded-editor.png")});
 for(let i=0;i<2;i++){
  await launchCommand(["--gk-open-recording",receipt.screenVideoPath]);
  await delay(1500);
  expect(await projectFiles()).toEqual(projectsBefore);
 }
 await app.evaluate(({app})=>app.exit(0));
 app=null;
 await launch(["--gk-open-recording",receipt.screenVideoPath]);
 page=await currentPage("editor");
 await expect.poll(async()=>page.locator("video").evaluateAll(videos=>videos.some(v=>v.readyState>=1)),{timeout:60000}).toBe(true);
 expect(await projectFiles()).toEqual(projectsBefore);
 await page.screenshot({path:path.join(output,"history-reopened.png")});
 expect(failures).toEqual([]);
 console.log("PASS saved history receipt and reopening existing project without duplication");
 await fs.writeFile(path.join(output,"result.json"),JSON.stringify({status:"passed",receipt,bytes:metadata.size,projects:projectsBefore,failures},null,2));
 console.log("RESULT",output);
}finally{
 if(app)await app.evaluate(({app})=>app.exit(0)).catch(()=>{});
 if(fixture&&!fixture.killed)fixture.kill();
}
