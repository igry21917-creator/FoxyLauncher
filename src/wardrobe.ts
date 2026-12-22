import type { Lang } from "./bridge";
import { palettes } from "./foxCosmetics";
import { coats, coatNames, coatLocked, foxCoat, petCoat, type Coat, type Streak } from "./streak";

export type Choice = Coat | "auto";

const accessories = {
  0: `<path fill="#633922" d="M4 11h24v2H4z"/><path fill="#e2a53c" d="M6 9h8v6H6zM18 9h8v6h-8z"/>
    <path fill="#fff0ac" d="M7 10h6v4H7zM19 10h6v4h-6z"/>`,
  sakura: `<path fill="#fff5de" d="M5 6h3v3h3v3H8v3H5v-3H2V9h3z"/><path fill="#ffb133" d="M5 9h3v3H5z"/>`,
  mint: `<path fill="#135747" d="M4 9h24v3H4z"/><path fill="#ffb350" d="M6 12h20v2H6z"/>
    <path fill="#a6ed61" d="M15 10V8h-4V5h4v2h2V4h5v3h-3v2h-2v1z"/>`,
  dusk: `<path fill="#ffda74" d="M4 11h10v1H4zM19 11h9v1h-9zM14 7h3v1h-2v4h4v-2h1v3h-2v1h-4v-1h-1V8h1z"/>`,
  100: `<path fill="#53c6ed" d="M1 11h6v8H1zM25 11h6v8h-6z"/><path fill="white" d="M1 12h4v6H1zM27 12h4v6h-4z"/>`,
  1000: `<path fill="#f32946" d="M13 11h2v2h2v-2h2v3h-2v2h-2v-2h-2zM6 14h4v2H6zM22 14h4v2h-4z"/>
    <path fill="#ffca54" d="M11 3h2v2h2V1h2v4h2V3h2v5H11zM3 14h3v3H3zM26 14h3v3h-3z"/>`,
};

// Each portrait uses the same pixel grid as the face markings.
function portrait(coat: Coat) {
  const [fur, shade, ear, muzzle = "#fff5e9"] = typeof coat === "string" ? palettes[coat]
    : coat === 1000 ? ["#fffafa","#dfdaef","#fc344b"]
    : coat === 100 ? ["#eefaff","#a8cde6","#49739d"] : ["#fa9147","#c35429","#462c2b"];
  return `<svg aria-hidden="true" viewBox="0 0 32 28" shape-rendering="crispEdges">
    <path fill="${ear}" d="M4 4h4v2h2v2h2v3H4zM28 4h-4v2h-2v2h-2v3h8z"/>
    <path fill="${fur}" d="M4 8h4v2h16V8h4v14H4z"/>
    <path fill="${shade}" d="M4 12h2v8H4zM26 12h2v8h-2zM6 22h20v2H6z"/>
    <path fill="${muzzle}" d="M2 19h6v2h5v-2h6v2h5v-2h6v3h-4v2h-5v2H11v-2H6v-2H2z"/>
    <path fill="#241f31" d="M8 16h3v5H8zM21 16h3v5h-3zM14 20h4v2h-4z"/>
    ${accessories[coat]}
  </svg>`;
}

export function wardrobe(state: Streak, lang: Lang, mini: boolean, selected: Choice,
  ready: boolean, busy: boolean, icon: (name:string) => string) {
  const ru = lang === "ru";
  const current = mini ? petCoat(state) ?? "auto" : foxCoat(state);
  const locked = selected !== "auto" && coatLocked(state, selected);
  const hint = locked ? (ru ? `Для открытия нужна серия ${selected} дн.` : `Unlock with a ${selected}-day streak.`)
    : selected === "auto" ? (ru ? "Мини-лисичка повторяет облик большой." : "The mini fox follows the main fox’s look.")
    : mini ? (ru ? "Спутник появится на голове при выборе скина игрока." : "Your companion sits on your head when a player skin is equipped.")
    : (ru ? "Выбери облик для примерки в 3D." : "Select a look to try it on in 3D.");
  return `<section class="wardrobe">
    <div class="coat-tabs pill-group">
      <button data-fox="full" aria-pressed="${!mini}">${icon("paw-print")}${ru ? "Лисичка" : "Fox"}</button>
      <button data-fox="mini" aria-pressed="${mini}">${icon("shirt")}${ru ? "Мини-лисичка" : "Mini fox"}</button>
    </div>
    <div class="coat-grid">${coats.map(coat => {
      const sealed = coatLocked(state, coat);
      return `<button data-coat="${coat}" aria-pressed="${selected === coat}">
        <span class="coat-art">${portrait(coat)}</span><strong>${coatNames[coat][ru ? 0 : 1]}</strong>
        <small>${sealed ? icon("lock")+" "+coat+(ru ? " дн." : " days")
          : current === coat ? icon("check")+(ru ? "Выбрано" : "Equipped")
          : typeof coat === "string" ? (ru ? "Бесплатно" : "Free") : (ru ? "Доступен" : "Available")}</small>
      </button>`;
    }).join("")}</div>
    ${mini ? `<button data-coat="auto" aria-pressed="${selected === "auto"}">${icon("refresh-cw")}${ru ? "Как у лисички" : "Match fox"}${current === "auto" ? icon("check") : ""}</button>` : ""}
    <p role="status">${hint}</p>
    <div class="coat-actions">
    <button id="replay-coat" ${!ready ? "disabled" : ""}>${icon("sparkles")}${ru ? "Превращение" : "Transform"}</button>
    <button class="primary" id="wear-coat" ${!ready || locked || busy || current === selected ? "disabled" : ""}>
      ${icon(locked ? "lock" : "check")}${locked ? (ru ? "Только примерка" : "Preview only") :
        current === selected ? (ru ? "Выбрано" : "Equipped") : (ru ? "Применить" : "Equip")}
    </button></div></section>`;
}
