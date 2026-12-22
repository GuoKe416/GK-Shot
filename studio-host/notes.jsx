import React, {useEffect, useRef, useState} from "react";
import {createRoot} from "react-dom/client";
import Markdown from "react-markdown";
import gfm from "remark-gfm";
import {Pin, PinOff, Pencil, Eye, GripHorizontal, Minus, X, Heading1, Heading2, Bold, Italic, Strikethrough, List, ListOrdered, ListChecks, Quote, Code, SeparatorHorizontal} from "lucide-react";

const tr = (zh, en) => window.gkChinese ? zh : en;
const db = new Promise((resolve, reject) => {
    const request = indexedDB.open("GK-Shot Notes", 1);
    request.onupgradeneeded = () => request.result.createObjectStore("images");
    request.onerror = () => reject(request.error);
    request.onsuccess = () => resolve(request.result);
});
async function imageData(id, blob) {
    const store = (await db).transaction("images", blob ? "readwrite" : "readonly").objectStore("images");
    const request = blob ? store.put(blob, id) : store.get(id);
    return new Promise((resolve, reject) => {
        store.transaction.oncomplete = () => resolve(request.result);
        store.transaction.onabort = () => reject(store.transaction.error);
    });
}
function Picture({src, alt}) {
    const [url, setUrl] = useState(null);
    useEffect(() => {
        let current = true, objectUrl;
        setUrl(null);
        if (/^image-[0-9a-f-]+$/.test(src)) imageData(src).then(blob => {
            if (current && blob) { objectUrl = URL.createObjectURL(blob); setUrl(objectUrl); }
        }).catch(() => {});
        return () => {current = false; if (objectUrl) URL.revokeObjectURL(objectUrl);};
    }, [src]);
    return url ? <img alt={alt} src={url}/> : <em>{alt}</em>;
}
const formats = [
    [Heading1,tr("一级标题","Heading 1"),"1","# "],
    [Heading2,tr("二级标题","Heading 2"),"2","## "],
    [Bold,tr("加粗","Bold"),"B","**",true],
    [Italic,tr("斜体","Italic"),"I","_",true],
    [Strikethrough,tr("删除线","Strikethrough"),"Shift+S","~~",true],
    [List,tr("无序列表","Bullet list"),"Shift+8","- "],
    [ListOrdered,tr("有序列表","Numbered list"),"Shift+7","1. "],
    [ListChecks,tr("任务清单","Task list"),"Shift+9","- [ ] "],
    [Quote,tr("引用","Quote"),"Shift+Q","> "],
    [Code,tr("行内代码","Inline code"),"E","`",true],
    [SeparatorHorizontal,tr("分隔线","Divider"),"Shift+H","---"],
];
function format(area,[,label,,mark,inline]) {
    area.focus();
    const {value,selectionStart:start,selectionEnd:end}=area;
    let from=start,to=end,insert,left,right;
    if (inline) {
        const selected=value.slice(start,end) || label;
        const wrap=!(start>=mark.length && value.slice(start-mark.length,start)===mark && value.slice(end,end+mark.length)===mark);
        if (!wrap) {from-=mark.length;to+=mark.length;}
        insert=wrap?mark+selected+mark:selected;
        left=from+(wrap?mark.length:0);right=left+selected.length;
    } else if(mark==="---") {
        from=to=end;insert="\n\n---\n\n";left=right=end+insert.length;
    } else {
        from=value.lastIndexOf("\n",start-1)+1;
        const limit=value.indexOf("\n",end>start?end-1:end);
        to=limit<0?value.length:limit;
        const lines=value.slice(from,to).split("\n");
        const prefix=i=>mark==="1. "?`${i+1}. `:mark;
        const clear=lines.every((line,i)=>line.startsWith(prefix(i)));
        insert=lines.map((line,i)=>clear?line.slice(prefix(i).length):prefix(i)+line.replace(/^(?:#{1,6} |[-*] (?:\[[ xX]\] )?|\d+\. |> )/,"")).join("\n");
        if(start===end) left=right=Math.max(from,start+insert.length-(to-from));
        else {left=from;right=from+insert.length;}
    }
    area.setSelectionRange(from,to);
    // Insert through the browser editing command to keep Ctrl+Z and Ctrl+Y working.
    document.execCommand("insertText",false,insert);
    area.setSelectionRange(left,right);
}
function Tool({label,icon:Icon,...props}) {
    return <button type="button" title={label} aria-label={label} {...props}><Icon/></button>;
}
function Note() {
    const [text, setText] = useState(() => localStorage.getItem("draft") || "");
    const [preview, setPreview] = useState(false);
    const [pinned, setPinned] = useState(true);
    const [error, setError] = useState("");
    const input = useRef(null);
    function update(value) {
        setText(value);
        try {localStorage.setItem("draft", value);setError("");}
        catch {setError(tr("保存失败，请检查磁盘空间", "Unable to save draft"));}
    }
    async function paste(event) {
        const files = Array.from(event.clipboardData.files).filter(file => /^image\/(png|jpeg|webp|gif)$/.test(file.type));
        if (!files.length) return;
        event.preventDefault();
        const area = input.current;
        try {
            for (const file of files) {
                const id = `image-${crypto.randomUUID()}`;
                await imageData(id, file);
                area.setRangeText(`\n![${tr("图片", "Image")}](${id})\n`, area.selectionStart, area.selectionEnd, "end");
                update(area.value);
            }
        } catch { setError(tr("图片保存失败", "Image could not be saved")); }
    }
    useEffect(() => {
        window.ipc.postMessage("ready");
        // Discard images removed in the previous session, keeping undo intact during editing.
        db.then(database => {
            const store=database.transaction("images", "readwrite").objectStore("images");
            const cursor=store.openKeyCursor();
            cursor.onsuccess=()=>{const entry=cursor.result;if(entry){if(!text.includes(entry.key))store.delete(entry.key);entry.continue();}};
        }).catch(()=>setError(tr("图片存储不可用", "Image storage unavailable")));
    }, []);
    useEffect(() => { if (!preview) input.current?.focus(); }, [preview]);
    useEffect(()=>{
        function keys(event){
            if(!event.ctrlKey || event.altKey || event.isComposing) return;
            if(event.code==="Enter"){ event.preventDefault();setPreview(v=>!v);return; }
            if(!input.current) return;
            const key=(event.shiftKey?"Shift+":"")+event.code.replace(/^(Key|Digit)/,"");
            const entry=formats.find(item=>item[2]===key);
            if(entry){event.preventDefault();format(input.current,entry);}
        }
        window.addEventListener("keydown",keys);
        return ()=>window.removeEventListener("keydown",keys);
    },[]);
    return <>
        <header><nav>
            <Tool icon={Pencil} label={tr("编辑","Edit")} aria-pressed={!preview} onClick={()=>setPreview(false)}/>
            <Tool icon={Eye} label={tr("预览","Preview")+" · Ctrl+Enter"} aria-pressed={preview} onClick={()=>setPreview(true)}/>
        </nav>
        <div id="drag" title={tr("拖动便签 · 不进入录制画面 · 本地自动保存","Drag note · Excluded from recording · Autosaved locally")} onMouseDown={e=>{if(e.button===0)window.ipc.postMessage("drag");}}><GripHorizontal/></div>
        <Tool icon={pinned?Pin:PinOff} label={pinned?tr("取消置顶","Unpin"):tr("置顶","Pin")} aria-pressed={pinned} onClick={()=>{window.ipc.postMessage(pinned ? "unpin" : "pin");setPinned(!pinned);}}/>
        <Tool icon={Minus} label={tr("最小化","Minimize")} onClick={()=>window.ipc.postMessage("minimize")}/>
        <Tool icon={X} id="close" label={tr("关闭","Close")} onClick={()=>window.ipc.postMessage("close")}/>
        </header>
        <main>
        {!preview && <aside>{formats.map(entry=><Tool key={entry[2]} icon={entry[0]} label={`${entry[1]} · Ctrl+${entry[2]}`} onMouseDown={e=>e.preventDefault()} onClick={()=>format(input.current,entry)}/>)}</aside>}
        {preview ? <article><Markdown remarkPlugins={[gfm]} skipHtml components={{img:Picture,a:({children})=><span>{children}</span>}}>{text || tr("切换到编辑，添加你的录屏提纲。", "Switch to Edit to write your outline.")}</Markdown></article> :
        <textarea ref={input} aria-label="Markdown" value={text} onChange={e=>update(e.target.value)} onPaste={paste} spellCheck={false}
          placeholder={tr("# 录屏提纲\n\n- 开场介绍\n- 演示重点\n\n支持 Markdown，按 Ctrl + V 粘贴图片。", "# Outline\n\n- Introduction\n- Demo\n\nWrite Markdown and paste images with Ctrl + V.")}/>}
        </main>
        {error && <div role="alert">{error}</div>}
    </>;
}
createRoot(document.getElementById("root")).render(<Note/>);
