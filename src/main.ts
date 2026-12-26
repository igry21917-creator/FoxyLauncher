import { getCurrentWebview } from "@tauri-apps/api/webview";
import "./drop.css";
import "@fontsource-variable/rubik";

import "./style.css";
import "./background.css";
import "./atmosphere.css";
import "./streak.css";
import { coats, coatLocked, foxCoat, openStreak, petCoat, setCosmetic, streakMenu, type Anniversary, type Reward, type Streak } from "./streak";
import { wardrobe, type Choice } from "./wardrobe";
import { cityName, conditions, manualControls, weatherKey } from "./atmosphere";
import "./mods.css";
import "./editor.css";
import "./profiles.css";
import {showLibrary} from "./library";
import { SkinEditor } from "./editor";
import { skinPanel, toggle } from "./skinPanel";
import { grass, head } from "./tiles";
import { friendsPanel, initFriends } from "./friends";
import { MascotReactions, type Reaction } from "./mascotReactions";
import { Grove } from "./grove";
import { showModel } from "./schematicPreview";
import { makeAtlas } from "./blockTextures";
import { loadSkinTexture } from "./player";
import { copy, type Key } from "./i18n";
import * as api from "./bridge";
import type { Prefs, Profile, Status } from "./bridge";
import type { Texture } from "three";
const iconFiles = import.meta.glob(
  "/node_modules/lucide-static/icons/{users,images,crown,lock,archive,sun,moon,sparkles,maximize,plus,house,puzzle,flame,shirt,layers,settings-2,terminal,trees,snowflake,rotate-3d,hand,citrus,download,play,user-round,globe,chevron-down,check,rotate-ccw,box,upload,leaf,gamepad-2,folder,pencil,eraser,pipette,paint-bucket,flip-horizontal,undo-2,redo-2,eye,eye-off,paw-print,scan,arrow-up-right,coffee,chevron-up,chevron-right,copy,trash-2,x,search,refresh-cw,settings}.svg",
  { eager: true, query: "?raw", import: "default" },
) as Record<string, string>;
function icon(n: string) {
  return (
    iconFiles["/node_modules/lucide-static/icons/" + n + ".svg"] || ""
  ).replace("<svg", '<svg draggable="false" aria-hidden="true" focusable="false"');
}
const tabs = {
  home: "house",
  packs: "layers",
  mods: "puzzle",
  skins: "shirt",
  coats: "paw-print",
  friends: "users",
  java: "coffee",
  settings: "settings",
} as const;
type Tab = keyof typeof tabs;
let tab: Tab = "home",
  profile: Profile,
  status: Status,
  grove: Grove | undefined;
const reactions = new MascotReactions();
let error: Key | null = null,
  sceneState: "loading" | "ok" | "failed" = "loading";
let editor: SkinEditor | undefined;
let editorTemplate: HTMLImageElement | undefined;
let instances: api.Instance[] = [];
let managing = false;
let creating: api.Instance | undefined;
let applied = false;
let saving = Promise.resolve(),
  skinRevision = 0,
  texture: Texture | null = null,
  skinBusy = false,
  launchLock = false;
const logs: { time: string; key: Key | null; detail: string }[] = [];
const q = <E extends HTMLElement = HTMLElement>(sel: string) =>
  document.querySelector<E>(sel)!;
const tr = (key: Key) => copy[profile.prefs.language][key];
function log(key: Key | null, detail = "") {
  const maxDetail = 2048;
  logs.push({ time: new Date().toLocaleTimeString("en-GB"), key,
    detail: detail.length > maxDetail ? detail.slice(0, maxDetail) + " …" : detail });
  if (logs.length > 500) logs.shift();
  if (q<HTMLDialogElement>("#journal")?.open && !logFrame) logFrame = requestAnimationFrame(renderLogs);
}
let logFrame = 0;
function renderLogs() {
  logFrame = 0;
  const target = q(".logs");
  if (!target) return;
  const panel = target;
  const follow = panel.scrollHeight - panel.clientHeight - panel.scrollTop < 40;
  target.textContent = logs.map(({ time, key, detail }) =>
    time + " " + (key ? tr(key) + " " : "") + detail
  ).join("\n");
  if (follow) panel.scrollTop = panel.scrollHeight;
}
function recordProblem(e: unknown) {
  const msg = String(e);
  error = msg.includes("invalid_directory") ? "invalid_directory" : msg.includes("invalid_jvm") ? "invalid_jvm" : msg.includes("invalid_png")
    ? "invalid_png"
    : msg.includes("invalid_profile")
      ? "invalid_profile"
      : "failed";
  log(error, msg);
  grove?.mood("sad");
}
function problem(e: unknown) {
  recordProblem(e);
  paint();
}
function savePrefs(prefs: Prefs) {
  saving = saving.catch(() => {}).then(() => api.save(prefs));
  return saving;
}
function persist() {
  const pending = savePrefs({ ...profile.prefs });
  pending.catch(problem);
  return pending;
}
function setPref<K extends keyof Prefs>(key: K, value: Prefs[K]) {
  profile.prefs[key] = value;
  void persist();
  if (key === "festive") {
    grove?.theme(profile.prefs.festive);
    react(profile.prefs.festive ? "winter" : "quiet");
    q("#theme").ariaChecked = String(profile.prefs.festive);
    return;
  }
  paint();
}
let defaultDir = "";
let kind: api.Kind | "local" = "release";
let term = "";
let installing = 0;
let scanning = false;
let runtimes: api.Runtime[] | undefined;
let prefsDraft: Prefs | undefined;
let saved = false;
const esc = (value: string) => value.replaceAll("&", "&amp;").replaceAll("<", "&lt;")
  .replaceAll(">", "&gt;").replaceAll('"', "&quot;");

function mount() {
  q("#app").innerHTML = `
    <div id="stage"><div id="wallpaper"></div><div id="canvas"></div>
      <div id="scene-msg"></div><div id="orbit"></div>
      <div class="speech" id="quote"></div>
    </div>
    <aside>
      <img draggable="false" class="launcher-logo" src="/fox.png" alt="">
      <div class="nav-pill" aria-hidden="true"></div>
      <nav></nav>
    </aside>
    <header><div class="brand">Foxy<span>Launcher</span><button id="launcher-update" class="mint-action"></button><small id="section-name"></small></div><div id="tools"></div></header>
    <main><section id="panel"><div class="inner"></div></section></main>
    <footer></footer>
    <div id="social-alert" role="alert"></div>
    <dialog id="journal"><div class="dialog-head"></div><pre class="logs"></pre></dialog>
    <dialog id="profile"></dialog>
    <div id="background-menu" popover></div>
    <div id="atmosphere-menu" popover></div>
    <div id="streak-menu" popover></div>
    <div id="crash-helper" role="alert"></div>`;
  new ResizeObserver(() => positionNavPill()).observe(q("aside"));
  reducedMotion.addEventListener("change", () => {
    pillMotion?.cancel();
    for (const pill of document.querySelectorAll(".filter-pill")) {
      for (const motion of pill.getAnimations()) motion.cancel();
    }
  });
}

const reducedMotion = matchMedia("(prefers-reduced-motion: reduce)");
let pillMotion: Animation | undefined;

function positionNavPill(animate = false) {
  const active = q('nav [aria-current="page"]');
  if (!active) return;
  const pill = q(".nav-pill");
  const aside = q("aside");
  const button = active.getBoundingClientRect();
  const newY = button.top - aside.getBoundingClientRect().top - aside.clientTop
    + (button.height - pill.offsetHeight) / 2;
  const target = pill.style.getPropertyValue("--pill-y");
  if (target === newY + "px") return;

  // Sample the visible transform before cancelling an interrupted jump.
  const start = animate && target && !reducedMotion.matches
    ? new DOMMatrixReadOnly(getComputedStyle(pill).transform) : null;
  const interrupted = pillMotion?.playState === "running";
  pillMotion?.cancel();
  pill.style.setProperty("--pill-y", newY + "px");
  if (!start) return;

  const oldY = start.m42;
  const deltaY = newY - oldY;
  const pose = (y: number, xScale: number, yScale: number) =>
    `translate3d(0,${y}px,0) scale(${xScale},${yScale})`;
  if (interrupted || Math.abs(deltaY) < 80) {
    const frames = [pose(oldY, start.a, start.d)];
    if (!interrupted) frames.push(pose(oldY + deltaY / 2, 1, 1 + Math.abs(deltaY) / 100));
    frames.push(pose(newY, 1, 1));
    pillMotion = pill.animate({transform:frames}, {
      duration:interrupted ? 180 : 230, easing:interrupted ? "ease-out" : "cubic-bezier(.35,0,.25,1)"
    });
    return;
  }
  const direction = Math.sign(deltaY);
  const stretch = Math.min(1.45, .9 + Math.abs(deltaY) / 580);
  pillMotion = animatePill(pill, [
    pose(oldY, start.a, start.d),
    pose(oldY + deltaY * .52, 1 - .14 * stretch, 1 + .18 * stretch),
    pose(newY + direction * 4, 1.07, .92),
    pose(newY - direction, .98, 1.02),
    pose(newY, 1, 1)
  ]);
}

function animatePill(pill: HTMLElement, [start, flight, landing, bounce, rest]: string[]) {
  return pill.animate([
    { offset:0, transform:start, easing:"cubic-bezier(.32,0,.68,.6)" },
    { offset:.35, transform:flight, easing:"cubic-bezier(.32,.5,.64,1)" },
    { offset:.75, transform:landing, easing:"ease-in-out" },
    { offset:.9, transform:bounce, easing:"ease-in-out" },
    { offset:1, transform:rest }
  ], { duration:360 });
}

// Keep the same animated node when paint replaces buttons during a download.
function capturePills(panel: HTMLElement) {
  const previous = new Map<string, { pill: HTMLElement; rect: DOMRect; selected: string }>();
  for (const pill of panel.querySelectorAll<HTMLElement>(".filter-pill")) {
    const button = pill.parentElement!;
    const group = button.closest(".pill-group")!;
    previous.set(group.className, { pill, rect: pill.getBoundingClientRect(), selected: JSON.stringify(button.dataset) });
  }
  return previous;
}

function placePills(panel: HTMLElement, previous?: ReturnType<typeof capturePills>) {
  const active = ".pill-group button[aria-pressed=true]";
  for (const button of panel.querySelectorAll<HTMLElement>(active)) {
    const old = previous?.get(button.closest(".pill-group")!.className);
    const pill = old?.pill ?? document.createElement("span");
    pill.className = "filter-pill";
    pill.setAttribute("aria-hidden", "true");
    button.append(pill);
    if (!old || old.selected === JSON.stringify(button.dataset) || reducedMotion.matches) continue;

    const motions = pill.getAnimations();
    for (const motion of motions) motion.cancel();
    const from = old.rect;
    const to = pill.getBoundingClientRect();
    if (!to.width || !to.height || !from.width || !from.height) continue;
    const dx = from.left - to.left + (from.width - to.width) / 2;
    const dy = from.top - to.top + (from.height - to.height) / 2;
    const distance = Math.hypot(dx, dy);
    if (!distance) continue;
    const sx = from.width / to.width, sy = from.height / to.height;
    const pose = (x: number, y: number, w: number, h: number) =>
      `translate3d(${x}px,${y}px,0) scale(${w},${h})`;
    const start = pose(dx, dy, sx, sy), end = pose(0, 0, 1, 1);

    // A quick reversal should settle directly, without another wind-up.
    if (motions.length || distance < 20 || button.hasAttribute("data-lang")) {
      pill.animate({transform:[start,end]}, {duration:165, easing:"cubic-bezier(.2,.75,.3,1)"});
      continue;
    }

    const horizontal = Math.abs(dy) < 3;
    const vertical = Math.abs(dx) < 3;
    // Advance the leading edge before the trailing edge. Limit the extra length
    // so a long jump never covers an entire row of filters.
    const limit = horizontal ? to.width * .85 : to.height * .42;
    const lag = Math.min(horizontal ? .72 : .4, limit / distance);
    const midX = horizontal ? dx / 2 + Math.sign(dx) * (from.width - to.width) * lag / 4 : dx / 2;
    const midWidth = (sx + 1) / 2 + (horizontal ? lag * distance / to.width : 0);
    const midHeight = (sy + 1) / 2 + (vertical ? lag * distance / to.height : 0);
    pill.animate([
      { transform:start, easing:"cubic-bezier(.28,0,.55,.54)" },
      { offset:.42, transform:pose(midX, dy / 2, midWidth, midHeight), easing:"cubic-bezier(.35,.5,.48,1)" },
      { transform:end }
    ], {duration:Math.min(310, 210 + distance * .32)});
  }
}

function sceneText() {
  const edit = tab === "skins";
  grove?.layout(tab === "home", edit, tab === "coats");
  renderQuote();
  q("#scene-msg").textContent = sceneState === "failed" ? tr("no3d") :
    sceneState === "loading" ? tr("load") : "";
  q("#orbit").innerHTML = `<span>${icon(edit ? "rotate-3d" : "hand")}${tr(edit ? "drawHelp" : "petHelp")}</span>
    <button id="help" aria-label="${tr(edit ? "centerView" : "petting")}" title="${tr(edit ? "centerView" : "petting")}">${icon(edit ? "scan" : "paw-print")}</button>`;
}

function activeJob() {
  return updating || managing || modBusy || choosing || !!installing || launchLock || ["downloading", "starting", "launching"].includes(status.stage);
}

let streak: Streak;
let equipping = false;
let miniTab = false;
let choice: Choice = 0;
let mannequin: Texture | undefined;

function previewChoice(animate: boolean) {
  const active = streak.activeCosmetics.filter(d => d < 100);
  const coat = miniTab || choice === "auto" ? foxCoat(streak) : choice;
  if (coat === 100 || coat === 1000) active.push(coat);
  const pet = miniTab ? (choice === "auto" ? undefined : choice) : petCoat(streak);
  grove?.cosmetics(active, coat, pet, animate && !reducedMotion.matches);
}

async function showWardrobe(mini: boolean) {
  miniTab = mini;
  choice = mini ? petCoat(streak) ?? "auto" : foxCoat(streak);
  if (!grove || sceneState !== "ok") return;
  previewChoice(false);
  if (mini && !texture && !mannequin) {
    const response = await fetch("/skins/editor-default-skin.png");
    mannequin = await loadSkinTexture(new Uint8Array(await response.arrayBuffer()));
    if (tab !== "coats" || !miniTab) return;
  }
  grove.skin(mini ? texture ?? mannequin ?? null : null, profile.prefs.arms, reducedMotion.matches);
}

async function wearChoice() {
  if (equipping || tab !== "coats") return;
  const selected = choice;
  if (selected !== "auto" && coatLocked(streak, selected)) return;
  equipping = true;
  try {
    if (miniTab) localStorage.setItem("foxy.petCoat", String(selected));
    else if (selected === 100 || selected === 1000) {
      streak = await setCosmetic(streak, selected, true);
    } else if (selected !== "auto") {
      const current = foxCoat(streak);
      if (current === 100 || current === 1000) streak = await setCosmetic(streak, current, false);
      localStorage.setItem("foxy.foxCoat", String(selected));
    }
    if (tab !== "coats") grove?.cosmetics(streak.activeCosmetics, foxCoat(streak), petCoat(streak));
    else grove?.mood("happy");
  } finally {
    equipping = false;
    paint();
  }
}

function refreshCoats(animate: boolean) {
  if (tab === "coats") {
    choice = miniTab ? petCoat(streak) ?? "auto" : foxCoat(streak);
    paint();
  }
  grove?.cosmetics(streak.activeCosmetics, foxCoat(streak), petCoat(streak), animate && !reducedMotion.matches);
}

function renderStreak() {
  q("#streak-menu").innerHTML = streakMenu(streak, profile.prefs.language, icon, sceneState === "ok");
  q<HTMLSelectElement>("#pet-coat").onchange = event => {
    localStorage.setItem("foxy.petCoat", (event.currentTarget as HTMLSelectElement).value);
    refreshCoats(tab === "coats" ? miniTab : !!texture);
  };
}
async function toggleReward(days: Reward) {
  if (equipping) return;
  equipping = true;
  try {
    const enabled = !streak.activeCosmetics.includes(days);
    streak = await setCosmetic(streak, days, enabled);
    refreshCoats(days >= 100);
    if (enabled) react(`reward${days}`, true);
    for (const button of document.querySelectorAll<HTMLElement>("[data-reward]")) {
      button.ariaChecked = String(streak.activeCosmetics.includes(Number(button.dataset.reward) as Reward));
    }
    q(`[data-reward="${days}"]`).focus();
  } finally { equipping = false; }
}

function celebrate(days: Anniversary | "preview") {
  if (!grove || sceneState !== "ok") return;
  q("#streak-menu").hidePopover();
  if (tab !== "home") navigate("home");
  grove.celebrate(days);
  react(days === "preview" ? "reward1000" : `jubilee${days}`, true);
}

let forecast:api.Current|undefined;
let forecastState: "forecastLoading"|"weatherError"|undefined;
let forecastRequest = 0, refreshTimer = 0, cityRequest = 0;
let cities:api.City[] = [];
let cityInput = "";
let searchState: "forecastLoading"|"cityError"|"noCity"|undefined;

function atmosphereControls() {
  const p = profile.prefs.atmosphere;
  return `<section class="atmosphere">
    <strong>${tr("atmosphere")}</strong>
    <label class="check"><span>${tr("liveWeather")}<small>${tr("weatherPrivacy")}</small></span>
      <input type="checkbox" data-live ${p.live?"checked":""}></label>
    ${p.live ? `
      <div class="forecast" aria-live="polite"></div>
      <form class="city-search" autocomplete="off"><input type="text" minlength="2" maxlength="100" required
        placeholder="${tr("citySearch")}" aria-label="${tr("citySearch")}" value="${esc(cityInput)}">
        <button>${tr("find")}</button></form>
      <div class="city-results" aria-live="polite">${searchState ? tr(searchState) : cities.map((city,i)=>
        `<button data-city="${i}">${esc(cityName(city))}</button>`).join("")}</div>
      <small>Open-Meteo · GeoNames</small>` : manualControls(p,tr)}
  </section>`;
}

function updateDaytime(announce = false) {
  const p = profile.prefs.atmosphere;
  const {phase,weather} = conditions(p,forecast);
  grove?.atmosphere(weather,phase);
  if (announce && weather !== "theme" && !status.diagnosis) react(weather);
  const label = q("#daytime");
  const temp = p.live && forecast ? Math.round(forecast.temperature_2m)+" °C" : "";
  const summary = [temp,tr(weatherKey(weather)),tr(phase)].filter(Boolean).join(" · ");
  label.title = tr("atmosphere")+" · "+summary;
  label.innerHTML = `${icon(phase === "night" || phase === "dusk" ? "moon" : "sun")}<span>${temp || tr(phase)}</span>`;
  document.querySelectorAll(".forecast").forEach(el=>{
    el.innerHTML = p.city ? `<b>${esc(cityName(p.city))}</b>
      ${forecast ? `<span>${summary}</span>` : ""}
      ${forecastState ? tr(forecastState) : ""}
      ${forecastState==="weatherError" ? `<button data-retry-weather>${tr("retryWeather")}</button>` : ""}` : "";
  });
}

function refreshControls(announce = false) {
  document.querySelectorAll(".atmosphere").forEach(el=>el.outerHTML=atmosphereControls());
  updateDaytime(announce);
}

async function refreshWeather() {
  const token = ++forecastRequest;
  clearTimeout(refreshTimer);
  const {live,city} = profile.prefs.atmosphere;
  if (live !== true || !city) return;
  forecastState = "forecastLoading";
  updateDaytime();
  try {
    await saving;
    if (token !== forecastRequest) return;
    const next = await api.fetchCityWeather(city);
    if (token !== forecastRequest) return;
    const changed = conditions(profile.prefs.atmosphere,forecast).weather !== conditions(profile.prefs.atmosphere,next).weather;
    forecast = next;
    forecastState = undefined;
    updateDaytime(changed);
  } catch {
    if (token !== forecastRequest) return;
    forecastState = "weatherError";
    updateDaytime();
  }
  refreshTimer = window.setTimeout(refreshWeather, forecastState ? 300000 : 1800000);
}

function changeCity(city:api.City|null,live:boolean) {
  cityRequest++;
  cities = [];
  cityInput = "";
  forecast = searchState = forecastState = undefined;
  profile.prefs.atmosphere = {...profile.prefs.atmosphere,live,city:live ? city : null};
  void persist();
  refreshControls();
  void refreshWeather();
}

document.addEventListener("input",e=>{
  if (e.target instanceof HTMLInputElement && e.target.closest(".city-search")) {
    cityInput = e.target.value;
  }
});

document.addEventListener("submit",async e=>{
  const form = e.target;
  if (!(form instanceof HTMLFormElement) || !form.matches(".city-search")) return;
  e.preventDefault();
  const token = ++cityRequest;
  cityInput = form.querySelector("input")!.value.trim();
  searchState = "forecastLoading";
  refreshControls();
  try {
    const results = await api.searchCity(cityInput);
    if (token !== cityRequest) return;
    cities = results;
    searchState = cities.length ? undefined : "noCity";
  } catch {
    if (token !== cityRequest) return;
    searchState = "cityError";
  }
  refreshControls();
});

document.addEventListener("change",e=>{
  const el = e.target;
  const p = profile.prefs.atmosphere;
  if (el instanceof HTMLInputElement && el.matches("[data-live]")) changeCity(null,el.checked);
  if (!(el instanceof HTMLSelectElement) || !el.closest(".manual-sky")) return;
  profile.prefs.atmosphere = el.matches("[data-weather]") ?
    {...p,weather:el.value as api.Weather} : {...p,phase:el.value as api.Phase};
  void persist();
  refreshControls(el.matches("[data-weather]"));
});

function crashCard() {
  const d = status.diagnosis;
  if (!d) return "";
  const action = d.kind === "out_of_memory" ? profile.prefs.memory <= 31744 ? "addRam" : "openPrefs" :
    d.kind === "wrong_java" ? "openJava" : d.kind === "missing_mod_dep" ? "openMods" : "openJournal";
  return `<button data-dismiss-crash aria-label="${tr("close")}">${icon("x")}</button>
    <strong>${icon("paw-print")}${tr(d.kind)}</strong>
    <small>${esc(d.dependency || d.excerpt)}</small>
    <button class="primary" data-fix="${action}" ${activeJob()?"disabled":""}>${tr(action)}</button>
    ${api.desktop && modded(profile.prefs.loader) ? `<button class="mint-action" data-audit ${activeJob()?"disabled":""}>${icon("refresh-cw")}<span data-audit-step>${tr(auditing?"auditing":"auditMods")}</span></button>`:""}`;
}

function renderCrash() {
  const card = q("#crash-helper");
  if (status.diagnosis) {
    card.inert = false;
    card.innerHTML = crashCard();
  } else if (card.firstChild && !card.inert) {
    card.inert = true;
    void waitForMotion(card).then(() => {
      if (card.inert) card.replaceChildren();
    });
  }
}

function fixCrash(action:string) {
  const d = status.diagnosis;
  if (!d || activeJob()) return;
  status = {...status,diagnosis:undefined};
  renderCrash();
  if (action === "addRam") {
    profile.prefs.memory = Math.min(32768,profile.prefs.memory+1024);
    const item = instances.find(i=>i.id === profile.prefs.instance);
    if (item) item.memory = profile.prefs.memory;
    else profile.prefs.baseMemory = profile.prefs.memory;
    if (prefsDraft) prefsDraft.memory = profile.prefs.memory;
    void launch();
  } else if (action === "openJava") navigate("java");
  else if (action === "openPrefs") navigate("settings");
  else if (action === "openMods") {
    section = "mod";
    query = d.dependency ?? "";
    offset = 0;
    if (tab === "mods") void loadMods();
    else navigate("mods");
  } else q("#openLog").click();
}

function chrome() {
  const p = profile.prefs;
  document.documentElement.lang = p.language;
  q("#app").dataset.view = tab;
  q("#section-name").textContent = tr(tab);
  q("nav").innerHTML = (Object.keys(tabs) as Tab[]).map(t =>
    `<button title="${tr(t)}" aria-label="${tr(t)}" data-tab="${t}" ${tab === t ? 'aria-current="page"' : ""}>
      ${icon(tabs[t])}</button>`).join("");
  q("#background-menu").innerHTML = backgroundControls();
  q("#atmosphere-menu").innerHTML = atmosphereControls();
  renderCrash();
  const count = streak.streakCount;
  const tier = count >= 1000 ? "legend" : count >= 100 ? "silver" : "";
  renderStreak();
  q("#tools").innerHTML = `
    <button id="background-toggle" popovertarget="background-menu" title="${tr("background")}" aria-label="${tr("background")}">${icon("images")}</button>
    <button id="openLog" aria-label="${tr("gameLog")}" title="${tr("gameLog")}">${icon("terminal")}<span>${tr("gameLog")}</span></button>
    <button id="theme" role="switch" aria-checked="${p.festive}" title="${tr("festive")}" aria-label="${tr("festive")}">
      ${icon("snowflake")}<i class="switch"></i></button>
    <button id="daytime" popovertarget="atmosphere-menu" aria-label="${tr("atmosphere")}"></button>
    <button id="streak" class="${tier}" popovertarget="streak-menu" title="${tr("streak")}" aria-label="${tr("streak")} ${count}">
      ${icon(count >= 1000 ? "crown" : "flame")}${count}</button>
    <div class="langs pill-group">${(["ru","en"] as const).map(l =>
      `<button data-lang="${l}" aria-pressed="${p.language === l}">${l.toUpperCase()}</button>`).join("")}</div>
    <button id="fullscreen" title="${tr("fullscreen")}" aria-label="${tr("fullscreen")}">${icon("maximize")}</button>
    <button id="account" aria-label="${tr("accounts")} · ${esc(p.nickname)}" title="${esc(p.nickname)}" ${activeJob() || skinBusy ? "disabled" : ""}>
      ${texture ? '<canvas id="avatar" width="8" height="8"></canvas>' : '<img draggable="false" src="/fox.png" alt="">'}
      <span>${esc(p.nickname)}</span>${icon("chevron-down")}</button>`;
  if (texture) {
    const ctx = q<HTMLCanvasElement>("#avatar").getContext("2d")!;
    for (const x of [8, 40]) ctx.drawImage(texture.image as CanvasImageSource,x,8,8,8,0,0,8,8);
  }
  q("#journal .dialog-head").innerHTML = `<h2>${icon("terminal")}${tr("gameLog")}</h2>
    <button id="copy">${icon("copy")}${tr("copyLogs")}</button>
    <button id="clear">${icon("trash-2")}${tr("clear")}</button>
    <button id="closeLog" aria-label="${tr("close")}">${icon("x")}</button>`;
}

function downloadLabel() {
  return tr(status.percent >= 96 && !modBusy && profile.prefs.loader==="vanilla" ? "downloadingJava" : "downloading") + " · " + status.percent + "%";
}

function dock() {
  const p=profile.prefs;
  const v = creating?.game_version ?? p.version;
  const loader = creating?.loader ?? p.loader;
  const pack=profile.packs.find(a=>a.id===p.pack);
  const instance=creating ?? instances.find(a=>a.id===p.instance);
  const installed = !creating && (p.loader==="local" || profile.installed.includes(profileId(p)));
  const busy = activeJob();
  const progress = status.stage === "downloading";
  const text = installing ? tr("downloadingJava") + " " + installing :
    progress ? downloadLabel() :
    tr(status.stage === "ready" || status.stage === "idle" ? (installed ? "idle" : "canInstall") : status.stage);
  const name = instance?.name ?? pack?.name ?? (loader==="local" ? p.build : v);
  const build = creating?.loader_version ?? p.build;
  const title = [name, name===v ? "" : v, build===name ? "" : build].filter(Boolean).join(" · ");
  const tone = installing || progress ? "working" : ["crash","error"].includes(status.stage) ? "bad" : "";
  q("footer").innerHTML = `
    <button id="switcher" class="current" title="${esc(title)}">${instance ? icon(instance.icon) : grass}
      <span><b>${esc(name)}</b><span class="current-detail">${badge(loader,p.build)}${instance || pack ? `<small>${esc(v)}</small>` : ""}</span></span>
      ${icon("chevron-up")}</button>
    <div class="launch-status ${tone}" role="status">
      <span>${text}</span>
      <div class="meter">${progress || installing ? `<progress aria-label="${tr(installing?"downloadingJava":"downloading")}" max="100" ${installing ? "" : 'value="' + status.percent + '"'}></progress>` : ""}</div>
    </div>
    <div class="launch-group">
      <button id="launch" ${!api.desktop || busy ? "disabled" : ""} title="${api.desktop ? tr(installed ? "play" : "install") : tr("desktopOnly")}">
        ${icon(installed ? "play" : "download")}${tr(installed ? "play" : "install")}</button>
      <button data-tab="packs" aria-label="${tr("selectVersion")}" title="${tr("selectVersion")}">${icon("chevron-up")}</button>
    </div>`;
}

function home(language: api.Lang) {
  const t = copy[language];
  const card = (target: "packs" | "skins", art: string, title: string, detail: string) =>
    `<button data-tab="${target}">
      <span class="cover" aria-hidden="true"><span class="art">${art}</span></span>
      <span class="card-copy"><span><strong>${title}</strong><small>${detail}</small></span>
        <i>${icon("chevron-right")}</i></span>
    </button>`;
  return `<div class="eyebrow"><i></i>Minecraft Java Edition</div>
    <h1>${t.world}<br><em>${t.clearing}</em></h1>
    <p class="home-intro">${t.homeIntro}</p>
    <div class="cards">
      ${card("packs",grass,t.selectVersion,t.packsCardHint)}
      ${card("skins",head,t.createSkin,t.skinHint)}
    </div>`;
}

const loaderNames = {vanilla:"Vanilla",optifine:"OptiFine",fabric:"Fabric",forge:"Forge",neoforge:"NeoForge",quilt:"Quilt"};
let locals: api.LocalProfile[]=[];
function badge(loader:string,id=""){
  const key=loader==="local" ? locals.find(row=>row[0]===id)?.[2] ?? "custom" : loader;
  const names:Record<string,string>={...loaderNames,optifine:"OF",labymod:"LabyMod",custom:tr("local")};
  return `<i class="engine-tag engine-${esc(key)}" title="${key==="optifine"?"OptiFine":esc(names[key])}">${esc(names[key])}</i>`;
}
function profileId(p:Prefs){
  switch(p.loader){
    case "vanilla":return p.version;
    case "local":return p.build;
    case "quilt":case "fabric":return p.loader+"-loader-"+p.build+"-"+p.version;
    case "optifine":return p.version+"-OptiFine_"+p.build;
    case "forge":return p.version+"-forge-"+p.build;
    case "neoforge":return "neoforge-"+p.build;
  }
}
function done(loader:api.Loader){
  return loader==="forge"?"forgeDone":loader==="optifine"?"optifineDone":loader==="quilt"?"quiltDone":loader==="vanilla"?"ready":"loaderDone";
}
const hasIrisCatalog=(l:api.Loader)=>["fabric","neoforge","forge","quilt"].includes(l);
const modded=(l:api.Loader)=>l!=="local" && l!=="vanilla" && l!=="optifine";
async function rescan(){
  locals=await api.localProfiles();
  if(tab==="packs" && kind==="local") {
    q("#versions").innerHTML=versionList();
    enterList();
  }
  dock();
}
async function pickLocal([id,base,engine]:api.LocalProfile){
  if(activeJob())return;
  const p=profile.prefs;
  if(p.instance)p.memory=p.baseMemory;
  // Reuse managed profiles' mods directory when opened from the disk list.
  let loader:api.Loader="local",build=id;
  if(profile.installed.includes(id)){
    const formats:Partial<Record<api.Loader,[string,string]>>={
      fabric:["fabric-loader-","-"+base],quilt:["quilt-loader-","-"+base],
      forge:[base+"-forge-",""],neoforge:["neoforge-",""],optifine:[base+"-OptiFine_",""],
    };
    const format=formats[engine as api.Loader];
    if(format && id.startsWith(format[0]) && id.endsWith(format[1])){
      loader=engine as api.Loader;
      build=id.slice(format[0].length,id.length-format[1].length);
    }else if(engine==="vanilla" && base===id){loader="vanilla";build="";}
  }
  Object.assign(p,{version:base,loader,build,instance:"",pack:""});
  prefsDraft=undefined;
  status={stage:"idle",version:id,percent:0};
  builds=[];noBuild="";
  if(engine==="optifine"||engine==="quilt"||engine==="forge")react(engine);
  paint();
  await persist();
}
function importJar(){
  const input=document.createElement("input");
  input.type="file";input.accept=".jar";
  input.onchange=async()=>{
    const file=input.files?.[0];
    if(!file || activeJob() || !confirm(tr("ofWarning")))return;
    managing=true;error=null;paint();
    try{
      if(file.size>64*1024*1024)throw Error("OptiFine.jar > 64 MB");
      await persist();
      await api.importOptifine(await file.arrayBuffer());
      profile=(await api.snapshot()).profile;
      instances=await api.instances();
      builds=[];
      await rescan();
      react("optifineDone",true);
    }catch(e){problem(e);}
    finally{managing=false;paint();}
  };
  input.click();
}
let builds:string[] = [], choosing = false, modBusy = false;
let section: api.ProjectType | "localMods" | "schematics" = "mod";
let schematics: api.Schematic[] = [];
let needsLitematica = false, schematicNote = "";
let showCatalog=true, buildTerm="", buildQuery="", buildCategory="all", buildPage=0;
let buildResults:api.CatalogPage|undefined;
let buildRequest=0, searchingBuilds=false, downloadingBuild="";
let zipFiles: api.ModFile[] = [], suggestions: api.PresetItem[] = [];
const presetKeys = ["fps_boost","foxy_complete","far_render_voxy","visual_shaders"] as const;
let presetId: typeof presetKeys[number] = "fps_boost";
let presetProgress: api.PresetProgress | null = null;
let presetReport: api.PresetReport | null = null;
let offline = false;
let irisNotice: api.IrisStatus | null = null;
let files:api.ModFile[] = [], hits:api.Hit[] = [];
let query = "", offset = 0, total = 0, loading = false, request = 0;
let removing = "", noBuild = "";

function tooOldForNeo(version:string){
  const match=/^1\.(\d+)(?:\.(\d+))?$/.exec(version);
  return match && (Number(match[1])<20 || Number(match[1])===20 && !Number(match[2]));
}
function loaderBar() {
  const p = profile.prefs, busy = activeJob() ? "disabled" : "";
  if (p.instance && tab === "mods") return `<div class="loader-bar"><button id="mod-instance">${icon("layers")}${esc(instances.find(i=>i.id===p.instance)?.name ?? "")} · ${esc(p.version)} · ${badge(p.loader,p.build)} ${esc(p.build)} ${icon("chevron-down")}</button></div>`;
  const options = builds.includes(p.build) ? builds : [p.build,...builds];
  return `<div class="loader-bar pill-group">
    <button class="game-filter" data-tab="packs">${icon("box")}${esc(p.version)}</button>
    ${(Object.keys(loaderNames) as (keyof typeof loaderNames)[]).map(l=>`<button data-loader="${l}" ${l==="neoforge"&&tooOldForNeo(p.version)?`disabled title="${tr("noBuild")}"`:""} aria-pressed="${p.loader===l}" ${busy}>${loaderNames[l]}</button>`).join("")}
    ${tab==="packs" && api.desktop && (p.loader==="vanilla" || p.loader==="forge") ? `<button id="import-of" ${busy}>${icon("upload")}${tr(p.loader==="forge"?"ofMod":"importOF")}</button>` : ""}
    ${p.loader==="vanilla" || p.loader==="local" ? "" : `<select id="build" aria-label="${tr("loader")}" ${busy || (p.pack || p.instance?"disabled":"")}>
      ${options.map(b=>`<option ${b===p.build?"selected":""}>${esc(b)}</option>`).join("")}</select>`}
    ${profile.packs.length ? `<select id="pack" aria-label="${tr("modpack")}" ${busy}>
      <option value="">${tr("baseProfile")}</option>
      ${profile.packs.map(pack=>`<option value="${esc(pack.id)}" ${pack.id===p.pack?"selected":""}>${esc(pack.name)} · ${esc(pack.version)}</option>`).join("")}
    </select>` : ""}
  </div>${choosing ? `<p>${tr("working")}</p>` : noBuild ? `<p class="err">${esc(noBuild)} · ${tr("noBuild")}</p>` : ""}`;
}

async function selectLoader(loader:api.Loader,version=profile.prefs.version,pack="") {
  if(loader==="local") loader="vanilla";
  if(kind==="local")kind=api.versions.find(([id])=>id===version)?.[1]??"release";
  if (activeJob()) return;
  choosing = true;
  noBuild = "";
  error = null;
  let reloadMods = false;
  if (loader !== "vanilla") paint();
  try {
    const p=profile.prefs;
    const selected=profile.packs.find(x=>x.id===pack);
    const options=loader==="vanilla" || selected ? [] : await api.loaders(version,loader);
    if (loader!=="vanilla" && !options.length && !selected) {
      noBuild = loaderNames[loader]+" "+version;
      return;
    }
    const switchedLoader = loader !== p.loader;
    const previous = loader===p.loader && version===p.version && !p.pack ? p.build : "";
    const selection = {version,loader,pack,instance:"",build:selected?.build || previous || options[0] || "",
      memory:p.instance ? p.baseMemory : p.memory};
    await savePrefs({...p,...selection});
    Object.assign(p,selection);
    builds=options;
    prefsDraft = undefined;
    status={stage:"idle",percent:0,version:profileId(p)};
    if ((pack || switchedLoader) && loader !== "vanilla") react(loader);
    else {
      const kind = api.versions.find(([id]) => id === version)?.[1];
      react(kind === "old_alpha" || kind === "old_beta" || /^1\.0(?:\.|$)/.test(version) ? "classicVersion" : "release");
    }
    offset=0;
    reloadMods = tab === "mods";
  } catch(e){recordProblem(e);}
  finally {
    choosing=false;
    if (reloadMods) void loadMods();
    else paint();
  }
}

async function loadMods(notice: api.IrisStatus | null = null){
  const seq=++request;
  loading=true;
  error=null;
  removing="";
  hits=[]; files=[]; total=0;
  zipFiles=[]; suggestions=[]; presetReport=null; offline=false; irisNotice=notice;
  schematics=[]; needsLitematica=false; schematicNote="";
  paint();
  try {
    await saving;
    const p=profile.prefs;
    if(section==="schematics"){
      if(api.desktop && showCatalog && !buildResults && !searchingBuilds) void searchBuilds();
      if(!api.desktop || !p.instance) return;
      const items=await api.listSchematics(p.instance);
      if(seq!==request) return;
      schematics=items;
      if(items.length){
        const installed=await api.checkLitematica(p.instance);
        if(seq===request) needsLitematica=!installed.litematica || !installed.malilib;
      }
      return;
    }
    if((!modded(p.loader) && section!=="resourcepack") || !api.desktop) return;
    if(section==="shader" && !hasIrisCatalog(p.loader))section="mod";
    const kind = section;
    const catalog = kind !== "localMods";
    const tips = section === "mod" && !query.trim() && offset === 0;
    const failed = (e: unknown) => { log("error",String(e)); return null; };
    const [local,zips,result,recommended] = await Promise.all([
      section==="resourcepack" ? [] : api.listMods(),
      section==="shader" || tips ? api.listShaders() : section==="resourcepack" ? api.listResources() : [],
      catalog ? api.projects(query.trim(),kind,p,offset).catch(failed) : null,
      tips ? api.modPreset(presetId,p.loader) : null,
    ]);
    if(seq!==request) return;
    files=local;
    zipFiles=zips;
    suggestions=recommended ?? [];
    offline=catalog && !result;
    hits=result?.hits || [];
    total=result?.total_hits || 0;
  } catch(e){if(seq===request)problem(e);}
  finally {if(seq===request){loading=false;if(tab==="mods")paint();}}
}

function renderQuote() {
  const bubble = q("#quote");
  const text = reactions.text(profile.prefs.language);
  if (bubble.textContent !== text && (tab === "home" || reactions.recent)) {
    const line = document.createElement("span");
    line.className = "state-change";
    line.textContent = text;
    bubble.replaceChildren(line);
  }
  bubble.classList.toggle("feedback", tab !== "home" && reactions.recent);
}

let quoteTimer = 0;
function react(event: Reaction, happy = false, report?:api.ModReport) {
  if (!reactions.choose(event,report && {updated:report.updated.length,added:report.dependencies.length,
    disabled:report.incompatible.length+report.duplicates.length})) return;
  if (happy) grove?.mood("happy");
  renderQuote();
  clearTimeout(quoteTimer);
  quoteTimer = window.setTimeout(renderQuote, 6050);
}

let auditing = false;
let lastAudit: {prefs:Prefs; report:api.ModReport} | undefined;

function reportList(label:string, names:string[], warn=false) {
  const title = `${label} (${names.length})`;
  return names.length ? `<details class="${warn?"warn":""}"><summary>${title}</summary><ul>${names.map(name=>`<li>${esc(name)}</li>`).join("")}</ul></details>` : `<div>${title}</div>`;
}

function reportResult(event:"autoFixed"|"migrated", r:api.ModReport) {
  log(event==="autoFixed"?"modReport":"migrateTitle",profile.prefs.version+" · "+profile.prefs.loader);
  for(const [key,items] of [["modsUpdated",r.updated],["depsAdded",r.dependencies],["modsOff",r.incompatible],["dupesOff",r.duplicates],["unknownMods",r.unknown]] as const)
    log(key,`(${items.length}) ${items.join(", ")}`);
  if (r.warnings.includes("distant_horizons_without_iris")) log("dhWarning");
  react(event,true,r);
}

function auditBar() {
  const p = profile.prefs, prev = lastAudit?.prefs;
  const same = prev && prev.instance===p.instance && prev.pack===p.pack && prev.version===p.version && prev.loader===p.loader && prev.gameDir===p.gameDir;
  const r = same && lastAudit?.report;
  return `<div class="audit-bar"><button class="mint-action" data-audit ${activeJob()||loading?"disabled":""}>
    ${icon("refresh-cw")}<span data-audit-step>${tr(auditing?"auditing":"auditMods")}</span></button>
    ${r && r.warnings.includes("distant_horizons_without_iris") ? `<strong role="alert">${tr("dhWarning")}</strong>` : ""}
    ${r ? `<details class="mod-report"><summary>${tr("modReport")}</summary>
      ${reportList(tr("modsUpdated"),r.updated)}${reportList(tr("depsAdded"),r.dependencies)}
      ${reportList(tr("modsOff"),r.incompatible,true)}${reportList(tr("dupesOff"),r.duplicates,true)}
      ${r.unknown.length?reportList(tr("unknownMods")+" · "+tr("unchanged"),r.unknown):""}
    </details>`:""}</div>`;
}

async function auditMods() {
  if(activeJob() || !modded(profile.prefs.loader)) return;
  auditing = modBusy = true;
  error = null;
  lastAudit = undefined;
  paint();
  try {
    await saving;
    const prefs = {...profile.prefs};
    const report = await api.auditMods(prefs, step => {
      document.querySelectorAll("[data-audit-step]").forEach(label => label.textContent = step);
    });
    lastAudit = {prefs,report};
    if(status.stage==="crash") status = {stage:"idle",version:profileId(prefs),percent:0};
    reportResult("autoFixed",report);
    if(tab==="mods") await loadMods();
  } catch(e) { problem(e); }
  finally { auditing = modBusy = false; paint(); }
}

let toggledMod = "";
async function manageMod(action:"install"|"toggle"|"delete",name:string,tip?:api.PresetItem){
  if(activeJob())return;
  modBusy=true;
  error=null;
  const kind = tip?.shader ? "shader" : section;
  let notice: api.IrisStatus | null = null;
  const title = tip?.title ?? hits.find(h => h.project_id === name)?.title ?? "";
  paint();
  try{
    await saving;
    if(action==="install"){
      if (kind === "localMods" || kind === "schematics") return;
      notice=await api.installMod(profile.prefs,name,kind);
      if(kind==="modpack"){
        const saved=(await api.snapshot()).profile;
        profile.packs=saved.packs;
        profile.prefs=saved.prefs;
        builds=[];
      }
      react(kind==="resourcepack" ? "resourcePack" : kind==="shader" ? "shaderPack" : kind==="modpack" ? "pack" : /shader|\biris\b|шейдер/i.test(title) ? "shader" : "mod", true);
    } else if(kind==="resourcepack"){
      if(action==="delete")await api.deleteResource(profile.prefs,name);
    } else if (kind==="shader") {
      if (action==="delete") await api.deleteShader(profile.prefs,name);
    } else {
      await api.changeMod(profile.prefs,name,action==="delete");
      if (action === "toggle") {
        const enable = name.endsWith(".disabled");
        toggledMod = enable ? name.slice(0,-9) : name+".disabled";
        react(enable ? "enabled" : "disabled");
      }
    }
    await loadMods(section===kind ? notice : null);
  }catch(e){problem(e);}
  finally {
    modBusy=false;
    paint();
    toggledMod = "";
  }
}

const irisId = "YL57xq9U";
const sodiumId = "AANobbMI";
const hasMod = (project: string, enabledOnly = false) =>
  files.some(([name,id]) => id === project && (!enabledOnly || !name.endsWith(".disabled")));

function progressLabel(p:api.PresetProgress) {
  return `${tr("presetBusy")} ${p.current}/${p.total}: ${p.title}…`;
}

async function installPreset() {
  if(activeJob() || !suggestions.length) return;
  modBusy=true;
  error=null;
  presetReport=null;
  presetProgress={current:1,total:suggestions.length,title:suggestions[0].title};
  paint();
  try {
    await saving;
    const report=await api.installPreset(profile.prefs,presetId,p=>{
      presetProgress=p;
      const label=q("#preset-label");
      if(label) label.textContent=progressLabel(p);
    });
    presetProgress=null;
    react("presetDone",true);
    presetReport=report;
    [files,zipFiles]=await Promise.all([api.listMods(),api.listShaders()]);
  } catch(e) { problem(e); }
  finally { presetProgress=null; modBusy=false; paint(); }
}

function recommendations(disabled: string) {
  if (!suggestions.length) return "";
  const tabs=presetKeys.map(key=>`<button data-preset="${key}" aria-pressed="${key===presetId}" ${disabled}>${tr(key)}</button>`).join("");
  const groups=[false,true].map(shader=>{
    const chips=suggestions.filter(h=>h.shader===shader).map(h=>{
      const installed=(shader?zipFiles:files).some(([,id])=>id===h.id);
      return `<button data-tip="${h.id}" title="${tr(installed?"modReady":"install")} · ${esc(h.slug)}"
        ${installed?"disabled":disabled}>${icon(installed?"check":"download")}${esc(h.title)}</button>`;
    }).join("");
    return chips ? `<div class="tip-group"><span>${tr(shader?"shader":"presetMods")}</span><div>${chips}</div></div>` : "";
  }).join("");
  const r=presetReport, p=presetProgress;
  return `<section id="recommendations" class="content-shelf" ${query.trim()?"hidden":""}>
    <h3>${icon("sparkles")}${tr("recommend")}</h3>
    <div class="preset-tabs pill-group">${tabs}</div>
    <button id="install-preset" ${disabled}>${icon("download")}<span id="preset-label" aria-live="polite">${p?esc(progressLabel(p)):tr("presetInstall")+" · "+suggestions.length}</span></button>
    ${p?`<progress id="preset-meter" max="100" value="${status.stage==="downloading"?status.percent:0}" aria-label="${tr("presetBusy")}"></progress>`:""}
    ${r?`<small role="status">${tr("presetAdded")} ${r.installed} · ${tr("presetExisting")} ${r.existing} · ${tr("presetSkipped")} ${r.skipped.length}
      ${r.skipped.length?"— "+esc(r.skipped.join(", ")):""}</small>`:""}
    ${groups}
    ${hasMod(sodiumId,true) && !hasMod(irisId) ? `<small>${tr("irisHint")}</small>` : ""}
  </section>`;
}

function zipList(disabled:string) {
  const resources=section==="resourcepack";
  if (loading) return "";
  const message = resources?"resourceHint":irisNotice==="required" ? "irisMissing" : irisNotice==="installed" ? "irisAdded" :
    hasMod(irisId,true) ? "chooseShader" : hasMod(irisId) ? "irisOff" : "irisAuto";
  return `<section class="content-shelf shader-files">
    <h3>${icon(resources?"layers":"sun")}${tr(resources?"resourceLocal":"shaderLocal")} <span>${zipFiles.length}</span></h3>
    <small role="status" class="${message==="irisMissing"?"err":""}">${tr(message)}</small>
    ${zipFiles.map(([name])=>`<div class="shader-file">
      <span>${esc(name)}</span>
      ${removing===name ? `<button class="danger" data-delete="${esc(name)}" ${disabled}>${tr("confirmMod")}</button>
        <button data-cancel="1">${tr("cancel")}</button>` :
        `<button title="${tr(resources?"removeResource":"removeShader")}" data-remove="${esc(name)}" ${disabled}>${icon("trash-2")}</button>`}
    </div>`).join("")}
  </section>`;
}

async function searchBuilds(page=0, speak=false){
  const seq=++buildRequest;
  if(!page) buildQuery=buildTerm.trim();
  else buildTerm=buildQuery;
  buildPage=page;
  buildResults=undefined;
  searchingBuilds=true;
  schematicNote="";
  if(speak) react("buildSearch");
  paint();
  try{
    const results=await api.searchBuilds(buildQuery,buildCategory,page);
    if(seq===buildRequest) buildResults=results;
  }catch(e){
    if(seq===buildRequest) log("error",String(e));
  }finally{
    if(seq===buildRequest){
      searchingBuilds=false;
      if(tab==="mods" && section==="schematics" && showCatalog) paint();
    }
  }
}

function schematicPanel(disabled:string){
  const p=profile.prefs;
  const tabs=`<div class="schematic-tabs pill-group">
    <button data-schematics="catalog" aria-pressed="${showCatalog}">${icon("layers")}${tr("buildCatalog")}</button>
    <button data-schematics="local" aria-pressed="${!showCatalog}">${icon("folder")}${tr("mySchematics")} (${loading?"…":schematics.length})</button>
  </div>`;
  const banner=!needsLitematica ? "" : (p.loader==="fabric" || p.loader==="neoforge") ? `
    <section class="content-shelf schematic-install">
      <span>${p.loader==="neoforge"?tr("neoPorts")+" · Forgematica + MaFgLib":tr("schematicMissing")}</span>
      <button class="mint-action" id="litematica-install" ${disabled}>${icon("download")}${tr(showCatalog?"installBuildMods":"installLitematica")}</button>
    </section>`:`<p class="schematic-note">${tr("schematicMissing")} · Litematica + MaLiLib</p>`;
  const note=schematicNote?`<output class="schematic-note" role="status">${esc(schematicNote)}</output>`:"";
  if(!showCatalog) return tabs+note+banner+localSchematics(disabled);

  const local=new Set(schematics.map(s=>s.filename.toLowerCase()));
  const cards=buildResults?.hits.map((build,i)=>{
    const installed=build.files.every(name=>local.has(name.toLowerCase()));
    const format=build.filename.slice(build.filename.lastIndexOf(".")).toLowerCase();
    const progress=downloadingBuild===build.url;
    return `<article class="build-card">
      <div class="build-cover">
        <img src="${esc(build.preview)}" alt="${esc(build.title)}" loading="lazy" referrerpolicy="no-referrer">
        <span>${esc(format)}${format===".zip"?" · "+build.files.length:""}</span>
      </div>
      <div class="build-info"><strong title="${esc(build.title)}">${esc(build.title)}</strong>
        <small title="${esc(build.author)}">${esc(build.author)}</small>
        <div class="build-actions">
          ${build.files.some(hasPaletteFormat)?`<button class="mint-action" data-build-materials="${i}">${icon("box")}${tr("inspectBuild")}</button>`:""}
          <button data-install-build="${i}" ${installed||loading?"disabled":disabled}>
            ${installed?tr("buildInstalled")+icon("check"):progress?tr("working"):icon("download")+tr("install")}
          </button>
        </div>
      </div>
    </article>`;
  }).join("");
  const controls=`<form id="build-search" class="search" autocomplete="off">${icon("search")}
    <input id="build-term" maxlength="100" aria-label="${tr("buildSearch")}" placeholder="${tr("buildSearch")}" value="${esc(buildTerm)}">
    <button class="mint-action" ${disabled}>${tr("find")}</button>
  </form>
  <div class="filters build-filters pill-group">
    ${(["all","farms","houses","redstone","decor"] as const).map(key=>
      `<button data-build-category="${key}" aria-pressed="${buildCategory===key}" ${disabled}>${tr(key==="all"?"allBuilds":key)}</button>`).join("")}
  </div>`;
  const pages=buildPage || buildResults?.has_more ? `<div class="pages">
    <button data-build-page="${buildPage-1}" ${!buildPage||searchingBuilds?"disabled":disabled}>${tr("prevPage")}</button>
    <span>${buildPage+1}</span>
    <button data-build-page="${buildPage+1}" ${!buildResults?.has_more?"disabled":disabled}>${tr("nextPage")}</button>
  </div>`:"";
  const empty=searchingBuilds?tr("working"):buildResults?tr("empty"):tr("catalogOffline");
  const choose=!p.instance?`<button class="mint-action" id="mod-instance" ${disabled}>${icon("layers")}${tr("selectSchematicInstance")}</button>`:"";
  return tabs+controls+note+banner+choose+`<div class="mod-list" id="build-results" aria-busy="${searchingBuilds}">
    ${cards?`<div class="build-grid">${cards}</div>`:`<p role="status">${empty}</p>`}
  </div>`+pages;
}

function localSchematics(disabled:string){
  const p=profile.prefs;
  if(!p.instance) return `<button id="mod-instance" class="mint-action" ${disabled}>${icon("layers")}${tr("selectSchematicInstance")}</button>`;
  const busy=loading?"disabled":disabled;
  const date=new Intl.DateTimeFormat(p.language,{dateStyle:"short",timeStyle:"short"});
  const numbers=new Intl.NumberFormat(p.language,{maximumFractionDigits:1});
  const rows=schematics.map(({filename,metadata,size,modified})=>{
    const name=metadata?.name?.trim() || filename;
    const format=filename.slice(filename.lastIndexOf(".")).toLowerCase();
    const dims=metadata?.enclosing_size;
    const blocks=metadata?.total_blocks;
    const bytes=size<1024 ? size+" B" : size<1048576 ? numbers.format(size/1024)+" KiB" : numbers.format(size/1048576)+" MiB";
    const details=[name!==filename?filename:"",metadata?.author,bytes,date.format(modified)].filter(Boolean).join(" · ");
    return `<article class="project schematic">
      ${icon("box")}<div><strong>${esc(name)}</strong>
      <small><b>${esc(format)}</b>${dims?`${dims.x}×${dims.y}×${dims.z}`:""}
      ${blocks!=null?tr("schematicBlocks")+" "+numbers.format(blocks):""}</small>
      <small>${esc(details)}</small></div>
      ${hasPaletteFormat(filename)?`<button class="get-mod" data-materials="${esc(filename)}" ${busy}>${tr("inspectBuild")}</button>`:""}
      <button data-schematic-copy="${esc(filename)}" title="${tr("schematicCopy")}" aria-label="${tr("schematicCopy")}" ${busy}>${icon("copy")}</button>
      <button class="danger" data-schematic-delete="${esc(filename)}" title="${tr("remove")}" aria-label="${tr("remove")}" ${busy}>${icon("trash-2")}</button>
    </article>`;
  }).join("");
  return `<div class="schematic-tools">
    <button class="mint-action" id="schematic-import" ${busy}>${icon("plus")}${tr("importSchematic")}</button>
    <button class="mint-action" id="schematic-open" ${busy}>${icon("folder")}${tr("schematicFolder")}</button>
    <button id="schematic-refresh" title="${tr("refresh")}" aria-label="${tr("refresh")}" ${busy}>${icon("refresh-cw")}</button>
  </div>
  <div id="schematic-list" class="mod-list">
    <div class="schematic-drop">${icon("upload")} ${busy?tr("working"):tr("dropSchematics")}
      <small>.litematic · .schem · .schematic · .nbt</small></div>
    ${rows}
  </div>`;
}

async function changeSchematic(action:"import"|"install"|"delete"|"copy"|api.CatalogBuild, filename="", toId="", paths:string[]|null=null){
  const id=profile.prefs.instance;
  if(!id || activeJob() || loading || section!=="schematics") return;
  modBusy=true;
  downloadingBuild=typeof action==="object"?action.url:"";
  schematicNote="";
  paint();
  let note="";
  let missingMods:boolean|undefined;
  try {
    await saving;
    if(typeof action==="object"){
      const result=await api.installBuild(id,action);
      missingMods=result.needs_litematica;
      react("buildDownloaded",true);
    } else if(action==="import"){
      const [count,skipped]=await api.importSchematic(id,paths);
      if(count) react("schematicImported",true);
      if(skipped) note=tr("schematicSkipped")+" — "+skipped;
    } else if(action==="install"){
      await api.installLitematica(id);
      react("litematicaInstalled",true);
    } else if(action==="copy"){
      note=tr(await api.copySchematic(id,toId,filename)?"schematicCopied":"schematicExists");
    } else {
      await api.deleteSchematic(id,filename);
    }
  } catch(e){
    log("error",String(e));
    note=String(e).includes("No compatible version") ? tr("noLitematica") :
      String(e)==="schematic_exists"?tr("schematicExists"):downloadingBuild?tr("buildFailed"):String(e);
  } finally {
    if(tab==="mods" && section==="schematics" && profile.prefs.instance===id){
      await loadMods();
      if(missingMods!==undefined && profile.prefs.instance===id) needsLitematica=missingMods;
      schematicNote=note;
    }
    downloadingBuild="";
    modBusy=false;
    paint();
  }
}

function hasPaletteFormat(filename:string) {
  return /\.(litematic|schem|schematic)$/i.test(filename);
}

function catalogMaterials(index:number) {
  const build=buildResults?.hits[index];
  if(!build) return;
  const files=build.files.filter(hasPaletteFormat);
  if(files.length===1) return void materialDialog(files[0],build);
  const modal=dialog(build.title,files.map((name,i)=>
    `<button class="material-file" data-file="${i}">${icon("box")}${esc(name)}</button>`).join(""));
  modal.querySelectorAll<HTMLButtonElement>("[data-file]").forEach(button=>{
    button.onclick=()=>void materialDialog(files[Number(button.dataset.file)],build);
  });
}

let disposeModel:(()=>void)|undefined;
async function materialDialog(filename:string,build?:api.CatalogBuild) {
  const modal=dialog(tr("inspectTitle"),`<div id="materials" role="status">${esc(build?.title||filename)} · ${tr("working")}</div>`,"materials-dialog");
  const body=q("#materials");
  const local=schematics.find(s=>s.filename.toLowerCase()===filename.toLowerCase());
  const request=build && !local ? api.previewCatalogSchematic(build.url,filename)
    : api.getSchematicMaterials(profile.prefs.instance,local?.filename??filename);
  const data=await request.catch(error=>{
    body.textContent=["preview_download","catalog_expired"].includes(String(error))?tr("previewError"):tr("materialError");
    return null;
  });
  if(!modal.open || !body.isConnected) return;
  if(!data) return;
  const ids=data.materials.map(m=>m.block_id).slice(0,4096);
  const atlas=await makeAtlas(ids,data.preview.palette,api.getBlockTextures);
  if(!modal.open || !body.isConnected) return;
  react("schematicMaterials",true);
  const lang=profile.prefs.language;
  const format=new Intl.NumberFormat(lang,{useGrouping:true}).format;
  const plural=new Intl.PluralRules(lang);
  function unit(n:number,stack=false) {
    const form=plural.select(n);
    const words=lang==="ru"
      ? stack?["стак","стака","стаков"]:["шалкер","шалкера","шалкеров"]
      : stack?["stack","stacks","stacks"]:["shulker box","shulker boxes","shulker boxes"];
    return format(n)+" "+words[form==="one"?0:form==="few"?1:2];
  }
  function packed(m:api.Material) {
    return [m.shulkers && unit(m.shulkers),m.stacks && unit(m.stacks,true),
      m.remainder && format(m.remainder)+(lang==="ru"?" шт.":" pcs")].filter(Boolean).join(" + ");
  }
  const summary=`${data.dimensions.join(" × ")} · ${tr("schematicBlocks")}: ${format(data.total_blocks)} · ${tr("materialTotal")}: ~${unit(data.total_shulkers)}`;
  body.removeAttribute("role");
  body.innerHTML=`<div class="inspect-meta"><strong>${esc(data.name)}</strong>
    ${build?`<small>${esc(build.author)}</small>`:""}<p>${summary}</p></div>
    <div class="inspect-columns">
    <section class="model-view">
      <div class="model-scene"><canvas aria-label="${tr("inspectTitle")}"></canvas>
        <span>3D · ${data.preview.step>1?"1∶"+data.preview.step:"1∶1"}</span>
        <button title="${tr("resetView")}" aria-label="${tr("resetView")}">${icon("refresh-cw")}</button>
      </div>
      <small>${tr("orbitHint")}</small>
      <label>${tr("modelLayer")} <input type="range" min="1" step="1"><output></output></label>
    </section>
    <section class="material-table">
    <strong>${tr("blockList")} · ${format(data.materials.length)}</strong>
    <div class="material-controls">
      <input type="text" autocomplete="off" aria-label="${tr("materialSearch")}" placeholder="${tr("materialSearch")}">
      <select aria-label="${tr("blockList")}"><option>${tr("packed")}</option><option>${tr("pieces")}</option></select>
    </div>
    <div class="material-header"><button data-sort="name">${tr("materialName")}</button><button data-sort="count">${tr("materialCount")} ↓</button></div>
    <ul tabindex="0"></ul></section></div>
    <div class="material-actions"><output></output><button class="mint-action">${icon("copy")}${tr("copyMaterials")}</button></div>`;
  const view=q(".model-view");
  try {
    disposeModel=showModel(view,data.preview,atlas);
    modal.onclose = async () => {
      const dispose = disposeModel;
      await waitForMotion(modal);
      if (!modal.open && disposeModel === dispose) {
        dispose?.();
        disposeModel = undefined;
      }
    };
  } catch {
    view.textContent=tr("modelError");
  }
  const search=q<HTMLInputElement>(".material-controls input");
  const mode=q<HTMLSelectElement>("#materials select");
  const list=q("#materials ul");
  const quantity=(m:api.Material)=>mode.selectedIndex?format(m.count):`${packed(m)} (${format(m.count)})`;
  const render=()=>{
    const term=search.value.trim().toLowerCase();
    list.innerHTML=data.materials.filter(m=>m.name.toLowerCase().includes(term)||m.block_id.toLowerCase().includes(term))
      .map(m=>`<li><img width="24" height="24" alt="" src="${atlas.icons.get(m.block_id)??atlas.icons.get("")}"><span>${esc(m.name)}<small>${esc(m.block_id)}</small></span><b>${quantity(m)}</b></li>`).join("")
      || `<li>${tr("empty")}</li>`;
  };
  search.oninput=mode.onchange=render;
  let sort="count",direction=-1;
  const headers=body.querySelectorAll<HTMLButtonElement>("[data-sort]");
  for(const header of headers) header.onclick=()=>{
    const key=header.dataset.sort!;
    direction=sort===key?-direction:key==="count"?-1:1;
    sort=key;
    data.materials.sort((a,b)=>direction*(sort==="name"?a.name.localeCompare(b.name):a.count-b.count));
    for(const button of headers) button.textContent=(button.dataset.sort==="name"?tr("materialName"):tr("materialCount"))
      +(button===header?(direction>0?" ↑":" ↓"):"");
    render();
    list.scrollTop=0;
  };
  render();
  search.focus();
  const output=q(".material-actions output");
  q(".material-actions button").onclick=async()=>{
    const rows=data.materials.map(m=>`[ ] ${m.name} (${m.block_id}) — ${quantity(m)}`);
    try {
      await navigator.clipboard.writeText([data.name,summary,...rows].join("\n"));
      output.textContent=tr("materialCopied");
    } catch {
      output.textContent=tr("copyError");
    }
  };
}

function schematicDialog(filename:string, remove:boolean){
  if(remove){
    const modal=dialog(tr("confirmMod"),`<p class="schematic-note">${esc(filename)}</p>
      <button class="danger" id="confirm-schematic">${icon("trash-2")}${tr("remove")}</button>`);
    q("#confirm-schematic").onclick=()=>{modal.close();void changeSchematic("delete",filename);};
    return;
  }
  const options=instances.filter(i=>i.id!==profile.prefs.instance).map(i=>
    `<div class="instance-row"><button data-destination="${esc(i.id)}">${icon(i.icon)}
      <span>${esc(i.name)}<small>${esc(i.game_version)} · ${badge(i.loader,i.loader_version)}</small></span>${icon("copy")}</button></div>`).join("");
  const modal=dialog(tr("schematicCopy"),`<p class="schematic-note">${esc(filename)}</p>
    <div class="instance-list">${options||tr("noDestination")}</div>`);
  for(const button of modal.querySelectorAll<HTMLButtonElement>("[data-destination]")){
    button.onclick=()=>{modal.close();void changeSchematic("copy",filename,button.dataset.destination);};
  }
}


function modPanel(){
  const p=profile.prefs;
  const disabled=activeJob()?"disabled":"";
  const controls=`${loaderBar()}<div class="filters mod-tabs pill-group">
    ${(["mod","modpack","shader","resourcepack","localMods","schematics"] as const).filter(t=>t!=="shader"||hasIrisCatalog(p.loader)).map(t=>`<button data-section="${t}" aria-pressed="${section===t}">${tr(t)}</button>`).join("")}
  </div>`;
  if(api.desktop && section==="schematics") return controls+schematicPanel(disabled);
  if(!api.desktop || (!modded(p.loader) && section!=="resourcepack"))return controls+`<p class="hint">${tr(api.desktop?"pickLoader":"desktopOnly")}</p>`;
  const local=section==="localMods";
  const rows=local ? files.map(([name])=>{
    const off=name.endsWith(".disabled");
    return `<article class="project ${off?"off":""}">${icon("puzzle")}
      <strong>${esc(name.replace(/\.disabled$/,""))}</strong>
      ${removing===name ? `<button class="danger" data-delete="${esc(name)}" ${disabled}>${tr("confirmMod")}</button>
      <button data-cancel="1">${tr("cancel")}</button>` :
      `<button class="mod-switch${name===toggledMod?" toggled":""}" role="switch" aria-checked="${!off}" aria-label="${tr(off?"enableMod":"disableMod")} ${esc(name)}" data-toggle="${esc(name)}" ${disabled}></button>
      <button title="${tr("removeMod")}" data-remove="${esc(name)}" ${disabled}>${icon("trash-2")}</button>`}
    </article>`;
  }).join("") : hits.map(h=>projectCard(h,disabled)).join("");
  const filters=section==="shader" || section==="resourcepack" ? zipList(disabled) : section==="mod" ? recommendations(disabled) : "";
  const placeholder=section==="resourcepack"?"resourceSearch":section==="shader" ? "shaderSearch" : section==="mod" ? "modSearch" : "packSearch";
  const results=loading ? tr("working") : offline ? tr("catalogOffline") : tr("empty");
  return controls+(local ? "" : `<form id="mod-search" class="search" autocomplete="off">${icon("search")}
    <input id="mod-term" maxlength="128" aria-label="${tr(placeholder)}" placeholder="${tr(placeholder)}" value="${esc(query)}" ${presetProgress?"disabled":""}><button ${presetProgress?"disabled":""}>${tr("find")}</button></form>`) +
    (section==="modpack" ? `<small class="pack-note">${tr("newProfile")}</small>` : "") +
    `<div class="mod-list">${local?auditBar():""}${filters}${rows||`<p>${results}</p>`}</div>` +
    pagination(local);
}

function projectCard(h:api.Hit,disabled:string){
    const p=profile.prefs;
    const installed=section==="modpack" ? profile.packs.some(a=>a.project===h.project_id && a.version===p.version && a.loader===p.loader) : (section==="shader"||section==="resourcepack"?zipFiles:files).some(([,id])=>id===h.project_id);
    const logo=h.icon_url?.startsWith("https://cdn.modrinth.com/") ? `<img draggable="false" loading="lazy" alt="" src="${esc(h.icon_url)}">` : icon("box");
    return `<article class="project">${logo}<div><strong>${esc(h.title)}</strong>
      <small>${esc(h.author)} · ${icon("download")} ${h.downloads.toLocaleString(p.language)}</small></div>
      <button class="get-mod" data-project="${esc(h.project_id)}" ${installed?"disabled":disabled}>${icon(installed?"check":"download")}${tr(installed?"modReady":"install")}</button></article>`;
}

function pagination(local:boolean){
  return `${!local && total>12 ? `<div class="pages"><button data-offset="${offset-12}" ${offset?"":"disabled"}>${tr("prevPage")}</button>
    <span>${offset+1}–${offset+hits.length} / ${total}</span>
    <button data-offset="${offset+12}" ${offset+hits.length>=total?"disabled":""}>${tr("nextPage")}</button></div>`:""}`;
}

function bindMods(){
  const search=q<HTMLFormElement>("#build-search");
  if(search){
    const input=q<HTMLInputElement>("#build-term");
    input.oninput=()=>{buildTerm=input.value;};
    search.onsubmit=e=>{e.preventDefault();void searchBuilds(0,true);};
  }
  const build=q<HTMLSelectElement>("#build"), pack=q<HTMLSelectElement>("#pack");
  if (build) build.onchange = () => {
    setPref("build", build.value);
    if (profile.prefs.loader !== "vanilla" && profile.prefs.loader !== "local") react(profile.prefs.loader);
  };
  if(pack)pack.onchange=()=>{
    const selected=profile.packs.find(item=>item.id===pack.value);
    void selectLoader(selected?.loader || profile.prefs.loader,selected?.version,pack.value);
  };
  const form=q<HTMLFormElement>("#mod-search");
  if(form){
    const input=q<HTMLInputElement>("#mod-term");
    input.oninput=()=>{
      query=input.value;
      const tips=q("#recommendations");
      if (tips) tips.hidden=!!query.trim();
      else if (section==="mod" && !query.trim()) {offset=0;void loadMods();}
    };
    form.onsubmit=e=>{e.preventDefault();offset=0;void loadMods();};
  }
}

function versionList() {
  if(kind==="local")return locals.filter(([id])=>id.toLowerCase().includes(term.trim().toLowerCase())).map(([id,base,engine])=>{
    const selected=profileId(profile.prefs)===id;
    return `<button class="item" data-local="${esc(id)}" aria-pressed="${selected}" ${activeJob()?"disabled":""}>
      ${badge(engine)}<span class="version-copy"><b title="${esc(id)}">${esc(id)}</b><small>${base===id?tr("disk"):esc(base)}</small></span>${icon(selected?"check":"chevron-right")}</button>`;
  }).join("") || `<p>${tr("empty")}</p>`;
  const list = api.versions.filter(([id,type]) => type === kind && id.toLowerCase().includes(term.trim().toLowerCase()));
  return list.map(([v]) => {
    const selected = v === profile.prefs.version && profile.prefs.loader!=="local";
    return `<button class="item" data-version="${esc(v)}" aria-pressed="${selected}" ${activeJob() ? "disabled" : ""}>
      ${badge(selected?profile.prefs.loader:"vanilla")}<span class="version-copy"><b title="${esc(v)}">${esc(v)}</b><small>${tr(profile.installed.includes(selected ? profileId(profile.prefs) : v) ? "installed" : kind)}</small></span>
      ${icon(selected ? "check" : "chevron-right")}</button>`;
  }).join("") || `<p>${tr("empty")}</p>`;
}

function versions() {
  return `${instanceBar()}${loaderBar()}<div class="version-tools"><label class="search">${icon("search")}<input id="search" autocomplete="off" aria-label="${tr("search")}" placeholder="${tr("search")}" value="${esc(term)}"></label>
    <div class="filters pill-group">${(["release","snapshot","old_beta","old_alpha","local"] as const).map(k =>
      `<button data-kind="${k}" aria-pressed="${kind === k}">${tr(k==="local"?"disk":k)}</button>`).join("")}</div>
    </div><div id="versions">${versionList()}</div>`;
}

async function scanJava() {
  if (!api.desktop || scanning) return;
  scanning = true;
  if (tab === "java") paint();
  try { runtimes = await api.listJava(); }
  catch (e) { problem(e); }
  finally {
    scanning = false;
    if (tab === "java") paint();
  }
}

async function installJava(major: number) {
  if (!api.desktop || activeJob()) return;
  error = null;
  installing = major;
  react("java");
  paint();
  try {
    await api.installJava(major);
    log("installed", "Temurin " + major);
    await scanJava();
  } catch (e) { problem(e); }
  finally { installing = 0; paint(); }
}

function javaPanel() {
  return `<p>${tr("auto")}</p>
    <h3>${tr("found")}<button id="refresh" title="${tr("refresh")}" ${!api.desktop || scanning || installing ? "disabled" : ""}>${icon("refresh-cw")}</button></h3>
    ${scanning ? tr("scanning") : runtimes?.map(([major,path,portable]) =>
      `<div class="runtime"><b>Java ${major} · ${tr(portable ? "portable" : "system")}</b><small>${esc(path)}</small></div>`).join("") ||
      `<p>${tr(api.desktop ? "empty" : "desktopOnly")}</p>`}
    <h3>Eclipse Temurin · x64</h3>
    ${[8,17,21,25].map(major => {
      const found = runtimes?.some(([m,,portable]) => m === major && portable);
      return `<button class="item" data-java="${major}" ${!api.desktop || activeJob() || scanning || found ? "disabled" : ""}>
        ${icon("coffee")}<b>Temurin ${major}</b><small>${tr(installing === major ? "loading" : found ? "installed" : "install")}</small>
        ${icon(found ? "check" : "download")}</button>`;
    }).join("")}`;
}

let hasBackground = false;
let customUrl = "";
let loadingBackground = false;

function backgroundControls() {
  const {background, dimming} = profile.prefs;
  const choices: api.Background[] = ["forest", "aurora", "sunset", "midnight"];
  if (hasBackground) choices.push("custom");
  return `<div class="background-controls">
    <div class="background-title"><strong>${tr("background")}</strong>
      <button data-bg="reset">${icon("rotate-ccw")}${tr("resetBackground")}</button></div>
    <div class="background-options">${choices.map(id => `
      <button data-bg="${id}" aria-pressed="${background === id}">
        <i data-sky="${id}">${id === "forest" ? icon("trees") : id === "custom" ? icon("images") : ""}</i>
        ${tr(id === "custom" ? "myBackground" : id)}${icon("check")}
      </button>`).join("")}</div>
    <button data-bg="upload" ${api.desktop ? "" : "disabled"}>${icon("upload")}${tr("uploadBackground")}</button>
    <label><span>${tr("dimming")}</span><b>${dimming}%</b>
      <input type="range" min="20" max="85" value="${dimming}" data-dimming></label>
  </div>`;
}

function applyBackground() {
  const {background, dimming} = profile.prefs;
  const layer = q("#wallpaper");
  layer.dataset.sky = background;
  layer.style.backgroundImage = background === "custom" ? `url("${customUrl}")` : "";
  layer.style.opacity = String(1 - dimming / 100);
  grove?.background(background === "forest", dimming);
}

async function loadBackground(pick: boolean) {
  const bytes = await api.backgroundImage(pick);
  if (!bytes.byteLength) return false;
  const url = URL.createObjectURL(new Blob([bytes]));
  const preview = new Image();
  preview.src = url;
  try {
    await preview.decode();
  } catch (e) {
    URL.revokeObjectURL(url);
    throw e;
  }
  if (customUrl) URL.revokeObjectURL(customUrl);
  customUrl = url;
  hasBackground = true;
  return true;
}

async function chooseBackground(choice: api.Background | "upload" | "reset") {
  if (loadingBackground) return;
  loadingBackground = true;
  try {
    const p = profile.prefs;
    if (choice === "upload" || (choice === "custom" && !customUrl)) {
      if (!await loadBackground(choice === "upload")) return;
    }
    const next = choice === "reset" ? "forest" : choice === "upload" ? "custom" : choice;
    const changed = p.background !== next || choice === "upload";
    p.background = next;
    if (choice === "reset") p.dimming = 20;
    if (error === "backgroundError") error = null;
    applyBackground();
    void persist();
    if (changed) react("background", true);
  } catch (e) {
    error = "backgroundError";
    log(error, String(e));
  } finally {
    loadingBackground = false;
  }
  q("#background-menu").hidePopover();
  paint();
}

document.addEventListener("input", e => {
  const slider = e.target;
  if (!(slider instanceof HTMLInputElement) || !slider.matches("[data-dimming]")) return;
  profile.prefs.dimming = slider.valueAsNumber;
  document.querySelectorAll<HTMLInputElement>("[data-dimming]").forEach(input => {
    input.value = slider.value;
    input.previousElementSibling!.textContent = slider.value + "%";
  });
  applyBackground();
});
document.addEventListener("change", e => {
  if ((e.target as Element).matches("[data-dimming]")) void persist();
});

let offer: api.LauncherUpdate | null = null;
let updateError: Key | undefined;
let checkingUpdate = false, updating = false;
let nextRemoteCheck = 0, promptedVersion = "";

function updateLabel(item: api.LauncherUpdate) {
  return item.version ? tr("updateTo") + " v" + item.version : tr("updateRestart");
}

function renderUpdate() {
  if (!api.desktop) return;
  const button = q<HTMLButtonElement>("#launcher-update");
  const label = offer ? updateLabel(offer) : "";
  if (button.title !== label) {
    button.title = label;
    button.ariaLabel = label;
    button.innerHTML = label ? icon("download") + "<b>" + esc(label) + "</b>" : "";
  }
  button.disabled = activeJob() || skinBusy || checkingUpdate;
  const area = q("#update-status");
  if (!area) return;
  const status = updating ? tr("updateInstalling") : checkingUpdate ? tr("updateChecking") :
    updateError ? tr(updateError) : offer ? offer.repo || tr("updateReady") :
    tr("updateCurrent");
  area.innerHTML = `<span>${esc(status)}</span>
    ${offer ? `<button class="mint-action" id="update-now" ${button.disabled ? "disabled" : ""}>${esc(label)}</button>` : ""}
    <button class="mint-action" id="check-update" ${checkingUpdate || updating ? "disabled" : ""}>
      ${icon("refresh-cw")}${tr("updateCheck")}</button>`;
}

async function checkUpdate(manual = false) {
  if (!api.desktop || checkingUpdate || updating) return;
  const localOnly = !manual && Date.now() < nextRemoteCheck;
  checkingUpdate = true;
  if (!localOnly) {
    nextRemoteCheck = Date.now() + 60 * 60_000;
    updateError = undefined;
    renderUpdate();
  }
  try {
    const result = await api.checkLauncherUpdate(localOnly);
    if (!localOnly || result || !offer?.repo) offer = result;
    if (result) updateError = undefined;
  } catch (e) {
    if (!localOnly) {
      offer = null;
      nextRemoteCheck = Date.now() + 15 * 60_000;
      updateError = /missing_exe|missing_digest|invalid_digest|missing_signature/.test(String(e)) ? "updateAsset" : "updateCheckFailed";
      log("failed", String(e));
    }
  } finally {
    checkingUpdate = false;
    if (!updating) {
      renderUpdate();
      suggestUpdate();
    }
  }
}

function suggestUpdate() {
  if (!offer?.version || offer.version === promptedVersion || tab !== "home" ||
      document.hidden || !document.hasFocus() || document.querySelector("dialog[open]")) return;
  promptUpdate();
}

function promptUpdate() {
  const item = offer;
  if (!item || activeJob() || skinBusy || dropping || checkingUpdate) return;
  if (item.version) promptedVersion = item.version;
  const modal = dialog(updateLabel(item), `<p class="update-source">${esc(item.repo ? "https://github.com/" + item.repo : tr("updateReady"))}</p>
    <p>${tr(item.repo ? "updateDownloadConfirm" : "updateConfirm")}</p>
    <div class="update-actions">
      <button class="mint-action" id="update-install">${icon("download")}${item.repo ? tr("updateInstall") : esc(updateLabel(item))}</button>
      <button id="update-later">${tr("updateLater")}</button>
    </div>`);
  const later=q<HTMLButtonElement>("#update-later");
  later.onclick=()=>modal.close();
  const install = q<HTMLButtonElement>("#update-install");
  install.onclick = async () => {
    if (activeJob() || skinBusy || dropping) return dropNotice(tr("updateBusy"));
    if (item !== offer || checkingUpdate) { modal.close(); return dropNotice(tr("updateChanged")); }
    updating = true;
    later.hidden = true;
    // Once confirmed, keep the restart notice visible until exit or failure.
    q<HTMLButtonElement>("#dismiss").disabled = true;
    modal.onclick = null;
    modal.oncancel = event => event.preventDefault();
    install.disabled = true;
    install.textContent = tr(item.repo ? "updateDownloading" : "updateInstalling");
    renderUpdate();
    try {
      await saving;
      await api.installLauncherUpdate(item, percent=>{
        install.textContent = percent === 100 ? tr("updateInstalling") : tr("updateDownloading") + " " + percent + "%";
      });
    } catch (e) {
      updating = false;
      if (install.isConnected) {
        modal.oncancel = null;
        modal.close();
      }
      log("failed", String(e));
      dropNotice(tr(String(e) === "busy" ? "updateBusy" : String(e)==="update_changed" ? "updateChanged" : "updateFailed"));
      void checkUpdate(true);
    }
  };
}

function settings() {
  const p = prefsDraft ??= {...profile.prefs};
  return `${api.desktop ? '<div id="update-status" role="status"></div>' : ""}${atmosphereControls()}${backgroundControls()}<form id="prefs">
    ${api.desktop ? `<p class="hint">${profile.prefs.language === "ru"
      ? "Обновления из GitHub отключены до поддержки подписи издателя."
      : "GitHub updates are disabled until publisher signatures are supported."}</p>` : ""}
    <label>${tr("memory")}<output>${p.memory} MB</output>
      <input name="memory" type="range" min="1024" max="32768" step="512" value="${p.memory}"></label>
    <label>${tr("directory")}<input name="gameDir" type="text" placeholder="${esc(defaultDir)}" value="${esc(p.gameDir)}">
      ${profile.prefs.instance ? `<small>${tr("instanceDir")}</small>` : ""}
      <small>${tr("directoryHint")}</small></label>
    <label>${tr("args")}<textarea name="jvm" rows="2" placeholder="-XX:+UseG1GC">${esc(p.jvm)}</textarea></label>
    <label class="check">${tr("showSkin")}<input type="checkbox" name="showSkin" ${p.showSkin?"checked":""}></label>
    <label class="check">${tr("discord")}<input type="checkbox" name="discord" ${p.discord?"checked":""}></label>
    <label class="check"><span>${tr("closeOnLaunch")}<br><small>${tr("closeHint")}</small></span>
      <input type="checkbox" class="switch" role="switch" name="closeOnLaunch" ${p.closeOnLaunch ? "checked" : ""}></label>
    <label class="check">${tr("minimize")}<input type="checkbox" name="minimize" ${p.minimize ? "checked" : ""}></label>
    <button class="primary" ${activeJob() ? "disabled" : ""}>${icon("check")}${tr(saved ? "saved" : "save")}</button>
  </form>`;
}

// Keep the pending change through loading paints. Search text and progress never change the key.
let listKey = "", pendingList = false;
function enterList() {
  const filter = section === "schematics" ? (showCatalog ? buildCategory : "local") : presetId;
  const key = tab === "packs" ? kind :
    tab === "mods" ? [section,profile.prefs.loader,filter].join(":") : "";
  if (key !== listKey) {
    listKey = key;
    pendingList = !!key && !matchMedia("(prefers-reduced-motion: reduce)").matches;
  }
  if (!pendingList) return;
  const list = q("#panel #versions, #panel .mod-list");
  if (!list) return;
  requestAnimationFrame(() => {
    if (!list.isConnected || !pendingList) return;
    const bounds = list.getBoundingClientRect();
    const visible: HTMLElement[] = [];
    for (const row of list.querySelectorAll<HTMLElement>(".item,.project,.shader-file,.build-card,[data-tip]")) {
      const rect = row.getBoundingClientRect();
      if (rect.top >= bounds.bottom) break;
      if (rect.bottom > bounds.top && rect.height) visible.push(row);
      if (visible.length === 10) break;
    }
    if (!visible.length) return;
    pendingList = false;
    visible.forEach((row,i) => {
      row.style.setProperty("--i",String(i));
      row.classList.add("list-enter");
    });
  });
}

let renderedTab: Tab = "home";
function paint() {
  const changed = renderedTab !== tab;
  const controls = "nav [aria-current],button[aria-pressed=true]:not(.item)";
  const selected = new Set(Array.from(document.querySelectorAll<HTMLElement>(controls), b => JSON.stringify(b.dataset)));
  renderedTab = tab;
  const focus = document.activeElement;
  const section = focus?.closest("nav,header,footer,#panel,#orbit,#journal");
  const key = focus?.getAttributeNames().find(k=>k.startsWith("data-"));
  const selector = focus?.id ? "#"+CSS.escape(focus.id) : key ? `[${key}="${CSS.escape(focus?.getAttribute(key) ?? "")}"]` : "";
  const selection = focus instanceof HTMLInputElement && focus.selectionStart!==null
    ? [focus.selectionStart,focus.selectionEnd] as const : null;
  const inner = q("#panel > .inner");
  const pills = changed || reducedMotion.matches ? undefined : capturePills(inner);
  const tools = q("#tools");
  const languagePill = reducedMotion.matches ? undefined : capturePills(tools);
  const instanceScroll = !changed ? q(".instances .instance-list")?.scrollTop : 0;
  const versionsScroll = !changed ? q("#versions")?.scrollTop : 0;
  const buildsScroll = !changed ? q("#build-results")?.scrollTop : 0;
  chrome();
  if (changed) requestAnimationFrame(() => positionNavPill(true));
  dock();
  const content = tab === "home" ? home(profile.prefs.language) : tab === "packs" ? versions() :
    tab === "mods" ? modPanel() : tab === "friends" ? friendsPanel() : tab === "java" ? javaPanel() : tab === "settings" ? settings() :
    tab === "coats" ? wardrobe(streak, profile.prefs.language, miniTab, choice, sceneState === "ok", equipping, icon) :
    editor ? skinPanel(editor, profile.prefs.language, icon, applied, skinBusy, !!profile.skin) :
      tr(sceneState === "failed" ? "no3d" : "load");
  inner.innerHTML = `${tab === "home" ? "" : "<h1>" + tr(tab) + "</h1>"}
    ${error ? '<p role="alert" class="err">' + tr(error) + '</p>' : ""}${content}`;
  if (instanceScroll && tab==="packs") q(".instances .instance-list").scrollTop = instanceScroll;
  if (versionsScroll && tab==="packs") q("#versions").scrollTop=versionsScroll;
  if (buildsScroll && q("#build-results")) q("#build-results").scrollTop=buildsScroll;
  for(const image of inner.querySelectorAll<HTMLImageElement>(".build-card img")){
    image.onerror=()=>image.closest(".build-card")?.remove();
  }
  placePills(inner, pills);
  placePills(tools, languagePill);
  for (const button of document.querySelectorAll<HTMLElement>(controls)) {
    if (button.closest(".pill-group")) continue;
    if (!selected.has(JSON.stringify(button.dataset))) button.classList.add("state-change");
  }
  enterList();
  if (changed) {
    for (const animation of inner.getAnimations()) animation.cancel();
    if (!matchMedia("(prefers-reduced-motion: reduce)").matches) {
      inner.animate([{ opacity: 0, transform: "translateY(4px)" }, { opacity: 1, transform: "none" }],
        { duration: 180, easing: "ease-out" });
    }
  }
  if (tab === "packs") q<HTMLInputElement>("#search").oninput = e => {
    term = (e.target as HTMLInputElement).value;
    q("#versions").innerHTML = versionList();
  };
  if(tab==="mods" || tab==="packs") bindMods();
  updateDaytime();
  if (tab === "settings") bindSettings();
  renderUpdate();
  if (tab === "skins" && editor) {
    const ink = q<HTMLInputElement>("#ink"), hex = q<HTMLInputElement>("#hex");
    ink.oninput = () => {
      if (editor!.tool === "pipette" || editor!.tool === "eraser") editor!.tool = "pencil";
      editor!.color = ink.value;
      hex.value = ink.value.toUpperCase();
    };
    ink.onchange = paint;
    hex.oninput = () => {
      if (/^#?[0-9a-f]{6}$/i.test(hex.value))
        ink.value = editor!.color = "#" + hex.value.slice(-6).toLowerCase();
    };
    hex.onchange = () => { hex.value = editor!.color.toUpperCase(); };
    q<HTMLInputElement>("#file").onchange = (ev) => {
      const file = (ev.target as HTMLInputElement).files?.[0];
      if (file) void importSkin(file);
    };
  }
  sceneText();
  if (section && selector && !focus?.isConnected) {
    const replacement=section.querySelector<HTMLElement>(selector);
    replacement?.focus({preventScroll:true});
    if(selection && replacement instanceof HTMLInputElement) replacement.setSelectionRange(...selection);
  }
}
function bindSettings() {
  const form = q<HTMLFormElement>("#prefs");
  form.oninput = () => {
    const data = new FormData(form);
    const memory = Number(data.get("memory"));
    if (memory > 6144 && (prefsDraft ?? profile.prefs).memory <= 6144) react("memory");
    prefsDraft = { ...profile.prefs, memory, gameDir: String(data.get("gameDir")).trim(),
      jvm: String(data.get("jvm")).trim(), minimize: data.has("minimize"),closeOnLaunch:data.has("closeOnLaunch"),showSkin:data.has("showSkin"),discord:data.has("discord") };
    q("output").textContent = memory + " MB";
    saved = false;
    q("#prefs button").innerHTML = icon("check") + tr("save");
  };
  form.onsubmit = async event => {
    event.preventDefault();
    if (!prefsDraft || activeJob()) return;
    const {memory,gameDir,jvm,minimize,closeOnLaunch,showSkin,discord} = prefsDraft;
    const next = { ...profile.prefs, memory, gameDir, jvm, minimize, closeOnLaunch, showSkin, discord };
    if (!api.desktop && gameDir && !/^[a-z]:[\\/]/i.test(gameDir)) return problem("invalid_directory");
    try {
      await saving.catch(() => {});
      await api.save(next);
      Object.assign(profile.prefs, {memory,gameDir,jvm,minimize,closeOnLaunch,showSkin,discord});
      const item = instances.find(i => i.id === profile.prefs.instance);
      if (item) item.memory = memory;
      else profile.prefs.baseMemory = memory;
      saved = true;
      error = null;
      paint();
    } catch (e) {
      if (String(e) === "invalid_repo") dropNotice(tr("updateInvalid"));
      else problem(e);
    }
  };
}

let resizing = false;
async function toggleFullscreen() {
  if (resizing) return;
  resizing = true;
  try { await api.fullscreen(); }
  catch (e) { problem(e); }
  finally { resizing = false; }
}
document.addEventListener("contextmenu", e => {
  const target = e.target;
  if (target instanceof HTMLTextAreaElement || (target instanceof HTMLInputElement && target.type === "text")) return;
  e.preventDefault();
});

window.addEventListener("keydown", e => {
  if (e.key !== "F11") return;
  e.preventDefault();
  if (!e.repeat) void toggleFullscreen();
});

window.addEventListener("keydown", e => {
  if (["F3", "F5", "F7"].includes(e.key) ||
      (e.ctrlKey && !e.altKey && ["KeyR", "KeyP", "KeyS", "KeyU", "KeyG"].includes(e.code))) {
    e.preventDefault();
  }
}, { capture: true });

function dialog(title:string, content:string, location = "") {
  disposeModel?.();
  disposeModel=undefined;
  const modal = q<HTMLDialogElement>("#profile");
  modal.className = location;
  modal.innerHTML = `<div class="dialog-head"><h2>${esc(title)}</h2>
    <button type="button" id="dismiss" aria-label="${tr("close")}">${icon("x")}</button></div>${content}`;
  q("#dismiss").onclick = () => modal.close();
  modal.onclick = e => {
    if (e.target !== modal) return;
    const r = modal.getBoundingClientRect();
    if (e.clientX < r.left || e.clientX > r.right || e.clientY < r.top || e.clientY > r.bottom) modal.close();
  };
  if (!modal.open) modal.showModal();
  else if (!matchMedia("(prefers-reduced-motion: reduce)").matches) {
    const entry = modal.animate([{opacity:0,transform:"translateY(8px) scale(.975)"},{opacity:1,transform:"none"}],
      {duration:210,easing:"cubic-bezier(.16,1,.3,1)"});
    modal.addEventListener("close", () => entry.cancel(), {once:true});
  }
  return modal;
}

async function accountMenu() {
  if (activeJob() || skinBusy) return;
  if (!api.desktop) return accountForm([]);
  const list = await api.accounts();
  const modal = dialog(tr("accounts"), `<div class="account-list pill-group">${list.map(a=>`
    <div class="account-row">
      <button data-user="${esc(a.id)}" aria-pressed="${a.active}">
        ${a.skin_file ? '<canvas width="8" height="8"></canvas>' : '<img draggable="false" src="/fox.png" alt="">'}
        <span>${esc(a.username)}<small>${tr("active")}</small></span>
      </button>
      <button title="${tr("edit")}" data-rename="${esc(a.id)}">${icon("pencil")}</button>
      <button title="${tr("remove")}" data-drop="${esc(a.id)}" ${list.length===1?"disabled":""}>${icon("trash-2")}</button>
    </div>`).join("")}</div>
    <button id="add-user" class="mint-action">${icon("plus")}${tr("addAccount")}</button>`, "accounts-menu");
  placePills(modal);
  q("#add-user").onclick = () => accountForm(list);
  for (const row of modal.querySelectorAll<HTMLElement>(".account-row")) {
    const button = row.querySelector<HTMLButtonElement>("[data-user]")!;
    const account = list.find(a=>a.id===button.dataset.user)!;
    button.onclick = () => account.active ? modal.close() : void manageAccount("select",account.id).catch(problem);
    row.querySelector<HTMLElement>("[data-rename]")!.onclick = () => accountForm(list,account);
    row.querySelector<HTMLElement>("[data-drop]")!.onclick = () => {
      dialog(account.username, `<button id="drop-user" class="danger">${tr("remove")}</button>`);
      q("#drop-user").onclick=()=>void manageAccount("delete",account.id).catch(problem);
    };
    const canvas = row.querySelector("canvas");
    if (canvas) void api.skinBytes(account.id).then(async bytes=>{
      if (!bytes) return;
      const img=await createImageBitmap(new Blob([bytes],{type:"image/png"}));
      const ctx=canvas.getContext("2d")!;
      for (const x of [8,40]) ctx.drawImage(img,x,8,8,8,0,0,8,8);
      img.close();
    }).catch(e=>log("error",String(e)));
  }
}

function accountForm(list:api.Account[], account?:api.Account) {
  const nick=account?.username ?? (api.desktop ? "" : profile.prefs.nickname);
  const modal=dialog(tr(nick?"edit":"addAccount"),`<form>
    <label>${tr("name")}<input type="text" id="nickname" value="${esc(nick)}"
      maxlength="16" required pattern="[a-zA-Z0-9_]{3,16}" autocomplete="off" aria-describedby="nickname-hint">
      <small id="nickname-hint">${tr("invalid_profile")}</small></label>
    <button class="primary">${tr("save")}</button></form>`);
  const input=q<HTMLInputElement>("#nickname");
  input.select();
  input.oninput=()=>input.setCustomValidity("");
  q<HTMLFormElement>("#profile form").onsubmit=e=>{
    e.preventDefault();
    if (list.some(a=>a.id!==account?.id && a.username.toLowerCase()===input.value.toLowerCase())) {
      input.setCustomValidity(tr("duplicate"));
      input.reportValidity();
      return;
    }
    if (!api.desktop) {setPref("nickname",input.value);modal.close();return;}
    void manageAccount(account?"rename":"add",account?.id??"",input.value).catch(problem);
  };
}

function moveMenuPill(menu: HTMLElement, id: string) {
  const previous = capturePills(menu);
  for (const button of menu.querySelectorAll<HTMLButtonElement>("[data-user], [data-instance]")) {
    button.ariaPressed = String((button.dataset.user ?? button.dataset.instance) === id);
  }
  placePills(menu, previous);
  const pill = menu.querySelector(".filter-pill");
  if (pill) return waitForMotion(pill);
}

async function manageAccount(action:api.AccountAction,id:string,name="") {
  if (activeJob() || skinBusy) return;
  const modal = q<HTMLDialogElement>("#profile");
  const menu = action === "select" ? modal.querySelector<HTMLElement>(".account-list") : null;
  managing=true;
  const old=profile.skin;
  if (menu) {
    menu.inert = true;
    q("#add-user").inert = true;
  } else {
    modal.close();
    paint();
  }
  try {
    await saving;
    const previousNickname=profile.prefs.nickname;
    await api.accountAction(action,id,name);
    profile=(await api.snapshot()).profile;
    const movement = menu?.isConnected && modal.open ? moveMenuPill(menu,id) : undefined;
    if (old!==profile.skin || (previousNickname!==profile.prefs.nickname && action!=="rename")) {
      editor=undefined;
      applied=false;
      await applySavedSkin(false,old!==profile.skin);
    }
    await movement;
    if (action==="add" || action==="select") react(action==="add"?"accountAdded":"switched",true);
  } finally {
    managing=false;
    if (menu?.isConnected) modal.close();
  }
  paint();
}

function instanceRows(tools:boolean) {
  const busy=activeJob()?"disabled":"";
  return instances.map(item=>`<div class="instance-row">
    <button data-instance="${item.id}" aria-pressed="${profile.prefs.instance===item.id}" ${busy}>
      ${icon(item.icon)}<span>${esc(item.name)}<small>${esc(item.game_version)} · ${badge(item.loader,item.loader_version)} · ${item.memory} MB</small></span>
      ${!tools || item.id===profile.prefs.instance ? icon("check") : ""}
    </button>
    ${tools?`<button title="${tr("shots")}" aria-label="${tr("shots")}" data-media="${item.id}" ${busy}>${icon("images")}</button>
      <button title="${tr("worlds")} · ${tr("backups")}" data-worlds="${item.id}" ${busy}>${icon("globe")}<span class="library-label">${tr("worlds")}</span></button>
      <button class="migrate" title="${tr("migrateTitle")}" aria-label="${tr("migrateTitle")}" data-migrate="${item.id}" ${busy}>${icon("refresh-cw")}</button>
      <button title="${tr("exportPack")}" data-export="${item.id}" ${busy}>${icon("upload")}</button>
      <button title="${tr("openInstance")}" data-open-instance="${item.id}" ${busy}>${icon("folder")}</button>
      <button title="${tr("remove")}" data-delete-instance="${item.id}" ${busy}>${icon("trash-2")}</button>`:""}
  </div>`).join("");
}
function instanceBar() {
  return `<div class="instances"><h3>${tr("myInstances")}
    <button class="mint-action" id="import-instance" ${activeJob()||!api.desktop?"disabled":""}>${icon("download")}${tr("importPack")}</button>
    <button class="mint-action" id="new-instance" ${activeJob()||!api.desktop?"disabled":""}>${icon("plus")}${tr("createInstance")}</button></h3>
    ${externalButton()}
    <div class="instance-list pill-group">${instanceRows(true)}</div></div>`;
}
function migrationDialog(id:string) {
  const item = instances.find(i=>i.id===id);
  if(!item || activeJob()) return;
  const engines = ["vanilla","fabric","neoforge","forge","quilt"] as const;
  const modal = dialog(tr("migrateTitle"),`<form id="migration">
    <strong>${esc(item.name)} · ${esc(item.game_version)} · ${badge(item.loader,item.loader_version)}</strong>
    <div class="migration-target">
      <label>Minecraft<select id="target-mc" required>${api.versions.map(([v])=>`<option ${v===item.game_version?"selected":""}>${esc(v)}</option>`).join("")}</select></label>
      <label>${tr("loader")}<select id="target-loader">${engines.map(l=>`<option value="${l}" ${l===item.loader?"selected":""}>${loaderNames[l]}</option>`).join("")}</select></label>
    </div>
    <label class="check">${tr("migrateCopy")}<input id="as-copy" type="checkbox" checked></label>
    <small class="warn" hidden>${tr("inPlace")}</small>
    <div class="mod-report" aria-live="polite"></div>
    <button class="primary">${tr("previewMods")}</button>
  </form>`,"migration-dialog");
  const form = q<HTMLFormElement>("#migration"), game = q<HTMLSelectElement>("#target-mc");
  const loader = q<HTMLSelectElement>("#target-loader"), asCopy = q<HTMLInputElement>("#as-copy");
  const submit = q<HTMLButtonElement>("#migration button"), note = q("#migration .mod-report");
  const warning = q("#migration small.warn");
  let preview:api.MigrationPreview | undefined;
  game.onchange = loader.onchange = () => {
    preview = undefined;
    note.replaceChildren();
    submit.textContent = tr("previewMods");
  };
  asCopy.onchange = () => { warning.hidden = asCopy.checked; };
  form.onsubmit = async e => {
    e.preventDefault();
    if(activeJob() || submit.disabled) return;
    const confirmed = preview;
    managing = true;
    submit.disabled = game.disabled = loader.disabled = asCopy.disabled = true;
    submit.textContent = tr(confirmed?"migrating":"auditing");
    error = null;
    paint();
    try {
      await saving;
      if(!confirmed) {
        note.replaceChildren();
        preview = await api.previewMigration(id,game.value,loader.value as api.Loader);
        const r = preview.report;
        note.innerHTML = `<strong>Minecraft ${esc(game.value)} · ${esc(loader.selectedOptions[0].text)} ${esc(preview.build)}</strong>
          ${reportList(tr("modReadyList"),r.ready)}
          ${reportList(tr("modMissingList"),r.incompatible,true)}
          ${r.unknown.length?reportList(tr("unknownMods"),r.unknown,true):""}
          ${r.duplicates.length?reportList(tr("migrationDupes"),r.duplicates,true):""}
          ${r.dependencies.length?reportList(tr("migrationDeps"),r.dependencies):""}`;
        return;
      }
      const result = await api.migrateInstance(confirmed.token,asCopy.checked);
      if(form.isConnected) modal.close();
      profile = (await api.snapshot()).profile;
      instances = await api.instances();
      prefsDraft = undefined;
      lastAudit = undefined;
      builds = [];
      status = {stage:"idle",version:profileId(profile.prefs),percent:0};
      reportResult("migrated",result);
      if(tab==="mods") void loadMods();
    } catch(err) {
      preview = undefined;
      note.textContent = String(err)==="noBuild" ? tr("noBuild") : String(err);
      if(!modal.open || !form.isConnected) problem(err);
      else log("error",String(err));
    } finally {
      managing = false;
      submit.disabled = game.disabled = loader.disabled = asCopy.disabled = false;
      submit.textContent = tr(preview?"migrateNow":"previewMods");
      paint();
    }
  };
}

function transfer(id=""){
  const action=id?"export":"import";
  dialog(tr(id?"exportPack":"importPack"),`<p class="pack-hint">${tr(id?"shareHint":"trustPack")}</p>
    <button class="mint-action" id="choose-pack">${icon(id?"upload":"download")}${tr(id?"exportPack":"importPack")}</button>`);
  q("#choose-pack").onclick=()=>void manageInstance(action,id);
}
function openMedia(id:string,page:"shots"|"worlds"="shots"){
  const item=instances.find(i=>i.id===id);
  if(!item || activeJob())return;
  const modal=dialog(item.name,`<div class="library-body">${tr("working")}</div>`,"library");
  showLibrary(modal,id,profile.prefs.language,icon,esc,async(name,restore)=>{
    managing=true;
    paint();
    try{
      await api.worldAction(id,name,restore);
      if(!restore)react("backupWorld",true);
    }finally{managing=false;paint();}
  },()=>transfer(id),page);
}

function externalButton(){
  return `<button type="button" data-external class="mint-action" ${activeJob()||!api.desktop?"disabled":""}>
    ${icon("download")}${profile.prefs.language==="ru"?"Импорт из":"Import from"} PineconeMC / Prism</button>`;
}

function externalDialog(){
  if(activeJob())return;
  const lang=profile.prefs.language, ru=lang==="ru";
  const modal=dialog(ru?"Импорт сборок":"Import instances",`
    <p>PineconeMC · Prism Launcher · Freesm Launcher</p>
    <p>${ru?"Оригиналы останутся на месте. Выбирай только проверенные моды.":"Originals stay in place. Only import mods you trust."}</p>
    <div class="external-actions">
      <button class="mint-action" id="portable">${ru?"Выбрать папку вручную":"Choose folder manually"}</button>
      <button class="primary" id="copy-all">${ru?"Импортировать все":"Import all"}</button>
    </div>
    <p role="status"></p><progress max="100" hidden></progress>
    <div class="external-items"></div><small role="alert"></small>`,"external");
  const list=q(".external-items"), note=q("#profile [role=status]"), errors=q("#profile [role=alert]");
  const bar=q<HTMLProgressElement>("#profile progress");
  const manual=q<HTMLButtonElement>("#portable"), all=q<HTMLButtonElement>("#copy-all");
  const items:api.ExternalInstance[]=[], done=new Set<string>();
  let busy=false;
  function render(){
    manual.disabled=busy;
    all.disabled=busy || items.length===done.size;
    list.innerHTML=items.map((item,i)=>{
      const copied=done.has(item.source_path);
      const size=new Intl.NumberFormat(lang,{maximumFractionDigits:1}).format(item.size/1048576);
      return `<article>
        <div><small>${esc(item.launcher)}</small><strong>${esc(item.name)}</strong>
          Minecraft ${esc(item.game_version)} · ${loaderNames[item.loader as keyof typeof loaderNames]} ${esc(item.loader_version)}
          <small title="${esc(item.worlds.join(", "))}">${ru?"Моды":"Mods"} · ${item.mods}　${ru?"Миры":"Worlds"} · ${item.worlds.length}　${size} MiB</small>
        </div>
        <button class="mint-action" data-copy="${i}" ${busy||copied?"disabled":""}>
          ${copied?(ru?"Готово":"Done"):(ru?"Импортировать":"Import")}</button>
      </article>`;
    }).join("");
  }
  function say(event:"externalFound"|"externalImported"){
    if(!list.isConnected || !modal.open)return;
    react(event,true);
    note.textContent=reactions.text(lang);
  }
  async function scan(portable:boolean){
    busy=true;
    render();
    note.textContent=portable?(ru?"Выбери папку instances":"Choose the instances folder"):tr("working");
    try{
      const result=await api.scanExternal(portable);
      for(const item of result.items){
        if(!items.some(old=>old.source_path===item.source_path))items.push(item);
      }
      errors.textContent=result.errors.join("\n");
      if(result.items.length)say("externalFound");
      else note.textContent=ru?"Сборки не найдены. Выбери папку instances.":"No instances found. Choose the instances folder.";
    }catch(err){note.textContent=String(err);}
    finally{busy=false;render();}
  }
  async function copy(queue:api.ExternalInstance[]){
    if(busy||activeJob())return;
    managing=busy=true;
    render();
    paint();
    bar.hidden=false;
    errors.textContent="";
    let stop:(()=>void)|undefined;
    try{
      stop=await api.onExternalProgress(percent=>{bar.value=percent;});
      for(const [i,item] of queue.entries()){
        bar.value=0;
        note.textContent=`${i+1} / ${queue.length} · ${item.name}`;
        try{
          await api.importExternal(item.source_path,item.name);
          done.add(item.source_path);
        }catch(err){errors.textContent+=`${item.name}: ${err}\n`;}
        render();
      }
      instances=await api.instances();
      if(!errors.textContent)say("externalImported");
      else {
        note.textContent=ru?"Не все сборки удалось перенести":"Some instances failed to import";
        if(!modal.open||!list.isConnected)problem(errors.textContent);
      }
    }catch(err){note.textContent=String(err);}
    finally{
      stop?.();
      bar.hidden=true;
      managing=busy=false;
      render();
      paint();
    }
  }
  list.onclick=e=>{
    const button=(e.target as Element).closest<HTMLButtonElement>("[data-copy]");
    if(button&&!button.disabled)void copy([items[Number(button.dataset.copy)]]);
  };
  manual.onclick=()=>void scan(true);
  all.onclick=()=>void copy(items.filter(item=>!done.has(item.source_path)));
  void scan(false);
}

function instanceMenu() {
  const modal=dialog(tr("myInstances"),`<div class="instance-list pill-group">
    ${instanceRows(false)}
    <div class="instance-row">
      <button data-instance="" aria-pressed="${!profile.prefs.instance}" ${activeJob()?"disabled":""}>
        ${grass}<span>${tr("useDefault")}<small>${esc(profile.prefs.version)}</small></span>${icon("check")}
      </button>
    </div>
  </div>
  ${externalButton()}
  <button id="browse" class="mint-action">${icon("layers")}${tr("packs")}</button>`,"switch-menu");
  placePills(modal);
  modal.querySelector('[aria-pressed="true"]')?.scrollIntoView({block:"nearest"});
  q("#browse").onclick=()=>{modal.close();navigate("packs");};
}

async function switchInstance(button: HTMLButtonElement) {
  if (activeJob()) return;
  const id = button.dataset.instance!;
  const modal = button.closest<HTMLDialogElement>("dialog.switch-menu");
  if (!modal) return manageInstance("select",id);
  if (button.ariaPressed === "true") return modal.close();

  const menu = button.closest<HTMLElement>(".instance-list")!;
  menu.inert = true;
  q("#browse").inert = true;
  try {
    const movement = moveMenuPill(menu,id);
    if (id) await manageInstance("select",id);
    else await selectLoader("vanilla");
    if (menu.isConnected && modal.open) {
      if (profile.prefs.instance === id) await movement;
      else await moveMenuPill(menu,profile.prefs.instance);
    }
  } finally {
    if (menu.isConnected) modal.close();
  }
}

function confirmInstance(id:string) {
  const item=instances.find(i=>i.id===id);
  if(!item)return;
  dialog(item.name,`<p>${tr("removeNotice")}</p><button class="danger" id="remove-instance">${icon("trash-2")}${tr("remove")}</button>`);
  q("#remove-instance").onclick=()=>void manageInstance("delete",id);
}

function createInstance(){
  const p=profile.prefs;
  const modal=dialog(tr("createInstance"),`${externalButton()}<form id="instance-form">
    <label>${tr("instanceName")}<input name="name" type="text" maxlength="48" required></label>
    <label>${tr("instanceIcon")}<span class="icon-choices">${["box","trees","flame","paw-print"].map((n,i)=>`
      <label><input type="radio" name="icon" value="${n}" ${i===0?"checked":""}>${icon(n)}</label>`).join("")}</span></label>
    <label>${tr("gameVersion")}<input type="text" name="game" id="mc" list="mc-options" required value="${esc(p.version)}" autocomplete="off"></label>
    <datalist id="mc-options">${api.versions.map(([id])=>`<option value="${esc(id)}"></option>`).join("")}</datalist>
    <label>${tr("loader")}<select id="engine">${Object.entries(loaderNames).map(([k,n])=>`<option value="${k}" ${k===p.loader?"selected":""}>${n}</option>`).join("")}</select></label>
    <select id="engine-build" aria-label="${tr("loader")}"></select>
    <label>${tr("memory")}<output>${p.memory} MB</output><input type="range" name="ram" min="1024" max="32768" step="512" value="${p.memory}"></label>
    <small role="alert"></small><button class="primary">${tr("createInstance")}</button></form>`);
  const form=q<HTMLFormElement>("#instance-form"), game=q<HTMLInputElement>("#mc");
  const engine=q<HTMLSelectElement>("#engine"), build=q<HTMLSelectElement>("#engine-build");
  const submit=q<HTMLButtonElement>("#instance-form button"), note=q("#instance-form small");
  const ram=q<HTMLInputElement>("#instance-form [name=ram]");
  ram.oninput=()=>{q("#instance-form output").textContent=ram.value+" MB";};
  let requestId=0;
  async function refresh(){
    const seq=++requestId;
    const loader=engine.value as api.Loader;

    const neo=engine.querySelector<HTMLOptionElement>('[value="neoforge"]');
    if(neo)neo.disabled=!!tooOldForNeo(game.value);
    build.hidden=loader==="vanilla";
    build.replaceChildren();
    submit.disabled=true;
    note.textContent="";
    if(!api.versions.some(([v])=>v===game.value)){note.textContent=tr("selectVersion");return;}
    if(loader==="vanilla"){submit.disabled=false;return;}
    note.textContent=tr("working");
    try{
      const versions=await api.loaders(game.value,loader);
      if(seq!==requestId || !modal.open)return;
      build.replaceChildren(...versions.map(v=>new Option(v,v)));
      submit.disabled=!versions.length;
      note.textContent=versions.length?"":tr("noBuild");
    }catch(e){if(seq===requestId)note.textContent=String(e);}
  }
  engine.onchange=()=>{
    const l=engine.value;
    if(l==="forge"||l==="quilt"||l==="optifine")react(l);
    void refresh();
  };
  game.oninput=()=>void refresh();
  void refresh();
  form.onsubmit=e=>{
    e.preventDefault();
    const data=new FormData(form);
    const name=String(data.get("name")).trim();
    if(!name || submit.disabled)return;
    void manageInstance("create","",{id:"",name,icon:String(data.get("icon")),game_version:game.value,
      loader:engine.value as api.Loader,loader_version:build.value,memory:Number(ram.value)});
  };
}

async function manageInstance(action:api.InstanceAction,id:string,spec?:api.Instance){
  if(activeJob())return;
  if (action !== "select") q<HTMLDialogElement>("#profile").close();
  if (action === "select" && id === profile.prefs.instance) return;
  let reloadMods = false;
  managing=true;
  creating=spec;
  error=null;
  // Keep the current frame while the selection is saved. activeJob still guards actions.
  if (action !== "select") paint();
  try {
    await saving;
    await api.instanceAction(action,id,spec);
    if(action==="open")return;
    if(action==="export"){react("exportedPack",true);return;}
    profile=(await api.snapshot()).profile;
    instances=await api.instances();
    prefsDraft=undefined;
    builds=[];
    status={stage:"idle",version:profileId(profile.prefs),percent:0};
    if(action==="import"){react("created",true);void rescan().catch(problem);}
    if(action==="create")react(spec && ["forge","optifine","quilt"].includes(spec.loader)?done(spec.loader):"created",true);
    reloadMods = tab === "mods";
  }catch(e){
    if(String(e)==="cancelled")return;
    instances=await api.instances().catch(()=>instances);
    recordProblem(e);
  } finally {
    creating=undefined;
    managing=false;
    if (reloadMods) void loadMods();
    else paint();
  }
}

async function copyLogs() {
  const ru = profile.prefs.language === "ru";
  if (!confirm(ru
    ? "Скопировать журнал с маскировкой личных данных? Перед отправкой проверь текст: автоматическая маскировка может пропустить некоторые сведения."
    : "Copy the journal with personal data redacted? Review it before sharing; automatic redaction may miss some information.")) return;
  const marker = ru ? "[личные данные скрыты]" : "[personal data redacted]";
  const sensitive = /(?:\b(?:authorization|bearer|token|password|passwd|secret|credential|session|apikey|api[-_ ]key|refresh[_ -]?token|access[_ -]?token)\b|(?:https?|wss?|file):\/\/|(?:^|\s)[a-z]:[\\/]|\\\\[^\s\\]+\\|\/(?:Users|home|mnt|var|tmp)\/|\b(?:\d{1,3}\.){3}\d{1,3}\b|(?:[0-9a-f]{0,4}:){3,}[0-9a-f]{0,4}|\beyJ[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\.[A-Za-z0-9_-]+\b)/i;
  const text = logs.map(({ time, key, detail }) =>
    time + " " + (key ? tr(key) + " " : "") +
    detail.split(/\r?\n/).map(line => sensitive.test(line) ? marker : line).join("\n")
  ).join("\n");
  try {
    await navigator.clipboard.writeText(text);
    q("#copy").textContent = tr("copied");
  } catch {
    const field = document.createElement("textarea");
    field.value = text;
    field.style.cssText = "position:fixed;left:-9999px;top:0";
    q("#journal").append(field);
    try {
      field.select();
      if (document.execCommand("copy")) q("#copy").textContent = tr("copied");
    } finally {
      field.remove();
      q("#copy").focus();
    }
  }
}

function validNick() {
  return /^[a-zA-Z0-9_]{3,16}$/.test(profile.prefs.nickname);
}
async function applySavedSkin(initial = false, switching = false) {
  const tick = ++skinRevision;
  const bytes = await api.skinBytes();
  const tex = bytes ? await loadSkinTexture(bytes) : null;
  if (tick !== skinRevision) {
    tex?.dispose();
    return;
  }
  texture = tex;
  if (tab === "coats") void showWardrobe(miniTab).catch(problem);
  else if (tab !== "skins") grove?.skin(tex, profile.prefs.arms, initial, switching);
  else if (!editor) showEditor();
  if (!managing) paint();
}

function showEditor() {
  if (!grove || sceneState !== "ok") return;
  if (!editorTemplate) {
    const image = new Image();
    image.src = "/skins/editor-default-skin.png";
    const revision = skinRevision;
    void image.decode().then(() => {
      editorTemplate = image;
      if (tab !== "skins" || revision !== skinRevision || editor) return;
      showEditor();
      paint();
    }).catch(problem);
    return;
  }
  if (!editor) {
    editor = new SkinEditor(profile.prefs.arms, texture ? texture.image as HTMLImageElement : editorTemplate);
    applied = !!texture;
    editor.onPaint = tool => react(tool === "fill" ? "fill" : "brush");
    editor.changed = (pixelsChanged) => {
      if (pixelsChanged) applied = false;
      if (tab === "skins") paint();
    };
  }
  grove.edit(editor);
  grove.skin(editor.texture, editor.arms);
}

function navigate(next: Tab) {
  if (next !== tab) {
    if (tab === "coats" && sceneState === "ok") {
      grove?.cosmetics(streak.activeCosmetics, foxCoat(streak), petCoat(streak));
      if (next !== "skins") grove?.skin(texture, profile.prefs.arms, reducedMotion.matches);
    }
    if (next === "skins") showEditor();
    if (tab === "skins" && sceneState === "ok") {
      grove?.edit();
      grove?.skin(texture, profile.prefs.arms);
    }
    tab = next;
    if (next === "coats") void showWardrobe(false).catch(problem);
    if (next === "mods") react("catalog");
    if (next === "skins") react("skins");
    if (next === "mods") void loadMods();
    noBuild = "";
    if ((next==="mods"||next==="packs") && !builds.length && profile.prefs.loader!=="vanilla" && profile.prefs.loader!=="local" && !profile.prefs.pack) {
      const {version,loader}=profile.prefs;
      void api.loaders(version,loader).then(items=>{
        if(profile.prefs.version===version && profile.prefs.loader===loader){
          builds=items;
          if(tab==="packs" || tab==="mods")paint();
        }
      }).catch(e=>log("error",String(e)));
    }
    if (next === "java") void scanJava();
    if (next === "packs") {
      void rescan().catch(problem);
      kind = profile.prefs.loader==="local" ? "local" : api.versions.find(([v]) => v === profile.prefs.version)?.[1] ?? "release";
      term = "";
    }
    saved = false;
    q("#panel").scrollTop = 0;
  }
  error = null;
  paint();
}

async function importSkin(file: File) {
  if (!editor || skinBusy) return;
  editor.locked = skinBusy = true;
  error = null;
  paint();
  try {
    if (file.size > 1048576) throw Error("invalid_png");
    const image = await loadSkinTexture(new Uint8Array(await file.arrayBuffer()));
    editor.importImage(image.image as CanvasImageSource);
    applied = false;
    image.dispose();
  } catch (e) {
    problem(e);
  } finally {
    if (editor) editor.locked = false;
    skinBusy = false;
    paint();
  }
}

async function saveSkin(reset: boolean) {
  if (!editor || skinBusy) return;
  editor.locked = skinBusy = true;
  error = null;
  paint();
  try {
    const bytes = reset ? null : await editor.png();
    const name = await api.setSkin(bytes, reset ? profile.prefs.arms : editor.arms);
    profile.skin = name;
    texture = bytes ? await loadSkinTexture(bytes) : null;
    if (reset) {
      if (tab === "skins") navigate("home");
      else if (tab === "coats") await showWardrobe(miniTab);
      else grove?.skin(null, profile.prefs.arms);
      editor = undefined;
      applied = false;
    } else {
      profile.prefs.arms = editor.arms;
      if (tab === "coats") await showWardrobe(miniTab);
      else if (tab !== "skins") grove?.skin(texture, editor.arms);
      await persist();
      applied = true;
      react("saved", true);
    }
  } catch (e) {
    problem(e);
  } finally {
    if (editor) editor.locked = false;
    skinBusy = false;
    paint();
  }
}

function editAction(action: string) {
  if (!editor || skinBusy) return;
  if (action === "import") return q<HTMLInputElement>("#file").click();
  if (action === "export") {
    const link = document.createElement("a");
    link.href = editor.canvas.toDataURL("image/png");
    link.download = "FoxyLauncher-skin.png";
    link.click();
    return;
  }
  if (action === "reset" && editorTemplate) {
    editor.importImage(editorTemplate);
    return;
  }
  if (action === "apply" || action === "removeSkin") return void saveSkin(action === "removeSkin");
  if (action === "classic" || action === "slim") {
    if (editor.arms !== action) react(action);
    editor.arms = action;
    applied = false;
    grove?.skin(editor.texture, editor.arms);
  } else {
    if (action === "outer" && !editor.outer) react("overlay");
    toggle(editor, action);
  }
  paint();
}

document.addEventListener("keydown", e => {
  if (tab !== "skins" || !editor || !e.ctrlKey || e.target instanceof HTMLInputElement) return;
  if (e.code === "KeyZ" || e.code === "KeyY") {
    e.preventDefault();
    editAction(e.code === "KeyY" || e.shiftKey ? "redo" : "undo");
  }
});

async function launch(friend?:string,world=false) {
  if (activeJob()) return;
  if (!validNick()) {
    problem(Error("invalid_profile"));
    return;
  }
  launchLock = true;
  error = null;
  paint();
  try {
    await persist();
    await api.runMinecraft(friend,world);
  } catch (e) {
    problem(e);
  } finally {
    launchLock = false;
    grove?.limitGameFps(false);
    paint();
  }
}
let skinActive=false;
function updateStatus(next: Status) {
  const prev = status.stage;
  status = next;
  if (prev === next.stage && !next.diagnosis) {
    if (next.stage === "downloading") {
      q<HTMLProgressElement>(".meter progress").value = next.percent;
      const meter=q<HTMLProgressElement>("#preset-meter");
      if(meter) meter.value=next.percent;
      q(".launch-status > span").textContent = downloadLabel();
    }
    return;
  }
  log(next.stage, next.version);
  if (next.stage !== "crash" || !launchLock)
    grove?.limitGameFps(next.stage === "launching");
  if (next.stage === "launching") {
    if (!profile.installed.includes(next.version) && profile.prefs.loader !== "local")
      profile.installed.push(next.version);
    react(skinActive?"skinPlay":"play", true);
    skinActive=false;
  }
  if (next.stage === "ready") {
    react(done(creating?.loader ?? profile.prefs.loader),true);
    if(tab==="packs")void rescan().catch(problem);
    if (!profile.installed.includes(next.version))
      profile.installed.push(next.version);
  }
  if (next.stage === "idle" && !modBusy) {
    react("idle");
    grove?.mood("idle");
  }
  if (next.diagnosis) log("crash",next.diagnosis.excerpt);
  if (next.stage === "error" || next.stage === "crash") {
    react(next.diagnosis?.kind ?? "crash");
    grove?.mood("sad");
  }
  paint();
}
document.addEventListener("click", (e) => {
  const target=e.target as Element;
  const b = target.closest<HTMLButtonElement>("button") ??
    target.closest(".build-card,.project.schematic")?.querySelector<HTMLButtonElement>("[data-build-materials],[data-materials]");
  if (!b || b.disabled) return;
  if (b.id === "launcher-update" || b.id === "update-now") promptUpdate();
  else if (b.id === "check-update") void checkUpdate(true);
  else if (b.dataset.city !== undefined) changeCity(cities[Number(b.dataset.city)],true);
  else if (b.hasAttribute("data-retry-weather")) void refreshWeather();
  else if (b.dataset.fix) fixCrash(b.dataset.fix);
  else if (b.hasAttribute("data-audit")) void auditMods();
  else if (b.dataset.schematics){
    showCatalog=b.dataset.schematics==="catalog";
    schematicNote="";
    if(showCatalog && !buildResults && !searchingBuilds) void searchBuilds();
    else paint();
  }
  else if (b.dataset.buildCategory){
    buildCategory=b.dataset.buildCategory;
    void searchBuilds(0,true);
  }
  else if (b.dataset.buildPage) void searchBuilds(Number(b.dataset.buildPage),true);
  else if (b.dataset.installBuild){
    const build=buildResults?.hits[Number(b.dataset.installBuild)];
    if(!profile.prefs.instance) instanceMenu();
    else if(build) void changeSchematic(build);
  }
  else if (b.id==="schematic-import") void changeSchematic("import");
  else if (b.id==="schematic-open") void api.openSchematics(profile.prefs.instance).catch(problem);
  else if (b.id==="schematic-refresh") void loadMods();
  else if (b.id==="litematica-install") void changeSchematic("install");
  else if (b.dataset.materials) void materialDialog(b.dataset.materials);
  else if (b.dataset.buildMaterials) catalogMaterials(Number(b.dataset.buildMaterials));
  else if (b.dataset.schematicCopy) schematicDialog(b.dataset.schematicCopy,false);
  else if (b.dataset.schematicDelete) schematicDialog(b.dataset.schematicDelete,true);
  else if (b.dataset.migrate) migrationDialog(b.dataset.migrate);
  else if (b.hasAttribute("data-dismiss-crash")) {
    status = {...status,diagnosis:undefined};
    renderCrash();
  }
  else if (b.dataset.bg) void chooseBackground(b.dataset.bg as api.Background | "upload" | "reset");
  else if (b.dataset.fox) {
    if (miniTab !== (b.dataset.fox === "mini")) {
      void showWardrobe(!miniTab).catch(problem);
      paint();
    }
  }
  else if (b.dataset.coat) {
    const next = b.dataset.coat === "auto" ? "auto" : coats.find(n => String(n) === b.dataset.coat);
    if (next !== undefined && (next !== "auto" || miniTab)) {
      choice = next;
      previewChoice(true);
      paint();
    }
  }
  else if (b.id === "replay-coat") previewChoice(true);
  else if (b.id === "wear-coat") void wearChoice().catch(problem);
  else if (b.dataset.reward) void toggleReward(Number(b.dataset.reward) as Reward).catch(problem);
  else if (b.id === "preview-kitsune") celebrate("preview");
  else if (b.id === "replay-streak") celebrate(Number(q<HTMLSelectElement>("#anniversary").value) as Anniversary);
  else if (b.dataset.lang) setPref("language", b.dataset.lang as api.Lang);
  else if (b.dataset.tab) {
    if (b.closest("#streak-menu")) q("#streak-menu").hidePopover();
    navigate(b.dataset.tab as Tab);
  }
  else if (b.dataset.edit) editAction(b.dataset.edit);
  else if (b.dataset.color && editor) {
    editor.color = b.dataset.color;
    if (editor.tool === "pipette" || editor.tool === "eraser") editor.tool = "pencil";
    paint();
  } else if(b.id==="import-of")importJar();
  else if(b.dataset.local){
    const item=locals.find(([id])=>id===b.dataset.local);
    if(item)void pickLocal(item).catch(problem);
  } else if(b.dataset.loader) void selectLoader(b.dataset.loader as api.Loader);
  else if(b.dataset.section){
    section=b.dataset.section as typeof section;
    if(section==="schematics") showCatalog=true;
    if (section !== "localMods" && section !== "schematics") react("catalog");
    query="";offset=0;void loadMods();
  } else if(b.dataset.offset){offset=Number(b.dataset.offset);void loadMods();}
  else if(b.dataset.preset){
    const key=presetKeys.find(k=>k===b.dataset.preset);
    if(key && key!==presetId && !activeJob()) {
      const seq=++request;
      void api.modPreset(key,profile.prefs.loader).then(items=>{
        if(seq!==request) return;
        presetId=key;
        suggestions=items;
        presetReport=null;
        paint();
      }).catch(problem);
    }
  }
  else if(b.id==="install-preset") void installPreset();
  else if(b.dataset.tip){
    const item=suggestions.find(h=>h.id===b.dataset.tip);
    if(item) void manageMod("install",item.id,item);
  }
  else if(b.dataset.project) void manageMod("install",b.dataset.project);
  else if(b.dataset.toggle) void manageMod("toggle",b.dataset.toggle);
  else if(b.dataset.delete) void manageMod("delete",b.dataset.delete);
  else if(b.dataset.remove || b.dataset.cancel){removing=b.dataset.remove || "";paint();}
  else if (b.dataset.version) {
    void selectLoader(profile.prefs.loader,b.dataset.version);
  } else if (b.dataset.kind) {
    kind = b.dataset.kind as typeof kind;
    if(kind==="local")void rescan().catch(problem);
    paint();
  } else if (b.dataset.java) void installJava(Number(b.dataset.java));
  else if (b.id === "refresh") void scanJava();
  else if (b.id === "account") void accountMenu().catch(problem);
  else if (b.id === "fullscreen") void toggleFullscreen();
  else if(b.dataset.worlds)openMedia(b.dataset.worlds,"worlds");
  else if(b.dataset.media)openMedia(b.dataset.media);
  else if(b.dataset.export)transfer(b.dataset.export);
  else if(b.id==="import-instance")transfer();
  else if(b.hasAttribute("data-external")) externalDialog();
  else if (b.id === "new-instance") createInstance();
  else if (b.id === "switcher" || b.id === "mod-instance") instanceMenu();
  else if (b.dataset.instance !== undefined) void switchInstance(b).catch(problem);
  else if (b.dataset.openInstance) void manageInstance("open", b.dataset.openInstance);
  else if (b.dataset.deleteInstance) confirmInstance(b.dataset.deleteInstance);
  else if (b.id === "help") {
    if (tab === "skins") grove?.focus();
    else { navigate("home"); react("stroke"); }
  }
  else if (b.id === "openLog") {
    q("#copy").innerHTML = icon("copy") + tr("copyLogs");
    q<HTMLDialogElement>("#journal").showModal();
    renderLogs();
    q(".logs").scrollTop = q(".logs").scrollHeight;
  }
  else if (b.id === "closeLog") q<HTMLDialogElement>("#journal").close();
  else if (b.id === "copy") void copyLogs();
  else if (b.id === "clear") { logs.length = 0; renderLogs(); }
  else if (b.id === "theme") setPref("festive", !profile.prefs.festive);
  else if (b.id === "launch") void launch();
});
let dropping = false;
let noticeTimer = 0;
function waitForMotion(element: Element) {
  return Promise.allSettled(element.getAnimations().map(a => a.finished));
}

async function removeDialog(modal: HTMLDialogElement) {
  await waitForMotion(modal);
  modal.remove();
}

function dropNotice(message: string) {
  const notice = document.querySelector<HTMLElement>("#drop-notice") ?? document.createElement("div");
  notice.id = "drop-notice";
  notice.popover = "manual";
  notice.setAttribute("role", "status");
  notice.textContent = message;
  if (!notice.isConnected) document.body.append(notice);
  notice.showPopover();
  clearTimeout(noticeTimer);
  noticeTimer = window.setTimeout(() => notice.hidePopover(), 5000);
}

async function askDrop(name: string, hint: string, choices: [string,string][]) {
  const modal = document.createElement("dialog");
  modal.className = "link-install drop-confirm";
  modal.setAttribute("aria-labelledby","drop-name");
  modal.innerHTML = `<form method="dialog">
    <div class="eyebrow">${icon("download")} FoxyLauncher</div>
    <h2 id="drop-name"><bdi>${esc(name)}</bdi></h2>
    <p>${esc(hint)}</p>
    <div class="link-buttons"><button value="" autofocus>${tr("cancel")}</button>
    ${choices.map(([value,label])=>`<button value="${value}" class="mint-action">${esc(label)}</button>`).join("")}</div>
  </form>`;
  document.body.append(modal);
  try {
    await new Promise<void>(resolve => {
      modal.onclose = () => resolve();
      modal.showModal();
    });
    return modal.returnValue;
  } finally { await removeDialog(modal); }
}

async function droppedSkin(bytes: number[], apply: boolean) {
  if (sceneState !== "ok") throw Error(tr("no3d"));
  if (!editorTemplate) {
    const image = new Image();
    image.src = "/skins/editor-default-skin.png";
    await image.decode();
    editorTemplate = image;
  }
  const skin = await loadSkinTexture(new Uint8Array(bytes));
  try {
    if (tab === "skins") showEditor();
    else navigate("skins");
    if (!editor) throw Error(tr("no3d"));
    editor.importImage(skin.image);
    applied = false;
    if (apply) await saveSkin(false);
    return !apply || applied;
  } finally { skin.dispose(); }
}

async function importDropped(path: string) {
  const ru = profile.prefs.language === "ru";
  const name = path.split(/[\\/]/).pop() ?? "";
  const preview = await api.inspectDrop(path);
  const pack = preview.kind === "pack";
  const schematic = preview.kind === "schematic";
  const instance = profile.prefs.instance;
  const dest = instances.find(i=>i.id === instance)?.name ?? instance;
  let hint = ru ? `Добавить в сборку «${dest}»?` : `Add to “${dest}”?`;
  let title = name;
  let choices: [string,string][];
  let skin: number[] | undefined;
  if (preview.kind === "unsupported") {
    react("dropUnsupported");
    dropNotice((ru ? "Формат не поддерживается — " : "Unsupported file — ") + name);
    return;
  }
  if (!instance && !pack && preview.kind !== "skin" && preview.kind !== "external") {
    dropNotice(ru ? "Сначала выберите сборку для импорта." : "Select an instance before importing.");
    return;
  }
  if (schematic) {
    choices = [["schematic",tr("schematics")]];
  } else if (preview.kind === "mod") {
    hint += ru ? " Устанавливайте только проверенные моды. Они могут выполнять код при запуске игры." :
      " Only install trusted mods. They can run code when the game starts.";
    choices = [["mod",ru ? "Добавить мод" : "Add mod"]];
  } else {
    if (preview.kind === "skin") {
      skin = preview.bytes;
      hint = ru ? "Применить скин или открыть в 3D-редакторе?" : "Apply this skin or open it in the 3D editor?";
      choices = [["edit",ru ? "3D-редактор" : "3D editor"],["apply",ru ? "Применить" : "Apply"]];
    } else if (pack || preview.kind === "external") {
      if (pack) title = preview.name;
      hint = name + (ru ? " · Доверяете этой сборке? Моды могут выполнять код при запуске игры." :
        " · Do you trust this pack? Mods can run code when the game starts.");
      choices = [[preview.kind,tr("importPack")]];
    } else {
      choices = [];
      if (preview.target !== "resourcepack") choices.push(["shader",tr("shader")]);
      if (preview.target !== "shader") choices.push(["resourcepack",tr("resourcepack")]);
      if (choices.length === 2) hint += ru ? " Выберите тип архива." : " Choose the archive type.";
    }
  }
  const target = await askDrop(title,hint,choices);
  if (!target) return;
  if (activeJob() || skinBusy || instance !== profile.prefs.instance) return dropNotice(tr("working"));
  managing = true;
  error = null;
  paint();
  try {
    await saving;
    let version: string | null = null;
    if (skin) {
      if (!await droppedSkin(skin,target === "apply")) return;
    } else if (preview.kind === "external") {
      await api.importExternal(path);
      instances = await api.instances();
    } else if (schematic) {
      const [count] = await api.importSchematic(instance,[path]);
      section = "schematics";
      showCatalog = false;
      if (tab === "mods") await loadMods();
      else navigate("mods");
      if (!count) return dropNotice(tr("schematicSkipped"));
    } else {
      version = await api.installDrop(path,instance,target,pack ? title : null);
      if (pack) await refreshImportedPack();
      if (tab === "mods") void loadMods();
    }
    react("dropImported",true);
    dropNotice((ru ? "Импортировано — " : "Imported — ") + (version ? `${title} · Modrinth · ${version}` : title));
  } finally {
    managing = false;
    paint();
  }
}

function listenForDrops() {
  const overlay = document.createElement("div");
  overlay.id = "drop-overlay";
  overlay.popover = "manual";
  document.body.append(overlay);
  return getCurrentWebview().onDragDropEvent(async ({payload}) => {
    const ru = profile.prefs.language === "ru";
    if (payload.type === "enter" || payload.type === "over") {
      if (!overlay.matches(":popover-open")) {
        overlay.innerHTML = `${icon("upload")}<strong>${ru
          ? "Отпустите папку сборки или файл для импорта (.mrpack, .foxpack, .litematic, .jar, .zip, скин .png)"
          : "Drop an instance folder or file (.mrpack, .foxpack, .litematic, .jar, .zip, .png skin)"}</strong>`;
        overlay.showPopover();
        react("dropHover");
      }
      return;
    }
    overlay.hidePopover();
    if (payload.type !== "drop") return;
    if (dropping || activeJob() || skinBusy || document.querySelector("dialog[open]"))
      return dropNotice(ru ? "Завершите текущее действие и повторите импорт." : "Finish the current action and try again.");
    dropping = true;
    try {
      for (const path of payload.paths) {
        try { await importDropped(path); }
        catch (e) {
          log("error",String(e));
          react("dropUnsupported");
          dropNotice(String(e).includes("invalid_png")
            ? (ru ? "Нужен PNG 64×64 или 64×32 до 1 МБ." : "Choose a 64×64 or 64×32 PNG up to 1 MB.")
            : String(e).includes("Missing Minecraft version") ? (ru ? "В сборке не указана версия Minecraft." : "Missing Minecraft version in instance metadata.")
            : String(e).includes("File already exists") ? (ru ? "Файл уже установлен." : "Already installed.")
            : (ru ? "Не удалось импортировать файл. Подробнее в журнале." : "Import failed. See the log for details."));
        }
      }
    } finally { dropping = false; }
  });
}

async function refreshImportedPack() {
  profile = (await api.snapshot()).profile;
  instances = await api.instances();
  prefsDraft = undefined;
  builds = [];
  status = {stage:"idle",version:profileId(profile.prefs),percent:0};
  void rescan().catch(problem);
}

async function confirmLink(request: api.InstallRequest) {
  const pack = request.kind === "pack";
  const ru = profile.prefs.language === "ru";
  const instance = profile.prefs.instance;
  const modal = document.createElement("dialog");
  modal.className = "link-install";
  modal.setAttribute("aria-labelledby", "link-title");
  const title = pack ? (ru ? "Сборка" : "Modpack") : (ru ? "Схематика" : "Schematic");
  const warning = pack
    ? (ru ? "Доверяешь этому сайту? Моды могут выполнять код при запуске игры." : "Do you trust this site? Mods can run code when the game starts.")
    : (ru ? "Добавим схематику в выбранную сборку?" : "Add this schematic to the selected instance?");
  modal.innerHTML = `<form method="dialog">
    <div class="eyebrow">${icon(pack ? "box" : "download")}${title}</div>
    <h2 id="link-title"><bdi>${esc(request.name)}</bdi></h2>
    <div class="link-origin">${ru ? "Источник" : "Source"} <strong dir="ltr">${esc(request.domain)}</strong></div>
    <div class="link-fox"><span aria-hidden="true">🦊</span><p>${!pack && !instance ? tr("selectSchematicInstance") : warning}</p></div>
    <div class="link-buttons"><button value="cancel" autofocus>${tr("cancel")}</button>
    <button value="install" class="mint-action" ${!pack && !instance ? "disabled" : ""}>${icon("download")}${tr("install")}</button></div>
  </form>`;
  document.body.append(modal);
  if(sceneState==="ok") grove?.mood("happy");
  await new Promise<void>(resolve => {
    modal.onclose = () => resolve();
    modal.showModal();
  });
  await removeDialog(modal);
  const accept = modal.returnValue === "install" && !activeJob();
  if (!accept) return api.answerInstall(request.id, false, instance);
  managing = true;
  error = null;
  paint();
  try {
    await saving.catch(async e => {
      await api.answerInstall(request.id, false, instance);
      throw e;
    });
    await api.answerInstall(request.id, true, instance);
    if (pack) {
      await refreshImportedPack();
    }
    react(pack ? "created" : "schematicImported", true);
    if (tab === "mods") void loadMods();
  } finally {
    managing = false;
    paint();
  }
}

let checkingLinks = false;
async function checkLinks() {
  if (checkingLinks) return;
  checkingLinks = true;
  try {
    let request;
    while ((request = await api.pendingInstall())) {
      while (dropping || activeJob() || document.querySelector("dialog[open]")) {
        await new Promise(resolve => setTimeout(resolve, 400));
      }
      await confirmLink(request).catch(problem);
    }
  } finally {
    checkingLinks = false;
  }
}

async function boot() {
  ({ profile, status, default_dir: defaultDir, has_background: hasBackground = false } = await api.snapshot());
  let milestone: Reward | null = null;
  try {
    [streak, milestone] = await openStreak();
  } catch (e) {
    log("failed", String(e));
    error = "failed";
    streak = { streakCount: 0, bestStreak: 0, lastDay: 0, unlockedRewards: [], activeCosmetics: [] };
  }
  profile.prefs.dimming = Math.max(20, Math.min(85, profile.prefs.dimming));
  if (profile.prefs.background === "custom") {
    try {
      await loadBackground(false);
    } catch (e) {
      profile.prefs.background = "forest";
      error = "backgroundError";
      log(error, String(e));
    }
  }
  instances = await api.instances();
  if(profile.prefs.loader==="local")locals=await api.localProfiles();
  const selected = profile.prefs.version;
  if (/^[0-9][a-zA-Z0-9._-]*$/.test(selected) && !api.versions.some(([v]) => v === selected))
    api.versions.unshift([selected, "release"]);
  mount();
  if(api.desktop) void initFriends({profile:()=>profile,redraw:()=>{if(tab==="friends")paint()},speak:event=>react(event,true),launch,persist,busy:activeJob,escape:esc}).catch(problem);
  if(api.desktop) void listenForDrops().catch(problem);
  applyBackground();
  window.setInterval(()=>updateDaytime(), 60000);
  for (const event of ["pointerdown", "pointerup", "pointermove", "keydown", "wheel", "visibilitychange"])
    document.addEventListener(event, reactions.activity, { passive: true });
  window.setInterval(() => {
    if (!document.hidden && !grove?.petting && !activeJob() && reactions.quiet) react("idle");
  }, 500);
  log("boot");
  paint();
  if (api.desktop) {
    void checkUpdate();
    window.setInterval(() => { if (!document.hidden) void checkUpdate(); }, 30000);
    window.addEventListener("focus", () => void checkUpdate());
    window.setInterval(suggestUpdate, 3000);
  }
  void refreshWeather();
  await api.subscribe(updateStatus, (line) => log(null, line), name => {
    if (skinBusy || managing || name === profile.skin) return;
    profile.skin = name;
    void applySavedSkin().catch(problem);
  },active=>{skinActive=active;});
  try {
    void api.loadVersions().then(() => {
      if (tab === "packs" && kind !== "local") {
        q("#versions").innerHTML = versionList();
        enterList();
      }
    }).catch((e) => log("error", String(e)));
    grove = new Grove(q("#canvas"), react);
    applyBackground();
    await grove.init();
    grove.cosmetics(streak.activeCosmetics, foxCoat(streak), petCoat(streak));
    grove.theme(profile.prefs.festive);
    updateDaytime();
    if (status.stage === "crash") {
      react(status.diagnosis?.kind ?? "crash");
      grove.mood("sad");
    }
    grove.limitGameFps(status.stage === "launching");
    if (api.desktop) {
      const sync = () => {
        void api
          .minimized()
          .then((v) => grove?.pauseMinimized(v))
          .catch(() => {});
      };
      window.addEventListener("resize", sync);
      window.addEventListener("focus", sync);
      window.addEventListener("blur", sync);
      setInterval(sync, 1000);
      sync();
    }
    if (profile.skin) await applySavedSkin(true);
    sceneState = "ok";
    if (tab === "skins") showEditor();
    if (tab === "coats") void showWardrobe(miniTab).catch(problem);
    if (milestone && status.stage !== "crash") {
      if (milestone === 3 || milestone === 30) react(`reward${milestone}`, true);
      else celebrate(milestone);
    }
  } catch (e) {
    console.error(e);
    sceneState = "failed";
  }
  if (tab === "skins" || tab === "coats") paint();
  else { sceneText(); renderStreak(); }
  if (api.desktop) {
    await api.onInstallPending(() => void checkLinks().catch(problem));
    void checkLinks().catch(problem);
  }
}
boot().catch((e) => {
  console.error(e);
  q("#app").textContent = "FoxyLauncher · " + String(e);
});
