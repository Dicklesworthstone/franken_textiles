import * as THREE from "three";
import { publishedGeometry } from "./replayAsset";
import { decodeRecording } from "./geometry-video/streamLoader";
import { dressCloth } from "./atelier3d/garment";
import { fabrics } from "./atelier3d/weave";
import {cuttingTable,sampleIndex} from "./construction/replay";

export type Garment = "bolero" | "trousers";
export type StudioMode = "cloth" | "construction" | "strain" | "contact";
export type PanelOutline = { name: string; path: string; box: string; color: string };

export type Exhibit = {
  vertices: number;
  triangles: number[];
  panels: Record<string, [number, number]>;
  seams: Record<string, { side_a: number[]; side_b: number[] }>;
  frames: number[];
  phases: {fold:number; zip:number};
  sourceFrames: number;
  strainRgb: ArrayLike<number>;
  summary: { edgeStrainPercent: { min: number; max: number; p95: number } };
};

// One small repeat tile, anchored to the flat board so the weave follows the panels.
export function weaveTexture() {
  const side = 64;
  const data = new Uint8Array(side * side * 4);
  for (let y = 0; y < side; y++) {
    for (let x = 0; x < side; x++) {
      const warp = Math.floor(x / 8);
      const weft = Math.floor(y / 8);
      const ridge = ((warp + weft) % 2 ? x : y) % 8;
      const value = Math.round(191 + 55 * Math.sin((ridge + 0.5) * Math.PI / 8));
      const i = 4 * (y * side + x);
      data.set([value, value, value, 255], i);
    }
  }
  const map = new THREE.DataTexture(data, side, side, THREE.RGBAFormat);
  map.colorSpace = THREE.SRGBColorSpace;
  map.wrapS = map.wrapT = THREE.RepeatWrapping;
  map.generateMipmaps = true;
  map.minFilter = THREE.LinearMipmapLinearFilter;
  map.magFilter = THREE.LinearFilter;
  map.needsUpdate = true;
  return map;
}

export async function loadGarment(garment: Garment, signal: AbortSignal) {
  const root = `/exhibits/${garment}`;
  const data: Exhibit = await publishedGeometry(root + ".json", signal).then((r) => r.json());
  // Keep assembly exact too. Even a small error in the last unsewn sample
  // changes the apparent velocity at the join.
  if (typeof DecompressionStream !== "undefined") {
    try {
      const [assembly, precision] = await Promise.all([
        publishedGeometry(root + ".assembly.fp32z", signal), publishedGeometry(root + ".fp32z", signal),
      ]);
      const firstSewn = data.frames.findIndex(f => f >= data.phases.fold + data.phases.zip - 1);
      const packed = await decodeRecording(assembly, precision, data.vertices * 3, data.frames.length, firstSewn);
      return createGarmentMesh(data, packed);
    } catch (err) {
      if (signal.aborted) throw err;
    }
  }
  const buffer = await publishedGeometry(root + ".bin", signal).then((r) => r.arrayBuffer());
  return createGarmentMesh(data, new Float32Array(buffer));
}

export function createGarmentMesh(data: Exhibit, frames: Float32Array, onBody = false, loads?: Float32Array) {
  const stride = data.vertices * 3;
  if (!stride || frames.length !== stride * data.frames.length ||
      data.strainRgb.length !== stride || data.frames[0] !== 0 ||
      data.frames.at(-1) !== data.sourceFrames - 1) {
    throw new Error("Incomplete garment replay");
  }
  const geometry = new THREE.BufferGeometry();
  const endpoint = frames.subarray(frames.length - stride);
  // Right-handed Z-up, front -Y → right-handed Y-up, front +Z.
  function upright(index: number, out: Float32Array) {
    const a = index * stride;
    for (let j = 0; j < stride; j += 3) {
      out[j] = frames[a+j];
      out[j+1] = frames[a+j+2];
      out[j+2] = -frames[a+j+1];
    }
  }
  const boardPoints = new Float32Array(stride);
  upright(0, boardPoints);
  const arrange = cuttingTable(boardPoints, Object.values(data.panels));
  // Fit all bends to one sphere around the flat board's centre. This keeps
  // framing stable through the hold and allows rotation at the default zoom.
  const table = new THREE.Sphere();
  if (onBody) {
    const point = new THREE.Vector3();
    let radiusSq = 0;
    for (let i = 0; i < data.frames.length && data.frames[i] < data.phases.fold; i++) {
      if (i > 0) upright(i, boardPoints);
      arrange(boardPoints);
      if (i === 0) new THREE.Box3().setFromArray(boardPoints).getCenter(table.center);
      for (let j = 0; j < stride; j += 3) {
        radiusSq = Math.max(radiusSq, point.fromArray(boardPoints, j).distanceToSquared(table.center));
      }
    }
    table.radius = Math.sqrt(radiusSq);
  }
  geometry.setIndex(data.triangles);
  const position = new THREE.Float32BufferAttribute(new Float32Array(stride), 3);
  position.setUsage(THREE.DynamicDrawUsage);
  geometry.setAttribute("position", position);
  // The first frame is the flat pattern board: its x and z are each vertex's place on the cut piece, in metres.
  const flat = new Float32Array(data.vertices * 2);
  for (let i = 0; i < data.vertices; i++) {
    flat[i * 2] = frames[i * 3];
    flat[i * 2 + 1] = frames[i * 3 + 2];
  }
  const panelColors = new Float32Array(stride);
  const palette = ["#e3b24a", "#71a989", "#df8269", "#718cab", "#cfbc9b", "#c384aa", "#7db5bd"];
  // Count edges once on the flat board. Only exterior edges belong to the panel silhouette.
  const boundary = new Map<number,number>();
  for (let t=0; t<data.triangles.length; t+=3) for (let j=0;j<3;j++){
    const a=data.triangles[t+j], b=data.triangles[t+(j+1)%3];
    const key=Math.min(a,b)*data.vertices+Math.max(a,b);
    boundary.set(key,(boundary.get(key)??0)+1);
  }
  const outer=[...boundary].filter(([,count])=>count===1).map(([key])=>[Math.floor(key/data.vertices),key%data.vertices]);
  const panels: PanelOutline[]=Object.entries(data.panels).map(([name,[start,end]],i)=>{
    const flat=(v:number)=>[frames[v*3]*1000,-frames[v*3+2]*1000];
    const edges=outer.filter(([a,b])=>a>=start && b<end);
    const coords=edges.flatMap(([a,b])=>[flat(a),flat(b)]);
    const xs=coords.map(p=>p[0]), ys=coords.map(p=>p[1]);
    const x=Math.min(...xs),y=Math.min(...ys),w=Math.max(...xs)-x,h=Math.max(...ys)-y;
    const pad=Math.max(w,h)*.05;
    return {name,color:palette[i%palette.length],path:edges.map(([a,b])=>"M"+flat(a).join(",")+"L"+flat(b).join(",")).join(" "),
      box:[x-pad,y-pad,w+2*pad,h+2*pad].join(" ")};
  });
  for (const [index, [start, end]] of Object.values(data.panels).entries()) {
    const color = new THREE.Color(palette[index % palette.length]);
    for (let i = start; i < end; i++) color.toArray(panelColors, i * 3);
  }
  const strainColors = new Float32Array(stride);
  const rgb = new THREE.Color();
  for (let i = 0; i < stride; i += 3) {
    rgb.setRGB(data.strainRgb[i] / 255, data.strainRgb[i + 1] / 255, data.strainRgb[i + 2] / 255, THREE.SRGBColorSpace);
    rgb.toArray(strainColors, i);
  }
  // The garment itself: a shell with thickness, woven on the grain, seams and edges finished.
  const dressed = dressCloth({ vertices: data.vertices, triangles: data.triangles, seams: Object.values(data.seams), panels: data.panels },
    flat, onBody ? fabrics.greenWool : fabrics.madderWool,
    { sewn: endpoint, edge: onBody ? "braid" : "hem", roundOutline: !onBody });
  const shell = dressed.shell;
  const displayThickness = shell.thickness;
  shell.attribute("color", panelColors, 3, true);
  const contactColors = loads && new Float32Array(stride);
  if (loads && contactColors) {
    const palette = ["#23394c","#56b7ad","#f4c06d","#b42d32"].map(v=>new THREE.Color(v));
    const stops = [0,.02,.1,1];
    loads.forEach((v,i)=>{
      const end=v<=stops[1]?1:v<=stops[2]?2:3;
      rgb.lerpColors(palette[end-1],palette[end],Math.min(1,(v-stops[end-1])/(stops[end]-stops[end-1]))).toArray(contactColors,i*3);
    });
  }

  const cut = new THREE.MeshStandardMaterial({
    vertexColors: true, side: THREE.DoubleSide, roughness: 0.93,
    polygonOffset: true, polygonOffsetFactor: 1, polygonOffsetUnits: 1,
  });
  // Lit like the cloth, so the folds and the jacket's shape still read under the colour scale.
  const strain = new THREE.MeshStandardMaterial({
    vertexColors: true, side: THREE.DoubleSide, roughness: 0.88, metalness: 0,
    polygonOffset: true, polygonOffsetFactor: 1, polygonOffsetUnits: 1,
  });
  const group = new THREE.Group();
  const fabric = dressed.mesh;
  const woven = dressed.materials, cutAll = [cut, cut, cut], strainAll = [strain, strain, strain];
  const lattice = new THREE.MeshBasicMaterial({
    color: "#ffdfad", side: THREE.DoubleSide, wireframe: true,
    transparent: true, opacity: 0.38, depthWrite: false,
  });
  const wire = new THREE.Mesh(geometry, lattice);
  const edges: number[] = [];
  for (const { side_a, side_b } of Object.values(data.seams)) {
    for (const side of [side_a, side_b]) {
      for (let i = 1; i < side.length; i++) edges.push(side[i - 1], side[i]);
    }
  }
  const seamGeometry = new THREE.BufferGeometry();
  seamGeometry.setAttribute("position", position);
  seamGeometry.setIndex(edges);
  const thread = new THREE.LineBasicMaterial({
    color: "#ffdfaa", transparent: true, opacity: 0.73, depthWrite: false,
  });
  const seams = new THREE.LineSegments(seamGeometry, thread);
  wire.renderOrder = 1;
  seams.renderOrder = 2;
  // The bound moves at every frame; the camera is always composed around the entire exhibit.
  fabric.frustumCulled = wire.frustumCulled = seams.frustumCulled = false;
  group.add(fabric, wire, seams);
  const seamNames = Object.keys(data.seams).sort();
  const capacity = Math.max(0, ...Object.values(data.seams).flatMap(s => [s.side_a.length, s.side_b.length]));
  // Both sides share the animated vertex buffer. Fixed screen-size dots remain legible from the
  // board to the sewn endpoint, where the larger outer dot is visible around the smaller one.
  function markSide(color: number, diameter: number, order: number) {
    const path = new THREE.BufferGeometry();
    path.setAttribute("position", position);
    const indices = new THREE.BufferAttribute(new Uint32Array(capacity), 1);
    path.setIndex(indices);
    const ink = new THREE.LineBasicMaterial({ color, toneMapped: false, depthTest: false, depthWrite: false });
    const dot = new THREE.PointsMaterial({ color, size: diameter, sizeAttenuation: false,
      toneMapped: false, depthTest: false, depthWrite: false });
    dot.onBeforeCompile = (shader) => {
      shader.fragmentShader = shader.fragmentShader.replace("#include <clipping_planes_fragment>",
        "#include <clipping_planes_fragment>\nif (distance(gl_PointCoord, vec2(0.5)) > 0.5) discard;");
    };
    const line = new THREE.Line(path, ink);
    const points = new THREE.Points(path, dot);
    line.renderOrder = order;
    points.renderOrder = order + 1;
    line.frustumCulled = points.frustumCulled = line.visible = points.visible = false;
    group.add(line, points);
    return {
      select(side: number[] | undefined) {
        line.visible = points.visible = !!side;
        if (!side) return;
        indices.array.set(side);
        indices.needsUpdate = true;
        path.setDrawRange(0, side.length);
      },
      dispose() { path.dispose(); ink.dispose(); dot.dispose(); },
    };
  }
  const sideA = markSide(0x40f3ee, 9, 3);
  const sideB = markSide(0xffb44c, 5, 5);
  let selected: Exhibit["seams"][string] | undefined;
  let lastFrame = -1;
  let sampledFrame = 0;
  let lastSpread = -1;
  let colorMode: StudioMode = "construction";
  let highlighted = "";
  const size = new THREE.Vector3();
  const center = new THREE.Vector3();
  function pose(mode: StudioMode, time: number, showWire: boolean, aspect: number, seam?: string, spread = 0, panel = "") {
    const endpointView = mode === "strain" || mode === "contact";
    const sourceFrame = (endpointView ? 1 : THREE.MathUtils.clamp(time, 0, 1)) * (data.sourceFrames - 1);
    const index = sampleIndex(data.frames, data.phases, sourceFrame);
    const separation = mode === "construction" ? THREE.MathUtils.clamp(spread, 0, 1) : 0;
    const moved = lastFrame !== index || lastSpread !== separation;
    if (moved) {
      sampledFrame=data.frames[index];
      const points = position.array as Float32Array;
      upright(index, points);
      if(data.frames[index]<data.phases.fold || separation>0)arrange(points,.035+.14*separation);
      position.needsUpdate = true;
      geometry.computeBoundingBox();
      geometry.boundingBox!.getSize(size);
      geometry.boundingBox!.getCenter(center);
      lastFrame = index;
      lastSpread = separation;
    }
    const thickness = mode === "cloth" && !showWire ? displayThickness : 0;
    if (moved || thickness !== shell.thickness) {
      shell.thickness = thickness;
      shell.detail = sampledFrame >= data.phases.fold + data.phases.zip - 1 ? 1 : 0;
      shell.update(position.array);
    }
    if (!onBody) {
      const scale = 1.66 / Math.max(size.y + size.z * 0.16, Math.hypot(size.x, size.z) / aspect, 0.001);
      group.scale.setScalar(scale);
      group.position.copy(center).multiplyScalar(-scale);
    }
    fabric.material = endpointView ? strainAll : mode === "construction" ? cutAll : woven;
    const focus = mode === "construction" && Object.hasOwn(data.panels,panel) ? panel : "";
    if (colorMode !== mode || highlighted !== focus) {
      highlighted=focus;
      colorMode = mode;
      const shown = (mode==="contact" && contactColors ? contactColors : mode==="strain" ? strainColors : panelColors).slice();
      if (focus) {
        const [start,end]=data.panels[focus];
        const muted=new THREE.Color("#465052");
        for(let v=0;v<data.vertices;v++) if(v<start || v>=end) muted.toArray(shown,v*3);
      }
      shell.attribute("color", shown, 3, true);
    }
    const pair = mode === "construction" && seam && Object.hasOwn(data.seams, seam) ? data.seams[seam] : undefined;
    if (selected !== pair) {
      selected = pair;
      sideA.select(pair?.side_a);
      sideB.select(pair?.side_b);
      cut.color.setHex(pair ? 0x747b79 : 0xffffff);
      lattice.opacity = pair ? 0.12 : 0.38;
    }
    wire.visible = showWire;
    // On the woven cloth a seam is shown by the cloth itself. The drawn seam lines belong to the cut-panel diagram.
    seams.visible = mode === "construction" && !pair;
  }
  return { group, pose, table, get sampledFrame(){return sampledFrame;}, seamNames, panels, strainRange: data.summary.edgeStrainPercent, dispose() {
    geometry.dispose();
    seamGeometry.dispose();
    sideA.dispose();
    sideB.dispose();
    dressed.dispose();
    for (const material of [cut, strain, lattice, thread]) material.dispose();
  }};
}
