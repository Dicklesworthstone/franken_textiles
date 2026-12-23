import * as THREE from "three";
import { capturePixelRatio } from "./capture-resolution";
import { RoomEnvironment } from "three/addons/environments/RoomEnvironment.js";
import { weaveMaps } from "./weave";

// One lighting set-up for every figure on the site: soft light from all round, a warm key light
// that casts the fold shadows, and a cool rim light that separates the figure from the backdrop.

export function prepareRenderer(renderer: THREE.WebGLRenderer) {
  renderer.setPixelRatio(capturePixelRatio(2));
  renderer.outputColorSpace = THREE.SRGBColorSpace;
  renderer.toneMapping = THREE.ACESFilmicToneMapping;
  renderer.toneMappingExposure = 1.02;
  renderer.shadowMap.enabled = true;
  renderer.shadowMap.type = THREE.PCFShadowMap;   // hardware-filtered; softness comes from shadow.radius
}

/** Khronos Neutral without its toe: a dye is shown at its own value and only the highlights above .76 are
 * compressed. The toe takes the 4 % reflection of a glossy surface back out of every colour. Wool has almost none,
 * so it turned navy ultramarine and took the grey out of bottle green. */
export function dyeToneMapping() {
  const empty = "vec3 CustomToneMapping( vec3 color ) { return color; }", chunks = THREE.ShaderChunk as Record<string, string>;
  chunks.tonemapping_pars_fragment = chunks.tonemapping_pars_fragment.replace(empty, `vec3 CustomToneMapping( vec3 color ) {
  color *= toneMappingExposure;
  float peak = max(color.r, max(color.g, color.b));
  if (peak < .76) return color;
  float shown = 1. - .0576 / (peak - .52);
  return mix(color * (shown / peak), vec3(shown), 1. - 1. / (.15 * (peak - shown) + 1.));
}`);
  return THREE.CustomToneMapping;
}

/** Short-range ambient occlusion for the dressed orthographic view. The shadow
 * map only sees the key light. A cuff or cord also screens some of the room.
 * Use the resolved depth from the same draw, including the actual trim. */
export function costumeShadows(renderer: THREE.WebGLRenderer) {
  const gl = renderer.getContext();
  if (!(gl instanceof WebGL2RenderingContext) || !gl.getExtension("EXT_color_buffer_float")) return;
  // Keep the canvas's antialiasing at the silhouette and around fine threads.
  // Both attachments must support the same count. Three uses a 24-bit
  // depth renderbuffer for the unsigned-int depth texture below.
  const supported = (format: number): Int32Array | null =>
    gl.getInternalformatParameter(gl.RENDERBUFFER, format, gl.SAMPLES);
  const colourSamples = supported(gl.RGBA16F), depthSamples = supported(gl.DEPTH_COMPONENT24);
  const samples = [4, 2].find(n => colourSamples?.includes(n) && depthSamples?.includes(n));
  if (!samples) return;
  const depth = new THREE.DepthTexture(1, 1, THREE.UnsignedIntType);
  const target = new THREE.WebGLRenderTarget(1, 1, { depthTexture: depth, samples, type: THREE.HalfFloatType,
    minFilter: THREE.NearestFilter, magFilter: THREE.NearestFilter });
  const size = new THREE.Vector2(), scale = new THREE.Vector2();
  const material = new THREE.ShaderMaterial({
    depthTest: false, depthWrite: false,
    uniforms: { image: { value: target.texture }, depths: { value: depth }, scale: { value: scale } },
    vertexShader: "void main() { gl_Position = vec4(position.xy, 0., 1.); }",
    fragmentShader: `
      uniform sampler2D image, depths;
      uniform vec2 scale; // metres per pixel and metres per unit depth
      float rise(vec2 uv, vec2 stepUV, float base) {
        return (base - texture2D(depths, uv + stepUV).r) * scale.y;
      }
      float slope(vec2 uv, vec2 stepUV, float base) {
        float a = rise(uv, stepUV, base), b = -rise(uv, -stepUV, base);
        return abs(a - b) < scale.x ? .5 * (a + b) : abs(a) < abs(b) ? a : b;
      }
      void main() {
        vec2 pixel = 1. / vec2(textureSize(depths, 0));
        vec2 uv = gl_FragCoord.xy * pixel;
        vec4 colour = texture2D(image, uv);
        if (colour.a == 0.) { gl_FragColor = colour; return; }
        // Resolve linear MSAA coverage before tone mapping. The transparent
        // canvas expects premultiplied sRGB after the output transfer.
        colour.rgb /= colour.a;
        float d = texture2D(depths, uv).r;
        if (d < 1.) {
          // Prefer the continuous side at an edge. On a plane, tilted or flat,
          // every neighbour lies in the tangent plane and contributes zero.
          vec3 n = normalize(vec3(-slope(uv, vec2(pixel.x, 0.), d),
                                  -slope(uv, vec2(0., pixel.y), d), scale.x));
          float sum = 0.;
          vec2 axis = vec2(1., 0.);
          for (int i = 0; i < 8; ++i) {
            float horizon = 0.;
            for (int j = 0; j < 3; ++j) {
              float radius = j == 0 ? .0025 : j == 1 ? .007 : .017;
              vec2 offset = round(axis * max(1., radius / scale.x));
              vec3 delta = vec3(offset * scale.x, rise(uv, offset * pixel, d));
              float distanceM = length(delta);
              float facing = (dot(n, delta) - .00016) / distanceM;
              horizon = max(horizon, facing * (1. - smoothstep(.005, .035, distanceM)));
            }
            sum += horizon;
            axis = mat2(.707107, .707107, -.707107, .707107) * axis;
          }
          colour.rgb *= exp(-1.65 * sum / 8.);
        }
        gl_FragColor = colour;
        #include <tonemapping_fragment>
        #include <colorspace_fragment>
        gl_FragColor.rgb *= colour.a;
      }`,
  });
  const quad = new THREE.Mesh(new THREE.PlaneGeometry(2, 2), material);
  quad.frustumCulled = false;
  return {
    draw(scene: THREE.Scene, camera: THREE.OrthographicCamera) {
      renderer.getDrawingBufferSize(size);
      // Avoid allocating a large floating-point multisample target for a print capture.
      if (!size.x || !size.y || size.x * size.y > 2_500_000) {
        if (target.width > 1 || target.height > 1) target.setSize(1, 1);
        return renderer.render(scene, camera);
      }
      target.setSize(size.x, size.y);
      scale.set((camera.top - camera.bottom) / (camera.zoom * size.y), camera.far - camera.near);
      renderer.setRenderTarget(target);
      try { renderer.render(scene, camera); }
      finally { renderer.setRenderTarget(null); }
      renderer.render(quad, camera);
    },
    dispose() { target.dispose(); quad.geometry.dispose(); material.dispose(); },
  };
}

export interface StudioLight {
  key: THREE.DirectionalLight;
  /** Aim the key light's shadow at a subject of this centre and radius (metres). */
  frame(center: THREE.Vector3, radius: number): void;
  /** Light the cutting table: a piece that turns over there shows a side the key light does not reach. */
  table(on: boolean): void;
  dispose(): void;
}

export function lightStudio(renderer: THREE.WebGLRenderer, scene: THREE.Scene, tone: "warm" | "cool" = "warm"): StudioLight {
  const pmrem = new THREE.PMREMGenerator(renderer);
  const room = new RoomEnvironment();
  const environment = pmrem.fromScene(room, 0.04).texture;
  room.dispose();
  pmrem.dispose();
  scene.environment = environment;
  scene.environmentIntensity = 0.4;
  const key = new THREE.DirectionalLight(tone === "warm" ? 0xfff0dc : 0xf2f6ff, 3.0);
  key.castShadow = true;
  key.shadow.mapSize.set(2048, 2048);
  key.shadow.radius = 4;
  key.shadow.bias = -0.00012;
  key.shadow.normalBias = 0.0022;
  const rim = new THREE.DirectionalLight(tone === "warm" ? 0xdfeeff : 0xfff1dd, 0.9);
  const fill = new THREE.DirectionalLight(0xffffff, 0.22);
  scene.add(key, key.target, rim, fill);
  // High and well to one side, so that folds throw shadows across the cloth.
  const direction = new THREE.Vector3(-0.78, 0.98, 0.5).normalize();
  function frame(center: THREE.Vector3, radius: number) {
    key.target.position.copy(center);
    key.position.copy(center).addScaledVector(direction, radius * 3);
    rim.position.copy(center).add(new THREE.Vector3(0.9, 0.7, -1.2).multiplyScalar(radius * 2));
    fill.position.copy(center).add(new THREE.Vector3(0.8, 0.1, 1.1).multiplyScalar(radius * 2));
    const camera = key.shadow.camera;
    camera.left = camera.bottom = -radius * 1.08;
    camera.right = camera.top = radius * 1.08;
    camera.near = radius * 0.5;
    camera.far = radius * 5.5;
    camera.updateProjectionMatrix();
    key.shadow.needsUpdate = true;
  }
  frame(new THREE.Vector3(0, 0, 0), 0.6);
  return {
    key, frame,
    table(on) { fill.intensity = on ? 1.3 : 0.22; key.intensity = on ? 2.4 : 3.0; },
    dispose() {
      scene.remove(key, key.target, rim, fill);
      scene.environment = null;
      environment.dispose();
      key.shadow.dispose();
    },
  };
}

/**
 * The body is shown as a tailor's form: the fitted body's own shape, covered in unbleached linen as a
 * dressmaker's dummy is. It carries no skin, face or hair, because none of those come from the body model.
 *
 * `scale` is how many of the scene's units make a metre (1 for metres, 100 for a scene in centimetres), which
 * sets the size of the linen's weave. `inset` draws the form that far inside its own surface (in scene units),
 * for a scene whose flat cloth facets would otherwise let a curved limb show through.
 */
export function formMaterial(colour = "#bfb09a", { scale = 1, inset = 0 }: { scale?: number; inset?: number } = {}) {
  const maps = weaveMaps("plain"), linen = maps.colour;
  maps.normal.dispose();
  const material = new THREE.MeshPhysicalMaterial({
    color: colour, roughness: 1, metalness: 0, specularIntensity: 0.12,
    sheen: 0.35, sheenRoughness: 0.9, sheenColor: "#f4ead8", envMapIntensity: 0.85,
  });
  material.onBeforeCompile = shader => {
    shader.uniforms.linen = { value: linen };
    shader.vertexShader = "varying vec3 formAt; varying vec3 formFacing;\n" + shader.vertexShader.replace("#include <begin_vertex>",
      `#include <begin_vertex>\nformAt = position; formFacing = normal;${inset ? `\ntransformed -= objectNormal * ${inset.toFixed(5)};` : ""}`);
    // The weave is laid on from three sides and blended by which way the surface faces: a body has no pattern
    // coordinates of its own. About 1.6 mm from yarn to yarn, a coarse tailor's linen.
    shader.fragmentShader = "varying vec3 formAt; varying vec3 formFacing; uniform sampler2D linen;\n" + shader.fragmentShader.replace("#include <color_fragment>", `#include <color_fragment>
  vec3 facing = pow(abs(normalize(formFacing)), vec3(4.)); facing /= facing.x + facing.y + facing.z;
  vec3 at = formAt * ${(52 / scale).toFixed(4)};
  float weave = dot(facing, vec3(texture2D(linen, at.yz).r, texture2D(linen, at.xz).r, texture2D(linen, at.xy).r));
  diffuseColor.rgb *= .74 + .34 * weave;`);
  };
  material.customProgramCacheKey = () => "atelier-form-" + scale + "-" + inset;
  material.addEventListener("dispose", () => linen.dispose());
  return material;
}

/** A floor that shows only the figure's shadow, so the figure stands on the page's own backdrop. */
export function shadowFloor(y: number, opacity = 0.2) {
  const material = new THREE.ShadowMaterial({ opacity });
  const mesh = new THREE.Mesh(new THREE.CircleGeometry(1.6, 48), material);
  mesh.rotation.x = -Math.PI / 2;
  mesh.position.y = y;
  mesh.receiveShadow = true;
  return { mesh, dispose() { mesh.geometry.dispose(); material.dispose(); } };
}
