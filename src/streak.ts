import { invoke } from "@tauri-apps/api/core";
import { desktop, type Lang } from "./bridge";

export const rewards = [3, 10, 30, 100, 1000] as const;
export type Reward = typeof rewards[number];
export type Anniversary = 10 | 100 | 1000;
export type Streak = {
  streakCount: number;
  bestStreak: number;
  unlockedRewards: Reward[];
  activeCosmetics: Reward[];
  lastDay: number;
};

const previewKey = "foxy.streak.v1";
function equip(state: Streak, days: Reward, enabled: boolean) {
  state.activeCosmetics = state.activeCosmetics.filter(d =>
    d !== days && !(enabled && days >= 100 && d >= 100));
  if (enabled) state.activeCosmetics.push(days);
}

export async function openStreak(): Promise<[Streak, Reward | null]> {
  let legacy = null;
  try { legacy = localStorage.getItem("openingStreak"); } catch { /* optional migration */ }
  if (desktop) return invoke("open_streak", { legacy });

  // Browser preview has no Tauri store.
  const now = new Date();
  const today = Date.UTC(now.getFullYear(), now.getMonth(), now.getDate()) / 86400000;
  const [day, count] = (legacy ?? "").split(":").map(Number);
  const valid = Number.isInteger(day) && day <= today && Number.isInteger(count) && count > 0 && count <= day;
  const state: Streak = JSON.parse(localStorage.getItem(previewKey) ?? "null") ?? {
    streakCount: valid ? count : 0, bestStreak: valid ? count : 0,
    lastDay: valid ? day : 0, unlockedRewards: [], activeCosmetics: [],
  };
  const advanced = today > state.lastDay;
  if (advanced) {
    state.streakCount = state.lastDay === today - 1 ? state.streakCount + 1 : 1;
    state.lastDay = today;
  }
  state.bestStreak = Math.max(state.streakCount, state.bestStreak);
  let milestone: Reward | null = null;
  for (const days of rewards) {
    if (days > state.bestStreak) break;
    const fresh = !state.unlockedRewards.includes(days);
    if (fresh) {
      state.unlockedRewards.push(days);
      equip(state, days, true);
    }
    if (state.streakCount === days && (advanced || fresh)) milestone = days;
  }
  localStorage.setItem(previewKey, JSON.stringify(state));
  return [state, milestone];
}

export async function setCosmetic(state: Streak, days: Reward, enabled: boolean): Promise<Streak> {
  if (desktop) return invoke("set_cosmetic", { days, enabled });
  if (!state.unlockedRewards.includes(days)) throw Error("reward_locked");
  const next = { ...state };
  equip(next, days, enabled);
  localStorage.setItem(previewKey, JSON.stringify(next));
  return next;
}

const names = {
  3: ["Янтарный шлейф", "Amber Trail"],
  10: ["Гирлянда «Северное сияние»", "Northern Lights Garland"],
  30: ["Спутник-огонёк", "Wisp Companion"],
  100: ["Серебряная лисица", "Silver Fox"],
  1000: ["Легендарная 9-хвостая Кицунэ", "Legendary Nine-Tailed Kitsune"],
};

export const coats = [0, "sakura", "mint", "dusk", 100, 1000] as const;
export type Coat = typeof coats[number];
export const coatNames = {
  0: ["Рыжая", "Classic"], sakura: ["Сакура", "Sakura"], mint: ["Мята", "Mint"],
  dusk: ["Сумерки", "Twilight"], 100: ["Снежная", "Snow"], 1000: ["Кицунэ", "Kitsune"],
};

export function coatLocked(state: Streak, coat: Coat) {
  return (coat === 100 || coat === 1000) && !state.unlockedRewards.includes(coat);
}

export function foxCoat(state: Streak): Coat {
  if (state.activeCosmetics.includes(1000)) return 1000;
  if (state.activeCosmetics.includes(100)) return 100;
  const saved = localStorage.getItem("foxy.foxCoat");
  return coats.find(c => c === saved) ?? 0;
}

export function petCoat(state: Streak): Coat | undefined {
  const saved = localStorage.getItem("foxy.petCoat");
  return coats.find(c => String(c) === saved && !coatLocked(state, c));
}

export function streakMenu(state: Streak, lang: Lang, icon: (name:string) => string, ready: boolean) {
  const ru = lang === "ru";
  const next = rewards.find(d => !state.unlockedRewards.includes(d));
  const count = state.streakCount;
  const days = ru ? "дн." : "days";
  const replay = [10, 100, 1000].filter(n => state.bestStreak >= n);
  return `<div class="flame-title">${icon("flame")}<strong>${ru ? "Огонёк" : "Flame"} · ${count} ${days}</strong>
      <span>${ru ? "Рекорд" : "Best"} · ${state.bestStreak}</span></div>
    ${next ? `<div class="flame-next">${ru ? "До следующей награды" : "Next reward"}<b>${count} / ${next}</b></div>
      <progress max="${next}" value="${count}" aria-label="${names[next][ru ? 0 : 1]}"></progress>`
      : `<p>${ru ? "Все награды открыты!" : "All rewards unlocked!"}</p>`}
    ${rewards.map(d => {
      const unlocked = state.unlockedRewards.includes(d);
      const name = names[d][ru ? 0 : 1];
      return `<button class="flame-reward" data-reward="${d}" role="switch"
        aria-checked="${state.activeCosmetics.includes(d)}" ${unlocked ? "" : "disabled"}>
        <b>${d}</b>${name}${unlocked ? '<i class="switch"></i>' : icon("lock")}</button>`;
    }).join("")}
    <label class="flame-replay pet-coat">${ru ? "Мини-лисичка" : "Mini fox"}
      <select id="pet-coat">
        <option value="auto">${ru ? "Как у лисы" : "Match fox"}</option>
        ${coats.map(d => {
          const name = coatNames[d][ru ? 0 : 1];
          const locked = coatLocked(state, d);
          return `<option value="${d}" ${locked ? "disabled" : ""} ${petCoat(state) === d ? "selected" : ""}>${name}${locked ? " · " + d + " " + days : ""}</option>`;
        }).join("")}
      </select>
    </label>
    <button class="flame-preview" data-tab="coats">${icon("paw-print")}${ru ? "Облики лисичек" : "Fox wardrobe"}</button>
    <button class="flame-preview" id="preview-kitsune" ${ready ? "" : "disabled"}>
      ${icon("eye")}${ru ? "Предпросмотр Кицунэ" : "Preview Kitsune"}</button>
    ${replay.length ? `<div class="flame-replay">
      <select id="anniversary" aria-label="${ru ? "Юбилей" : "Anniversary"}">
        ${replay.reverse().map(n => `<option value="${n}">${n} ${days}</option>`).join("")}
      </select>
      <button id="replay-streak" ${ready ? "" : "disabled"}>${icon("play")}${ru ? "Проиграть юбилей" : "Replay celebration"}</button>
    </div>` : ""}`;
}
