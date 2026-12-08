import {
  AmbientLight,
  Box3,
  BoxGeometry,
  CanvasTexture,
  CircleGeometry,
  CylinderGeometry,
  DirectionalLight,
  DoubleSide,
  ExtrudeGeometry,
  Group,
  LinearFilter,
  Mesh,
  MeshBasicMaterial,
  MeshPhysicalMaterial,
  MeshStandardMaterial,
  PerspectiveCamera,
  Plane,
  Quaternion,
  Raycaster,
  Scene,
  Shape,
  ShapeGeometry,
  SRGBColorSpace,
  Vector2,
  Vector3,
  WebGLRenderer,
  type BufferGeometry,
  type Camera,
} from "three";
import {
  ANDROID_FOLD,
  ANDROID_FOLD_TURN_MS,
  createAndroidFoldScene,
  isFoldInnerAspect,
} from "./device-fold";
import { deviceModel, type DeviceModelSource } from "./device-models";
import { loadDeviceModel, mountDuoPhone, mountImportedPhone, type LoadedDeviceModel } from "./device-model-scene";

export type DeviceChassis = "ios-phone" | "ios-tablet" | "android-phone" | "android-tablet";

interface ChassisProfile {
  id: DeviceChassis;
  bezel: number;
  bodyRadius: number;
  screenRadius: number;
  depth: number;
  backColor: number;
  buttons: ReadonlyArray<{ edge: "left" | "right" | "top"; offset: number; length: number }>;
  camera: {
    width: number;
    height: number;
    insetX: number;
    insetY: number;
    lensRadius: number;
    lenses: ReadonlyArray<readonly [number, number]>;
    flash: readonly [number, number] | null;
  };
}

const IOS_PHONE: ChassisProfile = {
  id: "ios-phone",
  bezel: 0.055,
  bodyRadius: 0.15,
  screenRadius: 0.105,
  depth: 0.085,
  backColor: 0x424b5d,
  buttons: [
    { edge: "right", offset: 0.35, length: 0.3 },
    { edge: "left", offset: 0.48, length: 0.18 },
    { edge: "left", offset: 0.22, length: 0.18 },
  ],
  camera: {
    width: 0.39,
    height: 0.44,
    insetX: 0.25,
    insetY: 0.29,
    lensRadius: 0.068,
    lenses: [[-0.08, 0.095], [0.08, -0.095]],
    flash: [0.085, 0.11],
  },
};

const IOS_TABLET: ChassisProfile = {
  id: "ios-tablet",
  bezel: 0.065,
  bodyRadius: 0.105,
  screenRadius: 0.045,
  depth: 0.055,
  backColor: 0x9ca5af,
  buttons: [
    { edge: "top", offset: 0.5, length: 0.15 },
    { edge: "right", offset: 0.78, length: 0.13 },
    { edge: "right", offset: 0.58, length: 0.13 },
  ],
  camera: {
    width: 0.19,
    height: 0.19,
    insetX: 0.15,
    insetY: 0.15,
    lensRadius: 0.045,
    lenses: [[0, 0]],
    flash: null,
  },
};

const ANDROID_PHONE: ChassisProfile = {
  id: "android-phone",
  bezel: 0.035,
  bodyRadius: 0.115,
  screenRadius: 0.08,
  depth: 0.085,
  backColor: 0x344449,
  buttons: [
    { edge: "right", offset: 0.2, length: 0.24 },
    { edge: "right", offset: 0.65, length: 0.32 },
  ],
  camera: {
    width: 0.24,
    height: 0.47,
    insetX: 0.18,
    insetY: 0.29,
    lensRadius: 0.056,
    lenses: [[0, 0.11], [0, -0.11]],
    flash: [0.1, 0],
  },
};

const ANDROID_TABLET: ChassisProfile = { ...IOS_TABLET, id: "android-tablet", backColor: 0x697b80 };

const SCREEN_HEIGHT = 2.2;

export function deviceChassis(platform: "ios" | "android", name: string): ChassisProfile {
  const tablet = /\b(ipad|tablet)\b/i.test(name);
  if (platform === "ios") return tablet ? IOS_TABLET : IOS_PHONE;
  return tablet ? ANDROID_TABLET : ANDROID_PHONE;
}

/** The pose stays where the drag left it. Only the restore control returns to the front. */
export function releaseDeviceRotation(rotation: Quaternion): Quaternion {
  return rotation.clone().normalize();
}

function roundedPath(width: number, height: number, radius: number) {
  const path = new Shape();
  const x = -width / 2;
  const y = -height / 2;
  const r = Math.min(radius, width / 2, height / 2);
  path.moveTo(x + r, y);
  path.lineTo(x + width - r, y);
  path.quadraticCurveTo(x + width, y, x + width, y + r);
  path.lineTo(x + width, y + height - r);
  path.quadraticCurveTo(x + width, y + height, x + width - r, y + height);
  path.lineTo(x + r, y + height);
  path.quadraticCurveTo(x, y + height, x, y + height - r);
  path.lineTo(x, y + r);
  path.quadraticCurveTo(x, y, x + r, y);
  return path;
}

export interface DevicePhoneView {
  setDevice(platform: "ios" | "android", name: string, aspect: number): void;
  paint(): void;
  hit(x: number, y: number, captured?: boolean): { x: number; y: number } | null;
  orbit(dx: number, dy: number): void;
  drag(active: boolean): void;
  touch(active: boolean): void;
  reset(): void;
  setFacing(angle: number): void;
  setFit(scale: number): void;
  setFold(angle: number | null): void;
  dispose(): void;
}

interface DeviceBody {
  root: Group;
  orientation: Group;
  setMap(next: CanvasTexture): void;
  screenPoint(x: number, y: number, camera: Camera, captured?: boolean): { x: number; y: number } | null;
  dispose(): void;
  setAngle?: (angle: number) => void;
  setScreenRotation?: (rotation: number) => void;
}

export function mountDevicePhone(view: HTMLCanvasElement, source: HTMLCanvasElement): DevicePhoneView {
  const renderer = new WebGLRenderer({ canvas: view, alpha: true, antialias: true, powerPreference: "low-power" });
  renderer.outputColorSpace = SRGBColorSpace;
  renderer.setClearColor(0x000000, 0);
  const blank = document.createElement("canvas");
  blank.width = 2;
  blank.height = 2;
  let texture = makeTexture(blank);
  let textureWidth = 0;
  let textureHeight = 0;
  let textureDirty = true;
  const scene = new Scene();
  const camera = new PerspectiveCamera(32, 1, 0.1, 30);
  camera.position.z = 5.5;
  scene.add(new AmbientLight(0xffffff, 2.4));
  const key = new DirectionalLight(0xe4edff, 5);
  key.position.set(-3, 4, 5);
  const rim = new DirectionalLight(0xffffff, 4);
  rim.position.set(3, 1, -3);
  const fill = new DirectionalLight(0x9facd4, 2);
  fill.position.set(-2, -2, -4);
  scene.add(key, rim, fill);

  let disposed = false;
  let profile = IOS_PHONE;
  let aspect = 9 / 19.5;
  let foldAngle: number | null = null;
  let innerAspect = ANDROID_FOLD.innerAspect;
  let foldTurn: { from: number; to: number; startedAt: number } | null = null;
  let modelSource: DeviceModelSource | null = null;
  let modelAsset: LoadedDeviceModel | null = null;
  let accessoryAsset: LoadedDeviceModel | null = null;
  let modelToken = 0;
  let modelAbort: AbortController | null = null;
  const useFold = () => foldAngle !== null && profile.id.startsWith("android") && !modelAsset;
  let duoAngle = 0;
  let facing = 0;
  const proceduralBody = (angle = foldAngle ?? 180): DeviceBody => (
    useFold() ? buildFold(texture, angle, innerAspect) : buildPhone(texture, profile, aspect)
  );
  const buildBody = (angle = foldAngle ?? 180): DeviceBody => {
    if (!modelAsset || !modelSource) return proceduralBody(angle);
    if (modelSource.id === "iphone-duo") return mountDuoPhone(modelAsset.asset, texture, duoAngle);
    const imported = mountImportedPhone(modelAsset.asset, texture);
    if (accessoryAsset) imported.orientation.add(accessoryAsset.asset);
    return imported;
  };
  let phone = buildBody();
  scene.add(phone.root);
  let raf = 0;
  let viewport = { width: 0, height: 0, pixelRatio: 0 };
  const motion = createDeviceMotion();
  motion.setPose(new Quaternion(), performance.now(), true);
  let fitScale = 0.565;
  const framing = createDeviceFraming(() => fitScale);

  const applyPose = () => {
    phone.root.quaternion.copy(motion.rotation);
  };

  const syncTexture = () => {
    const resized = source.width > 0 && source.height > 0 && (source.width !== textureWidth || source.height !== textureHeight);
    if (!textureDirty && !resized) return;
    textureDirty = false;
    if (source.width <= 0 || source.height <= 0) {
      texture.needsUpdate = true;
      return;
    }
    if (!resized) {
      texture.needsUpdate = true;
      return;
    }
    // texStorage keeps the first canvas size, so a larger simulator frame needs a new texture.
    const previous = texture;
    texture = makeTexture(source);
    textureWidth = source.width;
    textureHeight = source.height;
    phone.setMap(texture);
    previous.dispose();
  };

  const resize = () => {
    // The float view narrows the canvas for the side rail. The buffer must match that box.
    const width = view.clientWidth || 0;
    const height = view.clientHeight || 0;
    if (width <= 0 || height <= 0) return false;
    const pixelRatio = Math.min(2, Math.max(1, window.devicePixelRatio || 1));
    if (viewport.width === width && viewport.height === height && viewport.pixelRatio === pixelRatio) return false;
    viewport = { width, height, pixelRatio };
    renderer.setDrawingBufferSize(width, height, pixelRatio);
    camera.aspect = width / height;
    camera.updateProjectionMatrix();
    return true;
  };

  const applyCamera = () => {
    const distance = framing.distance();
    camera.near = Math.max(0.01, distance / 80);
    camera.far = Math.max(30, distance * 12);
    camera.position.set(framing.center.x, framing.center.y, distance);
    camera.lookAt(framing.center.x, framing.center.y, 0);
    camera.updateProjectionMatrix();
  };

  const fit = (immediate = false) => {
    if (!viewport.width || !viewport.height) return;
    applyPose();
    phone.root.updateMatrixWorld(true);
    framing.setBounds(
      new Box3().setFromObject(phone.root),
      (camera.fov * Math.PI) / 360,
      camera.aspect,
      performance.now(),
      immediate,
    );
    applyCamera();
  };

  const releaseModel = () => {
    accessoryAsset?.asset.removeFromParent();
    accessoryAsset?.dispose();
    accessoryAsset = null;
    modelAsset?.dispose();
    modelAsset = null;
    modelSource = null;
  };
  const install = (next: DeviceBody, immediate: boolean) => {
    scene.remove(phone.root);
    phone.dispose();
    phone = next;
    scene.add(phone.root);
    phone.orientation.rotation.z = facing;
    phone.setScreenRotation?.(facing);
    applyPose();
    fit(immediate);
  };
  const rebuild = (immediate: boolean, angle = foldAngle ?? 180) => {
    try {
      install(buildBody(angle), immediate);
    } catch {
      releaseModel();
      install(proceduralBody(angle), immediate);
    }
  };
  const applyModel = (source: DeviceModelSource | null) => {
    if (source && source.id === modelSource?.id && source.url === modelSource.url) return;
    modelToken += 1;
    const token = modelToken;
    modelAbort?.abort();
    modelAbort = null;
    scene.remove(phone.root);
    phone.dispose();
    releaseModel();
    modelSource = source;
    phone = proceduralBody();
    scene.add(phone.root);
    applyPose();
    fit(true);
    if (!source) return;
    const controller = new AbortController();
    modelAbort = controller;
    void (async () => {
      let loaded: LoadedDeviceModel | null = null;
      let keyboard: LoadedDeviceModel | null = null;
      try {
        loaded = await loadDeviceModel(source.url, controller.signal);
        keyboard = source.accessoryUrl ? await loadDeviceModel(source.accessoryUrl, controller.signal) : null;
        if (token !== modelToken || disposed) {
          keyboard?.dispose();
          loaded.dispose();
          return;
        }
        modelAsset = loaded;
        accessoryAsset = keyboard;
        rebuild(true);
      } catch {
        keyboard?.dispose();
        loaded?.dispose();
        if (token !== modelToken || disposed) return;
        modelSource = null;
      }
    })();
  };
  const visibleFold = (fallback: number) => {
    if (!foldTurn) return fallback;
    const progress = Math.min(1, (performance.now() - foldTurn.startedAt) / ANDROID_FOLD_TURN_MS);
    const eased = progress * progress * (3 - 2 * progress);
    return foldTurn.from + (foldTurn.to - foldTurn.from) * eased;
  };

  const draw = () => {
    if (disposed) return;
    syncTexture();
    const now = performance.now();
    const moved = motion.advance(now);
    if (moved) applyPose();
    let folding = false;
    if (foldTurn && phone.setAngle) {
      const progress = Math.min(1, (now - foldTurn.startedAt) / ANDROID_FOLD_TURN_MS);
      const eased = progress * progress * (3 - 2 * progress);
      phone.setAngle(foldTurn.from + (foldTurn.to - foldTurn.from) * eased);
      if (progress === 1) foldTurn = null;
      folding = true;
    }
    const resized = resize();
    if (viewport.width > 0 && (resized || moved || folding)) fit((resized && !moved) || folding);
    framing.advance(now);
    applyCamera();
    if (viewport.width > 0 && viewport.height > 0) renderer.render(scene, camera);
    raf = requestAnimationFrame(draw);
  };

  applyPose();
  syncTexture();
  if (resize()) fit(true);
  raf = requestAnimationFrame(draw);

  return {
    setDevice(platform, name, nextAspect) {
      const next = deviceChassis(platform, name);
      const safe = nextAspect > 0.2 && nextAspect < 2.5 ? nextAspect : aspect;
      const profileChanged = next.id !== profile.id;
      const aspectChanged = Math.abs(safe - aspect) >= 0.01;
      profile = next;
      aspect = safe;
      const source = deviceModel(platform, name);
      if (source) {
        applyModel(source);
        return;
      }
      if (modelSource || modelAsset) {
        applyModel(null);
        return;
      }
      if (isFoldInnerAspect(safe)) {
        const innerChanged = Math.abs(safe - innerAspect) >= 0.01;
        innerAspect = safe;
        if (useFold() && innerChanged) {
          foldTurn = null;
          rebuild(true, visibleFold(foldAngle ?? 180));
          return;
        }
      }
      if (useFold()) {
        if (profileChanged || !phone.setAngle) rebuild(true, foldAngle ?? 180);
        return;
      }
      if (!profileChanged && !aspectChanged && !phone.setAngle) return;
      foldTurn = null;
      rebuild(true);
    },
    paint() {
      textureDirty = true;
      syncTexture();
    },
    orbit(dx, dy) {
      motion.orbit(dx * viewport.width, dy * viewport.height, performance.now());
    },
    drag(active) {
      motion.dragActive(active, performance.now());
    },
    touch(active) {
      const now = performance.now();
      motion.hold(active, now);
      framing.hold(active, now);
    },
    reset() {
      motion.setPose(new Quaternion(), performance.now(), false);
    },
    setFacing(angle) {
      facing = angle;
      phone.orientation.rotation.z = angle;
      phone.setScreenRotation?.(angle);
      fit(false);
    },
    setFit(scale) {
      fitScale = scale;
      fit(true);
    },
    setFold(next) {
      if (modelSource?.id === "iphone-duo") {
        if (next === null || !phone.setAngle || next === duoAngle) return;
        const from = visibleFold(duoAngle);
        duoAngle = next;
        const reduced = globalThis.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;
        if (reduced) {
          foldTurn = null;
          phone.setAngle(next);
          fit(true);
          return;
        }
        foldTurn = { from, to: next, startedAt: performance.now() };
        return;
      }
      if (modelSource || modelAsset) return;
      if (next === foldAngle && (next === null) === !phone.setAngle) return;
      const previous = foldAngle;
      foldAngle = next;
      if (!useFold() || !phone.setAngle) {
        foldTurn = null;
        rebuild(true, next ?? 180);
        return;
      }
      const angle = next ?? 180;
      const from = visibleFold(previous ?? angle);
      const reduced = globalThis.matchMedia?.("(prefers-reduced-motion: reduce)").matches ?? false;
      if (reduced) {
        foldTurn = null;
        phone.setAngle(angle);
        fit(true);
        return;
      }
      foldTurn = { from, to: angle, startedAt: performance.now() };
    },
    hit(x, y, captured = false) {
      applyPose();
      phone.root.updateMatrixWorld(true);
      camera.updateMatrixWorld(true);
      return phone.screenPoint(x, y, camera, captured);
    },
    dispose() {
      disposed = true;
      modelToken += 1;
      modelAbort?.abort();
      cancelAnimationFrame(raf);
      scene.remove(phone.root);
      phone.dispose();
      releaseModel();
      texture.dispose();
      renderer.dispose();
      renderer.forceContextLoss();
    },
  };
}

function buildFold(texture: CanvasTexture, angle: number, innerAspect: number): DeviceBody {
  const fold = createAndroidFoldScene(texture, { rotation: 0 }, angle, innerAspect);
  return {
    root: fold.root,
    orientation: fold.orientation,
    setMap(next) {
      fold.setDisplay(next, { rotation: 0 });
    },
    screenPoint: (x, y, camera, captured) => fold.screenPoint(x, y, camera, captured ?? false),
    setAngle: fold.setAngle,
    dispose: () => fold.dispose(),
  };
}

function makeTexture(canvas: HTMLCanvasElement) {
  const next = new CanvasTexture(canvas);
  next.colorSpace = SRGBColorSpace;
  next.minFilter = LinearFilter;
  next.magFilter = LinearFilter;
  next.generateMipmaps = false;
  return next;
}

function buildPhone(texture: CanvasTexture, profile: ChassisProfile, aspect: number) {
  const root = new Group();
  const orientation = new Group();
  root.add(orientation);
  const screenWidth = SCREEN_HEIGHT * aspect;
  const width = screenWidth + profile.bezel * 2;
  const height = SCREEN_HEIGHT + profile.bezel * 2;
  const backZ = 0.01 - profile.depth;
  const metal = new MeshStandardMaterial({ color: 0xb5bcc7, metalness: 0.88, roughness: 0.27 });
  const glass = new MeshPhysicalMaterial({ color: 0x141820, metalness: 0.15, roughness: 0.2, clearcoat: 1 });
  const backMaterial = new MeshStandardMaterial({ color: profile.backColor, metalness: 0.45, roughness: 0.32 });
  const lensMaterial = new MeshPhysicalMaterial({ color: 0x071326, metalness: 0.6, roughness: 0.12, clearcoat: 1 });
  const materials = [metal, glass, backMaterial, lensMaterial];

  const body = new Mesh(
    new ExtrudeGeometry(roundedPath(width, height, profile.bodyRadius), {
      depth: profile.depth,
      bevelEnabled: true,
      bevelSize: 0.012,
      bevelThickness: 0.012,
      bevelSegments: 3,
      steps: 1,
      curveSegments: 12,
    }),
    metal,
  );
  body.position.z = 0.025 - profile.depth;
  orientation.add(body);

  const face = new Mesh(new ShapeGeometry(roundedPath(width - 0.014, height - 0.014, profile.bodyRadius - 0.01), 16), glass);
  face.position.z = 0.04;
  orientation.add(face);

  const back = new Mesh(new ShapeGeometry(roundedPath(width - 0.012, height - 0.012, profile.bodyRadius - 0.01), 16), backMaterial);
  back.rotation.y = Math.PI;
  back.position.z = backZ;
  orientation.add(back);

  const screenGeometry = new ShapeGeometry(roundedPath(screenWidth, SCREEN_HEIGHT, profile.screenRadius), 20);
  writeUv(screenGeometry, screenWidth, SCREEN_HEIGHT);
  const screenMaterial = new MeshBasicMaterial({ map: texture, toneMapped: false, side: DoubleSide });
  const display = new Mesh(screenGeometry, screenMaterial);
  display.position.z = 0.043;
  orientation.add(display);

  for (const { edge, offset, length } of profile.buttons) {
    const mesh = new Mesh(
      new BoxGeometry(edge === "top" ? length : 0.026, edge === "top" ? 0.026 : length, profile.depth * 0.65),
      metal,
    );
    mesh.position.set(
      edge === "top" ? offset : (edge === "left" ? -1 : 1) * (width / 2 + 0.015),
      edge === "top" ? height / 2 + 0.015 : offset,
      (0.025 + backZ) / 2,
    );
    orientation.add(mesh);
  }

  const rearCamera = new Group();
  rearCamera.position.set(width / 2 - profile.camera.insetX, height / 2 - profile.camera.insetY, back.position.z + 0.001);
  rearCamera.rotation.y = Math.PI;
  orientation.add(rearCamera);
  const plateFront = 0.025 + 0.007;
  const ringDepth = 0.025;
  const plate = new Mesh(
    new ExtrudeGeometry(
      roundedPath(profile.camera.width, profile.camera.height, Math.min(profile.camera.width, profile.camera.height) / 4),
      { depth: 0.025, bevelEnabled: true, bevelSize: 0.009, bevelThickness: 0.007, bevelSegments: 2 },
    ),
    backMaterial,
  );
  rearCamera.add(plate);
  for (const [x, y] of profile.camera.lenses) {
    const radius = profile.camera.lensRadius;
    const ring = new Mesh(new CylinderGeometry(radius + 0.014, radius + 0.014, ringDepth, 32), metal);
    ring.rotation.x = Math.PI / 2;
    ring.position.set(x, y, plateFront + ringDepth / 2 - 0.003);
    rearCamera.add(ring);
    const lens = new Mesh(new CircleGeometry(radius, 32), lensMaterial);
    lens.position.set(x, y, ring.position.z + ringDepth / 2 + 0.0005);
    rearCamera.add(lens);
  }
  const flashMaterial = new MeshBasicMaterial({ color: 0xf2ead6 });
  if (profile.camera.flash) {
    const flash = new Mesh(new CircleGeometry(0.022, 20), flashMaterial);
    flash.position.set(profile.camera.flash[0], profile.camera.flash[1], plateFront + 0.0005);
    rearCamera.add(flash);
  }
  const screenPoint = createScreenPoint(display, orientation, screenWidth, SCREEN_HEIGHT);

  return {
    root,
    orientation,
    width,
    height,
    setMap(next: CanvasTexture) {
      screenMaterial.map = next;
      screenMaterial.needsUpdate = true;
    },
    screenPoint,
    dispose() {
      root.traverse((object) => {
        if (object instanceof Mesh) object.geometry.dispose();
      });
      for (const material of materials) material.dispose();
      screenMaterial.dispose();
      flashMaterial.dispose();
    },
  };
}

function writeUv(geometry: BufferGeometry, width: number, height: number) {
  const position = geometry.getAttribute("position");
  const uv = geometry.getAttribute("uv");
  if (!uv) return;
  for (let i = 0; i < position.count; i += 1) {
    uv.setXY(i, (position.getX(i) + width / 2) / width, (position.getY(i) + height / 2) / height);
  }
  uv.needsUpdate = true;
}

function createScreenPoint(display: Mesh, orientation: Group, width: number, height: number) {
  const raycaster = new Raycaster();
  const pointer = new Vector2();
  const local = new Vector3();
  display.geometry.computeBoundingBox();
  const z = display.position.z + (display.geometry.boundingBox?.max.z ?? 0);
  const plane = new Plane(new Vector3(0, 0, 1), -z);
  return (x: number, y: number, camera: Camera, captured = false) => {
    orientation.updateWorldMatrix(true, true);
    camera.updateMatrixWorld(true);
    pointer.set(x * 2 - 1, 1 - y * 2);
    raycaster.setFromCamera(pointer, camera);
    if (!captured) {
      const hit = raycaster.intersectObject(display, false)[0];
      if (!hit) return null;
      local.copy(hit.point);
      orientation.worldToLocal(local);
    } else {
      const ray = raycaster.ray.clone().applyMatrix4(orientation.matrixWorld.clone().invert());
      if (!ray.intersectPlane(plane, local)) return null;
    }
    return {
      x: Math.min(1, Math.max(0, (local.x + width / 2) / width)),
      y: 1 - Math.min(1, Math.max(0, (local.y + height / 2) / height)),
    };
  };
}

function rotationVector(rotation: Quaternion) {
  const q = rotation.clone().normalize();
  if (q.w < 0) q.set(-q.x, -q.y, -q.z, -q.w);
  const length = Math.hypot(q.x, q.y, q.z);
  return length < 1e-8
    ? new Vector3()
    : new Vector3(q.x, q.y, q.z).multiplyScalar((2 * Math.atan2(length, q.w)) / length);
}

function fromVector(vector: Vector3) {
  const angle = vector.length();
  return angle < 1e-8
    ? new Quaternion()
    : new Quaternion().setFromAxisAngle(vector.clone().divideScalar(angle), angle);
}

function createDeviceMotion() {
  const gain = 0.006;
  const response = 0.5;
  const damping = 0.78;
  const frequency = (2 * Math.PI) / response;
  const decay = frequency * damping;
  const stepSeconds = 1 / 120;
  const flickThreshold = 4.5;
  const flickLimit = 22;
  const spinDecay = 1.1;
  const settleFrequency = 2;
  const rotation = new Quaternion();
  const target = new Quaternion();
  const velocity = new Vector3();
  const gestureVelocity = new Vector3();
  let spring: { at: number; rotation: Quaternion; velocity: Vector3; steps: number } | null = null;
  let spin: { at: number; rotation: Quaternion; velocity: Vector3; correction: Vector3 } | null = null;
  let drag: { start: Quaternion; x: number; y: number; error: Vector3; at: number } | null = null;
  let held = false;
  let interruptedDrag = false;
  let lastInput = -Infinity;
  const beginSpring = (next: Quaternion, now: number) => {
    target.copy(next).normalize();
    spring = { at: now, rotation: rotation.clone(), velocity: velocity.clone(), steps: 0 };
  };
  const release = (now: number) => {
    if (!drag) return;
    if (now - lastInput > 100) gestureVelocity.set(0, 0, 0);
    velocity.multiplyScalar(0.2).addScaledVector(gestureVelocity, 0.8).clampLength(0, flickLimit);
    const moved = drag.x !== 0 || drag.y !== 0;
    drag = null;
    if (moved && velocity.length() >= flickThreshold) {
      const projected = releaseDeviceRotation(rotation.clone().premultiply(fromVector(velocity.clone().multiplyScalar(1 / spinDecay))));
      target.copy(projected);
      spin = {
        at: now,
        rotation: rotation.clone(),
        velocity: velocity.clone(),
        correction: rotationVector(target.clone().multiply(projected.invert())),
      };
      return;
    }
    beginSpring(releaseDeviceRotation(moved ? target : rotation), now);
  };
  const advance = (now: number) => {
    if (held || !Number.isFinite(now)) return false;
    if (spin) {
      const seconds = Math.max(0, (now - spin.at) / 1000);
      const coast = Math.exp(-spinDecay * seconds);
      const settle = Math.exp(-settleFrequency * seconds);
      const correction = fromVector(spin.correction.clone().multiplyScalar(1 - (1 + settleFrequency * seconds) * settle));
      rotation
        .copy(spin.rotation)
        .premultiply(fromVector(spin.velocity.clone().multiplyScalar((1 - coast) / spinDecay)))
        .premultiply(correction)
        .normalize();
      velocity.copy(spin.velocity).multiplyScalar(coast).applyQuaternion(correction).addScaledVector(spin.correction, settleFrequency ** 2 * seconds * settle);
      if (rotation.angleTo(target) < 0.01 && velocity.length() < 0.08) {
        spin = null;
        rotation.copy(target);
        velocity.set(0, 0, 0);
      }
      return true;
    }
    if (drag) {
      const seconds = Math.min(0.05, Math.max(0, (now - drag.at) / 1000));
      drag.at = now;
      const steps = Math.ceil(seconds * 120);
      const dt = steps ? seconds / steps : 0;
      for (let step = 0; step < steps; step += 1) {
        const error = rotationVector(target.clone().multiply(rotation.clone().invert()));
        if (error.lengthSq() > 1e-10) {
          const axis = error.clone().normalize();
          const turns = Math.round((drag.error.dot(axis) - error.length()) / (2 * Math.PI));
          error.addScaledVector(axis, turns * 2 * Math.PI);
        }
        drag.error.copy(error);
        const omega = (2 * Math.PI) / 0.68;
        const acceleration = error.clampLength(0, 1.2).multiplyScalar(omega * omega).addScaledVector(velocity, -2 * 1.12 * omega);
        velocity.addScaledVector(acceleration, dt).clampLength(0, 9);
        rotation.premultiply(fromVector(velocity.clone().multiplyScalar(dt))).normalize();
      }
      return steps > 0;
    }
    if (!spring) return false;
    const seconds = Math.max(0, (now - spring.at) / 1000);
    const steps = Math.min(240, Math.floor(seconds / stepSeconds));
    const integrate = (q: Quaternion, speed: Vector3, dt: number) => {
      const error = rotationVector(target.clone().multiply(q.clone().invert()));
      const acceleration = error.multiplyScalar(frequency * frequency).addScaledVector(speed, -2 * decay);
      speed.addScaledVector(acceleration, dt).clampLength(0, 9);
      q.premultiply(fromVector(speed.clone().multiplyScalar(dt))).normalize();
    };
    for (; spring.steps < steps; spring.steps += 1) integrate(spring.rotation, spring.velocity, stepSeconds);
    rotation.copy(spring.rotation);
    velocity.copy(spring.velocity);
    const nextRotation = spring.rotation.clone();
    const nextVelocity = spring.velocity.clone();
    integrate(nextRotation, nextVelocity, stepSeconds);
    const fraction = Math.min(1, (seconds - steps * stepSeconds) / stepSeconds);
    rotation.slerp(nextRotation, fraction);
    velocity.lerp(nextVelocity, fraction);
    if (steps === 240 || (rotation.angleTo(target) < 0.0005 && velocity.length() < 0.005)) {
      rotation.copy(target);
      velocity.set(0, 0, 0);
      spring = null;
    }
    return true;
  };
  const beginDrag = (now: number) => {
    if (held || drag) return;
    advance(now);
    drag = { start: rotation.clone(), x: 0, y: 0, error: new Vector3(), at: now };
    target.copy(rotation);
    gestureVelocity.set(0, 0, 0);
    lastInput = -Infinity;
    spring = null;
    spin = null;
  };
  return {
    rotation,
    setPose(next: Quaternion, now: number, immediate = false) {
      advance(now);
      drag = null;
      spin = null;
      beginSpring(next, now);
      if (immediate) {
        rotation.copy(target);
        velocity.set(0, 0, 0);
        spring = null;
      }
    },
    dragActive(active: boolean, now: number) {
      if (active) {
        if (drag || spin) {
          advance(now);
          drag = null;
          spin = null;
        }
        beginDrag(now);
      } else {
        advance(now);
        release(now);
      }
    },
    orbit(x: number, y: number, now: number) {
      if (held || ![x, y, now].every(Number.isFinite) || (!x && !y)) return;
      advance(now);
      beginDrag(now);
      if (!drag) return;
      const previous = target.clone();
      drag.x += x;
      drag.y += y;
      target.copy(fromVector(new Vector3(drag.y * gain, drag.x * gain, 0))).multiply(drag.start).normalize();
      const seconds = (now - lastInput) / 1000;
      gestureVelocity.copy(rotationVector(target.clone().multiply(previous.invert())));
      if (seconds > 0 && seconds < 0.1) gestureVelocity.divideScalar(seconds).clampLength(0, flickLimit);
      else gestureVelocity.set(0, 0, 0);
      lastInput = now;
    },
    hold(active: boolean, now: number) {
      if (held === active) return;
      if (active) {
        interruptedDrag = drag !== null || spin !== null;
        drag = null;
        spin = null;
        spring = null;
        velocity.set(0, 0, 0);
      }
      held = active;
      if (!active) {
        if (interruptedDrag) beginSpring(releaseDeviceRotation(rotation), now);
        else if (rotation.angleTo(target) > 0.0005) beginSpring(target, now);
        interruptedDrag = false;
      }
    },
    advance,
  };
}

function createDeviceFraming(scale: () => number) {
  const center = new Vector3();
  const target = new Vector3();
  const velocity = new Vector3();
  const bounds = new Box3();
  let distance = 1;
  let targetDistance = 1;
  let distanceVelocity = 0;
  let tanX = 1;
  let tanY = 1;
  let at = 0;
  let initialized = false;
  let moving = false;
  let held = false;
  const advance = (now: number, immediate = false) => {
    if (held) {
      at = now;
      return false;
    }
    const dt = Math.max(0, (now - at) / 1000);
    at = now;
    if (!moving) return false;
    const omega = 14;
    const falloff = Math.exp(-omega * dt);
    const error = center.clone().sub(target);
    const coefficient = velocity.clone().addScaledVector(error, omega);
    center.copy(error).addScaledVector(coefficient, dt).multiplyScalar(falloff).add(target);
    velocity.addScaledVector(coefficient, -omega * dt).multiplyScalar(falloff);
    const distanceError = distance - targetDistance;
    const distanceCoefficient = distanceVelocity + omega * distanceError;
    distance = targetDistance + (distanceError + distanceCoefficient * dt) * falloff;
    distanceVelocity = (distanceVelocity - omega * distanceCoefficient * dt) * falloff;
    moving = center.distanceTo(target) > 0.0005
      || velocity.length() > 0.005
      || Math.abs(distance - targetDistance) > 0.0005
      || Math.abs(distanceVelocity) > 0.005;
    if (immediate || !moving) {
      center.copy(target);
      distance = targetDistance;
      velocity.set(0, 0, 0);
      distanceVelocity = 0;
      moving = false;
    }
    return true;
  };
  return {
    center,
    setBounds(next: Box3, vertical: number, aspect: number, now: number, immediate = false) {
      if (next.isEmpty()) return;
      advance(now);
      bounds.copy(next);
      tanY = Math.tan(vertical);
      tanX = tanY * aspect;
      bounds.getCenter(target);
      target.z = 0;
      const size = bounds.getSize(new Vector3());
      targetDistance = Math.max(1, Math.max(size.x / tanX, size.y / tanY) * scale() + bounds.max.z);
      moving = true;
      advance(now, immediate || !initialized);
      initialized = true;
    },
    advance,
    hold(active: boolean, now: number) {
      held = active;
      at = now;
    },
    distance() {
      const clearance = Math.max(
        Math.abs(bounds.min.x - center.x) / tanX,
        Math.abs(bounds.max.x - center.x) / tanX,
        Math.abs(bounds.min.y - center.y) / tanY,
        Math.abs(bounds.max.y - center.y) / tanY,
      );
      return Math.max(distance, clearance * 1.02 + bounds.max.z, 1);
    },
  };
}
