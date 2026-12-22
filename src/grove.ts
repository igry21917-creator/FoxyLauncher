import { nightSky } from "./night";
import { FoxCosmetics } from "./foxCosmetics";
import { Celebrations } from "./celebrations";
import type { Anniversary, Coat, Reward } from "./streak";
import type { Phase, Weather } from "./bridge";
import * as T from "three";
import { OrbitControls } from "three/addons/controls/OrbitControls.js";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";
import type { SkinEditor } from "./editor";
import { PlayerSkinMesh } from "./player";
import type { Arms } from "./bridge";
import { Actor, type Mood } from "./mascotActor";
const clamp = T.MathUtils.clamp,
  smooth = (t: number) => {
    t = clamp(t, 0, 1);
    return t * t * (3 - 2 * t);
  };
const V = () => new T.Vector3();
const duration = 0.85;
const revealDuration = 3.6;
const sweaterAt = 0.16;
const flightAt = 0.25;
const wispStartY = 1.12;
const landingAt = 0.60;

type Block = [number, number, number, number, number, number, string];
function blocks(scene: T.Group, items: Block[]) {
  const mesh = new T.InstancedMesh(
    new T.BoxGeometry(),
    new T.MeshStandardMaterial({ roughness: 1 }),
    items.length,
  );
  const temp = new T.Object3D(),
    color = new T.Color();
  items.forEach(([x, y, z, w, h, d, c], i) => {
    temp.position.set(x, y, z);
    temp.scale.set(w, h, d);
    temp.updateMatrix();
    mesh.setMatrixAt(i, temp.matrix);
    mesh.setColorAt(i, color.set(c));
  });
  scene.add(mesh);
}
function seeded() {
  let a = 137;
  return () => {
    a = (Math.imul(a, 1664525) + 1013904223) >>> 0;
    return a / 4294967296;
  };
}
function makeGrove(scene: T.Group) {
  const rand = seeded(),
    items: Block[] = [];
  const b = (
    x: number,
    y: number,
    z: number,
    w: number,
    h: number,
    d: number,
    c: string,
  ) => items.push([x, y, z, w, h, d, c]);
  // Shared cell boundaries keep adjacent faces and soil layers from overlapping.
  const cell = 0.233, snow = 0.053, turf = 0.057;
  for (let i = -5; i <= 5; i++)
    for (let j = -4; j <= 4; j++) {
      if (
        Math.abs(i) + Math.abs(j) > 7 ||
        (Math.abs(i) === 5 && Math.abs(j) > 1)
      )
        continue;
      const x = i * cell,
        z = j * cell,
        k = 0.15 + rand() * 0.1;
      b(
        x,
        -snow - turf - k / 2,
        z,
        cell,
        k,
        cell,
        rand() > 0.5 ? "#765b3f" : "#695139",
      );
      b(x, -snow - turf / 2, z, cell, turf, cell, "#727449");
      b(
        x,
        -snow / 2,
        z,
        cell,
        snow,
        cell,
        rand() < 0.85 ? "#e2e8da" : "#d1e0d4",
      );
    }
  function pine(
    x: number,
    z: number,
    h: number,
  ) {
    b(x, h * 0.19, z, h * 0.12, h * 0.4, h * 0.12, "#564635");
    for (let i = 0; i < 4; i++) {
      const w = h * (0.62 - 0.126 * i),
        y = h * (0.36 + 0.17 * i);
      b(
        x,
        y,
        z,
        w,
        h * 0.24,
        w,
        i % 2 ? "#35654c" : "#28543e",
      );
      b(
        x,
        y + h * 0.125,
        z,
        w * 0.88,
        h * 0.055,
        w * 0.88,
        "#d8e2cf",
      );
    }
  }
  pine(-0.85, -0.52, 0.73);
  pine(0.96, -0.36, 0.5);
  blocks(scene, items);
}
function heartGlyph() {
  const c = document.createElement("canvas");
  c.width = c.height = 32;
  const g = c.getContext("2d")!;
  g.fillStyle = "#fff";
  ["0110110", "1111111", "1111111", "0111110", "0011100", "0001000"].forEach(
    (row, y) =>
      [...row].forEach((v, x) => {
        if (v === "1") g.fillRect(2 + x * 4, 4 + y * 4, 4, 4);
      }),
  );

  const tex = new T.CanvasTexture(c);
  tex.magFilter = T.NearestFilter;
  return tex;
}
class Hearts {
  readonly mesh: T.Points;
  private xyz = new Float32Array(72 * 3);
  private vel = new Float32Array(72 * 3);
  private life = new Float32Array(72);
  private index = 0;
  constructor(scene: T.Scene) {
    this.xyz.fill(999);
    const g = new T.BufferGeometry();
    g.setAttribute(
      "position",
      new T.BufferAttribute(this.xyz, 3).setUsage(T.DynamicDrawUsage),
    );
    this.mesh = new T.Points(
      g,
      new T.PointsMaterial({
        map: heartGlyph(),
        color: 0xff8890,
        size: 20,
        transparent: true,
        alphaTest: 0.1,
        depthWrite: false,
      }),
    );
    this.mesh.frustumCulled = false;
    scene.add(this.mesh);
  }
  emit(p: T.Vector3, count: number) {
    for (let i = 0; i < count; i++) {
      const k = this.index++ % 72,
        a = 3 * k;
      this.life[k] = 0.5 + Math.random() * 0.46;
      this.xyz[a] = p.x + (Math.random() - 0.5) * 0.14;
      this.xyz[a + 1] = p.y;
      this.xyz[a + 2] = p.z + (Math.random() - 0.5) * 0.14;
      this.vel[a] = (Math.random() - 0.5) * 0.6;
      this.vel[a + 1] = 0.32 + Math.random() * 0.55;
      this.vel[a + 2] = (Math.random() - 0.5) * 0.6;
    }
  }
  update(dt: number) {
    let changed = false;
    for (let i = 0; i < 72; i++) {
      if (this.life[i] <= 0) continue;
      changed = true;
      this.life[i] -= dt;
      for (let a = 0; a < 3; a++)
        this.xyz[3 * i + a] =
          this.life[i] > 0
            ? this.xyz[3 * i + a] + this.vel[3 * i + a] * dt
            : 999;
    }
    if (changed) this.mesh.geometry.attributes.position.needsUpdate = true;
  }
}
class VoxelBurst {
  private mesh = new T.InstancedMesh(
    new T.BoxGeometry(),
    new T.MeshStandardMaterial({ roughness: 0.7, emissive: 0x602900 }),
    48,
  );
  private cube = new T.Object3D();
  private particles = Array.from({ length: 48 }, () => ({
    position: V(), velocity: V(), life: 0, size: 0,
  }));
  private index = 0;

  constructor(scene: T.Scene) {
    this.mesh.count = 0;
    this.mesh.frustumCulled = false;
    this.mesh.instanceMatrix.setUsage(T.DynamicDrawUsage);
    const colors = [0xff842b, 0xffedca, 0xffc33d].map(c => new T.Color(c));
    for (let i = 0; i < this.particles.length; i++)
      this.mesh.setColorAt(i, colors[i % colors.length]);
    scene.add(this.mesh);
  }

  emit(center: T.Vector3, count: number, radius: number) {
    for (let i = 0; i < count; i++) {
      const p = this.particles[this.index++ % this.particles.length];
      const angle = (i + Math.random()) * 2 * Math.PI / count;
      const x = Math.cos(angle), z = Math.sin(angle);
      p.position.set(x, Math.random() * 2 - 1, z).multiplyScalar(radius).add(center);
      p.velocity.set(x, 0.2 + Math.random() * 1.6, z).multiplyScalar(0.6 + radius * 2);
      p.size = (0.04 + radius * 0.15) * (0.65 + Math.random() * 0.7);
      p.life = 0.21 + radius * 0.25 + Math.random() * 0.12;
    }
  }

  update(dt: number) {
    this.mesh.count = 0;
    for (const p of this.particles) {
      if (p.life <= 0) continue;
      p.life -= dt;
      p.velocity.y -= 6 * dt;
      p.position.addScaledVector(p.velocity, dt);
      this.cube.position.copy(p.position);
      this.cube.rotation.set(p.life * 9, p.position.x * 5, p.life * 6);
      this.cube.scale.setScalar(p.size * smooth(p.life / 0.17));
      this.cube.updateMatrix();
      this.mesh.setMatrixAt(this.mesh.count++, this.cube.matrix);
    }
    if (this.mesh.count) this.mesh.instanceMatrix.needsUpdate = true;
  }
}

function wispPosition(out: T.Vector3, progress: number, crown: number) {
  const u = smooth(progress);
  const arc = 4 * u * (1 - u);
  return out.set(0.68 * arc, T.MathUtils.lerp(wispStartY, crown, u) + 0.68 * arc, 0.42 * arc);
}

class FoxWisp extends T.Group {
  private amber = false;
  private core = new T.Group();
  private light = new T.PointLight(0xff9d3b, 0, 4);
  private trail = new T.InstancedMesh(
    new T.BoxGeometry(),
    new T.MeshBasicMaterial({ toneMapped: false }),
    56,
  );
  private cube = new T.Object3D();
  private motes = Array.from({ length: this.trail.count }, () => ({
    origin: V(), drift: V(), age: 1,
  }));

  constructor(scene: T.Scene) {
    super();
    this.name = "foxWisp";
    const box = new T.BoxGeometry();
    for (const [size, color, opacity] of [
      [0.135, 0xfff0b8, 1], [0.185, 0xff9d3b, 0.42], [0.24, 0xff9d3b, 0.16],
    ]) {
      const cube = new T.Mesh(box, new T.MeshBasicMaterial({
        color, opacity, transparent: opacity < 1, depthWrite: opacity === 1, toneMapped: false,
      }));
      cube.scale.setScalar(size);
      this.core.add(cube);
    }

    // A small radial halo keeps the glow local without a full-screen bloom pass.
    const pixels = new Uint8Array(64 * 64 * 4);
    for (let i = 0; i < 64 * 64; i++) {
      const r = Math.hypot(i % 64 - 31.5, Math.floor(i / 64) - 31.5) / 32;
      pixels.set([255, 255, 255, 255 * Math.max(0, 1 - r) ** 2], i * 4);
    }
    const map = new T.DataTexture(pixels, 64, 64);
    map.magFilter = map.minFilter = T.LinearFilter;
    map.needsUpdate = true;
    const halo = new T.Sprite(new T.SpriteMaterial({
      map, color: 0xff9d3b, depthWrite: false, blending: T.AdditiveBlending, toneMapped: false,
    }));
    halo.scale.setScalar(0.85);
    this.core.add(halo);
    this.core.visible = false;
    this.add(this.core, this.light);

    this.trail.frustumCulled = false;
    this.trail.instanceMatrix.setUsage(T.DynamicDrawUsage);
    this.equip([]);
    this.trail.count = 0;
    // The trail lives in world space while the light follows the core.
    scene.add(this, this.trail);
  }

  equip(active: Reward[]) {
    this.amber = active.includes(3);
    const colors = (active.includes(1000) ? [0xfbbf24, 0xfff8df, 0xffd65a]
      : active.includes(100) ? [0x20ddcf, 0xe0ffff, 0x6efffc]
      : this.amber ? [0xff7614, 0xffefad, 0xffb428] : [0xff9d3b, 0xfff0b8, 0xffc34d])
      .map(c => new T.Color(c));
    this.light.color.copy(colors[0]);
    this.core.children.forEach((part, i) => {
      (part as T.Mesh<T.BoxGeometry,T.MeshBasicMaterial>).material.color.copy(colors[i === 0 ? 1 : 0]);
    });
    for (let i = 0; i < this.motes.length; i++) this.trail.setColorAt(i, colors[i % colors.length]);
    this.trail.instanceColor!.needsUpdate = true;
  }

  update(previous: number, t: number, dt: number, crown: number) {
    const span = landingAt - flightAt;
    const flying = t >= flightAt && t < landingAt;
    this.core.visible = flying;
    this.light.intensity = 0;
    if (flying) {
      const u = (t - flightAt) / span;
      wispPosition(this.position, u, crown);
      const power = (0.35 + 0.65 * Math.sin(Math.PI * u)) * (this.amber ? 1.7 : 1);
      this.light.intensity = power * (1.8 + 0.16 * Math.sin(31 * u));
      this.core.scale.setScalar(Math.sqrt(power));
      this.core.children[0].rotation.set(4 * u, 3 * u, 0.7);
      this.core.children[1].rotation.set(-3 * u, 0.5, 5 * u);
      this.core.children[2].rotation.set(0.7, 5 * u, -4 * u);
    }

    if (!flying && !this.trail.count && (previous < flightAt || previous >= landingAt))
      return;
    // Sample crossed instants in either direction, even at the 12 FPS game cap.
    this.trail.count = 0;
    const count = this.amber ? this.motes.length : this.motes.length / 2;
    const lifetime = this.amber ? .62 : .35;
    for (let i = 0; i < count; i++) {
      const mote = this.motes[i];
      const u = (i + 0.5) / count;
      const birth = flightAt + span * u;
      if ((previous < birth) !== (t < birth)) {
        wispPosition(mote.origin, u, crown);
        mote.drift.set(Math.random() - 0.5, 0.3 + Math.random() * 0.55, Math.random() - 0.5);
        mote.age = Math.abs(t - birth);
      } else mote.age += dt;
      if (mote.age >= lifetime) continue;
      const life = 1 - mote.age / lifetime;
      this.cube.position.copy(mote.origin).addScaledVector(mote.drift, mote.age);
      this.cube.rotation.set(i, 9 * mote.age, i * 0.7);
      this.cube.scale.setScalar((0.046 + 0.012 * Math.sin(i * 7)) * smooth(life));
      this.cube.updateMatrix();
      this.trail.setMatrixAt(this.trail.count++, this.cube.matrix);
    }
    if (this.trail.count) this.trail.instanceMatrix.needsUpdate = true;
  }
}

export class Grove {
  private renderer: T.WebGLRenderer;
  private scene = new T.Scene();
  private forestSky = true;
  private weather: Weather = "theme";
  private phase: Phase = "night";
  private sun = new T.DirectionalLight(0xffe1af, 2.5);
  private ambient = new T.HemisphereLight(0xfff0d4, 0xa5b8ab, 2.4);
  private rain = new T.InstancedMesh(new T.BoxGeometry(.012,.095,.012),
    new T.MeshBasicMaterial({color:0x80caff, transparent:true, opacity:.7, depthWrite:false}),160);
  private flies = new T.InstancedMesh(new T.BoxGeometry(.022,.022,.022),
    new T.MeshBasicMaterial({color:0xffed84, fog:false}),22);
  private meteor = new T.Mesh(new T.BoxGeometry(.46,.012,.012),new T.MeshBasicMaterial({color:0xe4faff,fog:false}));
  private particle = new T.Matrix4();
  private camera = new T.OrthographicCamera();
  private controls: OrbitControls;
  private full!: Actor;
  private pet!: Actor;
  private player?: PlayerSkinMesh;
  private pendingSkin?: { tex: T.Texture; arms: Arms };
  private environment = new T.Group();
  private editor?: SkinEditor;
  private space = false;
  private focusing = false;
  private drawing = false;
  private festive = true;
  private trees!: T.Object3D;
  private forest!: T.Object3D;
  private fruit!: T.Object3D;
  private ray = new T.Raycaster();
  private cursor = new T.Vector2();
  private screen = new T.Vector2();
  private center = V();
  private hearts: Hearts;
  private sparks: VoxelBurst;
  private foxWisp = new FoxWisp(this.scene);
  private effects = new Celebrations(this.scene);
  private appearance?: FoxCosmetics;
  private active: Reward[] = [];
  private snow: T.Points;
  private snowPos: Float32Array;
  private progress = 0;
  private target = 0;
  private raf = 0;
  private last = 0;
  private ready = false;
  private game = false;
  private minimized = false;
  private pointer = -1;
  private petDrag = false;
  private held?: Actor;
  private contact = V();
  private viewInverse = new T.Quaternion();
  private home = true;
  private parallax = new T.Vector2();
  private orbit = new T.Spherical();
  private origin = new T.Vector2();
  private heartTime = 0;
  constructor(
    private host: HTMLElement,
    private say: (key: "fruit" | "stroke") => void,
  ) {
    this.renderer = new T.WebGLRenderer({
      antialias: true,
      alpha: true,
      powerPreference: "high-performance",
    });
    this.renderer.localClippingEnabled = true;
    this.renderer.setPixelRatio(Math.min(window.devicePixelRatio, 1.5));
    host.append(this.renderer.domElement);
    this.renderer.toneMapping = T.ACESFilmicToneMapping;
    this.renderer.toneMappingExposure = 1.12;
    this.renderer.setClearColor(0x0f261f, 0);
    this.scene.fog = new T.Fog(0x102d24, 6.22, 11.87);
    this.sun.position.set(-3, 6, 4);
    this.rain.visible = this.flies.visible = this.meteor.visible = false;
    this.rain.frustumCulled = this.flies.frustumCulled = false;
    this.meteor.rotation.z = .44;
    this.scene.add(this.ambient, this.sun, this.rain, this.flies, this.meteor);
    const rim = new T.DirectionalLight(0xffa65a, 1.0);
    rim.position.set(3, 3, -3);
    this.scene.add(rim);
    makeGrove(this.environment);
    this.scene.add(this.environment);
    this.camera.near = 0.05;
    this.camera.far = 55;
    const focus = new T.Vector3(0, 1.02, 0);
    this.camera.position.set(1.35, 1.02, 4.8).multiplyScalar(1.17).add(focus);
    this.controls = new OrbitControls(this.camera, this.renderer.domElement);
    this.controls.enabled = false;
    this.controls.target.copy(focus);
    this.controls.enablePan = false;
    this.controls.enableZoom = false;
    this.controls.enableDamping = true;
    this.camera.lookAt(focus);
    this.hearts = new Hearts(this.scene);
    this.sparks = new VoxelBurst(this.scene);
    this.snowPos = new Float32Array(160 * 3);
    const rand = seeded();
    for (let i = 0; i < this.snowPos.length; i += 3) {
      this.snowPos[i] = rand() * 7 - 3.5;
      this.snowPos[i + 1] = rand() * 5;
      this.snowPos[i + 2] = rand() * 6 - 3;
    }
    const geo = new T.BufferGeometry();
    geo.setAttribute(
      "position",
      new T.BufferAttribute(this.snowPos, 3).setUsage(T.DynamicDrawUsage),
    );
    this.snow = new T.Points(
      geo,
      new T.PointsMaterial({
        size: 2.5,
        opacity: 0.66,
        transparent: true,
        depthWrite: false,
        color: 0xfff6df,
      }),
    );
    this.scene.add(this.snow);
    let resizeFrame = 0;
    const resize = () => {
      if (!resizeFrame) resizeFrame = requestAnimationFrame(() => {
        resizeFrame = 0;
        this.renderer.setPixelRatio(Math.min(window.devicePixelRatio, 1.5));
        this.resize();
      });
    };
    new ResizeObserver(resize).observe(host);
    window.addEventListener("resize", resize);
    this.resize();
    this.bindPointer();
    window.addEventListener(
      "pointermove",
      (e) => {
        const bounds = this.host.getBoundingClientRect();
        this.cursor.set(
          this.horizontal((e.clientX - bounds.left) / bounds.width),
          clamp(1 - ((e.clientY - bounds.top) / bounds.height) * 2, -1, 1),
        );
      },
      { passive: true },
    );
    document.addEventListener("visibilitychange", () => this.schedule());
  }
  async init() {
    const loader = new GLTFLoader();
    const [m, p] = await Promise.all([
      loader.loadAsync("/models/mascot-final.glb"),
      loader.loadAsync("/models/fox-pet.glb"),
    ]);
    this.full = new Actor(m, "Head");
    this.pet = new Actor(p, "Pet_Head");
    this.appearance = new FoxCosmetics(this.full, this.pet);
    this.pet.root.visible = false;
    for (const key of ["Pet_Root", "Pet_Tail"])
      if (!p.scene.getObjectByName(key)) throw Error("missing " + key);
    this.trees = m.scene.getObjectByName("outfit_default")!;
    this.forest = m.scene.getObjectByName("outfit_forest")!;
    const source = m.scene.getObjectByName("tangerines")!;
    this.fruit = new T.Group();
    this.fruit.name = "tangerines";
    m.scene.updateMatrixWorld(true);
    source.traverse((o) => {
      if (o instanceof T.Mesh) {
        const fruit = new T.Mesh(o.geometry, o.material);
        fruit.name = o.name;
        fruit.applyMatrix4(o.matrixWorld);
        this.fruit.add(fruit);
      }
    });
    source.visible = false;
    this.scene.add(this.full.root, this.fruit);
    this.forest.visible = false;
    this.ready = true;
    this.theme(this.festive);
    this.schedule();
  }
  private anchor = .73;
  private destination = .73;
  private sceneZoom = 1;

  private horizontal(x: number) {
    const delta = x - this.anchor;
    return clamp(delta / (delta < 0 ? this.anchor : 1 - this.anchor), -1, 1);
  }

  private catalog = false;
  layout(home: boolean, edit: boolean, catalog = this.catalog) {
    this.catalog = catalog;
    this.home = home;
    const wideHome = home && this.host.clientWidth >= 1366;
    const fan = this.active.includes(1000) || this.petCoat === 1000 || this.effects.show === 1000 || this.effects.show === "preview";
    this.destination = wideHome ? .66 : home && fan ? .755 : home || edit || this.catalog ? .73 : .815;
    this.sceneZoom = wideHome ? 1.11 : 1;
  }

  // Shift the projection so orbit, zoom and pixel picking share the same pivot.
  private frameView(w: number, h: number) {
    this.camera.setViewOffset(w, h, (.5 - this.anchor) * w, .035 * h, w, h);
  }

  private editorZoom() {
    return Math.min(2.1, this.camera.top / 2.1, this.camera.right / 0.84);
  }

  private resize() {
    const w = this.host.clientWidth,
      h = this.host.clientHeight;
    if (!w || !h) return;
    if (this.home) this.layout(true, false);
    if (!this.camera.view) {
      this.anchor = this.destination;
      this.camera.zoom = this.sceneZoom;
    }
    const relativeZoom = this.camera.zoom / this.editorZoom();
    // Orthographic framing depends on the frustum, not the orbit radius.
    const half = Math.max(2.38, (3.65 * h) / w);
    this.camera.left = (-half * w) / h;
    this.camera.right = -this.camera.left;
    this.camera.top = half;
    this.camera.bottom = -half;
    if (this.editor && !this.focusing) {
      this.camera.zoom = clamp(relativeZoom * this.editorZoom(), this.controls.minZoom, this.controls.maxZoom);
    }
    this.frameView(w, h);
    this.updateSky(w, h);
    this.renderer.setSize(w, h, false);
  }
  private updateSky(w: number, h: number) {
    if (this.scene.background instanceof T.Texture) this.scene.background.dispose();
    const overcast = ["rain","cloudy","snow"].includes(this.weather);
    this.scene.background = this.effects.night && w && h ? nightSky(w, h, seeded(), "night", false)
      : this.forestSky && w && h ? nightSky(w, h, seeded(), this.phase, overcast) : null;
  }
  background(forest: boolean, dimming: number) {
    // The original forest already includes the baseline shading.
    this.scene.backgroundIntensity = ((100 - dimming) / 80) ** 2.2;
    if (forest === this.forestSky) return;
    this.forestSky = forest;
    this.updateSky(this.host.clientWidth, this.host.clientHeight);
  }
  edit(editor?: SkinEditor) {
    if (this.editor === editor) return;
    if (this.effects.show) this.celebrate();
    this.releasePet();
    this.editor?.end();
    this.editor = editor;
    this.fruit.visible = this.festive && !editor;
    this.drawing = this.space = false;
    this.pointer = -1;
    this.parallax.set(0, 0);
    this.controls.enabled = !!editor;
    this.controls.enableZoom = !!editor;
    this.controls.minZoom = 0.8;
    this.controls.maxZoom = 5;
    this.controls.mouseButtons.RIGHT = editor ? T.MOUSE.ROTATE : T.MOUSE.PAN;
    this.controls.minAzimuthAngle = -Infinity;
    this.controls.maxAzimuthAngle = Infinity;
    this.controls.minPolarAngle = 0;
    this.controls.maxPolarAngle = Math.PI;
    this.host.classList.toggle("editing", !!editor);
    this.focusing = true;
    this.player?.show(new Set(), true);
    this.petDrag = false;
  }

  focus() {
    this.focusing = true;
  }

  private focusStep(dt: number) {
    const cam = this.camera, controls = this.controls;
    const step = 1 - Math.exp(-9 * dt);
    const angle = this.orbit.setFromVector3(this.contact.copy(cam.position).sub(controls.target));
    const zoom = this.editor ? this.editorZoom() : this.sceneZoom;
    const theta = this.editor ? 0 : 0.274;
    const phi = this.editor ? 1.52 : 1.37;
    angle.theta += (theta - angle.theta) * step;
    angle.phi += (phi - angle.phi) * step;
    controls.target.lerp(this.center.set(0, this.editor ? 1.14 : 1.02, 0), step);
    cam.position.setFromSpherical(angle).add(controls.target);
    cam.zoom += (zoom - cam.zoom) * step;
    cam.updateProjectionMatrix();
    const remaining = Math.abs(angle.theta - theta) + Math.abs(angle.phi - phi)
      + Math.abs(cam.zoom - zoom) + controls.target.distanceTo(this.center);
    if (remaining < 0.002) this.focusing = false;
  }

  private cameraStep(dt: number) {
    if (this.focusing) this.focusStep(dt);
    else if (!this.editor && this.camera.zoom !== this.sceneZoom) {
      this.camera.zoom = T.MathUtils.damp(this.camera.zoom, this.sceneZoom, 8, dt);
      if (Math.abs(this.camera.zoom - this.sceneZoom) < .0001) this.camera.zoom = this.sceneZoom;
      this.camera.updateProjectionMatrix();
    }
    if (this.editor) {
      this.controls.update();
      return;
    }
    if (!this.focusing) {
      const factor = this.home ? T.MathUtils.degToRad(1.8) : 0;
      this.parallax.x = T.MathUtils.damp(this.parallax.x, this.cursor.x * factor, 6, dt);
      this.parallax.y = T.MathUtils.damp(this.parallax.y, this.cursor.y * factor, 6, dt);
      this.orbit.set(this.camera.position.distanceTo(this.controls.target),
        1.37 - this.parallax.y, 0.274 + this.parallax.x);
      this.camera.position.setFromSpherical(this.orbit).add(this.controls.target);
    }
    this.camera.lookAt(this.controls.target);
  }

  skin(tex: T.Texture | null, arms: Arms, initial = false, switchAccount = false) {
    this.releasePet();
    this.pendingSkin = undefined;
    if (switchAccount && tex && this.player && this.progress > 0) {
      this.pendingSkin = { tex, arms };
      this.target = 0;
      return;
    }
    if (!tex) {
      this.target = 0;
      if (initial) this.progress = 0;
      return;
    }
    const old = this.player;
    if (old) {
      old.head.remove(this.pet.root);
      this.scene.remove(old);
      old.dispose();
    }
    this.player = new PlayerSkinMesh(tex, arms);
    this.scene.add(this.player);
    this.player.head.add(this.pet.root);
    this.pet.root.position.set(0, 0.5, 0);
    this.target = 1;
    if (initial) {
      this.progress = 1;
      this.pet.idlePose();
    }
    this.player.visible = this.progress * duration > flightAt;
    this.schedule();
  }
  theme(on: boolean) {
    this.festive = on;
    this.snow.visible = this.weather === "snow" || (this.weather === "theme" && on);
    if (this.fruit) this.fruit.visible = on && !this.editor;
  }
  atmosphere(weather: Weather, phase: Phase) {
    if (weather === this.weather && phase === this.phase) return;
    this.weather = weather;
    this.phase = phase;
    this.theme(this.festive);
    this.rain.visible = weather === "rain";
    this.flies.visible = phase === "night" && weather === "clear";
    const cloudy = weather === "rain" || weather === "cloudy" || weather === "snow";
    const day = phase === "day", night = phase === "night";
    this.scene.fog = weather === "cloudy" ? new T.Fog(night ? 0x334557 : 0x94aeb4, 4.7, 9.3)
      : new T.Fog(day ? 0x95baba : 0x102d24, 6.22, 11.87);
    this.sun.color.set(cloudy ? 0xa6c4e6 : day ? 0xffefba : night ? 0xffe1af : 0xff9c68);
    this.sun.intensity = cloudy ? .85 : day ? 3.6 : 2.5;
    this.sun.position.set(phase === "dawn" ? 4 : -3, day || night ? 6 : 2, 4);
    this.ambient.color.set(cloudy ? 0xb7d1e1 : 0xfff0d4);
    this.ambient.intensity = cloudy && night ? 1.65 : 2.4;
    this.updateSky(this.host.clientWidth,this.host.clientHeight);
  }
  private foxCoat: Coat = 0;
  private petCoat?: Coat;
  private coatTime = 0;
  private nextCoat = false;
  private coatLook = new T.Vector2();
  cosmetics(active: Reward[], foxCoat: Coat, petCoat?: Coat, animate = false) {
    this.foxCoat = foxCoat;
    this.petCoat = petCoat;
    this.active = active;
    if (animate && this.ready && !this.effects.show && (this.progress === 0 || this.progress === 1)) {
      if (this.coatTime > 0) this.nextCoat = true;
      else this.startReveal();
    } else this.celebrate();
  }

  celebrate(show?: Anniversary | "preview") {
    this.coatTime = 0;
    this.nextCoat = false;
    const night = this.effects.night;
    this.effects.start(show);
    this.layout(this.home, !!this.editor);
    this.applyCoat(show);
    if (night !== this.effects.night) this.updateSky(this.host.clientWidth, this.host.clientHeight);
  }

  private applyCoat(show?: Anniversary | "preview") {
    const active: Reward[] = show === "preview" || show === 1000
      ? [...this.active.filter(d => d < 100), 1000] : this.active;
    this.appearance?.apply(active, show === "preview" || show === 1000 ? 1000 : this.petCoat, false, this.foxCoat);
    this.effects.equip(active, this.petCoat);
    this.foxWisp.equip(active);
  }

  private startReveal() {
    this.nextCoat = false;
    this.coatTime = revealDuration;
    this.layout(this.home, !!this.editor);
    this.appearance?.apply(this.active, this.petCoat, true, this.foxCoat);
    this.effects.equip(this.active, this.petCoat);
    this.foxWisp.equip(this.active);
  }

  private changeCoat(dt: number) {
    // Finish the current edge quickly if a new choice is waiting.
    this.coatTime = Math.max(0, this.coatTime - dt * (this.nextCoat ? 7 : 1));
    const t = 1 - this.coatTime / revealDuration;
    this.appearance?.revealStep(t);
    if (this.coatTime === 0 && this.nextCoat) this.startReveal();
    // Notice the glow, glance between paws, then follow it up to the ears.
    const turn = smooth((t - .36) / .105);
    const up = smooth((t - .66) / .12);
    const glance = smooth(t / .085) * smooth((1 - t) / .14);
    const across = -.63 * smooth((t - .09) / .09) + 1.23 * turn - .69 * up;
    const height = -.96 + .29 * smooth((t - .14) / .1) + 1.22 * up - .48 * smooth((t - .81) / .09);
    return this.coatLook.set(across, height).lerp(this.cursor, 1 - glance);
  }

  mood(m: Mood) {
    if (this.ready) {
      this.releasePet();
      this.full.play(m);
      this.pet.play(m);
    }
  }
  limitGameFps(on: boolean) {
    this.game = on;
    this.schedule();
  }
  pauseMinimized(on: boolean) {
    this.minimized = on;
    this.schedule();
  }
  private schedule() {
    const pause = this.minimized || document.hidden || !this.ready;
    if (pause) {
      cancelAnimationFrame(this.raf);
      this.raf = 0;
      this.last = 0;
      return;
    }
    if (!this.raf) this.raf = requestAnimationFrame(this.frame);
  }
  private transform(dt: number) {
    if (this.effects.show) {
      if (this.player) this.player.visible = false;
      this.pet.root.visible = this.forest.visible = false;
      this.full.root.visible = this.trees.visible = true;
      this.full.root.scale.setScalar(1);
      this.full.root.position.y = this.effects.jump;
      this.foxWisp.update(0, 0, dt, 0);
      return;
    }
    // One reversible timeline. Only crossing a boundary triggers a burst.
    const previous = this.progress * duration;
    const step = dt / duration;
    this.progress = this.target
      ? Math.min(1, this.progress + step)
      : Math.max(0, this.progress - step);
    const t = this.progress * duration;
    const player = this.player;
    const crown = (player?.head.position.y ?? 1.5) + 0.5;
    const forest = t >= sweaterAt;
    const landed = t >= landingAt;
    if ((t >= flightAt) !== (previous >= flightAt))
      this.sparks.emit(this.center.set(0, wispStartY, 0), 28, 0.24);
    if (landed !== (previous >= landingAt)) {
      if (landed) this.pet.idlePose();
      this.sparks.emit(this.center.set(0, crown, 0), 14, 0.21);
    }
    this.foxWisp.update(previous, t, dt, crown);

    // Shrink around the torso rather than pulling the fox down to its feet.
    const prep = clamp(t / flightAt, 0, 1);
    const fold = smooth((prep - 0.23) / 0.77);
    const crouch = Math.sin(Math.PI * smooth(prep / 0.35));
    const scale = 1 - 0.95 * fold;
    this.trees.visible = !forest;
    this.forest.visible = forest;
    this.full.root.visible = t < flightAt;
    this.full.root.position.y = (1 - scale) * wispStartY + 0.19 * Math.sin(Math.PI * fold);
    const width = scale + 0.035 * crouch;
    this.full.root.scale.set(width, scale - 0.085 * crouch, width);

    if (!player) return;
    if (t === 0 && !this.target) {
      this.pet.root.visible = false;
      player.head.remove(this.pet.root);
      this.scene.remove(player);
      player.dispose();
      this.player = undefined;
      if (this.pendingSkin) this.skin(this.pendingSkin.tex, this.pendingSkin.arms);
      return;
    }

    // Rise through the ground, settling before the wisp reaches the crown.
    const flight = clamp((t - flightAt) / (landingAt - flightAt), 0, 1);
    const rise = smooth(flight / 0.82);
    const bounce = Math.sin(Math.PI * smooth((flight - 0.68) / 0.32));
    player.visible = t > flightAt;
    player.position.y = -1.72 * (1 - rise) + 0.045 * bounce;
    player.scale.setScalar(0.85 + 0.15 * smooth(flight));
    if (this.editor) player.show(this.editor.hidden, this.editor.visible);

    const land = clamp((t - landingAt) / (duration - landingAt), 0, 1);
    const impact = Math.sin(Math.PI * smooth(land / 0.64));
    const rebound = Math.sin(Math.PI * smooth((land - 0.4) / 0.6));
    this.pet.root.visible = landed &&
      (!this.editor || (this.editor.pet && !this.editor.hidden.has("head")));
    this.pet.root.position.y = 0.5 + 0.06 * (1 - smooth(land / 0.32)) + 0.025 * rebound;
    this.pet.root.scale.set(1, 1 - 0.10 * impact, 1);
  }

  private frame = (now: number) => {
    if (this.game && this.last && now - this.last < 1000 / 12 - 1) {
      this.raf = requestAnimationFrame(this.frame);
      return;
    }
    const dt = this.last ? Math.min(0.1, (now - this.last) / 1000) : 0;
    this.last = now;
    if (this.anchor !== this.destination) {
      this.anchor = T.MathUtils.damp(this.anchor, this.destination, 8, dt);
      if (Math.abs(this.anchor - this.destination) < .0001) this.anchor = this.destination;
      const { fullWidth, fullHeight } = this.camera.view!;
      this.frameView(fullWidth, fullHeight);
    }
    this.cameraStep(dt);
    if (this.effects.update(dt, !!this.editor)) this.celebrate();
    this.transform(dt);
    const gaze = this.coatTime > 0 ? this.changeCoat(dt) : this.cursor;
    const inspect = this.coatTime > 0 ? 1 - this.coatTime / revealDuration : 0;
    if (this.full.root.visible) this.full.update(dt, gaze, inspect);
    if (this.pet.root.visible && this.player?.visible)
      this.pet.update(dt, gaze, inspect);
    this.appearance?.update(now / 1000, dt, this.trees.visible);
    const fox = this.full.root.visible ? this.full : this.pet;
    this.effects.follow(dt, !this.editor && fox.root.visible ? fox.head : undefined, fox === this.pet);
    if (this.snow.visible || this.rain.visible) {
      for (let i = 0; i < this.snowPos.length; i += 3) {
        this.snowPos[i + 1] -= dt * (this.rain.visible ? 3.9 + .25*(i%7) : 0.21 + 0.025 * (i % 7));
        if (this.snowPos[i + 1] < -0.3) this.snowPos[i + 1] = 4.8;
        if (this.rain.visible) this.rain.setMatrixAt(i/3, this.particle.makeTranslation(
          this.snowPos[i],this.snowPos[i+1],this.snowPos[i+2]));
      }
      if (this.rain.visible) this.rain.instanceMatrix.needsUpdate = true;
      else this.snow.geometry.attributes.position.needsUpdate = true;
    }
    const t = now / 1000, streak = t % 29;
    this.meteor.visible = this.forestSky && this.flies.visible && streak < .85;
    if (this.meteor.visible) this.meteor.position.set(.6 - streak*3, 3.35 - streak*1.4, -2);
    if (this.flies.visible) {
      for (let i=0;i<this.flies.count;i++) {
        const s = .65 + .45*Math.sin(t*2+i*3.7);
        this.particle.makeScale(s,s,s).setPosition(2.3*Math.sin(i*4+t*.21),
          1+.62*Math.sin(i*7+t*.63),1.65*Math.cos(i*3.2+t*.29));
        this.flies.setMatrixAt(i,this.particle);
      }
      this.flies.instanceMatrix.needsUpdate = true;
    }
    this.hearts.update(dt);
    this.sparks.update(dt);
    // Keep the trees behind the model and expose the soles from below.
    this.environment.rotation.y = this.editor ? this.controls.getAzimuthalAngle() : 0;
    this.environment.visible = this.camera.position.y > 0.15;
    this.renderer.render(this.scene, this.camera);
    this.raf = requestAnimationFrame(this.frame);
  };
  private aim(e: PointerEvent, x = e.clientX, y = e.clientY) {
    const r = this.host.getBoundingClientRect();
    this.screen.set(
      (2 * (x - r.left)) / r.width - 1,
      1 - (2 * (y - r.top)) / r.height,
    );
    this.ray.setFromCamera(this.screen, this.camera);
  }
  private touchHead() {
    if (!this.ready || (this.progress > 0 && this.progress < 1)) return false;
    const mini = !this.effects.show && this.progress === 1,
      actor = mini ? this.pet : this.full;
    actor.head.getWorldPosition(this.center);
    this.center.y += mini ? 0.03 : 0.24;
    this.ray.ray.closestPointToPoint(this.center, this.contact);
    this.contact.sub(this.center).applyQuaternion(this.viewInverse.copy(this.camera.quaternion).invert());
    // Extend the hit area above the forehead to include the upright ears.
    const radius = mini ? .2 : .32;
    const dy = this.contact.y - clamp(this.contact.y, 0, mini ? .09 : .32);
    if (this.contact.x ** 2 + dy ** 2 > radius ** 2) return false;
    actor.pet(clamp(this.contact.x / radius, -1, 1), clamp(this.contact.y / radius, -1, 1));
    this.held = actor;
    return true;
  }
  get petting() { return !!this.held; }

  private releasePet() {
    this.held?.release();
    this.held = undefined;
  }
  private stroke(e: PointerEvent) {
    if (!this.editor || this.editor.locked || !this.player || this.progress < 1) return;
    const dx = e.clientX - this.origin.x, dy = e.clientY - this.origin.y;
    const steps = Math.max(1, Math.ceil(Math.hypot(dx, dy) / 2));
    for (let i = 1; i <= steps; i++) {
      this.aim(e, this.origin.x + dx * i / steps, this.origin.y + dy * i / steps);
      const hit = this.player.pixel(this.ray, this.editor.outer);
      if (hit) this.editor.paint(hit, e.altKey);
    }
    this.origin.set(e.clientX, e.clientY);
  }

  private bindPointer() {
    const el = this.renderer.domElement;
    window.addEventListener("keydown", (e) => {
      if (!this.editor || e.code !== "Space" || e.target instanceof HTMLInputElement) return;
      e.preventDefault();
      this.space = true;
    });
    window.addEventListener("keyup", e => { if (e.code === "Space") this.space = false; });
    window.addEventListener("blur", () => {
      this.space = false;
      this.releasePet();
      this.pointer = -1;
      this.petDrag = false;
      this.cursor.set(0, 0);
      if (this.drawing) {
        this.editor?.end();
        this.drawing = false;
        this.pointer = -1;
      }
    });
    el.addEventListener("wheel", () => { if (this.editor) this.focusing = false; }, true);
    el.addEventListener(
      "pointerdown",
      (e) => {
        if (this.editor) {
          this.focusing = false;
          if (e.button !== 0 || this.space || this.pointer !== -1) return;
          e.stopImmediatePropagation();
          if (document.activeElement instanceof HTMLInputElement) document.activeElement.blur();
          e.preventDefault();
          this.pointer = e.pointerId;
          this.drawing = true;
          el.setPointerCapture(e.pointerId);
          this.origin.set(e.clientX, e.clientY);
          this.editor.begin();
          this.stroke(e);
          return;
        }
        if (e.button !== 0 || this.pointer !== -1) return;
        this.aim(e);
        this.origin.set(e.clientX, e.clientY);
        this.pointer = e.pointerId;
        el.setPointerCapture(e.pointerId);
        this.petDrag = this.touchHead();
        if (this.petDrag) {
          this.heartTime = performance.now();
          this.hearts.emit(this.center, 2);
          this.say("stroke");
        }
      },
      true,
    );
    el.addEventListener("pointermove", (e) => {
      if (this.editor) {
        if (this.drawing && this.pointer === e.pointerId && (e.buttons & 1)) this.stroke(e);
        return;
      }
      if (e.pointerId !== this.pointer || !this.petDrag) return;
      this.aim(e);
      if (!(e.buttons & 1) || !this.touchHead()) {
        this.releasePet();
        return;
      }
      if (
        Math.hypot(e.clientX - this.origin.x, e.clientY - this.origin.y) > 4 &&
        performance.now() - this.heartTime > 170
      ) {
        this.heartTime = performance.now();
        this.hearts.emit(this.center, 2);
        this.origin.set(e.clientX, e.clientY);
      }
    });
    const finish = (e: PointerEvent) => {
      if (e.pointerId !== this.pointer) return;
      if (this.drawing) {
        if (e.type === "pointerup") this.stroke(e);
        this.drawing = false;
        this.pointer = -1;
        this.editor?.end();
        return;
      }
      if (
        e.type === "pointerup" &&
        !this.petDrag &&
        this.fruit?.visible &&
        Math.hypot(e.clientX - this.origin.x, e.clientY - this.origin.y) < 5
      ) {
        this.aim(e);
        if (this.ray.intersectObjects(this.fruit.children, false).length) {
          this.mood("happy");
          this.say("fruit");
        }
      }
      this.pointer = -1;
      this.releasePet();
      this.petDrag = false;
    };
    for (const name of [
      "pointerup",
      "pointercancel",
      "lostpointercapture",
    ] as const)
      el.addEventListener(name, finish, true);
    window.addEventListener("pointerout", e => {
      if (!e.relatedTarget) { this.cursor.set(0, 0); this.releasePet(); }
    });
  }
}
