import * as THREE from "three";
import type { OrbitControls } from "three/addons/controls/OrbitControls.js";
import "./view-controls.css";

// One camera grammar for every 3D view on the site.
//
//   mouse     drag turns · right-drag or Shift-drag moves · Ctrl/⌘ + wheel or a trackpad pinch zooms
//             towards the pointer; a plain wheel always scrolls the page
//   touch     one finger turns · two fingers zoom and move
//   keyboard  arrows turn · Shift-arrows move · + and − zoom · Home or 0 resets
//   anywhere  double-click or the reset button returns to the opening view
//
// A view passes the OrbitControls it already owns; this adds what each one used to leave out and
// draws the same three buttons in its corner. A view keeps whatever framing it needs through
// `home`, and repaints through `paint` when it renders on demand.

type Camera = THREE.OrthographicCamera | THREE.PerspectiveCamera;

export interface ViewOptions {
  /** Repaint after a camera change (views that render on demand). */
  paint?: () => void;
  /** The view's own opening framing. Without it the state saved by `setHome` is restored. */
  home?: () => void;
  /** How far the view may be moved from its opening target, as a fraction of the opening frame. */
  reach?: number;
  /** Where the buttons sit (half-way up the right edge by default). `false` draws none. */
  tools?: "right" | "bottom-right" | "bottom-left" | "top-right" | "top-left" | false;
  /** Arrow keys turn the view. Off for views that already bind them to something else. */
  turnKeys?: boolean;
  /** A dark stage: the buttons take the light-on-dark colours. */
  dark?: boolean;
  /** Pixels that the page's own labels cover along the top and bottom of the view; `extents` keeps clear of them. */
  labels?: () => { top: number; bottom: number };
}

export interface ViewControls {
  /** Return to the opening view. */
  home(): void;
  /** Take the present camera as the opening view (call after the view has framed its subject). */
  setHome(): void;
  /** The subject has moved: measure how far the view has been carried from this point from now on. */
  retarget(point: THREE.Vector3): void;
  /** Zoom by a factor (above one comes closer). */
  zoom(factor: number): void;
  /** The shape (width over height) of a view of this many pixels, without its buttons and labels. */
  shape(width: number, height: number): number;
  /** Zoom to extents, for an orthographic view: half the height to show, and the point to aim at, so that `box`
   *  fills the view as the camera is now turned and no part of it is behind the buttons or the labels. */
  extents(box: THREE.Box3, width: number, height: number): { half: number; aim: THREE.Vector3 };
  /** Face the cutting table straight on when the pieces come onto it, and turn back to where the view faced before
   *  when they leave it. In between, the view stays as the visitor turns it. */
  face(table: boolean): void;
  dispose(): void;
}

// A plain wheel belongs to the page: a view never stops it scrolling, however long the pointer has rested on
// the view (a reader who stopped to watch a replay and scrolls on was stuck under the view). Ctrl/⌘ + wheel,
// which is also what a trackpad pinch sends, zooms the view, as an embedded map does.
let hinted = false;

function icon(path: string) {
  const svg = document.createElementNS("http://www.w3.org/2000/svg", "svg");
  svg.setAttribute("viewBox", "0 0 16 16");
  svg.setAttribute("aria-hidden", "true");
  const line = document.createElementNS("http://www.w3.org/2000/svg", "path");
  line.setAttribute("d", path);
  svg.appendChild(line);
  return svg;
}

function button(label: string, path: string, act: () => void) {
  const element = document.createElement("button");
  element.type = "button";
  element.setAttribute("aria-label", label);
  element.title = label;
  element.appendChild(icon(path));
  element.addEventListener("click", act);
  return element;
}

export function fullControls(orbit: OrbitControls, canvas: HTMLCanvasElement, options: ViewOptions = {}): ViewControls {
  const camera = orbit.object as Camera;
  const repaint = () => options.paint?.();

  orbit.enableRotate = true;
  orbit.enableZoom = true;
  orbit.enablePan = true;
  orbit.screenSpacePanning = true;
  orbit.zoomToCursor = true;
  orbit.mouseButtons = { LEFT: THREE.MOUSE.ROTATE, MIDDLE: THREE.MOUSE.DOLLY, RIGHT: THREE.MOUSE.PAN };
  orbit.touches = { ONE: THREE.TOUCH.ROTATE, TWO: THREE.TOUCH.DOLLY_PAN };
  // A vertical swipe still scrolls the page; a swipe that starts sideways turns the view, and from
  // then on belongs to the view in both directions. OrbitControls would otherwise claim every touch.
  canvas.style.touchAction = "pan-y";
  if (!canvas.hasAttribute("tabindex")) canvas.tabIndex = 0;
  canvas.style.cursor = "grab";

  // The opening view, and how far the subject may be carried from it.
  const homeTarget = orbit.target.clone();
  let homeDistance = 1;
  function measure() {
    homeTarget.copy(orbit.target);
    homeDistance = camera.position.distanceTo(orbit.target);
  }
  // Half the height of the unzoomed frame, in world units. An orthographic view may reframe itself
  // as its subject changes, so its frame is read when needed and not remembered.
  function span() {
    const half = camera instanceof THREE.OrthographicCamera
      ? Math.min(camera.top - camera.bottom, camera.right - camera.left) / 2
      : homeDistance * Math.tan(THREE.MathUtils.degToRad(camera.fov) / 2);
    return half > 0 && Number.isFinite(half) ? half : 1;
  }
  measure();
  orbit.saveState();
  const offset = new THREE.Vector3();
  const keepInReach = () => {
    const limit = span() * (options.reach ?? 0.9);
    offset.copy(orbit.target).sub(homeTarget);
    const length = offset.length();
    if (length <= limit) return;
    // Carry the camera back with the target so the direction of view is kept.
    offset.multiplyScalar(limit / length - 1);
    orbit.target.add(offset);
    camera.position.add(offset);
    repaint();                              // listeners added before this one painted the unclamped view
  };

  // Where the camera stood from its target before it was turned to the cutting table; null off the table.
  let before: THREE.Vector3 | null = null;
  function home() {
    before = null;
    if (options.home) options.home();
    else orbit.reset();
    repaint();
  }
  function zoom(factor: number) {
    if (camera instanceof THREE.OrthographicCamera) {
      camera.zoom = THREE.MathUtils.clamp(camera.zoom * factor, orbit.minZoom, orbit.maxZoom);
      camera.updateProjectionMatrix();
    } else {
      offset.copy(camera.position).sub(orbit.target);
      const distance = THREE.MathUtils.clamp(offset.length() / factor, orbit.minDistance, orbit.maxDistance);
      camera.position.copy(orbit.target).add(offset.setLength(distance));
    }
    orbit.update();
    repaint();
  }
  function move(right: number, up: number) {
    const step = span() / (camera instanceof THREE.OrthographicCamera ? camera.zoom : 1) * 0.12;
    offset.setFromMatrixColumn(camera.matrix, 0).multiplyScalar(right * step);
    orbit.target.add(offset);
    camera.position.add(offset);
    offset.setFromMatrixColumn(camera.matrix, 1).multiplyScalar(up * step);
    orbit.target.add(offset);
    camera.position.add(offset);
    orbit.update();
    repaint();
  }
  // Turning works in the camera's own up-space, as OrbitControls does: a view with z up (camera.up = +z) turns about
  // z, not about the world's y.
  const toYUp = new THREE.Quaternion(), fromYUp = new THREE.Quaternion(), yUp = new THREE.Vector3(0, 1, 0);
  function turn(azimuth: number, polar: number) {
    toYUp.setFromUnitVectors(camera.up, yUp);
    fromYUp.copy(toYUp).invert();
    const spherical = new THREE.Spherical().setFromVector3(offset.copy(camera.position).sub(orbit.target).applyQuaternion(toYUp));
    spherical.theta += azimuth;
    spherical.phi = THREE.MathUtils.clamp(spherical.phi + polar, Math.max(orbit.minPolarAngle, 0.02), Math.min(orbit.maxPolarAngle, Math.PI - 0.02));
    camera.position.copy(orbit.target).add(offset.setFromSpherical(spherical).applyQuaternion(fromYUp));
    camera.lookAt(orbit.target);
    orbit.update();
    repaint();
  }

  const wheel = (event: WheelEvent) => {
    if (event.ctrlKey || event.metaKey) return;  // OrbitControls zooms and stops the page
    event.stopImmediatePropagation();            // the page scrolls; OrbitControls never sees it
  };
  const keydown = (event: KeyboardEvent) => {
    if (event.altKey || event.ctrlKey || event.metaKey) return;
    const arrow = { ArrowLeft: [-1, 0], ArrowRight: [1, 0], ArrowUp: [0, 1], ArrowDown: [0, -1] }[event.key];
    if (arrow && event.shiftKey) move(arrow[0], arrow[1]);
    else if (arrow && options.turnKeys) turn(-arrow[0] * Math.PI / 18, -arrow[1] * Math.PI / 18);
    else if (options.turnKeys && (event.key === "+" || event.key === "=")) zoom(1.2);
    else if (options.turnKeys && (event.key === "-" || event.key === "_")) zoom(1 / 1.2);
    else if (event.key === "0" || (options.turnKeys && event.key === "Home")) home();
    else return;
    event.preventDefault();
    event.stopImmediatePropagation();
  };
  const grabbing = () => { canvas.style.cursor = "grabbing"; };
  const released = () => { canvas.style.cursor = "grab"; };
  const menu = (event: Event) => event.preventDefault();   // the right button moves the view
  canvas.addEventListener("wheel", wheel, { capture: true, passive: true });
  canvas.addEventListener("keydown", keydown, { capture: true });
  canvas.addEventListener("dblclick", home);
  canvas.addEventListener("contextmenu", menu);
  orbit.addEventListener("change", keepInReach);
  orbit.addEventListener("start", grabbing);
  orbit.addEventListener("end", released);

  // The buttons, and a line of help the first time a pointer comes over any view on the page.
  let tools: HTMLDivElement | undefined;
  let hint: HTMLParagraphElement | undefined;
  let hintTimer = 0;
  const host = canvas.parentElement;
  const showHint = () => {
    if (hinted || !tools) return;
    hinted = true;
    hint = document.createElement("p");
    hint.className = "view-hint";
    hint.textContent = window.matchMedia("(pointer: coarse)").matches
      ? "Drag to turn · pinch to zoom · two fingers to move"
      : "Drag to turn · Ctrl or ⌘ + scroll to zoom · right-drag to move";
    tools.appendChild(hint);
    hintTimer = window.setTimeout(() => hint?.classList.add("is-gone"), 5200);
  };
  if (options.tools !== false && host) {
    if (getComputedStyle(host).position === "static") host.style.position = "relative";
    tools = document.createElement("div");
    tools.className = `view-tools view-tools-${options.tools ?? "right"}${options.dark ? " view-tools-dark" : ""}`;
    tools.setAttribute("role", "group");
    tools.setAttribute("aria-label", "View");
    tools.append(
      button("Zoom in", "M8 3.5v9M3.5 8h9", () => zoom(1.25)),
      button("Zoom out", "M3.5 8h9", () => zoom(1 / 1.25)),
      button("Reset the view", "M3.2 8a4.8 4.8 0 1 0 1.5-3.5M3 2.6v2.4h2.4", home),
    );
    host.appendChild(tools);
    canvas.addEventListener("pointerenter", showHint);
  }

  // What is left of a view once its buttons and its page's own labels are taken off. The buttons stand 12 px in from
  // the right edge by default; leave 8 px between them and the subject.
  function clear(width: number, height: number) {
    const side = tools && (options.tools ?? "right") === "right" ? Math.min(tools.offsetWidth + 20, width / 4) : 0;
    const { top, bottom } = options.labels?.() ?? { top: 0, bottom: 0 };
    return { side, top, bottom, wide: Math.max(width - side, 1), tall: Math.max(height - top - bottom, height / 3, 1) };
  }

  return {
    home,
    zoom,
    shape(width, height) { const free = clear(width, height); return free.wide / free.tall; },
    extents(box, width, height) {
      camera.updateMatrix();
      const right = new THREE.Vector3().setFromMatrixColumn(camera.matrix, 0), up = new THREE.Vector3().setFromMatrixColumn(camera.matrix, 1);
      const size = box.getSize(offset), free = clear(width, height), tall = Math.max(height, 1);
      const across = Math.abs(size.x * right.x) + Math.abs(size.y * right.y) + Math.abs(size.z * right.z);
      const upward = Math.abs(size.x * up.x) + Math.abs(size.y * up.y) + Math.abs(size.z * up.z);
      const half = Math.max(upward / free.tall, across / free.wide) * tall * 0.53;   // a 6 % margin
      const aim = box.getCenter(new THREE.Vector3())
        .addScaledVector(right, free.side * half / tall).addScaledVector(up, (free.top - free.bottom) * half / tall);
      return { half, aim };
    },
    face(table) {
      if (table === !!before) return;
      offset.copy(camera.position).sub(orbit.target);
      if (before) { offset.copy(before); before = null; }
      else { before = offset.clone(); offset.set(0, 0, offset.length()); }
      camera.position.copy(orbit.target).add(offset);
      orbit.update();
    },
    setHome() { measure(); orbit.saveState(); },
    retarget(point) { homeTarget.copy(point); },
    dispose() {
      window.clearTimeout(hintTimer);
      canvas.removeEventListener("wheel", wheel, { capture: true });
      canvas.removeEventListener("keydown", keydown, { capture: true });
      canvas.removeEventListener("dblclick", home);
      canvas.removeEventListener("contextmenu", menu);
      canvas.removeEventListener("pointerenter", showHint);
      orbit.removeEventListener("change", keepInReach);
      orbit.removeEventListener("start", grabbing);
      orbit.removeEventListener("end", released);
      tools?.remove();
    },
  };
}
