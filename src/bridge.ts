import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { getCurrentWindow } from "@tauri-apps/api/window";
export type InstallRequest = { id:string; kind:"pack"|"schematic"; name:string; domain:string };
export const onInstallPending = (notify:()=>void) => listen<null>("install-pending", notify);
export const pendingInstall = () => invoke<InstallRequest|null>("pending_install");
export const answerInstall = (id:string, accept:boolean, instance:string) =>
  invoke<void>("answer_install", {id, accept, instance});

export type Arms = "classic" | "slim";
export type Lang = "ru" | "en";
export type City = { name:string; country:string; admin1:string; latitude:number; longitude:number; timezone:string };
export type Current = { temperature_2m:number; weather_code:number; is_day:number };
export type Weather = "theme" | "clear" | "rain" | "snow" | "cloudy";
export type Phase = "dawn" | "day" | "dusk" | "night";
export type Atmosphere = { live:boolean; city:City|null; weather:Weather; phase:Phase };
export const searchCity = (query:string) => invoke<City[]>("search_city",{query});
export const fetchCityWeather = (city:City) => invoke<Current>("fetch_city_weather", {
  lat:city.latitude, lon:city.longitude, timezone:city.timezone
});
export type Background = "forest" | "aurora" | "sunset" | "midnight" | "custom";
export const backgroundImage = (pick: boolean) => invoke<ArrayBuffer>("background_image", { pick });
export type Prefs = {
  memory: number;
  baseMemory: number;
  instance: string;
  gameDir: string;
  minimize: boolean;
  closeOnLaunch: boolean;
  showSkin:boolean;
  discord:boolean;
  updateRepo:string;
  jvm: string;
  nickname: string;
  version: string;
  loader: Loader;
  build: string;
  pack: string;
  language: Lang;
  festive: boolean;
  background: Background;
  dimming: number;
  atmosphere: Atmosphere;
  arms: Arms;
};
export type Loader = "vanilla" | "optifine" | "fabric" | "forge" | "neoforge" | "quilt" | "local";
export type LocalProfile = [id:string,base:string,loader:string];
export const localProfiles = () => desktop ? invoke<LocalProfile[]>("local_profiles") : Promise.resolve([]);
export const importOptifine = (bytes: ArrayBuffer) => invoke<void>("import_optifine", bytes);
export type Pack = Pick<Prefs, "version" | "loader" | "build"> & {id:string; project:string; name:string};
export type Profile = {
  packs: Pack[];
  prefs: Prefs;
  skin: string | null;
  installed: string[];
};
export type Stage =
  "idle" | "downloading" | "starting" | "launching" | "crash" | "ready" | "error";
export type Diagnosis = {
  kind: "out_of_memory" | "wrong_java" | "missing_mod_dep" | "graphics_driver" | "unknown_crash";
  dependency: string | null;
  excerpt: string;
};
export type Status = { stage: Stage; percent: number; version: string; diagnosis?: Diagnosis };
export type Kind = "release" | "snapshot" | "old_beta" | "old_alpha";
export type Runtime = [major: number, path: string, portable: boolean];
export const versions: [string, Kind][] = [["1.21.1", "release"], ["1.20.4", "release"]];
export const desktop = isTauri();
export type LauncherUpdate = { repo:string; version:string; digest:string };
export const checkLauncherUpdate = (localOnly = false) => invoke<LauncherUpdate | null>("check_launcher_update",{localOnly});
export async function installLauncherUpdate(expected:LauncherUpdate, show:(percent:number)=>void) {
  const stop=await listen<number>("launcher-update-progress", e=>show(e.payload));
  try { await invoke<void>("install_launcher_update",{expected}); }
  finally { stop(); }
}
const defaults: Profile = {
  prefs: {
    updateRepo: "",
    nickname: "FoxPlayer",
    version: versions[0][0], loader:'vanilla', build:'', pack:'', memory: 2048, baseMemory: 2048, instance: "", gameDir: "", minimize: false, closeOnLaunch:true, showSkin:true, discord:true, jvm: "",
    language: "ru",
    festive: true,
    background: "forest",
    dimming: 20,
    atmosphere: {live:false, city:null, weather:"theme", phase:"night"},
    arms: "classic",
  },
  skin: null,
  installed: [], packs: [],
};
const storeKey = "pine.preview.v1";
const state: Status = { stage: "idle", percent: 0, version: "" };
function local(): Profile {
  const p = JSON.parse(localStorage.getItem(storeKey) || JSON.stringify(defaults));
  return { ...defaults, ...p, prefs: { ...defaults.prefs, ...p.prefs } };
}
const write = (p: Profile) => localStorage.setItem(storeKey, JSON.stringify(p));
export function snapshot(): Promise<{ profile: Profile; status: Status; default_dir: string; has_background?: boolean }> {
  return desktop
    ? invoke("load_profile")
    : Promise.resolve({ profile: local(), status: state, default_dir: "%APPDATA%\\FoxyLauncher\\minecraft" });
}
export async function save(prefs: Prefs) {
  if (desktop) return invoke<void>("save_profile", { prefs });
  const p = local();
  p.prefs = prefs;
  write(p);
}
export async function skinBytes(account?:string): Promise<Uint8Array<ArrayBuffer> | null> {
  if (desktop) {
    const b = await invoke<number[] | null>("read_skin",{account});
    return b ? new Uint8Array(b) : null;
  }
  const b = localStorage.getItem(storeKey + ".png");
  return b ? Uint8Array.from(atob(b), (s) => s.charCodeAt(0)) : null;
}
export async function setSkin(bytes: Uint8Array | null, arms: Arms) {
  if (desktop)
    return invoke<string | null>("set_skin", {
      arms, bytes: bytes ? Array.from(bytes) : null,
    });
  const p = local();
  p.skin = bytes ? "skin.png" : null;
  if (bytes) {
    let s = "";
    for (const byte of bytes) s += String.fromCharCode(byte);
    localStorage.setItem(storeKey + ".png", btoa(s));
  } else localStorage.removeItem(storeKey + ".png");
  write(p);
  window.dispatchEvent(new Event("pine-skin"));
  return p.skin;
}
export async function subscribe(
  onState: (s: Status) => void,
  onLog: (line: string) => void,
  onSkin: (skin: string | null) => void,
  onGameSkin: (active:boolean) => void,
) {
  if (desktop) {
    const removeA = await listen<Status>("mascot:state", (e) =>
      onState(e.payload),
    );
    const removeGameSkin = await listen<boolean>("game:skin-active",e=>onGameSkin(e.payload));
    const removeLog = await listen<string>("game:log", (e) => onLog(e.payload));
    const removeB = await listen<string | null>("mascot:skin-changed", (e) => onSkin(e.payload));
    return () => {
      removeGameSkin();
      removeLog();
      removeA();
      removeB();
    };
  }
  const refreshSkin = () => onSkin(local().skin);
  window.addEventListener("pine-skin", refreshSkin);
  return () => {
    window.removeEventListener("pine-skin", refreshSkin);
  };
}
export function minimized() {
  return desktop ? getCurrentWindow().isMinimized() : Promise.resolve(false);
}
export async function loadVersions() {
  if (!desktop) return;
  const releases = await invoke<typeof versions>("list_versions");
  if (releases.length) versions.splice(0, versions.length, ...releases);
}
export async function runMinecraft(friend?:string,world=false) {
  if (!desktop) throw Error("FoxyLauncher desktop required");
  await invoke<void>("run_minecraft",{friend,world});
}

export const listJava = () => invoke<Runtime[]>("list_java");
export const installJava = (major: number) => invoke<void>("install_java", { major });

export type Hit = {project_id:string; title:string; author:string; downloads:number; icon_url:string | null};
export type ModFile = [string, string | null];
export const loaders = (gameVersion:string, loader:Loader) =>
  invoke<string[]>("list_loaders", {gameVersion, loader});
export type ProjectType = "mod" | "shader" | "resourcepack" | "modpack";
export type IrisStatus = "present" | "installed" | "disabled" | "required";
export const projects = (query:string, projectType:ProjectType | "recommendations", p:Prefs, offset:number) =>
  invoke<{hits:Hit[]; total_hits:number}>("search_modrinth", {query,projectType,gameVersion:p.version,loader:p.loader,offset});
export const listMods = () => invoke<ModFile[]>("list_mods");
export type Schematic = {
  filename:string; size:number; modified:number;
  metadata: {
    name:string|null; author:string|null; enclosing_size:{x:number;y:number;z:number}|null; total_blocks:number|null;
  } | null;
};
export const listSchematics = (instanceId:string) => invoke<Schematic[]>("list_schematics",{instanceId});
export type Material = {
  block_id:string; name:string; count:number; shulkers:number; stacks:number; remainder:number;
};
export type BlockState = {name:string; properties:Record<string,string>};
export type SchematicPreview = {size:number[]; step:number; palette:BlockState[]; cells:number[]};
type SchematicDetails = {
  name:string; dimensions:number[]; total_blocks:number; total_shulkers:number; materials:Material[];
  preview:SchematicPreview;
};
export const getBlockTextures = (blockIds:string[]) =>
  invoke<Record<string,string>>("get_block_textures",{blockIds});
export const getSchematicMaterials = (instanceId:string,filename:string) =>
  invoke<SchematicDetails>("get_schematic_materials",{instanceId,filename});
export const previewCatalogSchematic = (url:string,member:string) =>
  invoke<SchematicDetails>("preview_catalog_schematic",{url,member});
export type CatalogBuild = {
  title:string; author:string; preview:string; url:string; filename:string; files:string[];
};
export type CatalogPage = {hits:CatalogBuild[]; has_more:boolean};
export const searchBuilds = (query:string,category:string,page:number) =>
  invoke<CatalogPage>("search_schematics_catalog",{query,category,page});
export const installBuild = (instanceId:string,{url,filename,title}:CatalogBuild) =>
  invoke<{needs_litematica:boolean}>("install_catalog_schematic",{instanceId,url,filename,title});
export const checkLitematica = (instanceId:string) =>
  invoke<{litematica:boolean;malilib:boolean}>("check_litematica_installed",{instanceId});
export const installLitematica = (instanceId:string) => invoke<void>("install_litematica",{instanceId});
export const importSchematic = (instanceId:string,filePaths:string[]|null) =>
  invoke<[number,number]>("import_schematic",{instanceId,filePaths});
export const copySchematic = (fromId:string,toId:string,filename:string) =>
  invoke<boolean>("copy_schematic_to_instance",{fromId,toId,filename});
export const deleteSchematic = (instanceId:string,filename:string) =>
  invoke<void>("delete_schematic",{instanceId,filename});
export const openSchematics = (instanceId:string) => invoke<void>("open_schematics_folder",{instanceId});
type DropPreview = {kind:"pack"; name:string} | {kind:"skin"; bytes:number[]} |
  {kind:"external"} | {kind:"mod"} | {kind:"schematic"} | {kind:"unsupported"} |
  {kind:"zip"; target:"shader"|"resourcepack"|"unknown"};
export const inspectDrop = (path:string) => invoke<DropPreview>("inspect_drop",{path});
export const installDrop = (path:string, instance:string, target:string, packName:string|null) =>
  invoke<string|null>("install_drop",{path,instance,target,packName});
const target = (p:Prefs) => p.instance ? "instance-"+p.instance : p.pack ? "pack-"+p.pack : p.loader+"-"+p.version;
export type ModReport = {
  warnings:string[]; ready:string[]; updated:string[]; dependencies:string[]; incompatible:string[]; duplicates:string[]; unknown:string[];
};
export type MigrationPreview = {token:string; build:string; report:ModReport};
export async function auditMods(p:Prefs, progress:(step:string)=>void) {
  const stop = await listen<string>("mods:audit-progress", e=>progress(e.payload));
  try {
    return await invoke<ModReport>("audit_and_fix_mods",{targetProfileDir:target(p)});
  } finally { stop(); }
}
export const previewMigration = (id:string,gameVersion:string,loader:Loader) =>
  invoke<MigrationPreview>("preview_instance_migration",{id,gameVersion,loader});
export const migrateInstance = (token:string,copy:boolean) =>
  invoke<ModReport>("migrate_instance",{token,copy});
export type PresetItem = {slug:string; id:string; title:string; shader:boolean};
export type PresetProgress = {current:number; total:number; title:string};
export type PresetReport = {installed:number; existing:number; skipped:string[]};
export const modPreset = (presetId:string, loader:Loader) =>
  invoke<PresetItem[]>("mod_preset",{presetId,loader});
export async function installPreset(p:Prefs,presetId:string,progress:(value:PresetProgress)=>void) {
  const stop = await listen<PresetProgress>("mods:preset-progress", e=>progress(e.payload));
  try {
    return await invoke<PresetReport>("install_mod_preset",{presetId,instanceId:p.instance || target(p)});
  } finally { stop(); }
}

export const installMod = (p:Prefs, projectId:string, projectType:ProjectType) =>
  invoke<IrisStatus | null>("install_modrinth_project", {projectId,projectType,versionId:null,targetProfileDir:target(p)});
export const listResources = () => invoke<ModFile[]>("list_resourcepacks");
export const deleteResource = (p:Prefs,name:string) => invoke<void>("delete_resourcepack",{name,targetProfileDir:target(p)});
export const listShaders = () => invoke<ModFile[]>("list_shaders");
export const deleteShader = (p:Prefs, name:string) =>
  invoke<void>("delete_shader", {name,targetProfileDir:target(p)});
export const changeMod = (p:Prefs, name:string, remove:boolean) =>
  invoke<void>(remove ? "delete_mod" : "toggle_mod", {name,targetProfileDir:target(p)});

export type Account = { id:string; username:string; active:boolean; skin_file:string|null; arm_model:Arms };
export type Instance = { id:string; name:string; icon:string; game_version:string; loader:Loader; loader_version:string; memory:number };
export type AccountAction = "add" | "select" | "rename" | "delete";
export type MediaEntry = {name:string;label:string;time:number};
export type InstanceMedia = {shots:MediaEntry[];worlds:MediaEntry[];backups:MediaEntry[]};
export const media = (id:string) => invoke<InstanceMedia>("instance_media",{id});
export const screenshot = (id:string,name:string,action:"thumb"|"full"|"copy"|"open") =>
  invoke<ArrayBuffer>("screenshot",{id,name,action});
export const worldAction = (id:string,name:string,restoreBackup:boolean) =>
  invoke<void>("world_action",{id,name,restoreBackup});
export type InstanceAction = "export" | "import" | "create" | "select" | "open" | "delete";
export const accounts = () => invoke<Account[]>("list_accounts");
export const instances = () => desktop ? invoke<Instance[]>("list_instances") : Promise.resolve([]);
export type ExternalInstance = Instance & {launcher:string; source_path:string; mods:number; worlds:string[]; size:number};
export const scanExternal = (manual:boolean) =>
  invoke<{items:ExternalInstance[];errors:string[]}>("scan_external_launchers",{manual});
export const importExternal = (sourcePath:string, targetName?:string) =>
  invoke<void>("import_external_instance",{sourcePath,targetName});
export const onExternalProgress = (show:(percent:number)=>void) =>
  listen<number>("external-import-progress",e=>show(e.payload));
export const accountAction = (action: AccountAction, id:string, name:string) =>
  invoke<void>("account_action",{action,id,name});
export const instanceAction = (action:InstanceAction,id:string,spec?:Instance) =>
  invoke<void>("instance_action",{action,id,spec});
export async function fullscreen() {
  if (!desktop) return document.fullscreenElement ? document.exitFullscreen() : document.documentElement.requestFullscreen();
  const win=getCurrentWindow();
  await win.setFullscreen(!await win.isFullscreen());
}
