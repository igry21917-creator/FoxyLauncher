import * as T from "three";
import type { GLTF } from "three/addons/loaders/GLTFLoader.js";

export type Mood = "idle" | "happy" | "sad";

// Exact critically damped step, including at the launcher's 12 FPS limit.
class Spring {
  value = 0;
  velocity = 0;

  step(target: number, dt: number, speed: number) {
    const decay = Math.exp(-speed * dt);
    const delta = this.value - target;
    const impulse = (this.velocity + speed * delta) * dt;
    this.velocity = (this.velocity - speed * impulse) * decay;
    this.value = target + (delta + impulse) * decay;
    return this.value;
  }
}

// The cub's paws are rigidly bound to Pet_Root. Cache the head vertices in
// Pet_Head space once, including the muzzle which extends beyond the paws.
class PawClearance {
  private points: T.Vector3[] = [];
  private top = -Infinity;
  private transform = new T.Matrix4();
  private inverse = new T.Matrix3();
  private delta = new T.Vector3();

  constructor(root: T.Group, head: T.Object3D) {
    const unique = new Map<string, T.Vector3>();
    root.traverse(mesh => {
      if (!(mesh instanceof T.SkinnedMesh)) return;
      const { position, skinIndex } = mesh.geometry.attributes;
      const { bones, boneInverses } = mesh.skeleton;
      for (let i = 0; i < position.count; i++) {
        const index = skinIndex.getX(i);
        const bone = bones[index];
        if (bone !== head && bone.name !== "Pet_Root") continue;
        const point = new T.Vector3().fromBufferAttribute(position, i)
          .applyMatrix4(mesh.bindMatrix).applyMatrix4(boneInverses[index]);
        if (bone === head) unique.set(point.toArray().join(","), point);
        else this.top = Math.max(this.top, point.y);
      }
    });
    this.points = [...unique.values()];
  }

  apply(body: T.Object3D, head: T.Object3D) {
    body.updateMatrix();
    head.updateMatrix();
    const m = this.transform.multiplyMatrices(body.matrix, head.matrix).elements;
    let bottom = Infinity;
    for (const p of this.points)
      bottom = Math.min(bottom, m[1] * p.x + m[5] * p.y + m[9] * p.z + m[13]);
    const lift = this.top + 0.001 - bottom;
    if (lift > 0) {
      this.inverse.setFromMatrix4(body.matrix).invert();
      head.position.add(this.delta.set(0, lift, 0).applyMatrix3(this.inverse));
    }
  }
}

const downLimit = T.MathUtils.degToRad(5.5);

function pulse(t: number, start: number, peak: number, end: number) {
  return T.MathUtils.smoothstep(t, start, peak) * (1 - T.MathUtils.smoothstep(t, peak, end));
}
const petLimit = T.MathUtils.degToRad(12);

export class Actor {
  readonly root: T.Group;
  readonly head: T.Object3D;
  private body: T.Object3D;
  private arms: T.Object3D[];
  private clearance?: PawClearance;
  private headPosition: T.Vector3;
  private held = false;
  private left: T.Object3D;
  private right: T.Object3D;
  private bones: { node: T.Object3D; base: T.Quaternion }[];
  private blink?: { weights: number[]; index: number; base: number };
  private mixer: T.AnimationMixer;
  private actions = new Map<string, T.AnimationAction>();
  private current: Mood = "idle";
  private remaining = 0;
  private resume?: { action: T.AnimationAction; from: number; elapsed: number; duration: number };
  private gaze = new T.Vector2();
  private touch = new T.Vector2();
  private pressure = new Spring();
  private earFold = new Spring();
  private earTurn = new Spring();
  private headBind = new T.Quaternion();
  private tiltX = new Spring();
  private tiltY = new Spring();
  private parent = new T.Quaternion();
  private rotation = new T.Quaternion();
  private angles = new T.Euler();
  private wait = 5 + Math.random() * 3;
  private gesture = 0;
  private earGesture = false;
  private side = 1;

  constructor(g: GLTF, name: "Head" | "Pet_Head") {
    this.root = g.scene;
    const bone = (key: string) => {
      const node = g.scene.getObjectByName(key);
      if (!(node instanceof T.Bone)) throw Error("missing bone " + key);
      return node;
    };
    const mini = name === "Pet_Head";
    this.head = bone(name);
    this.head.getWorldQuaternion(this.headBind);
    this.headPosition = this.head.position.clone();
    this.body = bone(mini ? "Pet_Body" : "Spine");
    this.left = bone(mini ? "Pet_Ear_L" : "Ear_L");
    this.right = bone(mini ? "Pet_Ear_R" : "Ear_R");
    this.arms = mini ? [] : [bone("Arm_R"), bone("Arm_L")];
    this.bones = [this.body, this.head, this.left, this.right, ...this.arms].map(node => ({node, base: node.quaternion.clone()}));
    if (mini) {
      this.clearance = new PawClearance(g.scene, this.head);
      const solid = g.scene.getObjectByName("FoxPet_solid") as T.Mesh;
      const index = solid?.morphTargetDictionary?.Pet_Blink;
      if (index === undefined || !solid.morphTargetInfluences) throw Error("missing Pet_Blink");
      // The exported blink translates both edges. Keep the lower lid in place.
      const blink = solid.geometry.morphAttributes.position![index];
      const position = solid.geometry.attributes.position;
      for (let i = 0; i < blink.count; i++) {
        if (blink.getY(i) < 0 && position.getY(i) < .15) blink.setY(i, 0);
      }
      this.blink = { weights: solid.morphTargetInfluences, index, base: 0 };
    }
    this.mixer = new T.AnimationMixer(g.scene);
    for (const clip of g.animations) this.actions.set(clip.name, this.mixer.clipAction(clip));
    for (const key of ["idle", "pet", "happy", "sad"])
      if (!this.actions.has(key)) throw Error("missing clip " + key);
    this.idlePose();
    this.root.traverse(o => {
      if (o instanceof T.SkinnedMesh) o.frustumCulled = false;
    });
  }

  private restore() {
    this.head.position.copy(this.headPosition);
    for (const {node, base} of this.bones) node.quaternion.copy(base);
    if (this.blink) this.blink.weights[this.blink.index] = this.blink.base;
  }

  private capture() {
    this.headPosition.copy(this.head.position);
    for (const {node, base} of this.bones) base.copy(node.quaternion);
    if (this.blink) this.blink.base = this.blink.weights[this.blink.index];
  }

  idlePose() {
    this.restore();
    this.mixer.stopAllAction();
    this.current = "idle";
    this.resume = undefined;
    this.remaining = 0;
    this.held = false;
    this.touch.set(0, 0);
    for (const spring of [this.pressure, this.earFold, this.tiltX, this.tiltY]) spring.value = spring.velocity = 0;
    this.earTurn.value = this.gaze.x * T.MathUtils.degToRad(48);
    this.earTurn.velocity = 0;
    this.actions.get("idle")!.reset().setEffectiveWeight(1).play();
    this.mixer.update(0.01);
    this.capture();
    this.root.updateMatrixWorld(true);
  }

  play(m: Mood) {
    if (this.current === m) return;
    const previous = this.actions.get(this.current)!;
    const next = this.actions.get(m)!;
    const duration = 0.18;
    previous.setEffectiveWeight(previous.getEffectiveWeight()).fadeOut(duration);
    // A new mood can reverse a fade before it is finished.
    const from = next.isRunning() ? next.getEffectiveWeight() : 0;
    this.resume = undefined;
    if (from > 0) {
      next.setEffectiveWeight(from);
      this.resume = { action: next, from, elapsed: 0, duration };
    } else {
      next.reset().setEffectiveWeight(1).play().fadeIn(duration);
      // Resolve the initial zero weight even if pointerup arrives before the next frame.
      this.mixer.update(0);
    }
    this.current = m;
    this.remaining = m === "happy" || m === "sad" ? next.getClip().duration : 0;
  }

  pet(x: number, y: number) {
    this.held = true;
    this.touch.set(x, y).clampLength(0, 1);
    this.play("idle");
  }

  get petPressure() { return this.pressure.value; }

  release() {
    this.held = false;
    // Drop drag momentum so a fast swipe cannot carry the head past neutral.
    this.pressure.velocity = this.tiltX.velocity = this.tiltY.velocity = 0;
  }

  // Pet_Head is almost horizontal in its bind pose. Apply offsets in world axes.
  private rotate(node: T.Object3D, pitch: number, yaw: number, roll: number) {
    node.parent!.getWorldQuaternion(this.parent);
    this.rotation.setFromEuler(this.angles.set(pitch, yaw, roll, "YXZ"));
    this.rotation.multiply(this.parent).premultiply(this.parent.invert());
    node.quaternion.premultiply(this.rotation);
  }

  update(dt: number, cursor: T.Vector2, inspect = 0) {
    this.restore();
    if (this.resume) {
      const r = this.resume;
      r.elapsed += dt;
      const t = Math.min(1, r.elapsed / r.duration);
      r.action.setEffectiveWeight(r.from + (1 - r.from) * t);
      if (t === 1) this.resume = undefined;
    }
    this.mixer.update(dt);
    this.capture();
    if (this.remaining > 0 && (this.remaining -= dt) <= 0) this.play("idle");

    const speed = this.held ? 16 : 12;
    const pressure = this.pressure.step(this.held ? 1 : 0, dt, speed);
    const x = this.tiltX.step(this.held ? this.touch.x : 0, dt, speed);
    const y = this.tiltY.step(this.held ? this.touch.y : 0, dt, speed);
    this.gaze.lerp(cursor, 1 - Math.exp(-12 * dt));
    const yaw = this.gaze.x * T.MathUtils.degToRad(48) * (1 - pressure);
    const pitch = -this.gaze.y * T.MathUtils.degToRad(28) * (1 - pressure);

    if (!inspect && this.current === "idle" && pressure < 0.01 && (this.wait -= dt) <= 0) {
      this.wait = 5 + Math.random() * 3;
      this.earGesture = Math.random() < 0.5;
      this.gesture = this.earGesture ? 0.38 : 1.25;
      this.side = Math.random() < 0.5 ? -1 : 1;
    }
    const wave = this.gesture > 0 ? Math.sin(Math.PI * this.gesture / (this.earGesture ? 0.38 : 1.25)) ** 2 : 0;
    this.gesture = Math.max(0, this.gesture - dt);
    const curious = this.earGesture ? 0 : this.side * wave * 0.115 * (1 - pressure);
    const mini = !!this.clearance;
    const roll = x * .12, lean = -y * 0.22;
    const follow = mini ? 0.35 : 0.35 / 3;
    // Pet_Body is the parent of Pet_Head: don't compound downward pitch.
    const bodyPitch = pitch * 0.25 + lean * follow;
    const headPitch = pitch + (mini ? lean : -y * petLimit);
    const side = Math.tanh(2.3 * x);
    const headRoll = side * (mini ? .10 : .12);
    let shift = 0, tilt = 0, perk = 0;
    if (inspect > 0) {
      const free = 1 - pressure;
      const spread = pulse(inspect, .67, .78, .93) * free;
      perk = pulse(inspect, .76, .8, .88) * free;
      // The gaze leads each paw. Lift quickly, settle, then tip the head for a closer look.
      for (let i = 0; i < 2; i++) {
        const direction = i === 0 ? -1 : 1;
        const phase = inspect - i * .27;
        const lift = T.MathUtils.smoothstep(phase, .12, .23) * (1 - T.MathUtils.smoothstep(phase, .34, .47)) * free;
        const peek = pulse(phase, .22, .29, .41) * free;
        shift += direction * lift;
        tilt += direction * peek;
        if (!mini) this.rotate(this.arms[i], -1.18 * lift + .16 * peek - .24 * spread,
          0, direction * (.34 * lift + .19 * peek + .51 * spread));
      }
    }
    this.rotate(this.body, mini ? Math.min(0, bodyPitch) : bodyPitch,
      yaw * .25 + shift * .13, roll * follow - shift * (mini ? .075 : .11));
    this.rotate(this.head, mini ? Math.min(headPitch, downLimit) : headPitch, yaw, headRoll + curious - .16 * tilt);
    this.clearance?.apply(this.body, this.head);
    // The bases trail a turn, then settle as the head holds its new direction.
    const turn = yaw - this.earTurn.step(yaw, dt, 10);
    const sway = .28 * Math.tanh(2.4 * turn) * (1 - pressure);
    const flick = this.earGesture ? wave * .23 * (1 - pressure) : 0;
    const tuck = this.updateEarFold(dt);
    const leftFold = tuck * (1 - .64 * Math.max(0, -side));
    const rightFold = tuck * (1 - .64 * Math.max(0, side));
    const back = mini ? -1.32 : -1.43;
    // Fold in the head's own frame so both ears follow a tilted head.
    this.foldEar(this.left, back * leftFold, sway - leftFold * .22 - (this.side > 0 ? flick : 0) - .22 * perk);
    this.foldEar(this.right, back * rightFold, sway + rightFold * .22 + (this.side < 0 ? flick : 0) + .22 * perk);
    if (this.blink) {
      const {weights, index, base} = this.blink;
      weights[index] = base + (1 - base) * T.MathUtils.smoothstep(pressure, 0, .85);
    }
  }

  private updateEarFold(dt: number) {
    if (this.held) return this.earFold.step(1, dt, 16);
    // A lightly bouncing return, preserving velocity through short repeated strokes.
    const { value, velocity } = this.earFold;
    const damping = 7, frequency = 9;
    const stiffness = damping ** 2 + frequency ** 2;
    const decay = Math.exp(-damping * dt);
    const cosine = Math.cos(frequency * dt), sine = Math.sin(frequency * dt) / frequency;
    this.earFold.value = decay * (value * cosine + (velocity + damping * value) * sine);
    this.earFold.velocity = decay * (velocity * cosine - (stiffness * value + damping * velocity) * sine);
    return this.earFold.value;
  }

  private foldEar(ear: T.Object3D, pitch: number, roll: number) {
    this.rotation.setFromEuler(this.angles.set(pitch, 0, roll, "YXZ"));
    this.rotation.multiply(this.headBind).premultiply(this.parent.copy(this.headBind).invert());
    ear.quaternion.premultiply(this.rotation);
  }
}
