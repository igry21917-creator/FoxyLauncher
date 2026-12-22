import * as T from "three";
import type { Arms } from "./bridge";
import type { Part, PlayerSkinMesh } from "./player";

export const palette = [
  "#f5c397", "#b67754", "#59392e", "#27232b", "#fff5df",
  "#c43540", "#791e33", "#216049", "#f5ae40", "#83bfdd",
];
export const tools = ["pencil", "eraser", "pipette", "fill"] as const;
type Hit = NonNullable<ReturnType<PlayerSkinMesh["pixel"]>>;

export class SkinEditor {
  readonly canvas = document.createElement("canvas");
  readonly ctx: CanvasRenderingContext2D;
  readonly texture: T.CanvasTexture;
  arms: Arms;
  tool: typeof tools[number] = "pencil";
  color = palette[8];
  recent: string[] = [];
  locked = false;
  outer = false;
  visible = true;
  pet = true;
  mirror = false;
  hidden = new Set<Part>();
  undo: ImageData[] = [];
  redo: ImageData[] = [];
  private before?: ImageData;
  private painted = false;
  private once = false;
  private pixels: ImageData;
  onPaint = (_tool: "pencil" | "fill") => {};
  changed = (_pixelsChanged: boolean) => {};

  constructor(arms: Arms, source: CanvasImageSource) {
    this.arms = arms;
    this.canvas.width = this.canvas.height = 64;
    this.ctx = this.canvas.getContext("2d", { willReadFrequently: true })!;
    this.ctx.drawImage(source, 0, 0);
    this.pixels = this.ctx.getImageData(0, 0, 64, 64);
    this.texture = new T.CanvasTexture(this.canvas);
    this.texture.colorSpace = T.SRGBColorSpace;
    this.texture.magFilter = this.texture.minFilter = T.NearestFilter;
    this.texture.generateMipmaps = false;
  }

  private update() {
    this.ctx.putImageData(this.pixels, 0, 0);
    this.texture.needsUpdate = true;
  }

  begin() {
    this.before = this.ctx.getImageData(0, 0, 64, 64);
    this.painted = this.once = false;
  }

  end() {
    if (this.before && this.painted) {
      this.undo.push(this.before);
      if (this.undo.length > 30) this.undo.shift();
      this.redo.length = 0;
      this.changed(true);
    }
    this.before = undefined;
  }

  history(forward: boolean) {
    this.end();
    const next = (forward ? this.redo : this.undo).pop();
    if (!next) return;
    (forward ? this.undo : this.redo).push(this.pixels);
    this.pixels = next;
    this.update();
    this.changed(true);
  }

  importImage(image: CanvasImageSource) {
    this.begin();
    this.ctx.clearRect(0, 0, 64, 64);
    this.ctx.drawImage(image, 0, 0);
    this.pixels = this.ctx.getImageData(0, 0, 64, 64);
    this.texture.needsUpdate = true;
    this.painted = true;
    this.end();
  }

  paint(hit: Hit, sample: boolean) {
    if (!this.before || this.once) return;
    const { x, y, rect, mirror } = hit;
    const [u,v,w,h] = rect;
    const bytes = this.pixels.data;
    const index = 64 * y + x;
    if (sample || this.tool === "pipette") {
      this.once = true;
      if (!bytes[index * 4 + 3]) return;
      this.color = "#" + Array.from(bytes.slice(index*4,index*4+3),
        b => b.toString(16).padStart(2,"0")).join("");
      this.changed(false);
      return;
    }

    const pixels = new Uint32Array(bytes.buffer);
    const rgba = new Uint8Array(4);
    if (this.tool !== "eraser") {
      for (let i=0; i<3; i++) rgba[i] = parseInt(this.color.slice(i*2+1,i*2+3),16);
      rgba[3] = 255;
    }
    const ink = new Uint32Array(rgba.buffer)[0];
    const area = new Set([index]);
    if (this.tool === "fill") {
      this.once = true;
      const original = pixels[index];
      for (const i of area) {
        const px = i % 64, py = Math.floor(i/64);
        for (const [a,b] of [[px-1,py],[px+1,py],[px,py-1],[px,py+1]]) {
          if (a>=u && a<u+w && b>=v && b<v+h && pixels[b*64+a] === original)
            area.add(b*64+a);
        }
      }
    }
    let dirty = false;
    const dot = (i: number) => {
      if (pixels[i] !== ink) {
        pixels[i] = ink;
        dirty = true;
      }
    };
    for (const i of area) {
      dot(i);
      if (this.mirror)
        dot((mirror[1] + Math.floor(i/64) - v)*64 + mirror[0] + w-1 - (i%64-u));
    }
    if (!dirty) return;
    if (!this.painted && (this.tool === "pencil" || this.tool === "fill")) this.onPaint(this.tool);
    if (!this.painted && this.tool !== "eraser")
      this.recent = [this.color, ...this.recent.filter(c => c !== this.color)].slice(0,8);
    this.painted = true;
    this.update();
  }

  async png() {
    const blob = await new Promise<Blob>((resolve, reject) =>
      this.canvas.toBlob(b => b ? resolve(b) : reject(Error("invalid_png")), "image/png"));
    return new Uint8Array(await blob.arrayBuffer());
  }
}
