import * as T from "three";
import type { Coat } from "./streak";

const cream = 0xfff2db, gold = 0xffbe40, ink = 0x292339;
const fabrics = {
  0: [0x204d40, 0xb23932, cream],
  sakura: [0x983262, 0xff91b0, 0xffe2d4],
  mint: [0x14645f, 0xd89850, 0x77edbe],
  dusk: [0x352464, 0x6750ac, 0xffda74],
  100: [0x396598, 0x64c9ea, 0xf3fcff],
  1000: [0xfdf1dc, 0xc61939, gold],
};

// Each pivot has bind-pose axes even on the cub's forward-facing head.
// Extend a private skeleton so cached outfits never change the fox's skin indices.
export class OutfitRig {
  private bones: T.Bone[];
  private inverses: T.Matrix4[];
  private hinges: { bone: T.Bone; gain: number; previous: T.Vector3; angle: T.Vector2; speed: T.Vector2 }[] = [];
  private point = new T.Vector3();
  private delta = new T.Vector3();
  private inverse = new T.Quaternion();
  private tracking = false;

  constructor(source: T.SkinnedMesh, private mini: boolean) {
    this.bones = source.skeleton.bones.slice();
    this.inverses = source.skeleton.boneInverses.slice();
  }

  joint(name: string) {
    const i = this.bones.findIndex(b => b.name === name);
    if (i < 0) throw Error("missing outfit bone " + name);
    return i;
  }

  pivot(parent: string, x: number, y: number, z: number, gain: number) {
    const index = this.joint(parent);
    const bind = new T.Matrix4().makeTranslation(x/32, y/32, z/32);
    const base = new T.Bone();
    base.applyMatrix4(this.inverses[index].clone().multiply(bind));
    this.bones[index].add(base);
    const bone = new T.Bone();
    base.add(bone);
    bone.name = "hinge" + this.bones.length;
    this.bones.push(bone);
    this.inverses.push(bind.invert());
    this.hinges.push({bone, gain, previous: new T.Vector3(), angle: new T.Vector2(), speed: new T.Vector2()});
    return bone.name;
  }

  skeleton() {
    return new T.Skeleton(this.bones, this.inverses);
  }

  update(visible: boolean, dt: number) {
    if (!visible || dt > .2) {
      this.tracking = false;
      return;
    }
    if (dt <= 0) return;
    const steps = Math.ceil(dt * 120), step = dt / steps;
    for (const {bone, gain, previous, angle, speed} of this.hinges) {
      // Sample ahead of the attachment to catch turns as well as translations.
      const base = bone.parent!;
      base.localToWorld(this.point.set(0, 0, this.mini ? .08 : .14));
      if (!this.tracking) {
        previous.copy(this.point);
        angle.set(0, 0);
        speed.set(0, 0);
      }
      base.getWorldQuaternion(this.inverse).invert();
      this.delta.subVectors(this.point, previous).applyQuaternion(this.inverse)
        .multiplyScalar(this.mini ? 2 : 1).clampLength(0, .12);
      previous.copy(this.point);
      const stiffness = 185 - gain * 85;
      for (let i = 0; i < steps; i++) {
        speed.x += (this.delta.z + this.delta.y * .55) * 19 / steps;
        speed.y -= this.delta.x * 21 / steps;
        speed.addScaledVector(angle, -stiffness * step).multiplyScalar(1 - 10 * step);
        angle.addScaledVector(speed, step);
      }
      // The cape hangs behind the spine. Limit its inward travel on the opposite side.
      const pitch = base.position.z < 0 && !this.mini
        ? T.MathUtils.clamp(angle.x, -.055, .28) : T.MathUtils.clamp(angle.x, -.28, .055);
      bone.rotation.set(gain * pitch, 0, gain * .38 * Math.tanh(angle.y * 3));
    }
    this.tracking = true;
  }
}

export function classicOutfit(frame: T.SkinnedMesh, parts: T.Mesh[], rig: OutfitRig) {
  const glasses = rig.joint(rig.pivot("Head", 0, 62, 0, .13));
  const hem = rig.joint(rig.pivot("Spine", 0, 31, 0, .18));
  const charm = rig.joint(rig.pivot("Spine", 0, 44, 5, .85));
  const head = rig.joint("Head"), spine = rig.joint("Spine");
  const skeleton = rig.skeleton();
  for (const mesh of parts) {
    if (!(mesh instanceof T.SkinnedMesh)) continue;
    const {position, skinIndex, skinWeight} = mesh.geometry.attributes;
    for (let i = 0; i < position.count; i++) {
      if (mesh !== frame) skinIndex.setX(i, charm);
      else if (skinIndex.getX(i) === head) skinIndex.setX(i, glasses);
      else if (skinIndex.getX(i) === spine && position.getY(i) < 31/32) {
        const weight = T.MathUtils.smoothstep(31 - position.getY(i)*32, 0, 7);
        skinIndex.setY(i, hem);
        skinWeight.setXY(i, 1-weight, weight);
      }
    }
    mesh.bind(skeleton, mesh.bindMatrix);
  }
  return glasses;
}

// Bake the weave and seams once. Faces with the same dimensions share a patch.
function fabricAtlas() {
  const size = 256;
  const pixels = new Uint8Array(size * size * 4);
  const texture = new T.DataTexture(pixels, size, size);
  texture.magFilter = texture.minFilter = T.NearestFilter;
  texture.needsUpdate = true;
  const patches = new Map<number, number>();
  let x = 0, y = 0, row = 0;
  function patch(w: number, h: number) {
    const key = w * size + h;
    const existing = patches.get(key);
    if (existing !== undefined) return existing;
    if (x + w > size) { x = 0; y += row; row = 0; }
    if (y + h > size) throw Error("outfit texture overflow");
    const start = y * size + x;
    patches.set(key, start);
    for (let v = 0; v < h; v++) for (let u = 0; u < w; u++) {
      const side = Math.min(u, w - 1 - u);
      const edge = Math.min(side, v, h - 1 - v);
      const grain = (u * 37 + v * 61 + u * v * 17) % 29;
      let light = 211 + grain;
      if (w >= 6 && h >= 6) {
        // Alternating threads, a rolled edge and deeper folds near the seams.
        light += ((u + (v >> 1)) % 2) * 13;
        if (side === 1 || (u % 7 === 3 && v < h / 3)) light -= 33;
        if (edge === 0) light = v === h - 1 ? 255 : 148 + grain;
        if (v === 1 && u % 3 !== 0) light = 254;
      }
      const at = (start + v * size + u) * 4;
      pixels[at] = pixels[at+1] = light;
      pixels[at+2] = light + Math.floor((255 - light) * .16);
      pixels[at+3] = 255;
    }
    x += w;
    row = Math.max(row, h);
    return start;
  }
  const uv: number[] = [];
  function face(width: number, height: number) {
    const w = Math.max(1, Math.round(width * 2)), h = Math.max(1, Math.round(height * 2));
    const start = patch(w, h);
    const u = start % size, v = Math.floor(start / size);
    const left = (u+.05)/size, right = (u+w-.05)/size;
    const bottom = (v+.05)/size, top = (v+h-.05)/size;
    uv.push(left,top, right,top, left,bottom, right,bottom);
  }
  return {texture, uv, face};
}

// Boxes use the GLB bind pose, in 1/32 blocks. Batch the whole outfit into one
// skinned mesh so a button, petal or stitch doesn't cost another draw call.
export function makeOutfit(rig: T.SkinnedMesh, look: Coat, mini: boolean, motion: OutfitRig) {
  const cube = new T.BoxGeometry();
  const atlas = fabricAtlas();
  const positions: number[] = [], normals: number[] = [], colors: number[] = [];
  const joints: number[] = [], weights: number[] = [], indices: number[] = [];
  const tint = new T.Color();
  const head = mini ? "Pet_Head" : "Head";
  const body = mini ? "Pet_Body" : "Spine";
  const [cloth, trim, accent] = fabrics[look];
  function box(bone: string, color: number, x: number, y: number, z: number, w: number, h: number, d: number) {
    const joint = motion.joint(bone);
    const offset = positions.length / 3;
    const { position, normal } = cube.attributes;
    tint.setHex(color).multiplyScalar(1.11);
    for (let i = 0; i < 2; i++) atlas.face(d, h);
    for (let i = 0; i < 2; i++) atlas.face(w, d);
    for (let i = 0; i < 2; i++) atlas.face(w, h);
    for (let i = 0; i < position.count; i++) {
      positions.push((x + w * position.getX(i)) / 32, (y + h * position.getY(i)) / 32, (z + d * position.getZ(i)) / 32);
      normals.push(normal.getX(i), normal.getY(i), normal.getZ(i));
      colors.push(tint.r, tint.g, tint.b);
      joints.push(joint, 0, 0, 0);
      weights.push(1, 0, 0, 0);
    }
    for (const i of cube.index!.array) indices.push(offset + i);
  }

  function pin(bone: string, x: number, y: number, z: number, size: number, rows: string[], palette: number[]) {
    rows.forEach((row, j) => {
      for (let i = 0; i < row.length; i++) {
        if (row[i] === ".") continue;
        box(bone, palette[Number(row[i])], x + (i - (row.length - 1) / 2) * size,
          y + ((rows.length - 1) / 2 - j) * size, z, size, size, size);
      }
    });
  }
  const flower = [".11..", "11011", ".0201", "1101.", ".1.1."];
  const star = ["..0..", ".010.", "01110", ".010.", "..0.."];
  const flame = ["...0...", "..00...", "..010.0", "0.011.0", "0001000", "0011100", ".01110.", "..000.."];
  const frost = ["0..0..0",".0.0.0.","..000..","0001000","..000..",".0.0.0.","0..0..0"];
  const sides = [-1, 1];
  // In 1/32 blocks the cub's forehead ends at z=10. Only the muzzle reaches 12–14.
  const cx = mini ? -1 : 0, top = mini ? 8 : 64, front = mini ? 10.15 : 8.7;

  if (mini) {
    // Leave the paws, chin and tail free while the cub leans over the player's head.
    const cape = motion.pivot(body, 0, 6, 3, .34);
    box(cape, cloth, 0, 4, -1.5, 12.5, 4.5, 12);
    box(cape, trim, 0, 4, -6.6, 12.8, 4.8, 1.6);
    box(cape, accent, 0, 4.4, 3.4, 13, 4.5, 2);
    box(cape, trim, 0, 6.4, -1, 1.4, .6, 7);
    box(cape, gold, 0, 2.4, -1.6, 12.8, .5, 11);
    for (const s of sides) {
      box(cape, trim, s*4, 6.4, -.8, .8, .5, 8);
      box(cape, accent, s*6.4, 4, .6, .6, 1, 1);
      if (look === "sakura") box(cape, trim, s*2, 7, -3, 3, 1.5, 3);
      if (look === "mint") box(cape, 0x864727, s*6, 4, -2, 2, 4, 4);
      if (look === "dusk") box(cape, accent, s*4, 6.5, -3, 1.5, .7, 1.5);
      if (look === 100) box(cape, trim, s*6, 3.7, 2, 2.2, 5, 2.4);
      if (look === 1000) box(cape, gold, s*6, 4, -2, 1, 2, 2);
    }
  } else {
    const robe = look === "sakura" || look === 1000;
    const boots = look === 100 ? 0x243d66 : look === "mint" ? 0x613728 : ink;
    box(body, cloth, 0, 36, 0, 16.4, 24, 8.5);
    for (const s of sides) {
      const leg = s > 0 ? "Leg_L" : "Leg_R";
      const arm = s > 0 ? "Arm_L" : "Arm_R";
      box(leg, robe ? trim : ink, s * 4, 13, 0, 8, 22, 8);
      box(leg, boots, s * 4, 4, .25, 8.1, 8, 8.7);
      box(leg, look === 100 ? accent : trim, s * 4, 8, 0, 8.2, 1.6, 8.4);
      box(leg, boots, s * 4, 1.6, .6, 8.2, 3.2, 9.4);
      box(leg, 0x191626, s * 4, .55, .65, 8.3, 1.1, 9.6);
      box(leg, look === 100 ? accent : gold, s * 5.8, 6.3, 4.7, 1.5, 1.5, .5);
      box(leg, 0x392835, s*4, 5.5, 4.7, 7.8, 1.1, .35);
      box(leg, 0x6d5360, s*4, 2.8, 5.35, 6, .45, .35);
      if (robe) {
        for (let i = 0; i < 3; i++)
          box(leg, look === 1000 ? 0x951431 : 0xd45681, s*(1.5+2.5*i), 12, 4.12, .8, 7, .36);
      } else {
        const seam = look === "mint" ? 0x715043 : look === 100 ? 0x465575 : 0x664991;
        box(leg, seam, s*7.3, 12.5, 4.1, .75, 8, .4);
        if (look === "dusk") {
          box(leg, gold, s*4, 12, 4.1, .8, .8, .4);
          pin(leg, s*5, 20, 4.7, .7, star, [gold, cream]);
        } else {
          box(leg, 0x393448, s*4, 16.5, 4.1, 5, 5.5, .45);
          for (let i = 0; i < 3; i++)
            box(leg, seam, s*(2.4 + 1.6*i), 18.5, 4.4, 1, .6, .3);
          box(leg, seam, s*4, 11, 4.1, 5, .7, .4);
        }
        for (let i = 0; i < 2; i++)
          box(leg, look === 100 ? 0x86bbd3 : 0xb68a62, s*4, 4.3 + i*1.4, 4.98, 2.6, .55, .3);
      }
      if (robe || look === "dusk") {
        box(leg, cloth, s * 4, 20, 0, 8, 8.1, 9);
        box(leg, accent, s * 4, 16, 0, 8, 1.2, 9.3);
        box(leg, trim, s * 1.2, 20.5, 4.7, 2.4, 8, .55);
      }
      box(arm, look === "mint" ? trim : cloth, s * 11, 37.5, 0, 6.4, 21, 8.6);
      const cuff = motion.pivot(arm, s * 11, robe ? 32 : 30, 0, robe ? .44 : .25);
      box(cuff, robe ? trim : accent, s * 11, 29, 0, robe ? 7.6 : 6.7, robe ? 7 : 3, robe ? 10 : 9);
      box(arm, accent, s * 11, 33, 0, 6.7, 1, 9);
      box(arm, boots, s * 11, 25, 0, 5.9, 4, 8);
      if (look !== "dusk") {
        box(arm, trim, s*11, 44, 0, 6.6, 1.4, 8.8);
        box(arm, accent, s*11, 42.5, 0, 6.6, .8, 8.8);
      }
      if (robe) {
        const edge = look === 1000 ? 0x951431 : 0x652048;
        for (let i = 0; i < 5; i++) {
          box(body, edge, s * (6 - 1.25 * i), 45.6 - i * 2, 4.38, 4, 2, .3);
          box(body, trim, s * (6 - 1.25 * i), 46 - i * 2, 4.6, 3, 2, .65);
          box(body, gold, s * (7 - 1.25 * i), 46 - i * 2, 5, .55, 2, .35);
        }
        box(cuff, edge, s*11, 26.6, 0, 7.8, 1.6, 10.2);
        box(cuff, gold, s*11, 27.5, 0, 7.9, .5, 10.3);
        pin(cuff, s*11, 30, 5.1, .65, star, [gold, cream]);
        for (let i = 0; i < 3; i++)
          box(cuff, gold, s*14.9, 29 + i%2, (i-1)*2, .4, 1, 1);
        box(body, accent, s * 7, 28, 4.6, 1, 7, .6);
        pin(leg, s*5.4, 21.5, 4.68, .74, look === 1000 ? star : flower, [gold, cream, trim]);
        for (let i = 0; i < 3; i++)
          box(leg, trim, s * (3+i*2), 17.5 + i, 4.7, 2, 1.5, .6);
      }
      if (look === "sakura") pin(arm, s * 11, 39, 4.6, 1, flower, [trim, cream, gold]);
      if (look === 1000) pin(arm, s*11, 37.8, 4.5, .84, flame, [trim, gold]);
      if (look === 100) {
        pin(arm, s*11, 38, 4.5, .84, frost, [accent, trim]);
        for (let i = 0; i < 3; i++)
          box(cuff, cloth, s*11 + (i-1)*1.7, 29, 4.6, .6, 1.7, .4);
      }
      if (look === "mint") {
        box(arm, cloth, s*11, 38, 4.5, 5, 6, .65);
        pin(arm, s*11, 38, 5, .8, ["...00","..010",".0100","0100.","0...."], [accent, cream]);
      }
      if (look === "mint" || look === 100) {
        box(body, look === "mint" ? 0x103f42 : 0x224976, s * 4.8, 29, 4.6, 5, 5, .8);
        box(body, trim, s * 4.8, 31, 5.1, 5.3, 1.6, .6);
        box(body, gold, s * 4.8, 30.6, 5.6, 1, 1, .5);
      }
    }
    if (robe) {
      box(body, look === 1000 ? ink : trim, 0, 34, 0, 17, 5, 9.7);
      for (const s of sides) {
        box(body, gold, 0, 34+s*2.3, 0, 17.2, .4, 9.95);
        for (let i = 0; i < 4; i++)
          box(body, look === 1000 ? trim : cream, s*(3.5+i*1.35), 34 + (i%2 ? .55 : -.55), 5.1, .8, 1.1, .4);
      }
      box(body, gold, 0, 34, 0, 17.2, 1, 10);
      if (look === "sakura") {
        const bow = motion.pivot(body, 0, 35, 5, .63);
        for (const s of sides) box(bow, 0xd7336c, 3*s, 34, 5.6, 4, 4, 1.4);
        pin(bow, 0, 34, 6.6, 1, flower, [trim, cream, gold]);
      } else {
        for (const s of sides) {
          const cord = motion.pivot(body, 2*s, 33.5, 5.2, .94 + s*.08);
          box(cord, trim, 2*s, 30, 5.2, 1, 7, 1);
          box(cord, gold, 2*s, 27, 5.4, 2, 2, 1.3);
          box(cord, trim, 2*s, 25.5, 5.4, 1.7, 1.4, 1);
          box(cord, cream, 2*s, 27.4, 6.1, .85, .55, .3);
        }
        pin(body, 0, 35, 5.6, 1.2, star, [gold, trim]);
      }
    } else if (look === "mint") {
      box(body, trim, 0, 45, 0, 17, 4, 10);
      box(body, 0x103f42, 0, 33, 4.4, 1.3, 18, .4);
      pin(body, -4.6, 39, 4.6, .92, star, [gold, cream]);
      for (let i = 0; i < 6; i++) box(body, accent, 0, 26+i*3, 4.8, .65, 1.6, .4);
      for (let i = 0; i < 10; i++) box(body, 0x613728, 6 - i * 1.25, 46 - i * 2, 5.4, 2.5, 2, 1);
      const bag = motion.pivot(body, -4, 31, 6, .78);
      box(bag, 0xaa5827, -5, 28, 6, 8, 7, 3);
      box(bag, trim, -5, 30, 7.6, 8.4, 3, 1);
      box(bag, gold, -5, 28.5, 8.3, 2, 2, 1);
      for (const s of sides) box(bag, 0x69351d, -5+2.8*s, 28, 8.2, .8, 5.8, .6);
      box(bag, 0x673b30, -5, 28.5, 8.9, .7, .7, .35);
    } else if (look === "dusk") {
      const cloak = motion.pivot(body, 0, 46, -5, .36);
      box(cloak, trim, 0, 33, -5, 19, 26, 2);
      box(cloak, gold, 0, 21, -5, 19.2, .65, 2.3);
      for (const s of sides) {
        box(body, trim, 6*s, 44, 0, 5, 7, 10);
        box(body, gold, 6*s, 40.5, 0, 5, 1, 10.2);
        const arm = s > 0 ? "Arm_L" : "Arm_R";
        box(arm, trim, 11*s, 44, 0, 7, 7, 10.2);
        box(arm, gold, 11*s, 40.5, 0, 7, 1, 10.4);
        pin(arm, 11*s, 44, 5.3, .88, star, [accent, cream]);
        for (let i = 0; i < 4; i++) {
          box(arm, accent, s*(10 + i%3), 35+i, 4.4, .7, .7, .4);
          box(body, gold, s*2.8, 26+i*4, 4.75, .6, 2.7, .45);
        }
        box(body, trim, 1.6*s, 32, 4.6, 2, 16, .8);
        pin(body, 5*s, 30 + s*2, 4.8, .8, star, [accent, cream]);
      }
      const brooch = motion.pivot(body, 0, 44, 5.5, .62);
      pin(brooch, 0, 42, 5.5, 1.4, star, [gold, cream]);
    } else if (look === 100) {
      box(body, accent, 0, 46, 0, 19, 5, 11);
      box(body, trim, 0, 43, 0, 18, 4, 11.5);
      const scarf = motion.pivot(body, 4, 42, 5.6, 1.1);
      box(scarf, trim, 4, 37, 5.6, 4, 11, 1.2);
      box(scarf, cream, 4, 33, 5.6, 4.2, 1.4, 1.5);
      for (let i = 0; i < 3; i++) box(scarf, trim, 2.5+i*1.5, 31, 5.6, .9, 2, 1.2);
      pin(body, -4.7, 37.6, 4.6, .8, frost, [accent, trim]);
      for (let i = 0; i < 4; i++) box(body, cream, -1, 39-i*4, 4.7, 1.4, 1.4, 1);
    }
  }

  if (look === "sakura") {
    const x = cx - (mini ? 5.3 : 7);
    const y = top - (mini ? .35 : 1);
    box(head, 0x9b3053, x, y, front-.28, 2.3, 1.5, 1.45);
    const clip = motion.pivot(head, x, y, front, .73);
    pin(clip, x, y, front+.55, mini ? .84 : 1.38, flower, [trim, cream, gold]);
    for (const s of sides) box(clip, gold, x + s, y-(mini ? 1.9 : 2.5), front+.32, .5, mini ? 2 : 3, .6);
  } else if (look === "mint") {
    box(head, cloth, cx, top-.3, front-.5, mini ? 12 : 17, 2, 2);
    box(head, trim, cx, top-(mini ? .6 : 1.2), front+1, mini ? 9 : 14, .8, 3);
    const sprout = motion.pivot(head, cx, top-.5, front, 1.05);
    pin(sprout, cx, top+1, front+.3, 1, ["....11","00.110",".000..","..0..."], [0x40ae59,0xb8f469]);
  } else if (look === "dusk") {
    box(head, gold, cx, top-1, front-.1, mini ? 10.5 : 17, .65, 1.25);
    const moon = motion.pivot(head, cx, top-1, front, .78);
    pin(moon, cx, top-1, front+.85, mini ? .85 : 1.2, [".00..","00...","00..0","00000",".000."], [accent]);
  } else if (look === 100) {
    for (const s of sides) {
      const x = cx + s * (mini ? 6.6 : 9);
      const muff = motion.pivot(head, x, top, front-3, .36);
      box(muff, trim, x, top-3, front-3, 3.3, mini ? 4 : 6, 6);
      box(muff, accent, x, top-3, front, 3.6, mini ? 3 : 5, 2);
    }
  } else if (look === 1000) {
    for (const s of sides) {
      const x = cx + s * (mini ? 5.6 : 8);
      box(head, gold, x - .45*s, top-.6, front-.35, 1.7, 1.2, 1.45);
      const bell = motion.pivot(head, x, top, front, .92 + .1*s);
      box(bell, trim, x, top-2, front, .75, 4, 1);
      box(bell, gold, x, top-4, front+.25, 1.8, 2, 1.8);
    }
  } else {
    const goggles = motion.pivot(head, cx, top-.5, front, .25);
    box(head, 0x563420, cx, top-.5, front, 11, 1.5, 1);
    for (const s of sides) {
      box(head, 0x563420, cx+5.1*s, top-.5, front-1.6, .85, 1.45, 3.6);
      box(goggles, gold, cx+3*s, top-.5, front+.6, 3.6, 2.5, 1);
      box(goggles, cream, cx+3*s, top-.5, front+1.2, 2.6, 1.5, .5);
    }
  }
  cube.dispose();
  const geometry = new T.BufferGeometry();
  geometry.setIndex(indices);
  geometry.setAttribute("position", new T.Float32BufferAttribute(positions, 3));
  geometry.setAttribute("normal", new T.Float32BufferAttribute(normals, 3));
  geometry.setAttribute("color", new T.Float32BufferAttribute(colors, 3));
  geometry.setAttribute("uv", new T.Float32BufferAttribute(atlas.uv, 2));
  geometry.setAttribute("skinIndex", new T.Uint16BufferAttribute(joints, 4));
  geometry.setAttribute("skinWeight", new T.Float32BufferAttribute(weights, 4));
  const mesh = new T.SkinnedMesh(geometry, new T.MeshStandardMaterial({vertexColors: true, map: atlas.texture}));
  mesh.bind(motion.skeleton(), rig.bindMatrix);
  mesh.frustumCulled = false;
  mesh.visible = false;
  rig.parent!.add(mesh);
  return mesh;
}
