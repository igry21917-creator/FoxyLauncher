import { CanvasTexture, LinearFilter, SRGBColorSpace } from "three";
import type { Phase } from "./bridge";

// Bake the skyline only on resize. Keep the stars stable as the window changes size.
export function nightSky(width: number, height: number, random: () => number, phase:Phase, cloudy:boolean) {
  const canvas = document.createElement("canvas");
  const w = canvas.width = Math.min(width, 2560);
  const h = canvas.height = Math.round(height * w / width);
  const ctx = canvas.getContext("2d")!;
  const sky = ctx.createLinearGradient(0, 0, 0, h);
  const palette = {
    night:["#04121e","#103741","#46847b"], dawn:["#424678","#e69b93","#ffe6ab"],
    day:["#3086bf","#87cee4","#f5ecc1"], dusk:["#422d65","#e47152","#ffc45a"]
  }[phase];
  const shades = cloudy ? (phase === "night" ? ["#081324","#1c3044","#344757"] : ["#364f66","#758b99","#adbec3"]) : palette;
  sky.addColorStop(0, shades[0]);
  sky.addColorStop(.32, shades[1]);
  sky.addColorStop(.56, shades[2]);
  sky.addColorStop(1, "#061711");
  ctx.fillStyle = sky;
  ctx.fillRect(0, 0, w, h);

  if (!cloudy && phase === "night") drawNight(ctx,w,h,random);
  if (!cloudy && phase !== "night") {
    const x = w * (phase === "dawn" ? .47 : .51), y = h * (phase === "day" ? .21 : .42);
    const halo = ctx.createRadialGradient(x,y,0,x,y,h*.24);
    halo.addColorStop(0,"#fffad6");
    halo.addColorStop(.17,"#fffad6");
    halo.addColorStop(.18,"#ffdb8f99");
    halo.addColorStop(1,"#ffda8800");
    ctx.fillStyle = halo;
    ctx.fillRect(0,0,w,h);
  }

  const colors = ["#295655", "#1a4341", "#103432", "#092724", "#051916"];
  colors.forEach((color, layer) => {
    ctx.fillStyle = color;
    const scale = h * .021 * (1 << layer);
    for (let x = 0; x < w + scale*.25; x += Math.max(1, scale*.08)) {
      const u = x / w;
      const y = h * (.48 + layer*.095 + .061*Math.sin(u*11+layer*2) +
        .028*Math.sin(u*29-layer) - .23*Math.pow(2*u-1, 6));
      ctx.fillRect(x, y, Math.ceil(scale*.08), h-y);
      const tree = scale * (.22 + random()*.85);
      for (let tier = 0; tier < 5; tier++) {
        const radius = tree*(.046 + tier*.038);
        const top = y-tree*(1-tier*.17);
        ctx.beginPath();
        ctx.moveTo(x, top);
        ctx.lineTo(x-radius, top+tree*.34);
        ctx.lineTo(x+radius, top+tree*.34);
        ctx.fill();
      }
    }
  });
  const texture = new CanvasTexture(canvas);
  texture.colorSpace = SRGBColorSpace;
  texture.generateMipmaps = false;
  texture.minFilter = LinearFilter;
  return texture;
}

function drawNight(ctx: CanvasRenderingContext2D,w:number,h:number,random:()=>number) {
  // Overlapping, translucent curtains of northern lights.
  for (let j = 0; j < 2; j++) {
    for (let x = 0; x < w; x += 2) {
      const u = x / w;
      const y = h * (.28 + .105 * Math.sin(10*u + j) + .027 * Math.sin(23*u) + j*.08);
      const veil = ctx.createLinearGradient(0, y - .32*h, 0, y + .075*h);
      veil.addColorStop(0, "#32dcad00");
      veil.addColorStop(.78, j ? "#41cbbc" : "#53ffa3");
      veil.addColorStop(1, "#32dcad00");
      ctx.globalAlpha = (.09 + random()*.055) * (1 + .62*Math.sin(u*17+j));
      ctx.fillStyle = veil;
      ctx.fillRect(x, 0, 2, h);
    }
  }

  ctx.fillStyle = "#e1fff7";
  for (let i = 0; i < 630; i++) {
    const x = random()*w, y = random()*h*.55;
    const size = random()**5 * 1.7 + .65;
    ctx.globalAlpha = (.35 + random()*.65) * (1-y/h);
    ctx.fillRect(x, y, size, size);
    if (i % 24 === 0) {
      ctx.fillRect(x-3, y, 7, 1);
      ctx.fillRect(x, y-3, 1, 7);
    }
  }
  ctx.globalAlpha = 1;
  const mx = w*.505, my = h*.225, r = h*.032;
  const glow = ctx.createRadialGradient(mx,my,0,mx,my,r*5);
  glow.addColorStop(0,"#fffac685");
  glow.addColorStop(1,"#bbffea00");
  ctx.fillStyle = glow;
  ctx.fillRect(0,0,w,h);
  ctx.fillStyle = "#fffad6";
  ctx.beginPath();
  ctx.arc(mx,my,r,-.35,4.38);
  ctx.quadraticCurveTo(mx-r*.68,my+r*.65,mx+r*.94,my-r*.34);
  ctx.fill();
}
