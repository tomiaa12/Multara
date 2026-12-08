import {
  Box3,
  BufferAttribute,
  CanvasTexture,
  DoubleSide,
  Group,
  Matrix4,
  Mesh,
  MeshBasicMaterial,
  Plane,
  Raycaster,
  Texture,
  Vector2,
  Vector3,
  type Camera,
  type Material,
  type Object3D,
} from "three";
import { GLTFLoader } from "three/addons/loaders/GLTFLoader.js";

export interface LoadedDeviceModel {
  asset: Group;
  dispose(): void;
}

function disposeObject(root: Object3D) {
  const geometries = new Set<Mesh["geometry"]>();
  const materials = new Set<Material>();
  const textures = new Set<Texture>();
  root.traverse((object) => {
    if (!(object instanceof Mesh)) return;
    geometries.add(object.geometry);
    const list = Array.isArray(object.material) ? object.material : [object.material];
    for (const material of list) {
      materials.add(material);
      for (const value of Object.values(material)) {
        if (value instanceof Texture) textures.add(value);
      }
    }
  });
  for (const geometry of geometries) geometry.dispose();
  for (const material of materials) material.dispose();
  for (const texture of textures) texture.dispose();
}

export async function loadDeviceModel(url: string, signal: AbortSignal): Promise<LoadedDeviceModel> {
  const response = await fetch(url, { signal });
  if (!response.ok) throw new Error(String(response.status));
  const data = await response.arrayBuffer();
  signal.throwIfAborted();
  const gltf = await new GLTFLoader().parseAsync(data, new URL(".", new URL(url, location.href)).href);
  if (signal.aborted) {
    disposeObject(gltf.scene);
    signal.throwIfAborted();
  }
  return { asset: gltf.scene, dispose: () => disposeObject(gltf.scene) };
}

function liftDisplay(mesh: Mesh) {
  const bounds = mesh.geometry.boundingBox;
  const height = bounds ? bounds.max.y - bounds.min.y : 1;
  const normal = new Vector3();
  const attribute = mesh.geometry.getAttribute("normal");
  if (attribute) normal.fromBufferAttribute(attribute, 0);
  if (normal.lengthSq() < 1e-8) normal.set(0, 0, 1);
  normal.normalize();
  mesh.position.addScaledVector(normal, Math.max(0.004, height * 0.004));
  mesh.renderOrder = 2;
  const material = mesh.material;
  if (material instanceof MeshBasicMaterial) {
    material.polygonOffset = true;
    material.polygonOffsetFactor = -2;
    material.polygonOffsetUnits = -2;
  }
}

function writeScreenUv(geometry: Mesh["geometry"], width: number, height: number, rotation = 0) {
  const position = geometry.getAttribute("position");
  if (!geometry.hasAttribute("uv")) {
    geometry.setAttribute("uv", new BufferAttribute(new Float32Array(position.count * 2), 2));
  }
  const uv = geometry.getAttribute("uv");
  const landscape = Math.abs(Math.abs(rotation) - Math.PI / 2) < 0.01;
  for (let i = 0; i < position.count; i += 1) {
    const u = (position.getX(i) + width / 2) / width;
    const v = (position.getY(i) + height / 2) / height;
    if (!landscape) uv.setXY(i, u, v);
    else if (rotation > 0) uv.setXY(i, 1 - v, u);
    else uv.setXY(i, v, 1 - u);
  }
  uv.needsUpdate = true;
}

export function mountImportedPhone(asset: Group, texture: CanvasTexture) {
  const screens: Mesh[] = [];
  asset.traverse((object) => {
    if (object instanceof Mesh && object.name === "device-screen") screens.push(object);
  });
  const display = screens[0];
  if (!display || screens.length !== 1) throw new Error("device-screen");
  asset.updateMatrixWorld(true);
  const screenBounds = new Box3().setFromObject(display);
  const screenWidth = screenBounds.max.x - screenBounds.min.x;
  const screenHeight = screenBounds.max.y - screenBounds.min.y;
  if (
    !(screenWidth > 0)
    || Math.abs(screenHeight - 2.2) > 0.001
    || Math.abs(screenBounds.min.x + screenBounds.max.x) > 0.001
    || Math.abs(screenBounds.min.y + screenBounds.max.y) > 0.001
  ) throw new Error("device-screen");
  writeScreenUv(display.geometry, screenWidth, screenHeight);
  const originalMaterial = display.material;
  const screenMaterial = new MeshBasicMaterial({ map: texture, toneMapped: false, side: DoubleSide });
  display.material = screenMaterial;
  display.geometry.computeBoundingBox();
  liftDisplay(display);
  const root = new Group();
  const orientation = new Group();
  orientation.add(asset);
  root.add(orientation);
  const bounds = new Box3().setFromObject(asset);
  const raycaster = new Raycaster();
  const pointer = new Vector2();
  const local = new Vector3();
  display.geometry.computeBoundingBox();
  const z = display.position.z + (display.geometry.boundingBox?.max.z ?? 0);
  const plane = new Plane(new Vector3(0, 0, 1), -z);
  return {
    root,
    orientation,
    width: bounds.max.x - bounds.min.x,
    height: bounds.max.y - bounds.min.y,
    setMap(next: CanvasTexture) {
      screenMaterial.map = next;
      screenMaterial.needsUpdate = true;
    },
    setScreenRotation(rotation: number) {
      writeScreenUv(display.geometry, screenWidth, screenHeight, rotation);
    },
    screenPoint(x: number, y: number, camera: Camera, captured = false) {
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
        x: Math.min(1, Math.max(0, (local.x + screenWidth / 2) / screenWidth)),
        y: 1 - Math.min(1, Math.max(0, (local.y + screenHeight / 2) / screenHeight)),
      };
    },
    dispose() {
      display.material = originalMaterial;
      screenMaterial.map = null;
      screenMaterial.dispose();
      orientation.remove(asset);
    },
  };
}

export function mountDuoPhone(asset: Group, texture: CanvasTexture, initialAngle: number) {
  const left = asset.getObjectByName("left-half");
  const right = asset.getObjectByName("right-half");
  const cover = asset.getObjectByName("cover-display");
  const innerLeft = asset.getObjectByName("inner-display-left");
  const innerRight = asset.getObjectByName("inner-display-right");
  if (!left || !right || !(cover instanceof Mesh) || !(innerLeft instanceof Mesh) || !(innerRight instanceof Mesh)) {
    throw new Error("duo");
  }
  const displays = [cover, innerLeft, innerRight];
  const originals = new Map<Mesh, Mesh["material"]>(displays.map((mesh) => [mesh, mesh.material]));
  const paint = (mesh: Mesh, id: 1 | 3) => {
    mesh.geometry.computeBoundingBox();
    const bounds = mesh.geometry.boundingBox;
    if (!bounds) return;
    const position = mesh.geometry.getAttribute("position");
    const uv = new Float32Array(position.count * 2);
    const sizeX = bounds.max.x - bounds.min.x;
    const sizeY = bounds.max.y - bounds.min.y;
    for (let i = 0; i < position.count; i += 1) {
      const x = (position.getX(i) - bounds.min.x) / sizeX;
      uv[i * 2] = id === 1 ? 1 - x : x;
      uv[i * 2 + 1] = (position.getY(i) - bounds.min.y) / sizeY;
    }
    mesh.geometry.setAttribute("uv", new BufferAttribute(uv, 2));
    mesh.material = new MeshBasicMaterial({ map: texture, toneMapped: false, side: DoubleSide });
    liftDisplay(mesh);
  };
  paint(cover, 1);
  paint(innerLeft, 3);
  paint(innerRight, 3);
  const root = new Group();
  const content = new Group();
  const orientation = new Group();
  content.add(asset);
  orientation.add(content);
  root.add(orientation);
  let angle = Number.NaN;
  const localBounds = new Box3();
  const relative = new Matrix4();
  const inverse = new Matrix4();
  const setAngle = (next: number) => {
    const clamped = Math.max(0, Math.min(180, next));
    if (clamped === angle) return;
    angle = clamped;
    const radians = ((180 - clamped) * Math.PI) / 360;
    left.rotation.y = radians;
    right.rotation.y = -radians;
    content.position.set(0, 0, 0);
    root.updateWorldMatrix(true, true);
    inverse.copy(root.matrixWorld).invert();
    localBounds.makeEmpty();
    asset.traverse((object) => {
      if (!(object instanceof Mesh)) return;
      if (!object.geometry.boundingBox) object.geometry.computeBoundingBox();
      if (!object.geometry.boundingBox) return;
      relative.multiplyMatrices(inverse, object.matrixWorld);
      localBounds.union(object.geometry.boundingBox.clone().applyMatrix4(relative));
    });
    content.position.copy(localBounds.getCenter(new Vector3())).negate();
  };
  const raycaster = new Raycaster();
  const pointer = new Vector2();
  const setMap = (next: CanvasTexture) => {
    for (const mesh of displays) {
      const material = mesh.material;
      if (material instanceof MeshBasicMaterial) {
        material.map = next;
        material.needsUpdate = true;
      }
    }
  };
  setAngle(initialAngle);
  return {
    root,
    orientation,
    setMap,
    setScreenRotation(rotation: number) {
      const landscape = Math.abs(Math.abs(rotation) - Math.PI / 2) < 0.01;
      for (const mesh of displays) {
        const bounds = mesh.geometry.boundingBox;
        if (!bounds) continue;
        const position = mesh.geometry.getAttribute("position");
        const uv = mesh.geometry.getAttribute("uv");
        const sizeX = bounds.max.x - bounds.min.x;
        const sizeY = bounds.max.y - bounds.min.y;
        for (let i = 0; i < position.count; i += 1) {
          let u = (position.getX(i) - bounds.min.x) / sizeX;
          let v = (position.getY(i) - bounds.min.y) / sizeY;
          if (mesh === cover) u = 1 - u;
          if (landscape) [u, v] = rotation > 0 ? [1 - v, u] : [v, 1 - u];
          uv.setXY(i, u, v);
        }
        uv.needsUpdate = true;
      }
    },
    setAngle,
    screenPoint(x: number, y: number, camera: Camera, captured = false) {
      root.updateMatrixWorld(true);
      camera.updateMatrixWorld(true);
      pointer.set(x * 2 - 1, 1 - y * 2);
      raycaster.setFromCamera(pointer, camera);
      const hit = raycaster.intersectObjects([cover, innerLeft, innerRight], false)[0];
      if (!hit?.uv || !hit.face || !(hit.object instanceof Mesh)) {
        if (!captured) return null;
        return null;
      }
      const panel = hit.object === cover ? 1 : 3;
      if (panel === 1) return { x: hit.uv.x, y: 1 - hit.uv.y };
      return { x: 1 - hit.uv.y, y: 1 - hit.uv.x };
    },
    dispose() {
      for (const [mesh, material] of originals) {
        const current = mesh.material;
        mesh.material = material;
        if (current instanceof MeshBasicMaterial) {
          current.map = null;
          current.dispose();
        }
      }
      orientation.remove(content);
      content.remove(asset);
    },
  };
}
