import * as T from "three";
import type { Anniversary, Coat, Reward } from "./streak";

const gold = new T.Color("#fbbf24"), honey = new T.Color("#ff912d");
const white = new T.Color("#fff5c2"), teal = new T.Color("#37f7e1");
const leaf = new T.Color("#8de663");
const tau = Math.PI * 2;
const clamp = (v: number) => T.MathUtils.clamp(v, 0, 1);

function spirit() {
  const group = new T.Group();
  const cube = new T.BoxGeometry();
  for (const [size, y, opacity] of [[.086, 0, 1], [.055, .06, 1], [.14, 0, .32], [.2, 0, .12]]) {
    const mesh = new T.Mesh(cube, new T.MeshBasicMaterial({
      transparent: opacity < 1, depthWrite: opacity === 1, opacity, toneMapped: false,
    }));
    mesh.position.y = y;
    mesh.scale.setScalar(size);
    group.add(mesh);
  }
  return group;
}

function foxFire(plane: T.PlaneGeometry) {
  const material = new T.ShaderMaterial({
    transparent: true, depthWrite: false, toneMapped: false,
    uniforms: { time: { value: 0 }, lean: { value: 0 } },
    vertexShader: `
      varying vec2 point;
      void main() {
        point = uv - vec2(.5, .34);
        vec4 center = modelViewMatrix[3];
        center.xy += position.xy * length(modelMatrix[0].xyz);
        gl_Position = projectionMatrix * center;
      }`,
    fragmentShader: `
      varying vec2 point;
      uniform float time, lean;
      float tongue(vec2 p, float width, float height) {
        float rise = clamp(p.y / height, 0., 1.);
        float radius = width * (1. - rise) * (1. - .42 * rise);
        float d = length(vec2(p.x, min(p.y, 0.)));
        return step(d, max(radius, .023)) * (1. - step(height, p.y));
      }
      void main() {
        // Sample the moving silhouette at the centre of each square texel.
        vec2 pixel = floor(point * 21. + .5) / 21.;
        vec2 p = pixel;
        float h = max(p.y, 0.);
        p.x += h * (lean + .18 * sin(19. * h - time) + .07 * sin(31. * h - 1.6 * time));
        float flame = tongue(p, .155, .48 + .06 * sin(time));
        flame = max(flame, tongue(vec2(p.x + .1 + .23 * h, p.y), .066, .27 + .045 * cos(time)));
        flame = max(flame, tongue(vec2(p.x - .1 - .17 * h, p.y), .073, .32 + .055 * sin(time)));
        float core = tongue(p, .098, .29 + .035 * cos(time));
        float halo = exp(-17. * dot(point, point)) * smoothstep(-.34, -.21, point.y);
        vec3 tint = mix(vec3(.06, .32, 1.), vec3(.17, .78, 1.), flame);
        tint = mix(tint, vec3(.9, 1., 1.), core);
        float alpha = max(.55 * halo, .92 * flame);
        for (int i = 0; i < 5; i++) {
          float id = float(i);
          float age = fract(time * .15 + id * .38);
          vec2 mote = vec2(.21 * sin(id * 9. + age * 2.) - age * lean * .36, .07 + age * .52);
          vec2 delta = abs(pixel - mote);
          float spark = (1. - step(.5 / 21., max(delta.x, delta.y))) * sin(age * 3.14159);
          alpha = max(alpha, spark);
          tint += spark * vec3(.56, .7, .8);
        }
        gl_FragColor = vec4(tint, alpha);
        #include <colorspace_fragment>
      }`,
  });
  const mesh = new T.Mesh(plane, material);
  mesh.visible = false;
  return { mesh, velocity: new T.Vector3() };
}

export class Celebrations {
  private companion = spirit();
  private flames;
  private anchor = new T.Vector3();
  private target = new T.Vector3();
  private voxels = new T.InstancedMesh(new T.BoxGeometry(), new T.MeshBasicMaterial({
    toneMapped: false, fog: false,
  }), 1100);
  private cube = new T.Object3D();
  private elapsed = 0;
  private time = 0;
  private wisp = false;
  private kitsune = false;
  private miniKitsune = false;
  private silver = false;
  show?: Anniversary | "preview";

  constructor(scene: T.Scene) {
    this.voxels.frustumCulled = false;
    this.voxels.instanceMatrix.setUsage(T.DynamicDrawUsage);
    this.voxels.count = 0;
    const plane = new T.PlaneGeometry();
    this.flames = [foxFire(plane), foxFire(plane), foxFire(plane)];
    scene.add(this.voxels, this.companion, ...this.flames.map(f => f.mesh));
  }

  equip(active: Reward[], petCoat?: Coat) {
    this.kitsune = active.includes(1000);
    this.miniKitsune = petCoat === undefined ? this.kitsune : petCoat === 1000;
    this.wisp = active.includes(30);
    this.silver = active.includes(100) && !this.kitsune;
    this.companion.children.forEach((part, i) => {
      const material = (part as T.Mesh<T.BoxGeometry, T.MeshBasicMaterial>).material;
      material.color.copy(i === 0 ? white : this.silver ? teal : honey);
    });
  }

  start(show?: Anniversary | "preview") {
    this.show = show;
    this.elapsed = 0;
  }

  get night() { return this.show === 100 || this.show === 1000; }
  get jump() {
    const t = clamp((this.elapsed - .12) / .82);
    return this.show === 10 ? 1.75 * t * (1 - t) : 0;
  }

  private voxel(x: number, y: number, z: number, size: number, color: T.Color, spin = 0) {
    this.cube.position.set(x, y, z);
    this.cube.rotation.set(spin, spin * .7, spin * .4);
    this.cube.scale.setScalar(size);
    this.cube.updateMatrix();
    const i = this.voxels.count++;
    this.voxels.setMatrixAt(i, this.cube.matrix);
    this.voxels.setColorAt(i, color);
  }

  private stars(t: number) {
    const fade = clamp(t * 4) * clamp(3.4 - t);
    for (let i = 0; i < 12; i++) {
      const a = i * tau / 12 + t * 1.55;
      const x = Math.cos(a) * 1.06, y = 1.15 + .25 * Math.sin(a * 2 + t), z = Math.sin(a) * .88;
      const size = (.045 + .01 * Math.sin(t * 7 + i)) * fade;
      this.voxel(x, y, z, size * 1.4, white);
      for (const side of [-1, 1]) {
        this.voxel(x + side * size, y, z, size, gold);
        this.voxel(x, y + side * size, z, size, gold);
        this.voxel(x, y + side * size * 1.7, z, size * .55, honey);
      }
    }
    for (let i = 0; i < 18; i++) {
      const age = t - .35 - Math.floor(i / 6) * .6;
      if (age < 0 || age > 1.55) continue;
      const a = i * 2.4, r = .4 + age * 1.1;
      const x = r * Math.cos(a), z = r * Math.sin(a) - .28;
      const y = 1.4 + (2.6 + .5 * Math.sin(i * 7)) * age - 2.35 * age ** 2;
      const size = .104 * clamp((1.55 - age) * 3);
      this.voxel(x, y, z, size, honey, age * 3);
      this.voxel(x + .02, y + .065, z, size * .42, leaf, age * 3);
    }
  }

  private fireworks(t: number, grand: boolean) {
    const count = grand ? 15 : 3;
    for (let i = 0; i < count; i++) {
      const age = t - i * (grand ? .31 : .87);
      if (age < 0 || age > 2.05) continue;
      const x = grand ? 2.65 * Math.sin(i * 4.1) : [-1.6, 1.05, -.34][i];
      const y = grand ? 1.7 + .86 * Math.sin(i * 1.52) : [1.85, 2.02, 2.34][i];
      const z = -1.1 - (i % 3) * .45;
      const color = grand ? (i % 2 ? honey : gold) : (i === 1 ? gold : teal);
      if (age < .42) {
        for (let j = 0; j < 8; j++)
          this.voxel(x, y * (age / .42) - j * .052, z, .047 - j * .005, j ? color : white);
        continue;
      }
      const u = age - .42;
      const radius = (grand ? 1.12 : .76) * (1 - Math.exp(-3 * u));
      for (let j = 0; j < 108; j++) {
        const h = j / 54 - 1, angle = j * 2.4 + i;
        const r = radius * Math.sqrt(1 - h * h);
        const size = (.026 + .017 * Math.sin(j * 17 + u * 10)) * clamp((1.63 - u) * 1.7);
        this.voxel(x + r * Math.cos(angle), y + radius * h - .49 * u * u, z + r * Math.sin(angle),
          size, j % 5 ? color : white, angle + u * 4);
      }
    }
    const fade = clamp(t * 2) * clamp((grand ? 6.8 : 4.5) - t);
    for (let strand = 0; strand < (grand ? 2 : 1); strand++) {
      for (let i = 0; i < 96; i++) {
        const u = i / 96, a = tau * u * 1.65 + t * 3.6 + strand * Math.PI;
        const r = 1.33 - u * .51 + .05 * Math.sin(i * 7);
        const size = fade * (.026 + .038 * (1 - u)) * (.8 + .2 * Math.cos(i + t * 7));
        const x = r * Math.cos(a), y = .09 + 1.92 * u, z = r * Math.sin(a);
        this.voxel(x, y, z, size, i % 3 ? grand ? gold : teal : grand ? honey : gold, a);
        if (grand) this.voxel(x, y + size, z, size * .64, white, a);
      }
    }
  }

  follow(dt: number, head: T.Object3D | undefined, mini: boolean) {
    const burning = mini ? this.miniKitsune : this.kitsune;
    const spirit = this.companion;
    spirit.visible = !!head && this.wisp && !burning;
    if (spirit.visible) {
      const a = this.time * .95;
      spirit.position.set(1.21 * Math.sin(a), .82 + .32 * Math.sin(2 * a) + .09 * Math.cos(a * 5), 1.04 * Math.cos(a));
      spirit.rotation.set(.24, a * 2, .32 * Math.sin(a * 4));
      spirit.scale.setScalar(.9 + .1 * Math.sin(6 * a));
    }
    if (!head || !burning) {
      for (const flame of this.flames) flame.mesh.visible = false;
      return;
    }
    // An offset from the pivot also captures head tilts and turns.
    head.localToWorld(this.anchor.set(0, .22, mini ? 0 : .15));
    const steps = Math.max(1, Math.ceil(dt * 90));
    const step = dt / steps;
    for (let i = 0; i < this.flames.length; i++) {
      const { mesh, velocity } = this.flames[i];
      const a = this.time * .79 + i * tau / 3;
      const radius = mini ? .59 : 1.21;
      // Dip below the eyes on the near side of the orbit.
      const front = Math.max(0, Math.cos(a - .27));
      const lift = .35 * Math.sin(2 * a + .6) - .55 * front ** 4;
      this.target.set(radius * Math.sin(a), (mini ? -.17 : -.37) + radius * lift,
        radius * .76 * Math.cos(a)).add(this.anchor);
      if (!mesh.visible) {
        mesh.position.copy(this.target);
        velocity.setScalar(0);
        mesh.visible = true;
      }
      // Substep the damped spring even when the launcher drops to 12 FPS.
      for (let n = 0; n < steps; n++) {
        velocity.addScaledVector(this.target, 85 * step).addScaledVector(mesh.position, -85 * step);
        velocity.multiplyScalar(1 - 11 * step);
        mesh.position.addScaledVector(velocity, step);
      }
      mesh.scale.setScalar((mini ? .39 : .64) * (1 + .06 * Math.sin(a * 7)));
      mesh.material.uniforms.time.value = this.time * 5 + i * 2;
      mesh.material.uniforms.lean.value = T.MathUtils.clamp(.22 * velocity.x, -.42, .42);
    }
  }

  update(dt: number, editing: boolean) {
    this.time += dt;
    this.elapsed += dt;
    this.voxels.count = 0;
    if (!editing && this.silver) {
      for (let i = 0; i < 24; i++) {
        const u = (this.time * 1.3 + i / 24) % 1;
        this.voxel(-.54 + .08 * Math.cos(i * 7 + u * 4), .52 + .42 * u, .2 + .08 * Math.sin(i),
          .08 * (1 - u), i % 3 ? teal : white, u * 4);
      }
    }
    if (this.show === 10) this.stars(this.elapsed);
    if (this.night) this.fireworks(this.elapsed, this.show === 1000);
    this.voxels.visible = this.voxels.count > 0;
    if (this.voxels.visible) {
      this.voxels.instanceMatrix.needsUpdate = true;
      this.voxels.instanceColor!.needsUpdate = true;
    }
    return this.show && this.elapsed >= (this.show === 10 ? 3.4 : this.show === 100 ? 4.5 : 7);
  }
}
