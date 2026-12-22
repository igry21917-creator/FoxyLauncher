import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import type { Reaction } from "./mascotReactions";
import type { Profile } from "./bridge";
import "./friends.css";

type Game = { version:string; loader:string; build:string; pack:string; instance:string; address:string; server_name?:string };
type Person = { friend_id:string; tag:string; relation:"friend"|"in"|"out"; status:"offline"|"online"|"in_game"; game:Game|null; invite:string|null };
type Friends = { tag:string; people:Person[]; error:string; hosting:boolean; local_ready:boolean; queued:string|null };

let state:Friends|undefined;
let draft="", notice="", pending=false;
let starting=false, stopping=false;
type UI = {
  profile:()=>Profile; redraw:()=>void; speak:(event:Reaction)=>void;
  launch:(friend?:string)=>Promise<void>; persist:()=>Promise<unknown>;
  busy:()=>boolean; escape:(s:string)=>string;
};
let ui:UI;
const t=(ru:string,en:string)=>ui.profile().prefs.language==="ru"?ru:en;
const button=(action:string,label:string,target="",disabled=false)=>
  `<button data-social="${action}" data-peer="${ui.escape(target)}" ${disabled?"disabled":""}>${label}</button>`;
const join=()=>t("Присоединиться","Join");
function describe(g:Game) {
  const name=g.instance || ui.profile().packs.find(p=>p.id===g.pack)?.name || g.pack;
  return ui.escape([name,g.version,g.loader,g.build,g.address||g.server_name].filter(Boolean).join(" · "));
}

export function friendsPanel(){
  if(!state)return '<p class="hint">FoxyLauncher Desktop</p>';
  const {people,tag,hosting,local_ready,error}=state;
  const local=!!error;
  const count=people.filter(p=>p.relation==="in").length;
  const group=(title:string,list:Person[])=>`<section><h3>${title}</h3>${list.map(p=>{
    const online=p.status!=="offline";
    const info=p.game?describe(p.game):p.status==="online"?t("В сети","Online"):"";
    return `<div class="peer"><i class="${online?"live":""}"></i><div><strong>${ui.escape(p.tag)}</strong>
      <small>${p.invite?t("Приглашение · ","Invite · "):""}${info}</small></div>
      ${p.relation==="in"?button("accept",t("Принять","Accept"),p.tag,local||pending)+button("reject",t("Отклонить","Decline"),p.tag,local||pending):""}
      ${p.relation==="out"?button("cancel",t("Отозвать заявку","Cancel request"),p.tag,local||pending):""}
      ${p.relation==="friend"?button("remove",t("Удалить","Remove"),p.tag,pending):""}
      ${online&&p.invite&&p.game?.address?button("join",join(),p.tag,ui.busy()):""}</div>`;
  }).join("")||'<small>—</small>'}</section>`;
  const out=people.filter(p=>p.relation==="out");
  return `<div class="friends">
    <section><div class="peer"><strong>${ui.escape(tag)}</strong>${button("copy",t("Скопировать мой код друга","Copy my friend code"))}</div>
    <div class="peer"><input id="friend-code" maxlength="21" placeholder="${t("Ник","Name")}#1234" value="${ui.escape(draft)}">
    ${button("request",t("Отправить заявку","Send request"),"",local||pending)}</div>
    <small role="status">${ui.escape(notice || (error==="local"?t("Локальный режим · Supabase не настроен","Local mode · Supabase is not configured"):error?t("Нет связи · ","Offline · ")+error:t("Синхронизация включена","Sync enabled")))}</small></section>
    ${group(t("Входящие заявки","Requests")+" · "+count,people.filter(p=>p.relation==="in"))}
    ${group(t("В сети / В игре","Online / In game"),people.filter(p=>p.relation==="friend"&&p.status!=="offline"))}
    <section><h3>${t("Локальная игра","Local multiplayer")}</h3>
    <div class="peer">
      ${button(hosting?"stop":"server",hosting?t("Остановить сервер","Stop server"):t("Запустить локальный сервер","Start local server"),"",hosting?stopping:starting||ui.busy())}
      ${hosting&&local_ready?button("join",t("Войти локально","Join locally"),"local",ui.busy()):""}
    </div>
    <small>${hosting&&!local_ready?t("Запускаем сервер…","Starting the server…")
      :t("Сервер доступен только на этом компьютере. Публикация в интернет отключена.","The server is available on this computer only. Internet sharing is disabled.")}</small></section>
    ${group(t("Не в сети","Offline"),people.filter(p=>p.relation==="friend"&&p.status==="offline"))}
    ${out.length?group(t("Отправленные","Sent"),out):""}</div>`;
}
function update(next:Friends){
  const old=state;
  state=next;
  const alert=document.querySelector<HTMLElement>("#social-alert")!;
  const invite=next.people.find(p=>p.invite && p.game?.address);
  alert.innerHTML=invite?`<span>${ui.escape(invite.tag)} · ${t("Зовёт в мир","Game invite")}</span>${button("join",join(),invite.tag,ui.busy())}${button("dismiss","×",`${invite.friend_id}|${invite.invite}`)}`:"";
  if(next.local_ready&&!old?.local_ready)ui.speak("serverReady");
  for(const p of next.people){
    const before=old?.people.find(x=>x.friend_id===p.friend_id);
    if(p.invite&&p.invite!==before?.invite)ui.speak("gameInvite");
    else if(p.relation==="in"&&!before)ui.speak("friendRequest");
    else if(before?.status==="offline"&&p.status!=="offline")ui.speak("friendOnline");
  }
  ui.redraw();
  if(next.queued&&!ui.busy())void ui.launch(next.queued);
}
async function refresh(){
  update(await invoke<Friends>("friends"));
}
export function initFriends(callbacks:UI){
  ui=callbacks;
  document.addEventListener("input",e=>{
    if(e.target instanceof HTMLInputElement&&e.target.id==="friend-code")draft=e.target.value;
  });
  document.addEventListener("click",e=>{
    const b=(e.target as Element).closest<HTMLButtonElement>("button[data-social]");
    if(b&&!b.disabled)void act(b.dataset.social!,b.dataset.peer!);
  });
  return listen<null>("social:changed",refresh).then(refresh);
}
async function act(action:string,target:string){
  if(!state)return;
  notice="";
  try{
    if(action==="join"){document.querySelector("#social-alert")!.replaceChildren();await ui.launch(target);return;}
    if(action==="dismiss"){update(await invoke<Friends>("friends",{action,target}));return;}
    if(action==="server"||action==="stop"){
      // The start command stays in flight for the entire server lifetime.
      if(action==="server")starting=true;
      else stopping=true;
      ui.redraw();
      if(action==="server"){
        if(!confirm(t("Принять Minecraft EULA (https://aka.ms/MinecraftEULA) и запустить сервер только на этом компьютере?","Accept the Minecraft EULA (https://aka.ms/MinecraftEULA) and start a server on this computer only?")))return;
        await ui.persist();
      }
      await invoke<void>("host_server",{stop:action==="stop"});
    }else if(action==="copy"){
      await navigator.clipboard.writeText(state.tag);
      notice=t("Скопировано","Copied");
    }else{
      if(action==="remove"&&!confirm(t("Удалить из друзей "+target+"?","Remove "+target+" from friends?")))return;
      if(action==="request"){
        target=draft.trim();
        if(!/^[a-zA-Z0-9_]{3,16}#\d{4}$/.test(target))throw Error(t("Введите код вида Ник#1234","Enter a code like Name#1234"));
      }
      pending=true;ui.redraw();
      update(await invoke<Friends>("friends",{action,target}));
      if(action==="request")draft="";
      notice=action==="invite"?t("Приглашение отправлено","Invite sent"):t("Готово","Done");
    }
  }catch(e){notice=String(e);}
  finally{
    if(action==="server")starting=false;
    else if(action==="stop")stopping=false;
    else if(action!=="join"&&action!=="dismiss"&&action!=="copy")pending=false;
    ui.redraw();
  }
}
