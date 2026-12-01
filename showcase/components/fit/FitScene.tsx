"use client";

// The fitted bodies as tailor's forms. `bodies` are the baked stages' vertex arrays (metres, z up, the wearer facing
// -y); `faces` is their shared triangle list. One form is shown solid; another, if given, as a translucent shell that
// shows only where it is larger than the solid one (it is depth-tested against the solid form and writes no depth).
// Renders on demand: after a change, a drag or a resize, never in a loop.
import { useEffect, useRef } from "react";
import * as THREE from "three";
import { formMaterial, lightStudio, prepareRenderer, shadowFloor } from "../atelier3d/studio";

export interface FitMesh { faces: Uint16Array; bodies: Float32Array[] }
interface Props { mesh: FitMesh; shown: number; shell: number | null; label: string }

export default function FitScene({ mesh, shown, shell, label }: Props) {
  const host = useRef<HTMLDivElement>(null);
  const api = useRef<{ set(shown: number, shell: number | null): void; turn(deg: number): void } | null>(null);

  useEffect(() => {
    const el = host.current;
    if (!el) return;
    const renderer = new THREE.WebGLRenderer({ antialias: true, alpha: true });
    prepareRenderer(renderer);
    renderer.domElement.setAttribute("aria-hidden", "true");
    el.appendChild(renderer.domElement);
    const scene = new THREE.Scene();
    const camera = new THREE.PerspectiveCamera(18, 1, 0.05, 20);
    const studio = lightStudio(renderer, scene);
    const turntable = new THREE.Group();
    scene.add(turntable);

    // Model frame (z up, facing -y) to the scene's (y up, facing +z).
    const geometries = mesh.bodies.map(v => {
      const g = new THREE.BufferGeometry();
      const p = new Float32Array(v.length);
      for (let i = 0; i < v.length; i += 3) { p[i] = v[i]; p[i + 1] = v[i + 2]; p[i + 2] = -v[i + 1]; }
      g.setAttribute("position", new THREE.BufferAttribute(p, 3));
      g.setIndex(new THREE.BufferAttribute(mesh.faces, 1));
      g.computeVertexNormals();
      g.computeBoundingBox();
      return g;
    });
    const box = new THREE.Box3();
    for (const g of geometries) box.union(g.boundingBox!);
    const centre = box.getCenter(new THREE.Vector3()), size = box.getSize(new THREE.Vector3());
    turntable.position.set(-centre.x, -box.min.y, -centre.z);
    const floor = shadowFloor(0, 0.18);
    scene.add(floor.mesh);
    studio.frame(new THREE.Vector3(0, size.y / 2, 0), size.y * 0.62);

    const solidMaterial = formMaterial("#c7b9a2");
    // The other body as an outline: opaque only where its surface turns away from the eye, so it reads as a rim round the
    // solid form wherever it is larger, and is hidden by the solid form's depth wherever it is smaller.
    const shellMaterial = new THREE.ShaderMaterial({
      transparent: true, depthWrite: false,
      uniforms: { colour: { value: new THREE.Color("#2f6f73") } },
      vertexShader: "varying vec3 n; varying vec3 v;\nvoid main() { vec4 p = modelViewMatrix * vec4(position, 1.); n = normalMatrix * normal; v = -p.xyz; gl_Position = projectionMatrix * p; }",
      fragmentShader: "uniform vec3 colour; varying vec3 n; varying vec3 v;\nvoid main() { float edge = 1. - abs(dot(normalize(n), normalize(v)));\n" +
        "  gl_FragColor = vec4(colour, smoothstep(.45, .8, edge) * .9);\n  #include <colorspace_fragment>\n}",
    });
    const solid = new THREE.Mesh(geometries[0], solidMaterial);
    solid.castShadow = true;
    const shellMesh = new THREE.Mesh(geometries[0], shellMaterial);
    shellMesh.renderOrder = 1;
    turntable.add(solid, shellMesh);

    let raf = 0, angle = 0;
    const draw = () => { raf = 0; renderer.render(scene, camera); };
    const request = () => { if (!raf) raf = requestAnimationFrame(draw); };
    const fit = () => {
      const w = el.clientWidth, h = el.clientHeight;
      if (!w || !h) return;
      renderer.setSize(w, h, false);
      camera.aspect = w / h;
      // Frame the whole figure with a margin, whichever of its height or width (turned) limits.
      const half = THREE.MathUtils.degToRad(camera.fov / 2);
      const reach = Math.max(size.y * 0.53, Math.max(size.x, size.z) * 0.53 / camera.aspect);
      camera.position.set(0, size.y * 0.5, reach / Math.tan(half) + Math.max(size.x, size.z) / 2);
      camera.lookAt(0, size.y * 0.5, 0);
      camera.updateProjectionMatrix();
      request();
    };
    const resize = new ResizeObserver(fit);
    resize.observe(el);

    api.current = {
      set(i, s) {
        solid.geometry = geometries[i];
        shellMesh.visible = s !== null && s !== i;
        if (s !== null) shellMesh.geometry = geometries[s];
        studio.key.shadow.needsUpdate = true;
        request();
      },
      turn(deg) { angle = deg; turntable.rotation.y = THREE.MathUtils.degToRad(angle); studio.key.shadow.needsUpdate = true; request(); },
    };

    // Drag to turn the form; the arrow keys do the same when the figure has focus.
    let drag: { x: number; a: number } | null = null;
    const down = (e: PointerEvent) => { drag = { x: e.clientX, a: angle }; el.setPointerCapture(e.pointerId); };
    const move = (e: PointerEvent) => { if (drag) api.current?.turn(drag.a + (e.clientX - drag.x) * 0.6); };
    const up = () => { drag = null; };
    const key = (e: KeyboardEvent) => {
      if (e.key === "ArrowLeft" || e.key === "ArrowRight") { e.preventDefault(); api.current?.turn(angle + (e.key === "ArrowLeft" ? -15 : 15)); }
    };
    el.addEventListener("pointerdown", down);
    el.addEventListener("pointermove", move);
    el.addEventListener("pointerup", up);
    el.addEventListener("pointercancel", up);
    el.addEventListener("keydown", key);
    return () => {
      cancelAnimationFrame(raf);
      resize.disconnect();
      el.removeEventListener("pointerdown", down);
      el.removeEventListener("pointermove", move);
      el.removeEventListener("pointerup", up);
      el.removeEventListener("pointercancel", up);
      el.removeEventListener("keydown", key);
      api.current = null;
      for (const g of geometries) g.dispose();
      solidMaterial.dispose(); shellMaterial.dispose(); floor.dispose(); studio.dispose();
      renderer.dispose();
      renderer.domElement.remove();
    };
  }, [mesh]);

  useEffect(() => { api.current?.set(shown, shell); }, [shown, shell, mesh]);

  return <div className="fi-figure">
    <div className="fi-canvas" ref={host} role="img" aria-label={label} tabIndex={0} />
    <div className="fi-turn" role="group" aria-label="Turn the form">
      {([["Front", 0], ["Side", 90], ["Back", 180]] as const).map(([t, d]) =>
        <button key={t} type="button" onClick={() => api.current?.turn(d)}>{t}</button>)}
    </div>
  </div>;
}
