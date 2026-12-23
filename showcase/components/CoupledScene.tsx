"use client";

import { publishedGeometry, replayAsset } from "./replayAsset";
import { decodeRecording } from "./geometry-video/streamLoader";
import {useEffect,useRef} from "react";
import * as T from "three";
import {OrbitControls} from "three/addons/controls/OrbitControls.js";
import {fullControls} from "./atelier3d/viewControls";
import joint from "../public/exhibits/poses/ensemble.json";
import {dressCloth} from "./atelier3d/garment";
import {fabrics} from "./atelier3d/weave";
import {formMaterial,lightStudio,prepareRenderer,shadowFloor} from "./atelier3d/studio";
import {cuttingTable,displayFrame} from "./construction/replay";

export default function CoupledScene({frame,onReady,onError}:{frame:number;onReady:(key:string)=>void;onError:(key:string)=>void}){
  const host=useRef<HTMLDivElement>(null),step=useRef(frame),update=useRef<()=>void>(()=>{});
  useEffect(()=>{step.current=frame;update.current();},[frame]);
  useEffect(()=>{
    const el=host.current!,abort=new AbortController(),{signal}=abort;
    let renderer:T.WebGLRenderer;try{renderer=new T.WebGLRenderer({antialias:true,alpha:true});}catch{onError(joint.case);return;}
    renderer.setClearColor(0,0);prepareRenderer(renderer);
    const canvas=renderer.domElement;el.append(canvas);canvas.tabIndex=0;canvas.setAttribute("role","img");
    canvas.setAttribute("aria-label","Bolero and trousers sewn together in one cloth-contact simulation. Drag or use the arrow keys to turn it, right-drag or Shift with the arrow keys to move it, pinch, hold Control or Command while scrolling, or use plus and minus to zoom. Home resets the view.");
    const scene=new T.Scene(),camera=new T.OrthographicCamera(-1,1,1,-1,.01,6);
    const controls=new OrbitControls(camera,canvas);controls.target.set(0,-.056,.067);camera.position.set(.7,.17,1.7);controls.update();
    controls.minZoom=.7;controls.maxZoom=4;controls.minPolarAngle=.2;controls.maxPolarAngle=1.73; // Never from under the floor.
    const draw=()=>renderer.render(scene,camera);
    const lost=(e:Event)=>{e.preventDefault();onError(joint.case);};
    controls.addEventListener("change",draw);canvas.addEventListener("webglcontextlost",lost);
    // The point the camera was last aimed at for the frame on show; the visitor moves the view from there.
    const aim=controls.target.clone();
    const follow=(focus:T.Vector3)=>{
      const shift=focus.clone().sub(aim);camera.position.add(shift);controls.target.add(shift);aim.copy(focus);view.retarget(aim);controls.update();
    };
    // On the table, the pieces are fitted again to the way the camera then faces.
    const home=()=>{camera.zoom=1;camera.updateProjectionMatrix();controls.target.copy(aim);camera.position.set(.7,.226,1.633).add(aim);controls.update();draw();relay();};
    const view=fullControls(controls,canvas,{paint:draw,home,turnKeys:true,labels:()=>({top:48,bottom:46})});
    // Half the figure's height and half its width; set from the body once it has loaded, so the whole figure is in view.
    let tall=.359,wide=.31;
    const resize=()=>{const w=el.clientWidth,h=el.clientHeight;if(!w||!h)return;const a=w/h,half=Math.max(tall,wide/a);
      Object.assign(camera,{left:-half*a,right:half*a,top:half,bottom:-half});camera.updateProjectionMatrix();renderer.setSize(w,h,false);draw();};
    // A view of another shape lays the pieces out again.
    let relay=()=>{};
    const observer=new ResizeObserver(()=>{resize();relay();});observer.observe(el);resize();
    const studio=lightStudio(renderer,scene,"warm");
    const inset=.0025,body=new T.BufferGeometry(),form=formMaterial(undefined,{inset});
    const disposables:{dispose():void}[]=[];
    async function loadEnsembleData(upper: { vertices: number; triangles: number[]; panels: Record<string, [number, number]>; seams: Record<string, { side_a: number[]; side_b: number[] }> }, lower: { vertices: number; triangles: number[]; panels: Record<string, [number, number]>; seams: Record<string, { side_a: number[]; side_b: number[] }> }) {
      const n = upper.vertices + lower.vertices;
      // Keep both layers in the same recorded coordinate system at every sewn pose.
      if (typeof DecompressionStream !== "undefined") {
        try {
          const [bodyResp, assembly, precision] = await Promise.all([
            publishedGeometry("/exhibits/poses/ensemble-body.bin.gz", signal),
            publishedGeometry("/exhibits/poses/ensemble.assembly.fp32z", signal),
            publishedGeometry("/exhibits/poses/ensemble.fp32z", signal),
          ]);
          const bodyRaw = new Uint8Array(await bodyResp.arrayBuffer());
          const bodyBuf = (bodyRaw[0] === 31 && bodyRaw[1] === 139)
            ? await new Response(new Blob([bodyRaw]).stream().pipeThrough(new DecompressionStream("gzip"))).arrayBuffer()
            : bodyRaw.buffer.slice(bodyRaw.byteOffset, bodyRaw.byteOffset + bodyRaw.byteLength);
          const firstSewn = joint.phases.fold + joint.phases.zip - 1;
          const head = new DataView(bodyBuf);
          const bn = head.getUint32(0, true), bi = head.getUint32(4, true);
          if (bodyBuf.byteLength !== 8 + bn * 12 + bi * 4) throw Error("Corrupt ensemble body slice");
          if (joint.counts[0] !== upper.vertices || joint.counts[1] !== lower.vertices) throw Error("Mismatched outfit stream stride");
          const bodyXYZ = new Float32Array(bodyBuf, 8, bn * 3);
          const bodyIndex = new Uint32Array(bodyBuf, 8 + bn * 12, bi);
          const packed = await decodeRecording(assembly, precision, n * 3, joint.frames, firstSewn);
          return { bodyXYZ, bodyIndex, packed };
        } catch (err) {
          if (signal.aborted) throw err;
        }
      }
      const data = await replayAsset("/exhibits/poses/ensemble.gz", joint.geometryIntegrity, signal)
        .then(r => new Response(r.body!.pipeThrough(new DecompressionStream("gzip"))).arrayBuffer());
      const head = new DataView(data), bn = head.getUint32(0, true), bi = head.getUint32(4, true);
      return {
        bodyXYZ: new Float32Array(data, 8, bn * 3),
        bodyIndex: new Uint32Array(data, 8 + bn * 12, bi),
        packed: new Float32Array(data, 8 + bn * 12 + bi * 4),
      };
    }
    Promise.all((["bolero","trousers"] as const).map(name=>replayAsset("/exhibits/"+name+".json",joint.layoutIntegrity[name],signal).then(r=>r.json())))
      .then(async ([upper,lower])=>{
        const loaded = await loadEnsembleData(upper, lower);
        return [loaded, upper, lower] as const;
      }).then(([{ bodyXYZ, bodyIndex, packed },upper,lower])=>{
      if(signal.aborted)return;
      const n=upper.vertices+lower.vertices;
      body.setAttribute("position",new T.Float32BufferAttribute(bodyXYZ,3));body.setIndex(new T.BufferAttribute(bodyIndex,1));body.rotateX(-Math.PI/2);body.computeVertexNormals();
      const figure=new T.Mesh(body,form);figure.castShadow=figure.receiveShadow=true;scene.add(figure);
      body.computeBoundingBox();body.computeBoundingSphere();
      studio.frame(body.boundingSphere!.center,body.boundingSphere!.radius);
      const box=body.boundingBox!,middle=box.getCenter(new T.Vector3()),extent=box.getSize(new T.Vector3());
      tall=extent.y*.54;wide=Math.max(extent.x,extent.z)*.56;
      follow(new T.Vector3(0,middle.y,middle.z));resize();
      const floor=shadowFloor(body.boundingBox!.min.y-.0005);scene.add(floor.mesh);disposables.push(floor);
      // The first native sample supplies flat pattern coordinates. Bolero vertices come first.
      if(packed.length!==n*3*joint.frames)throw Error("Mismatched native outfit cache");
      const last=(joint.frames-1)*n*3;
      // The form stays fixed throughout the recording. Match the inset used by
      // its shader once, and constrain both skins only while the form is visible.
      const {position,normal}=body.attributes;
      const surface={points:Float32Array.from(position.array,(v,i)=>v-inset*normal.array[i]),triangles:bodyIndex};
      let displayed=-1,onTable=false;
      relay=()=>{if(onTable){displayed=-1;update.current();}};
      // Right-handed Z-up, front -Y → right-handed Y-up, front +Z.
      const upright=(from:number,count:number,out=new Float32Array(count*3))=>{
        for(let i=0;i<count*3;i+=3){out[i]=packed[from+i];out[i+1]=packed[from+i+2];out[i+2]=-packed[from+i+1];}
        return out;};
      const garments=([[upper,0,fabrics.greenWool,"braid"],[lower,upper.vertices,fabrics.rustTwill,"hem"]] as const).map(([layout,start,fabric,edge])=>{
        const flat=new Float32Array(layout.vertices*2);
        for(let i=0;i<layout.vertices;i++){flat[i*2]=packed[(start+i)*3];flat[i*2+1]=packed[(start+i)*3+2];}
        const garment=dressCloth({vertices:layout.vertices,triangles:layout.triangles,seams:Object.values(layout.seams),panels:layout.panels},
          flat,fabric,{sewn:upright(last+start*3,layout.vertices),edge,roundOutline:true,
            form:()=>figure.visible?surface:undefined});
        scene.add(garment.mesh);disposables.push(garment);
        return {garment,start,points:new Float32Array(layout.vertices*3)};
      });
      const xyz=new Float32Array(n*3),ranges:number[][]=[];
      for(const [layout,start] of [[upper,0],[lower,upper.vertices]] as const)
        for(const [a,b] of Object.values(layout.panels) as number[][])ranges.push([a+start,b+start]);
      const arrange=cuttingTable(upright(0,n,xyz),ranges,upright((joint.phases.fold-1)*n*3,n));
      update.current=()=>{const index=displayFrame(Math.round((joint.frames-1)*step.current/135),joint.phases);
        // All zip ticks hold the same wrapped panels, including on a reverse scrub.
        if(index===displayed)return;
        displayed=index;
        const board=new T.Box3(),tracking=index<joint.phases.fold;
        figure.visible=floor.mesh.visible=!tracking;
        upright(index*n*3,n,xyz);if(tracking)arrange(xyz,view.shape(el.clientWidth,el.clientHeight));
        for(const {garment,start,points} of garments){
          garment.shell.detail=index>=joint.phases.fold+joint.phases.zip-1?1:0;
          points.set(xyz.subarray(start*3,start*3+points.length));garment.update(points);
          if(tracking)board.union(new T.Box3().setFromBufferAttribute(new T.BufferAttribute(points,3)));
        }
        // The pieces always fill the view, and a zoom or a shift set for them does not carry over to the figure.
        if(tracking||onTable){camera.zoom=1;camera.position.add(aim).sub(controls.target);controls.target.copy(aim);controls.update();}
        onTable=tracking;view.face(onTable);studio.table(onTable);
        const fit=tracking?view.extents(board,el.clientWidth,el.clientHeight):null;
        tall=fit?fit.half:extent.y*.54;wide=fit?0:Math.max(extent.x,extent.z)*.56;
        // Follow the subject, keeping however far the visitor has moved the view.
        follow(fit?fit.aim:middle);resize();
        canvas.dataset.nativeFrame=String(index);draw();};
      update.current();canvas.dataset.run=joint.case;canvas.dataset.full="true";canvas.dataset.coupled="true";onReady(joint.case);
    }).catch(()=>{if(!signal.aborted)onError(joint.case);});
    return ()=>{abort.abort();update.current=()=>{};observer.disconnect();view.dispose();controls.dispose();canvas.removeEventListener("webglcontextlost",lost);
      for(const item of disposables)item.dispose();
      body.dispose();form.dispose();studio.dispose();renderer.dispose();renderer.forceContextLoss();canvas.remove();};
  },[onReady,onError]);
  return <div className="dr-canvas" ref={host}/>;
}
