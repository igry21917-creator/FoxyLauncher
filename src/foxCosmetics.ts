import * as T from "three";
import type { Actor } from "./mascotActor";
import type { Coat, Reward } from "./streak";
import { classicOutfit, makeOutfit, OutfitRig } from "./foxOutfits";

// Main fur, shadow, ear tips and light fur. Shared with the wardrobe portraits.
export const palettes = {
  sakura: ["#ff92b1","#d84d83","#862c58","#fff0df"],
  mint: ["#68e5c4","#169f95","#185065","#e1fff6"],
  dusk: ["#9182ed","#554ab1","#312456","#ffdaaf"],
} as const;

const gold = new T.Color("#fbbf24");
const snow = new T.Color("#f8fafc");
const mint = new T.Color("#64ffcf");
const silver = new T.Color("#b6cde5");
const lilac = new T.Color("#9b8aa9");
const paleLilac = new T.Color("#e6dfec");
const burgundy = new T.Color("#861a43");
const vermilion = new T.Color("#ed2438");
const ice = new T.Color("#9ddaff");

// One world-space front crosses the skinned fur, sweater and fan. The extra
// shader and old vertex colours are only used while changing coats.
class CoatReveal {
  readonly front = { value: new T.Vector4() };
  readonly fan = { value: new T.Vector3() };
  readonly tint = { value: new T.Color() };
  readonly restore: (() => void)[] = [];
  private materials = new Map<string, T.MeshStandardMaterial>();

  use(mesh: T.Mesh, part: "fur" | "fan" | "sweater" | "incoming" | "outgoing", source = mesh.material as T.MeshStandardMaterial) {
    const original = mesh.material as T.MeshStandardMaterial;
    const key = source.uuid + part;
    let material = this.materials.get(key);
    if (!material) {
      material = source.clone();
      material.customProgramCacheKey = () => "coat-" + part;
      material.onBeforeCompile = shader => {
        shader.uniforms.coatFront = this.front;
        shader.uniforms.coatFan = this.fan;
        shader.uniforms.coatTint = this.tint;
        shader.vertexShader = `
          varying vec4 coatPos;
          ${part === "fur" ? "attribute vec4 oldCoat; varying vec4 previousCoat;" : ""}
        ` + shader.vertexShader.replace("#include <project_vertex>", `
          #include <project_vertex>
          coatPos = vec4((modelMatrix * vec4(transformed, 1.)).xyz, position.y);
          ${part === "fur" ? "previousCoat = oldCoat;" : ""}
        `);
        shader.fragmentShader = `
          varying vec4 coatPos;
          uniform vec4 coatFront;
          uniform vec3 coatFan;
          uniform vec3 coatTint;
          ${part === "fur" ? "varying vec4 previousCoat;" : ""}
        ` + shader.fragmentShader.replace("#include <map_fragment>", `
          // Quantize the waves to the voxel grid. The seed stays fixed per sweep.
          vec3 p = floor((coatPos.xyz - vec3(0., coatFront.y, 0.)) * coatFront.z);
          vec3 h = fract(p * vec3(.1031, .1030, .0973) + coatFront.w);
          h += dot(h, h.yzx + 33.33);
          float grain = fract((h.x + h.y) * h.z) - .5;
          float phase = coatFront.w + coatFront.x * .055;
          float wave = 5. * sin(p.x * .29 + p.z * .19 + phase)
                     + 3. * sin(p.z * .53 - p.x * .68 + p.y * .12 - phase)
                     + 1.8 * sin(p.x * 1.43 + p.z * 1.15 + phase * 2.);
          float edge = coatFront.x - p.y + wave + grain * 5.;
          ${part === "fan" ? `
            // Grow from the roots and retract from the tips, even on bent tails.
            float along = floor(clamp(coatPos.w * coatFan.z, 0., 1.) * 40.);
            float threshold = coatFan.y > .5 ? 18. + along : 58. - along;
            edge = coatFront.x - threshold + wave * .48 + grain * 2.;
          ` : ""}
          float changed = step(0., edge);
          ${part === "incoming" ? "if (changed < .5) discard;" : ""}
          ${part === "outgoing" ? "if (changed > .5) discard;" : ""}
          float fanVisible = mix(coatFan.x, coatFan.y, changed);
          ${part === "fan" ? "if (fanVisible < .5) discard;" : ""}
          ${part === "fur" ? `
            if (previousCoat.a > .5 && fanVisible > .5) discard;
            if (fanVisible > .5) diffuseColor *= texture2D(map, vMapUv);
          ` : "#include <map_fragment>"}
        `).replace("#include <color_fragment>", part === "fur"
          ? "diffuseColor.rgb *= mix(previousCoat.rgb, vColor.rgb, changed);"
          : "#include <color_fragment>").replace("#include <opaque_fragment>", `
          float rim = 1. - smoothstep(.65, 1.7, abs(edge));
          float halo = 1. - smoothstep(0., 5., abs(edge));
          outgoingLight += coatTint * (halo * 1.9 + rim * 4.) + vec3(rim * 2.);
          #include <opaque_fragment>
        `);
      };
      this.materials.set(key, material);
    }
    mesh.material = material;
    this.restore.push(() => { mesh.material = original; });
  }

  finish() {
    for (const reset of this.restore) reset();
    this.restore.length = 0;
  }
}

function crown() {
  const group = new T.Group();
  const cube = new T.BoxGeometry();
  const metal = new T.MeshStandardMaterial({ color: gold, emissive: 0xad5400, metalness: .42, roughness: .32 });
  const gem = new T.MeshBasicMaterial({ color: ice, toneMapped: false });
  function block(x: number, y: number, z: number, w: number, h: number, d: number, jewel = false) {
    const mesh = new T.Mesh(cube, jewel ? gem : metal);
    mesh.position.set(x, y, z);
    mesh.scale.set(w, h, d);
    group.add(mesh);
  }
  for (const side of [-1, 1]) {
    block(0, 0, side * .12, .4, .065, .045);
    block(side * .177, 0, 0, .045, .065, .2);
    for (let i = -2; i <= 2; i++) {
      const h = i === 0 ? .13 : Math.abs(i) === 2 ? .094 : .045;
      block(i * .085, .032 + h / 2, side * .12, .06, h, .045);
    }
  }
  block(0, .038, .15, .052, .052, .022, true);
  return group;
}

const faceWidth = 31, earStart = 39, paintWidth = 48, paintHeight = 25;

function facePaint() {
  const canvas = document.createElement("canvas");
  canvas.width = paintWidth;
  canvas.height = paintHeight;
  const ctx = canvas.getContext("2d")!;
  ctx.fillStyle = "#fff";
  ctx.fillRect(0, 0, canvas.width, canvas.height);
  ctx.fillStyle = "#ed2438";
  // Left half through the centre column. Leave the last row white for unpainted UVs.
  const markings = [
    "................",
    "...............#",
    "..............##",
    ".............###",
    "........#.....##",
    ".......##......#",
    ".......###......",
    "....#...##......",
    "....##...##..#..",
    "....###..#..#...",
    "....####...##...",
    ".....####..##...",
    "......####.###..",
    "..##....##..####",
    "..##.....##.####",
    "..........#..###",
    ".#............##",
    ".###...........#",
    "..####..........",
    "....###.........",
    "................",
    ".##.............",
    "..###...........",
    "....#...........",
  ];
  markings.forEach((row, y) => {
    for (let x = 0; x < row.length; x++) {
      if (row[x] !== "#") continue;
      ctx.fillRect(x, y, 1, 1);
      ctx.fillRect(faceWidth - 1 - x, y, 1, 1);
    }
  });

  // A stepped edge across the ear, mirrored on the opposite side.
  const shades = ["#ffd2cf", "#ff9490", "#fa5055", "#ed2438"];
  for (const [x, height] of [2, 2, 1, 2, 3, 2, 3, 3].entries()) {
    for (let i = 0; i < shades.length; i++) {
      ctx.fillStyle = shades[i];
      ctx.fillRect(earStart + x, 0, 1, paintHeight - height - i);
    }
  }
  const texture = new T.CanvasTexture(canvas);
  texture.colorSpace = T.SRGBColorSpace;
  texture.minFilter = texture.magFilter = T.NearestFilter;
  texture.generateMipmaps = false;
  return texture;
}

// Joint centres along the two curls in their resting mesh coordinates.
const adultCurl = [
  new T.Vector3(0, .75, -.08), new T.Vector3(.17, .75, -.32),
  new T.Vector3(.32, .84, -.41), new T.Vector3(.41, 1.06, -.46),
];
const cubCurl = [
  new T.Vector3(.094, .103, -.1625), new T.Vector3(.275, .094, -.18),
  new T.Vector3(.36, .05, -.055), new T.Vector3(.375, .01, .09),
];
const curlWeights = adultCurl.length * 2;

// The full fox has no tail bone. Both shared meshes bind only the tail to Spine.
// Keep the original indices for the normal coat and reuse the extracted voxels in the fan.
function coat(mesh: T.SkinnedMesh, tailBone: string, paint: T.Texture, template?: T.Group) {
  const geo = mesh.geometry;
  const { color, position, skinIndex, normal } = geo.attributes;
  const original = color.clone();
  const index = geo.getIndex()!;
  const body: number[] = [], tail: number[] = [];
  const { bones } = mesh.skeleton;
  const joint = bones.findIndex(b => b.name === tailBone);
  for (let i = 0; i < index.count; i++) {
    const v = index.getX(i);
    (skinIndex.getX(v) === joint ? tail : body).push(v);
  }
  const trimmed = new T.Uint16BufferAttribute(body, 1);
  const bends = Array.from({ length: curlWeights }, () =>
    new T.BufferAttribute(new Float32Array(position.count * 3), 3));
  // Each ear bends independently, with zero displacement at its attachment.
  const earBends = Array.from({ length: 4 }, () =>
    new T.BufferAttribute(new Float32Array(position.count * 3), 3));
  const left = bones.findIndex(b => b.name === (template ? "Ear_L" : "Pet_Ear_L"));
  const right = bones.findIndex(b => b.name === (template ? "Ear_R" : "Pet_Ear_R"));
  const head = bones.findIndex(b => b.name === (template ? "Head" : "Pet_Head"));
  const skinWeight = geo.attributes.skinWeight;
  for (let i = 0; i < position.count; i++) {
    const bone = skinIndex.getX(i);
    if (bone !== left && bone !== right) continue;
    const offset = bone === left ? 0 : 2;
    const height = template ? (position.getY(i) - 2) / .3 : (position.getY(i) - .25) / .125;
    // Keep the bottom edge on the skull as the ear folds back.
    const hinge = T.MathUtils.smoothstep(height, 0, .48);
    skinIndex.setY(i, head);
    skinWeight.setXYZW(i, hinge, 1 - hinge, 0, 0);
    const bend = T.MathUtils.clamp(height, 0, 1) ** 2;
    earBends[offset].setX(i, bend);
    earBends[offset + 1].setZ(i, bend);
  }
  geo.morphTargetsRelative = true;
  geo.morphAttributes.position = [...bends, ...earBends];
  if (template) {
    // The adult's eyes are coloured voxels. Compress the eye rows and taper
    // the displacement into the surrounding face to keep voxel seams closed.
    const lids = new T.BufferAttribute(new Float32Array(position.count * 3), 3);
    for (let i = 0; i < position.count; i++) {
      if (skinIndex.getX(i) !== head || position.getZ(i) < .23) continue;
      const x = Math.abs(position.getX(i));
      const dy = position.getY(i) - 1.640625;
      const mask = 1 - T.MathUtils.smoothstep(Math.abs(x - .15625), .032, .075);
      const fade = 1 - T.MathUtils.smoothstep(Math.abs(dy), .063, .14);
      lids.setY(i, (-.84 * dy + .012 * (1 - Math.abs(x - .15625) / .032)) * mask * fade);
    }
    geo.morphAttributes.position.push(lids);
  }
  mesh.updateMorphTargets();
  if (template) {
    const geometry = new T.BufferGeometry();
    const points: number[] = [], colors: number[] = [], normals: number[] = [];
    let top = 0;
    for (const i of tail) {
      const x = position.getX(i), y = position.getY(i) - .75, z = position.getZ(i) + .08;
      // Rotate the curled tail upright, centre its tip and lengthen it for the silhouette.
      const height = .64 * y - .77 * z;
      points.push(x - .13 * height, height * 1.95, .77 * y + .64 * z);
      normals.push(normal.getX(i), (.64 * normal.getY(i) - .77 * normal.getZ(i)) / 1.95,
        .77 * normal.getY(i) + .64 * normal.getZ(i));
      top = Math.max(top, height * 1.95);
    }
    const white = new T.Color(0xffffff);
    for (let i = 1; i < points.length; i += 3) {
      const t = points[i] / top;
      (t >= .76 ? vermilion : white).toArray(colors, colors.length);
    }
    geometry.setAttribute("position", new T.Float32BufferAttribute(points, 3));
    geometry.setAttribute("normal", new T.Float32BufferAttribute(normals, 3));
    geometry.setAttribute("color", new T.Float32BufferAttribute(colors, 3));
    template.add(new T.Mesh(geometry, mesh.material));

    // Rest the single curl beside the sweater after copying the fan template.
    for (let i = 0; i < position.count; i++) {
      if (skinIndex.getX(i) !== joint) continue;
      const x = position.getX(i), z = position.getZ(i);
      const turn = T.MathUtils.smoothstep(-z, .14, .47) * .68;
      const c = Math.cos(turn), s = Math.sin(turn);
      position.setXYZ(i, x * c - (z + .14) * s, position.getY(i), x * s + (z + .14) * c - .14);
      const nx = normal.getX(i), nz = normal.getZ(i);
      normal.setXYZ(i, nx * c - nz * s, normal.getY(i), nx * s + nz * c);
    }
  }
  // Blend only near each hinge. Beyond it the entire remaining curl rotates
  // about that joint, so the centreline segments keep their rest lengths.
  const curl = template ? adultCurl : cubCurl;
  const axis = (template ? new T.Vector3(0, -1, -.75) : new T.Vector3(0, 1, .28)).normalize();
  const radius = new T.Vector3(), direction = new T.Vector3();
  const width = template ? .095 : .065;
  for (let j = 0; j < curl.length; j++) {
    const along = new T.Vector3().subVectors(curl[j + 1] ?? curl[j], curl[j - 1] ?? curl[j]).normalize();
    for (let i = 0; i < position.count; i++) {
      if (skinIndex.getX(i) !== joint) continue;
      radius.fromBufferAttribute(position, i).sub(curl[j]);
      if (j) radius.multiplyScalar(T.MathUtils.smoothstep(radius.dot(along), -width, width));
      radius.addScaledVector(axis, -radius.dot(axis));
      direction.crossVectors(axis, radius);
      bends[2 * j].setXYZ(i, direction.x, direction.y, direction.z);
      bends[2 * j + 1].setXYZ(i, radius.x, radius.y, radius.z);
    }
  }
  const baseMaterial = mesh.material as T.MeshStandardMaterial;
  const paintedMaterial = baseMaterial.clone();
  paintedMaterial.map = paint;
  const uv = new T.Float32BufferAttribute(new Float32Array(position.count * 2), 2);
  for (let i = 0; i < position.count; i++) {
    const bone = skinIndex.getX(i);
    const x = position.getX(i), y = position.getY(i);
    if (bones[bone].name.includes("Ear_")) {
      // Rest-pose pixels stay attached when the ears fold or sway.
      const u = template ? (Math.abs(x) - .055) / .24 : (Math.abs(x + .03125) - .03125) / .125;
      const v = template ? (y - 1.998) / .3 : (y - .25) / .125;
      uv.setXY(i, (earStart + .01 + 7.98 * u) / paintWidth, (.01 + 7.98 * v) / paintHeight);
    } else if (bone === head && normal.getZ(i) >= .5 && original.getX(i) >= .24) {
      const u = .5 + (x + (template ? 0 : .03125)) / (template ? .48 : .375);
      uv.setXY(i, u * faceWidth / paintWidth, (y - (template ? 1.60 : .063)) / (template ? .39 : .187));
    }
  }
  geo.setAttribute("uv", uv);
  const previous = new T.BufferAttribute(new Float32Array(position.count * 4), 4);
  geo.setAttribute("oldCoat", previous);
  return (look: Coat, reveal?: CoatReveal) => {
    const kitsune = look === 1000;
    const palette = typeof look === "string" ? palettes[look].map(hex => new T.Color(hex)) : undefined;
    mesh.material = kitsune ? paintedMaterial : baseMaterial;
    geo.setIndex(kitsune ? trimmed : index);
    if (reveal) {
      for (let i = 0; i < position.count; i++) {
        previous.setXYZW(i, color.getX(i), color.getY(i), color.getZ(i), skinIndex.getX(i) === joint ? 1 : 0);
      }
      previous.needsUpdate = true;
      geo.setIndex(index);
      reveal.restore.push(() => geo.setIndex(kitsune ? trimmed : index));
      reveal.use(mesh, "fur", paintedMaterial);
    }
    color.array.set(original.array);
    if (look !== 0) {
      for (let i = 0; i < color.count; i++) {
        const red = original.getX(i), green = original.getY(i), blue = original.getZ(i);
        if (palette) {
          const bone = bones[skinIndex.getX(i)].name;
          if (red < .24 && !bone.includes("Ear_")) continue;
          const shade = red < .32 ? palette[2] : green > .5 ? palette[3] : green < .23 ? palette[1] : palette[0];
          const light = .73 + .27 * red;
          color.setXYZ(i, shade.r * light, shade.g * light, shade.b * light);
          continue;
        }
        if (kitsune) {
          const joint = skinIndex.getX(i);
          const bone = bones[joint].name;
          const ear = bone.includes("Ear_");
          const paw = bone === "Pet_Root" && red < .32;
          if (paw) color.setXYZ(i, burgundy.r, burgundy.g, burgundy.b);
          else if (ear || (joint === head && red >= .24)) color.setXYZ(i, 1, 1, 1);
          else if (red >= .24) {
            const shade = green > .5 ? paleLilac : lilac;
            const light = .78 + .22 * red;
            color.setXYZ(i, shade.r * light, shade.g * light, shade.b * light);
          }
          continue;
        }
        if (red < .24 || red < blue * 1.3) continue; // keep eyes, muzzle and dark markings
        const shade = green > .5 ? snow : silver;
        const light = .78 + .22 * red;
        color.setXYZ(i, shade.r * light, shade.g * light, shade.b * light);
      }
    }
    color.needsUpdate = true;
  };
}

// Shared relative morphs bend both voxel layers along the same centreline.
function prepareTail(template: T.Group) {
  const length = new T.Box3().setFromObject(template).max.y;
  for (const mesh of template.children) {
    if (!(mesh instanceof T.Mesh)) continue;
    const geometry = mesh.geometry as T.BufferGeometry;
    const { position, normal } = geometry.attributes;
    const offsets = Array.from({ length: curlWeights }, () =>
      new T.BufferAttribute(new Float32Array(position.count * 3), 3));
    const normals = offsets.map(offset => offset.clone());
    const segment = length / adultCurl.length;
    for (let j = 0; j < adultCurl.length; j++) {
      for (let i = 0; i < position.count; i++) {
        const y = position.getY(i) - j * segment;
        const blend = j ? T.MathUtils.smoothstep(y, -.45 * segment, .45 * segment) : 1;
        const x = position.getX(i) * blend;
        const nx = normal.getX(i) * blend, ny = normal.getY(i) * blend;
        // The fan template stands upright, so each hinge turns about -Z.
        offsets[2 * j].setXYZ(i, y * blend, -x, 0);
        offsets[2 * j + 1].setXYZ(i, x, y * blend, 0);
        normals[2 * j].setXYZ(i, ny, -nx, 0);
        normals[2 * j + 1].setXYZ(i, nx, ny, 0);
      }
    }
    geometry.morphTargetsRelative = true;
    geometry.morphAttributes.position = offsets;
    geometry.morphAttributes.normal = normals;
    mesh.updateMorphTargets();
  }
  return length;
}

function springMotion() {
  return {
    lag: new T.Vector3(), velocity: new T.Vector3(),
    tip: new T.Vector3(), tipVelocity: new T.Vector3(),
  };
}

function advanceSpring(motion: ReturnType<typeof springMotion>, movement: T.Vector3,
  stiffness: number, steps: number, step: number) {
  const { lag, velocity, tip, tipVelocity } = motion;
  for (let n = 0; n < steps; n++) {
    lag.sub(movement);
    velocity.addScaledVector(lag, -stiffness * step).multiplyScalar(1 - 10 * step);
    lag.addScaledVector(velocity, step).clampLength(0, .32);
    // The softer second spring lets the tip keep moving after the base stops.
    const pull = stiffness * .72 * step;
    tipVelocity.addScaledVector(lag, pull).addScaledVector(tip, -pull)
      .multiplyScalar(1 - 8 * step);
    tip.addScaledVector(tipVelocity, step);
  }
}

function animateCurl(angles: Float32Array, weights: number[][], motion: ReturnType<typeof springMotion>,
  mini: boolean, wave: number, wag: number, strength: number, dt: number) {
  const { lag, tip } = motion;
  const sway = T.MathUtils.lerp(.13 * Math.sin(wave), .23 * Math.sin(wag), strength);
  const base = 1.4 * lag.x + .45 * lag.y;
  const end = 2.2 * tip.x + tip.y + .6 * tip.z;
  let prevSin = 0, prevCos = 1;
  for (let j = 0; j < angles.length; j++) {
    const t = j / (angles.length - 1);
    const drive = sway + T.MathUtils.lerp(base, end, t);
    const target = (mini ? .31 : .39) * (.55 + .9 * t) * Math.tanh(4 * drive);
    const angle = T.MathUtils.damp(angles[j], target, 30 / (1 + 4 * t), dt);
    angles[j] = angle;
    // Differences between adjacent rotations carry every downstream
    // joint with its parent without adding the parent's angle twice.
    const sin = Math.sin(angle), cos = Math.cos(angle);
    for (const weight of weights) {
      weight[2 * j] = sin - prevSin;
      weight[2 * j + 1] = cos - prevCos;
    }
    prevSin = sin;
    prevCos = cos;
  }
}

function fan(actor: Actor, template: T.Group, length: number, mini: boolean, originals: T.SkinnedMesh[]) {
  const group = new T.Group();
  group.position.set(0, mini ? .14 : 0, mini ? -.16 : -.2);
  group.scale.setScalar(mini ? .32 : 1);
  group.scale.x *= .87;
  (mini ? actor.root : actor.root.getObjectByName("Spine")!).add(group);
  const tails = Array.from({ length: 9 }, (_, i) => {
    const tail = template.clone();
    const high = i >= 5, side = high ? i - 6.5 : i - 2;
    tail.position.set(-side * .08, high ? .22 : 0, high ? -.4 : -.055 * side * side);
    tail.scale.y = (high ? 1.09 : .91) - Math.abs(side) * .03;
    tail.rotation.set(high ? -.54 : -.14, side * -.09, side * (high ? .61 : .73), "ZXY");
    tail.updateMatrix();
    tail.matrixAutoUpdate = false;
    group.add(tail);
    return {
      tail, phaseOffset: side * .3 + (high ? .65 : 0),
      angles: new Float32Array(adultCurl.length),
      weights: tail.children.map(mesh => (mesh as T.Mesh).morphTargetInfluences!),
    };
  });
  const sparks = new T.InstancedMesh(new T.OctahedronGeometry(),
    new T.MeshBasicMaterial({ color: ice, toneMapped: false }), 18);
  sparks.frustumCulled = false;
  group.add(sparks);
  const spark = new T.Object3D();
  const tiara = crown();
  tiara.scale.setScalar(mini ? .58 : 1);
  // Pet_Head points forward in bind pose, unlike the upright Head.
  const mount = new T.Group();
  mount.position.set(mini ? -.03125 : 0, mini ? .425 : 2.35, mini ? .125 : .04);
  actor.root.add(mount);
  actor.head.attach(mount);
  mount.add(tiara);
  const { bones, boneInverses } = originals[0].skeleton;
  const ears = ["L", "R"].map((side, i) => {
    const index = bones.findIndex(b => b.name === (mini ? "Pet_Ear_" : "Ear_") + side);
    const bind = new T.Quaternion().setFromRotationMatrix(boneInverses[index]).invert();
    const tipPoint = new T.Vector3(0, 1, 0).transformDirection(boneInverses[index])
      .multiplyScalar(mini ? .125 : .3);
    return { ...springMotion(), bone: bones[index], bind, tipPoint,
      previous: new T.Vector3(), offset: curlWeights + i * 2, side: i === 0 ? 1 : -1 };
  });
  group.visible = tiara.visible = false;
  return {
    group, tiara, tails, sparks, spark, length, actor, mini,
    ears, motion: springMotion(), angles: new Float32Array(adultCurl.length),
    originalWeights: originals.map(mesh => mesh.morphTargetInfluences!),
    previous: new T.Vector3(), tracking: false, wagStrength: 0,
  };
}

export class FoxCosmetics {
  private coats;
  private fans;
  private reveal = new CoatReveal();
  private dress;
  private outfits: { mesh: T.Mesh; motion: OutfitRig; actor: Actor }[] = [];
  private anchor = new T.Vector3();
  private movement = new T.Vector3();
  private bend = new T.Vector3();
  private inverse = new T.Quaternion();
  private bulbs: { material: T.MeshStandardMaterial; original: T.MeshStandardMaterial }[] = [];
  private glasses;
  private garland = new T.InstancedMesh(new T.BoxGeometry(.036, .04, .033),
    new T.MeshBasicMaterial({ toneMapped: false }), 7);
  private lights = false;

  constructor(full: Actor, pet: Actor) {
    const template = new T.Group();
    const paint = facePaint();
    const fur = full.root.getObjectByName("fox_shared__Fur_voxel_colours") as T.SkinnedMesh;
    const solid = full.root.getObjectByName("fox_shared__Solid_voxel_colours") as T.SkinnedMesh;
    const cub = pet.root.getObjectByName("FoxPet_fur") as T.SkinnedMesh;
    this.coats = [
      coat(fur, "Spine", paint, template),
      coat(solid, "Spine", paint, template),
      coat(cub, "Pet_Tail", paint),
    ];
    const length = prepareTail(template);
    this.fans = [fan(full, template, length, false, [fur, solid]), fan(pet, template, length, true, [cub])];
    const outfit = full.root.getObjectByName("outfit_default")!;
    const matrix = new T.Matrix4();
    for (let i = -3; i <= 3; i++) {
      matrix.makeTranslation(i * .069, .598 + i * i * .007, .208);
      this.garland.setMatrixAt(i + 3, matrix);
      this.garland.setColorAt(i + 3, mint);
    }
    this.garland.visible = false;
    full.root.getObjectByName("Spine")!.add(this.garland);
    for (const node of outfit.children) {
      if (!(node instanceof T.Mesh) || !/__(Amber|Cherry|Ice_blue|Mint)(_LED_center)?$/.test(node.name)) continue;
      const original = node.material;
      node.material = original.clone();
      this.bulbs.push({ material: node.material, original });
    }
    const frame = outfit.getObjectByName("outfit_default__Solid_voxel_colours") as T.SkinnedMesh;
    const original = outfit.children.filter((o): o is T.Mesh => o instanceof T.Mesh);
    const classic = new OutfitRig(frame, false);
    const glasses = classicOutfit(frame, original, classic);
    this.outfits.push({mesh: frame, motion: classic, actor: full});
    const looks = [new Map<Coat, T.Mesh[]>([[0, original]]), new Map<Coat, T.Mesh[]>()];
    const worn: T.Mesh[][] = [original, []];
    this.dress = (look: Coat, mini: boolean, reveal?: CoatReveal) => {
      const i = Number(mini);
      let next = looks[i].get(look);
      if (!next) {
        const source = mini ? cub : frame;
        const motion = new OutfitRig(source, mini);
        const mesh = makeOutfit(source, look, mini, motion);
        this.outfits.push({mesh, motion, actor: mini ? pet : full});
        next = [mesh];
        looks[i].set(look, next);
      }
      const previous = worn[i];
      if (previous !== next) {
        for (const mesh of previous) {
          if (reveal) {
            reveal.use(mesh, "outgoing");
            reveal.restore.push(() => { mesh.visible = false; });
          } else mesh.visible = false;
        }
      }
      for (const mesh of next) {
        mesh.visible = true;
        reveal?.use(mesh, previous === next ? "sweater" : "incoming");
      }
      worn[i] = next;
    };
    const { color, skinIndex } = frame.geometry.attributes;
    const base = color.clone();
    this.glasses = (on: boolean) => {
      color.array.set(base.array);
      if (on) for (let i = 0; i < color.count; i++) {
        if (skinIndex.getX(i) === glasses && base.getX(i) < .4)
          color.setXYZ(i, gold.r, gold.g, gold.b);
      }
      color.needsUpdate = true;
    };
  }

  apply(active: Reward[], pet?: Coat, animate = false, coat: Coat = 0) {
    this.reveal.finish();
    this.garland.visible = this.lights = active.includes(10);
    const kitsune = active.includes(1000);
    const full = kitsune ? 1000 : active.includes(100) ? 100 : coat;
    const mini = pet ?? full;
    this.glasses(this.lights);
    if (!this.lights) for (const bulb of this.bulbs) bulb.material.copy(bulb.original);
    const cub = this.fans[1].actor.root.visible;
    const reveal = animate ? this.reveal : undefined;
    if (reveal) {
      const wasFan = this.fans[cub ? 1 : 0].group.visible;
      const target = cub ? mini : full;
      reveal.front.value.set(-16, cub ? 1.82 : 0, cub ? 86 : 24, Math.random() * 6);
      reveal.fan.value.set(Number(wasFan), Number(target === 1000), 1 / this.fans[0].length);
      if (typeof target === "string") reveal.tint.value.set(palettes[target][0]);
      else reveal.tint.value.copy(target === 1000 ? ice : target === 100 ? mint : gold);
    }
    this.dress(full, false, cub ? undefined : reveal);
    this.dress(mini, true, cub ? reveal : undefined);
    this.coats[0](full, cub ? undefined : reveal);
    this.coats[1](full, cub ? undefined : reveal);
    this.coats[2](mini, cub ? reveal : undefined);
    this.fans.forEach((fan, i) => {
      const enabled = i === 0 ? kitsune : mini === 1000;
      if (fan.group.visible !== enabled) fan.tracking = false;
      fan.group.visible = fan.tiara.visible = enabled;
      if (reveal && fan.mini === cub && (enabled || reveal.fan.value.x)) {
        fan.group.visible = fan.tiara.visible = true;
        for (const { tail } of fan.tails) {
          for (const mesh of tail.children) reveal.use(mesh as T.Mesh, "fan");
        }
        reveal.restore.push(() => {
          fan.group.visible = fan.tiara.visible = enabled;
          fan.tiara.scale.setScalar(cub ? .58 : 1);
          fan.sparks.visible = true;
        });
      }
    });
  }

  revealStep(t: number) {
    if (t >= 1) return this.reveal.finish();
    const { front, fan } = this.reveal;
    front.value.x = -16 + 94 * t;
    if (fan.value.x === fan.value.y) return;
    const cub = this.fans[1].actor.root.visible;
    const { tiara, sparks } = this.fans[cub ? 1 : 0];
    const size = T.MathUtils.smoothstep(t, .75, .94);
    tiara.scale.setScalar((cub ? .58 : 1) * (fan.value.y ? size : 1 - size));
    sparks.visible = fan.value.y ? t > .85 : t < .26;
  }

  update(time: number, dt: number, sweater = true) {
    for (const {mesh, motion, actor} of this.outfits) {
      motion.update(actor.root.visible && mesh.visible && mesh.parent!.visible, dt);
    }
    this.garland.visible = this.lights && sweater;
    if (this.garland.visible) {
      this.bulbs.forEach(({ material }, i) => {
        material.color.copy(mint).lerp(gold, .5 + .5 * Math.sin(time * 3 + Math.floor(i / 2) * 1.57));
        material.emissive.copy(material.color);
        material.emissiveIntensity = i % 2 ? 2 : .6;
      });
      for (let i = 0; i < this.garland.count; i++)
        this.garland.setColorAt(i, this.bulbs[(i % 4) * 2].material.color);
      this.garland.instanceColor!.needsUpdate = true;
    }
    for (const fan of this.fans) {
      const { group, tiara, tails, spark, sparks, length, actor, mini } = fan;
      if (!actor.root.visible) {
        fan.tracking = false;
        continue;
      }
      // A point in front of the head captures turns as well as jumps.
      actor.head.localToWorld(this.anchor.set(0, mini ? .23 : .31, mini ? 0 : .26));
      if (!fan.tracking) {
        fan.previous.copy(this.anchor);
        fan.wagStrength = actor.petPressure;
        fan.angles.fill(0);
        for (const tail of tails) tail.angles.fill(0);
        for (const { lag, velocity, tip, tipVelocity } of [fan.motion, ...fan.ears]) {
          lag.setScalar(0);
          velocity.setScalar(0);
          tip.setScalar(0);
          tipVelocity.setScalar(0);
        }
        for (const ear of fan.ears) ear.bone.localToWorld(ear.previous.copy(ear.tipPoint));
        fan.tracking = true;
      }
      const steps = Math.max(1, Math.ceil(dt * 90));
      const step = dt / steps;
      for (const ear of fan.ears) {
        const point = ear.bone.localToWorld(this.bend.copy(ear.tipPoint));
        this.movement.subVectors(point, ear.previous).clampLength(0, mini ? .07 : .16).divideScalar(steps);
        ear.previous.copy(point);
        advanceSpring(ear, this.movement, 155 + ear.side * 12, steps, step);
        // Convert world-space inertia back to the rest pose used by the morphs.
        ear.bone.getWorldQuaternion(this.inverse).invert().premultiply(ear.bind);
        this.bend.copy(ear.lag).multiplyScalar(.46).addScaledVector(ear.tip, 1.12)
          .applyQuaternion(this.inverse);
        this.bend.x -= ear.side * .48 * this.bend.y;
        this.bend.z += .34 * this.bend.y;
        this.bend.y = 0;
        this.bend.clampLength(0, mini ? .039 : .092).multiplyScalar(1 - .8 * actor.petPressure);
        for (const weights of fan.originalWeights) {
          weights[ear.offset] = this.bend.x;
          weights[ear.offset + 1] = this.bend.z;
        }
      }
      // Ease sharp changes of direction before they reach the tail springs.
      this.anchor.lerpVectors(fan.previous, this.anchor, 1 - Math.exp(-14 * dt));
      this.movement.subVectors(this.anchor, fan.previous)
        .multiplyScalar(mini ? 2 : 1).clampLength(0, .35).divideScalar(steps);
      fan.previous.copy(this.anchor);
      const pressure = actor.petPressure;
      if (!mini) {
        for (const weights of fan.originalWeights)
          weights[curlWeights + 4] = T.MathUtils.smoothstep(pressure, 0, .85);
      }
      fan.wagStrength = T.MathUtils.damp(fan.wagStrength, pressure, 9, dt);
      const strength = fan.wagStrength;
      const wag = time * 5.4;
      // All nine roots follow the same actor. Only the wave phase differs.
      advanceSpring(fan.motion, this.movement, 88, steps, step);
      if (!group.visible || (this.reveal.restore.length && this.reveal.fan.value.x !== this.reveal.fan.value.y)) {
        animateCurl(fan.angles, fan.originalWeights, fan.motion, mini, time * 1.8, wag, strength, dt);
        if (!group.visible) continue;
      }
      tiara.rotation.set(.12 * Math.tanh(fan.motion.tip.z * 5), .14 * Math.sin(time * 1.4),
        -.18 * Math.tanh(fan.motion.tip.x * 5));
      tails.forEach((motion, i) => {
        const { tail, angles, weights, phaseOffset } = motion;
        const wave = time * 1.8 + phaseOffset;
        animateCurl(angles, weights, fan.motion, mini, wave, wag + phaseOffset, strength, dt);
        for (let j = 0; j < 2; j++) {
          const phase = (time * .33 + i * .381 + j * .5) % 1;
          const t = .72 + .38 * phase;
          // Follow the same centreline as the mesh, including the delayed tip.
          spark.position.set(0, length * t, .13);
          for (let k = 0; k < angles.length; k++) {
            const y = length * (t - k / angles.length);
            if (y <= 0) break;
            spark.position.x += weights[0][2 * k] * y;
            spark.position.y += weights[0][2 * k + 1] * y;
          }
          spark.position.x += (j ? 1 : -1) * (.15 + .1 * Math.sin(wave));
          spark.position.applyMatrix4(tail.matrix);
          spark.position.y += phase * .2;
          spark.scale.setScalar(.034 * Math.sin(phase * Math.PI));
          spark.scale.y *= 1.65;
          spark.updateMatrix();
          sparks.setMatrixAt(i * 2 + j, spark.matrix);
        }
      });
      sparks.instanceMatrix.needsUpdate = true;
    }
  }
}
