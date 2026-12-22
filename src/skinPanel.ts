import { palette, tools, type SkinEditor } from "./editor";
import { parts, type Part } from "./player";
import type { Lang } from "./bridge";

const labels = {
  ru: {
    pencil: "Карандаш", eraser: "Ластик", pipette: "Пипетка · Alt", fill: "Заливка",
    mirror: "Зеркало по X", undo: "Отмена · Ctrl+Z", redo: "Повтор · Ctrl+Y",
    layer: "Слой рисования", base: "Основной", outer: "Внешний", eye: "Показать / скрыть внешний слой",
    head: "Голова", body: "Торс", rightArm: "П. рука", leftArm: "Л. рука",
    rightLeg: "П. нога", leftLeg: "Л. нога", parts: "Видимость", pet: "Лисичка",
    arms: "Модель рук", recent: "Недавние", apply: "Применить к профилю",
    import: "Импорт PNG", export: "Экспорт PNG", reset: "Сбросить холст", removeSkin: "Снять скин профиля",
    saved: "Скин применён", color: "Цвет", draft: "Черновик",
  },
  en: {
    pencil: "Pencil", eraser: "Eraser", pipette: "Eyedropper · Alt", fill: "Fill",
    mirror: "Mirror X", undo: "Undo · Ctrl+Z", redo: "Redo · Ctrl+Y",
    layer: "Painting layer", base: "Base", outer: "Overlay", eye: "Toggle overlay visibility",
    head: "Head", body: "Torso", rightArm: "R. arm", leftArm: "L. arm",
    rightLeg: "R. leg", leftLeg: "L. leg", parts: "Visibility", pet: "Fox",
    arms: "Arm model", recent: "Recent", apply: "Apply to profile",
    import: "Import PNG", export: "Export PNG", reset: "Reset canvas", removeSkin: "Remove profile skin",
    saved: "Skin applied", color: "Color", draft: "Draft",
  },
};

export function skinPanel(e: SkinEditor, lang: Lang, icon: (name: string) => string, saved: boolean, busy: boolean, hasSkin: boolean) {
  const t = labels[lang];
  const button = (action: string, label: string, glyph = "", active?: boolean, disabled = false, text = false) =>
    `<button data-edit="${action}" title="${label}" aria-label="${label}"
      ${active == null ? "" : 'aria-pressed="' + active + '"'} ${disabled ? "disabled" : ""}>
      ${glyph ? icon(glyph) : ""}${text || !glyph ? label : ""}</button>`;
  const swatch = (c: string) =>
    `<button data-color="${c}" aria-label="${c}" title="${c}" style="background:${c}" aria-pressed="${c === e.color}"></button>`;
  return `<fieldset class="editor" ${busy ? "disabled" : ""}>
    <div class="ed-files">${button("import",t.import,"upload",undefined,false,true)}
      ${button("export",t.export,"download",undefined,false,true)}
      <input id="file" type="file" accept="image/png,.png" hidden>
      <small>${saved ? t.saved : t.draft} · 64 × 64</small></div>
    <div class="ed-tools">
      ${tools.map(tool => button(tool,t[tool],tool === "fill" ? "paint-bucket" : tool,tool === e.tool)).join("")}
      ${button("mirror",t.mirror,"flip-horizontal",e.mirror)}
      <i></i>${button("undo",t.undo,"undo-2",undefined,!e.undo.length)}
      ${button("redo",t.redo,"redo-2",undefined,!e.redo.length)}
    </div>
    <div class="ed-colors">
      <label><input type="color" id="ink" aria-label="${t.color}" value="${e.color}">
      <input id="hex" aria-label="HEX" maxlength="7" autocomplete="off" value="${e.color.toUpperCase()}" spellcheck="false"></label>
      <div class="swatches">${palette.map(swatch).join("")}</div>
    </div>
    <div class="ed-recent"><small>${t.recent}</small><div class="swatches">
      ${e.recent.map(swatch).join("")}${"<i></i>".repeat(8-e.recent.length)}
    </div></div>
    <div class="ed-options"><div>
      <strong>${t.layer}</strong>
      <div class="ed-row">${button("base",t.base,"",!e.outer)}${button("outer",t.outer,"",e.outer)}
        ${button("eye",t.eye,e.visible ? "eye" : "eye-off",e.visible)}</div>
      <strong>${t.arms}</strong>
      <div class="ed-row">${button("classic","Classic 4px","",e.arms==="classic")}${button("slim","Slim 3px","",e.arms==="slim")}</div>
      ${button("pet",t.pet,"paw-print",e.pet,false,true)}
    </div><div class="ed-parts"><strong>${t.parts}</strong>
      <div class="mannequin">${parts.map(p => button(p,t[p],"",!e.hidden.has(p))).join("")}</div>
    </div></div>
    ${button("apply",t.apply,"check",undefined,false,true)}
    <div class="ed-reset">
      ${button("reset",t.reset,"rotate-ccw",undefined,false,true)}
      ${hasSkin ? button("removeSkin",t.removeSkin,"user-round",undefined,false,true) : ""}
    </div>
  </fieldset>`;
}

export function toggle(e: SkinEditor, action: string) {
  if (parts.includes(action as Part)) {
    const p = action as Part;
    if (e.hidden.has(p)) e.hidden.delete(p);
    else e.hidden.add(p);
  } else if (action === "eye") {
    e.visible = !e.visible;
    if (!e.visible) e.outer = false;
  } else if (action === "outer" || action === "base") {
    e.outer = action === "outer";
    if (e.outer) e.visible = true;
  } else if (action === "pet") e.pet = !e.pet;
  else if (action === "mirror") e.mirror = !e.mirror;
  else if (action === "undo" || action === "redo") e.history(action === "redo");
  else if (tools.includes(action as typeof e.tool)) e.tool = action as typeof e.tool;
}
