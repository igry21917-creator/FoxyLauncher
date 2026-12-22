import { copy } from "./i18n";
import * as api from "./bridge";

type Page = "shots" | "worlds" | "backups";
export function showLibrary(modal:HTMLDialogElement,id:string,lang:api.Lang,
  icon:(key:string)=>string,esc:(value:string)=>string,
  change:(name:string,restore:boolean)=>Promise<void>,share:()=>void,page:Page){
  const t=copy[lang];
  const root=modal.querySelector<HTMLElement>(".library-body")!;
  const date=(time:number)=>new Date(time).toLocaleString(lang,{dateStyle:"medium",timeStyle:"short"});
  const urls:string[]=[];
  let data:api.InstanceMedia,epoch=0,busy=false;
  let observer:IntersectionObserver|undefined;
  function reset(){
    ++epoch;
    observer?.disconnect();
    urls.splice(0).forEach(url=>URL.revokeObjectURL(url));
    modal.classList.remove("photo-full");
  }
  modal.addEventListener("close",reset,{once:true});
  function note(text:string){
    const el=root.querySelector("output");
    if(el)el.textContent=text;
  }
  async function loadImage(img:HTMLImageElement,entry:api.MediaEntry,full:boolean){
    const generation=epoch;
    try{
      const bytes=await api.screenshot(id,entry.name,full?"full":"thumb");
      if(epoch!==generation||!img.isConnected)return;
      const mime=full && /\.png$/i.test(entry.name)?"image/png":"image/jpeg";
      const url=URL.createObjectURL(new Blob([bytes],{type:mime}));
      urls.push(url);
      img.src=url;
    }catch{if(epoch===generation)img.alt=t.failed;}
  }
  function preview(index:number){
    reset();
    const entry=data.shots[index];
    modal.classList.add("photo-full");
    root.innerHTML=`<img draggable="false" class="photo" alt="${esc(entry.name)}"><div class="photo-actions">
      <button data-page="shots">${icon("rotate-ccw")}${t.shots}</button>
      <output>${date(entry.time)}</output>
      <button data-reveal="${index}">${icon("folder")}${t.showFile}</button>
      <button class="mint-action" data-copy-image="${index}">${icon("copy")}${t.copyShot}</button>
    </div>`;
    void loadImage(root.querySelector("img")!,entry,true);
  }
  function render(message=""){
    reset();
    const rows=data[page];
    const empty=page==="shots"?t.shotEmpty:page==="worlds"?t.worldEmpty:t.backupEmpty;
    root.innerHTML=`<div class="filters library-tabs">
      ${(["shots","worlds","backups"] as const).map(k=>`<button data-page="${k}" aria-pressed="${page===k}">${t[k]} · ${data[k].length}</button>`).join("")}
      <button data-share="1">${icon("upload")}${t.sharePack}</button></div>
      <div class="library-scroll ${page==="shots"?"shot-grid":""}">
      ${!rows.length?`<p>${empty}</p>`:rows.map((entry,i)=>page==="shots"?
        `<button class="shot" data-shot="${i}" title="${esc(entry.name)}"><img draggable="false" alt="${esc(entry.name)}"><small>${date(entry.time)}</small></button>`:
        `<div class="world-row">${icon(page==="worlds"?"globe":"archive")}<span title="${esc(entry.name)}"><b>${esc(entry.label)}</b><small>${date(entry.time)}</small></span>
        <button class="mint-action" data-world="${i}">${icon(page==="worlds"?"archive":"rotate-ccw")}${page==="worlds"?t.createBackup:t.restoreBackup}</button></div>`).join("")}
      </div><output role="status">${esc(message)}</output>`;
    if(page!=="shots")return;
    const pending:HTMLImageElement[]=[];
    let workers=0;
    const generation=epoch;
    async function worker(){
      ++workers;
      while(pending.length && generation===epoch){
        const img=pending.shift()!;
        await loadImage(img,data.shots[Number(img.parentElement!.dataset.shot)],false);
      }
      --workers;
    }
    observer=new IntersectionObserver(entries=>{
      if(epoch!==generation)return;
      for(const entry of entries)if(entry.isIntersecting){
        observer?.unobserve(entry.target);
        pending.push(entry.target as HTMLImageElement);
      }
      while(workers<2 && pending.length)void worker();
    },{root:root.querySelector(".library-scroll"),rootMargin:"150px"});
    root.querySelectorAll("img").forEach(img=>observer?.observe(img));
  }
  async function refresh(message=""){
    data=await api.media(id);
    if(modal.open&&root.isConnected)render(message);
  }
  root.onclick=async event=>{
    const button=(event.target as Element).closest("button");
    if(!button||busy)return;
    const d=button.dataset;
    try{
      if(d.page){page=d.page as Page;render();}
      else if(d.share){modal.close();share();}
      else if(d.shot)preview(Number(d.shot));
      else if(d.copyImage||d.reveal){
        const generation=epoch;
        await api.screenshot(id,data.shots[Number(d.copyImage??d.reveal)].name,d.copyImage?"copy":"open");
        if(d.copyImage&&generation===epoch)note(t.copied);
      }else if(d.world){
        const entry=data[page][Number(d.world)];
        const restore=page==="backups";
        if(restore && !d.confirmed){
          const row=button.parentElement!;
          row.innerHTML=`<span><b>${esc(entry.label)} · ${date(entry.time)}</b><small>${t.restoreNote}</small></span>
            <button data-page="backups">${t.cancel}</button><button class="danger" data-confirmed="1" data-world="${d.world}">${t.restoreBackup}</button>`;
          row.scrollIntoView({block:"nearest"});
          return;
        }
        busy=true;
        note(t.working);
        await change(entry.name,restore);
        await refresh(restore?t.restoredWorld:t.backupSaved);
      }
    }catch(e){note(String(e));}finally{busy=false;}
  };
  void refresh().catch(e=>{root.textContent=String(e);});
}
