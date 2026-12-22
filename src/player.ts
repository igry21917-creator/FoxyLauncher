import * as T from "three";
import type { Arms } from "./bridge";
export const parts = ["head", "body", "rightArm", "leftArm", "rightLeg", "leftLeg"] as const;
export type Part = typeof parts[number];
export type Rect = [number, number, number, number];
// Legacy skins share the right limbs. Mirror each face and exchange the sides.
function expandLegacySkin(img: HTMLImageElement) {
  const canvas = document.createElement("canvas");
  canvas.width = canvas.height = 64;
  const ctx = canvas.getContext("2d")!;
  ctx.drawImage(img,0,0);
  ctx.scale(-1,1);
  for (const [src,dest] of [[0,16],[40,32]]) {
    for (const [from,to,y,h] of [[4,4,0,4],[8,8,0,4],[0,8,4,12],[4,4,4,12],[8,0,4,12],[12,12,4,12]]) {
      ctx.drawImage(img,src+from,16+y,4,h,-dest-to-4,48+y,4,h);
    }
  }
  return canvas;
}

export async function loadSkinTexture(bytes: Uint8Array<ArrayBuffer>) {
  if (
    bytes.length > 1048576 ||
    bytes.length < 24 ||
    ![137, 80, 78, 71, 13, 10, 26, 10].every((n, i) => bytes[i] === n)
  )
    throw Error("invalid_png");
  const header = new DataView(bytes.buffer, bytes.byteOffset, bytes.byteLength);
  if (header.getUint32(16) !== 64 || ![32,64].includes(header.getUint32(20)))
    throw Error("invalid_png");
  const url = URL.createObjectURL(new Blob([bytes], { type: "image/png" }));
  try {
    const img = new Image();
    img.src = url;
    try {
      await img.decode();
    } catch {
      throw Error("invalid_png");
    }
    if (img.width !== 64 || img.height !== header.getUint32(20)) throw Error("invalid_png");
    const tex = new T.Texture(img.height === 32 ? expandLegacySkin(img) : img);
    tex.colorSpace = T.SRGBColorSpace;
    tex.magFilter = T.NearestFilter;
    tex.minFilter = T.NearestFilter;
    tex.generateMipmaps = false;
    tex.needsUpdate = true;
    return tex;
  } finally {
    URL.revokeObjectURL(url);
  }
}
function box(
  w: number,
  h: number,
  d: number,
  u: number,
  v: number,
  inflate: number,
) {
  const g = new T.BoxGeometry(
    (w + 2 * inflate) / 16,
    (h + 2 * inflate) / 16,
    (d + 2 * inflate) / 16,
  );
  const rects: Rect[] = [
    [u + d + w, v + d, d, h],
    [u, v + d, d, h],
    [u + d, v, w, d],
    [u + d + w, v, w, d],
    [u + d, v + d, w, h],
    [u + 2 * d + w, v + d, w, h],
  ];
  const uv = g.attributes.uv;
  rects.forEach(([x, y, ww, hh], face) => {
    for (let n = 0; n < 4; n++) {
      const k = 4 * face + n;
      uv.setXY(
        k,
        (x + uv.getX(k) * ww) / 64,
        1 - (y + (1 - uv.getY(k)) * hh) / 64,
      );
    }
  });
  g.userData.rects = rects;
  return g;
}
export class PlayerSkinMesh extends T.Group {
  readonly head = new T.Group();
  private parts: T.Mesh[] = [];
  private base: T.MeshStandardMaterial;
  private overlay: T.MeshStandardMaterial;
  constructor(
    texture: T.Texture,
    arms: Arms,
  ) {
    super();
    this.base = new T.MeshStandardMaterial({ map: texture, alphaTest: 0.01, roughness: 0.95 });
    this.overlay = new T.MeshStandardMaterial({
      map: texture,
      alphaTest: 0.01,
      polygonOffset: true,
      polygonOffsetFactor: -1,
      polygonOffsetUnits: -1,
      roughness: 0.95,
    });
    // Clip only the emerging player, leaving the grove and fox intact.
    const ground = new T.Plane(new T.Vector3(0, 1, 0), 0.001);
    this.base.clippingPlanes = this.overlay.clippingPlanes = [ground];
    this.head.position.y = 1.5;
    this.add(this.head);
    const part = (
      group: T.Group,
      w: number,
      h: number,
      d: number,
      x: number,
      y: number,
      u: number,
      v: number,
      ou: number,
      ov: number,
      hat = false,
    ) => {
      for (const outer of [false, true]) {
        const m = new T.Mesh(
          box(
            w,
            h,
            d,
            outer ? ou : u,
            outer ? ov : v,
            outer ? (hat ? 0.45 : 0.23) : 0,
          ),
          outer ? this.overlay : this.base,
        );
        m.position.set(x / 16, y / 16, 0);
        if (hat && outer) m.scale.y = 8 / 8.9; // Keep the attachment plane at exactly +0.5.
        m.name = parts[Math.floor(this.parts.length / 2)];
        group.add(m);
        this.parts.push(m);
      }
    };
    part(this.head, 8, 8, 8, 0, 4, 0, 0, 32, 0, true);
    part(this, 8, 12, 4, 0, 18, 16, 16, 16, 32);
    const w = arms === "slim" ? 3 : 4;
    part(this, w, 12, 4, -4 - w / 2, 18, 40, 16, 40, 32);
    part(this, w, 12, 4, 4 + w / 2, 18, 32, 48, 48, 48);
    part(this, 4, 12, 4, -2, 6, 0, 16, 0, 32);
    part(this, 4, 12, 4, 2, 6, 16, 48, 0, 48);
  }
  show(hidden: Set<Part>, overlay: boolean) {
    for (const mesh of this.parts)
      mesh.visible = !hidden.has(mesh.name as Part) && (mesh.material === this.base || overlay);
  }

  pixel(ray: T.Raycaster, outer: boolean) {
    const material = outer ? this.overlay : this.base;
    const targets = this.parts.filter(m => m.visible && m.material === material);
    const hit = ray.intersectObjects(targets, false)[0];
    if (!hit?.uv || hit.faceIndex == null) return;
    const mesh = hit.object as T.Mesh;
    const face = Math.floor(hit.faceIndex / 2);
    const rect: Rect = mesh.geometry.userData.rects[face];
    const [u, v, w, h] = rect;
    const x = T.MathUtils.clamp(Math.floor(hit.uv.x * 64), u, u + w - 1);
    const y = T.MathUtils.clamp(Math.floor((1 - hit.uv.y) * 64), v, v + h - 1);
    // Paired limbs are adjacent, with two meshes per limb (base and overlay).
    const index = this.parts.indexOf(mesh);
    const twin = this.parts[index < 4 ? index : index ^ 2];
    const mirror: Rect = twin.geometry.userData.rects[face < 2 ? 1 - face : face];
    return { x, y, rect, mirror };
  }

  dispose() {
    for (const p of this.parts) p.geometry.dispose();
    this.base.map?.dispose();
    this.base.dispose();
    this.overlay.dispose();
  }
}
