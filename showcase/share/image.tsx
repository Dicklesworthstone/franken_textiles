import { createHash } from "node:crypto";
import { readFile } from "node:fs/promises";
import { join } from "node:path";
import { ImageResponse } from "next/og";
import sharp from "sharp";
import { plates, type Plate, type PlateId } from "./catalog";

// A note drawn over a picture, in the picture's own pixels (after any crop): an outlined box, a measured line
// with its two ends, and a label at a point. Marks repeat a result the page itself computes; never invent one.
type Mark = { box?: [x: number, y: number, w: number, h: number]; line?: [x1: number, y1: number, x2: number, y2: number]; label?: string; at?: [x: number, y: number]; tone?: "chalk" | "rust" };
// brightness scales a render's lightness and lifts its colour a little (saturation 1.3); 1 keeps the lightness of
// a pale render on a mid-grey studio backdrop, which a lift would wash out against the paper card.
type Artwork = { file: string; crop?: [left: number, top: number, width: number, height: number]; contain?: string; preserveOutline?: boolean; position?: string; brightness?: number; marks?: Mark[] };
const raisedArmStudy = "public/fittings/bolero-raised-start.png";
// The photo workbench's sample: the sheet the engine found by its edges and the sleeve length it read
// (public/exhibits/measure/photo.json: corners, request a/b and result 199.9 ± 1.1 mm).
const sleeveMarks: Mark[] = [
  { box: [155.5, 185.5, 294, 416], label: "A4 · found by its edges", at: [155.5, 160], tone: "chalk" },
  { line: [878, 245, 878, 525], label: "199.9 ± 1.1 mm", at: [726, 372], tone: "rust" },
];
const art: Record<string, Artwork> = {
  "full-hand-cut": {file:"public/media/construction-bolero-full-hand-cut.jpg"},
  "full-hand-join": {file:"public/media/construction-bolero-full-hand-join.jpg"},
  "full-hand-sewn": {file:"public/media/construction-bolero-full-hand.jpg",crop:[620,120,2580,1900]},
  "full-hand-flat": {file:"public/media/construction-bolero-full-hand-cut.jpg",crop:[1000,220,1920,1820],contain:"#ece8df",preserveOutline:true},
  "blue-cut": {file:"public/media/construction-blue-cut.jpg"},
  "blue-join": {file:"public/media/construction-blue-join.jpg"},
  "bolero-settled": {file:"public/fittings/raised-start-revised.webp",crop:[0,96,1200,390]},
  "bolero-refused": {file:"public/fittings/raised-start-refused.webp",crop:[0,96,1200,390]},
  "bolero-back-cut": {file:raisedArmStudy,crop:[1541,72,434,360],contain:"#f5f1e7",preserveOutline:true},
  "eased-dress": {file:"public/media/construction-eased.jpg"},
  // centred on the dress, and clear of the film frame's caption letters at x < 480
  "eased-dress-tall": {file:"public/media/construction-eased.jpg",crop:[484,0,2872,2160]},
  "eased-flat": {file:"public/media/construction-eased-cut.jpg",crop:[960,200,1920,1760],contain:"#ece8df",preserveOutline:true},
  "eased-cut": {file:"public/media/construction-eased-cut.jpg"},
  "eased-join": {file:"public/media/construction-eased-join.jpg"},
  "skirt-column": {file:"public/atelier/column-680.webp"},
  "skirt-flare": {file:"public/atelier/form.webp"},
  "wrap-skirt": {file:"share/art/wrap-skirt.png",contain:"#ded8c6"},
  atelier: {file:"public/media/atelier-cover.webp"},
  pose: {file:"public/media/drape-room-mobile.webp"},
  load: {file:"public/media/drape-room-contact.webp"},
  "trouser-form": {file:"public/media/trouser-form.jpg",crop:[0,0,676,618]},
  dress: {file:"public/media/construction-sundress.jpg"},
  "sundress-compare": {file:"share/art/sundress-compare.png",contain:"#d3dfd4"},
  waistcoat: {file:"share/art/waistcoat.png",contain:"#ded8c6"},
  "waistcoat-inside-out": {file:"share/art/waistcoat-inside-out.png",contain:"#142127"},
  hussar: {file:"public/media/construction-blue.jpg"},
  regiments: {file:"public/media/wardrobe-hussar.jpg"},
  draft: {file:"share/art/draft.jpg",crop:[477,0,730,710]},
  cut: {file:"share/art/cut.jpg"},
  stitch: {file:"share/art/stitch.jpg"},
  strip: {file:"public/media/rig-strip.jpg",contain:"#afbeb6"},
  "friction-sled": {file:"share/art/friction-sled.png",contain:"#ded8c6"},
  cylinder: {file:"public/media/rig-cylinder.jpg"},
  bolero: {file:"public/media/bolero.jpg",contain:"#212622"},
  construction: {file:"public/media/construction.jpg",contain:"#212622"},
  trace: {file:"public/labs/trace-overlay.webp"},
  source: {file:"public/labs/trace-bolero.png"},
  calibration: {file:"public/workbench/calibration/calib-sheet-a4.png"},
  sleeve: {file:"public/workbench/atelier-assets/photo-example-sleeve.jpg"},
  "sleeve-measured": {file:"public/workbench/atelier-assets/photo-example-sleeve.jpg",marks:sleeveMarks},
  "material-detail": {file:"public/media/rig-strip.jpg",crop:[1278,210,1335,1770]},
  "material-rig": {file:"public/workbench/atelier-assets/material-rig.webp"},
  "trace-review": {file:"public/workbench/atelier-assets/trace-review.webp",contain:"#f3efe6",preserveOutline:true},
  "knit-workbench": {file:"share/art/knit-workbench.png",contain:"#17242b"},
  "knit-panel": {file:"share/art/knit-panel.png"},
  "dye-regimes": {file:"share/art/dye-regimes.png",contain:"#18242b"},
  "multiscale-knit": {file:"share/art/multiscale-knit.png",contain:"#f7f4ed"},
  "portrait-sundress": {file:"public/media/home/sundress.webp"},
  "portrait-blue": {file:"public/media/home/blue.webp"},
  "portrait-flare": {file:"public/media/home/flare.webp"},
  // the second dolman, cut like the home portraits: the middle of its construction film poster
  "portrait-yellow": {file:"public/media/construction-yellow.jpg",crop:[1056,0,1728,2160]},
  "portrait-ensemble": {file:"public/media/home/ensemble.webp"},
  "portrait-trousers": {file:"public/media/home/trousers.webp"},
  "portrait-bolero": {file:"public/media/home/bolero.webp"},
  // real frames of the live figure (WebGPU cloth), captured from /live/ in headless Chromium
  "live-stand": {file:"public/media/live/live-stand.webp",crop:[0,0,960,801]},
  "live-raise": {file:"public/media/live/live-raise.webp",crop:[0,0,960,801]},
  "pose-down": {file:"public/media/home/pose-arms-down.webp",crop:[0,0,816,768]},
  "pose-up": {file:"public/media/home/pose-one-arm-up.webp",crop:[0,0,816,768]},
  "flat-check-failing": {file:"public/fittings/flat-check-labels.png",crop:[0,52,1894,612],contain:"#ffffff",preserveOutline:true},
  "flat-check-trued": {file:"public/fittings/flat-check-repaired.png",crop:[0,52,1893,612],contain:"#ffffff",preserveOutline:true},
  "bolero-on-form": {file:"public/about/bolero-on-anny-92cm.jpg",crop:[0,0,450,513],brightness:1},
  "bolero-on-form-side": {file:"public/about/bolero-on-anny-92cm.jpg",crop:[400,0,400,513],brightness:1},
  "trousers-on-form": {file:"public/about/trousers-on-anny-92cm.jpg",crop:[0,0,450,513],brightness:1},
  // Exhibit stages captured by scripts/render-exhibit-cards.mjs, trimmed of the page edge.
  "tiling-floor": {file:"public/media/cards/tiling.webp",crop:[30,0,780,560]},
  "sewing-pieces": {file:"public/media/cards/sewing.webp",crop:[46,0,748,560]},
  "thermal-stack": {file:"public/media/cards/thermal.webp",contain:"#26333c",preserveOutline:true},
  "waistcoat-front": {file:"public/media/cards/waistcoat.webp"},
  "waistcoat-closed": {file:"public/media/cards/inside-out.webp",crop:[250,20,340,520]},
  "waistcoat-layers": {file:"share/art/waistcoat-inside-out.png",crop:[380,90,600,920]},
  "wash-piece": {file:"public/media/cards/wash.webp",crop:[10,4,820,552]},
};

// The site's own tokens (app/style.css, construction.css): paper and ink, a rust accent, a warm hairline.
const ink = { paper: "#f7f4ed", card: "#fffdf8", text: "#202c33", soft: "#3b4649", muted: "#5d676a", rule: "#d3ccbe", rust: "#a24628", brown: "#87402f" };
const fontSpecs = [
  ["Serif","instrument-serif",400,"normal"],
  ["Serif","instrument-serif",400,"italic"],
  ["Sans","dm-sans",400,"normal"],
  ["Sans","dm-sans",600,"normal"],
  ["Mono","ibm-plex-mono",500,"normal"],
] as const;
const bytes = (file: string) => readFile(join(process.cwd(), file));
const fonts = () => Promise.all(fontSpecs.map(async ([name,family,weight,style])=>({
  name, weight, style,
  data:await bytes(`node_modules/@fontsource/${family}/files/${family}-latin-${weight}-${style}.woff`),
})));

async function picture(key: string, width: number, height: number, whole=false) {
  const {file,crop,contain,preserveOutline,position,brightness,marks} = art[key];
  let img=sharp(await bytes(file));
  let [w,h]=[0,0];
  if(crop) {
    const [left,top,cw,ch]=crop;
    img=img.extract({left,top,width:cw,height:ch});
    [w,h]=[cw,ch];
  } else if(marks) {
    const m=await sharp(await bytes(file)).metadata();
    [w,h]=[m.width??0,m.height??0];
  }
  if(brightness) img=sharp(await img.modulate({brightness,saturation:1.3}).png().toBuffer());
  const fit=(whole||preserveOutline)&&contain?"contain":"cover";
  const data=await img.resize(width,height,{fit,position:position??"centre",background:contain??"#202927"}).flatten({background:"#f0ede2"}).jpeg({quality:92}).toBuffer();
  const photo=<img alt="" width={width} height={height} style={{borderRadius:4}} src={"data:image/jpeg;base64,"+data.toString("base64")}/>;
  if(!marks) return photo;
  // Where a source pixel lands in the cell (sharp centres both cover and contain).
  const s=fit==="cover"?Math.max(width/w,height/h):Math.min(width/w,height/h);
  const X=(x:number)=>x*s+(width-w*s)/2, Y=(y:number)=>y*s+(height-h*s)/2;
  return (
    <div style={{display:"flex",position:"relative",width,height,overflow:"hidden",borderRadius:4}}>
      {photo}
      {marks.map((m,i)=>{
        // chalk: a pale line that reads on the dark cloth the photo examples sit on
        const tone=m.tone==="rust"?"#c4532c":ink.paper, label=m.tone==="rust"?ink.paper:ink.text;
        return (
          <div key={i} style={{display:"flex",position:"absolute",left:0,top:0,width,height}}>
            {m.box&&<div style={{display:"flex",position:"absolute",left:X(m.box[0]),top:Y(m.box[1]),width:m.box[2]*s,height:m.box[3]*s,border:`2px solid ${tone}`,borderRadius:2}}/>}
            {m.line&&<svg width={width} height={height} viewBox={`0 0 ${width} ${height}`} style={{position:"absolute",left:0,top:0}}>
              <line x1={X(m.line[0])} y1={Y(m.line[1])} x2={X(m.line[2])} y2={Y(m.line[3])} stroke={tone} strokeWidth="2.5"/>
              <circle cx={X(m.line[0])} cy={Y(m.line[1])} r="7" fill="none" stroke={tone} strokeWidth="2.5"/>
              <circle cx={X(m.line[2])} cy={Y(m.line[3])} r="7" fill="none" stroke={tone} strokeWidth="2.5"/>
            </svg>}
            {m.label&&m.at&&<div style={{display:"flex",position:"absolute",left:X(m.at[0]),top:Y(m.at[1]),padding:"3px 8px",borderRadius:3,background:tone,color:label,fontFamily:"Mono",fontSize:13,fontWeight:500,letterSpacing:.4}}>{m.label}</div>}
          </div>
        );
      })}
    </div>
  );
}

// "Sew it before you [cut] it." -> words, the bracketed one set in rust italic.
function words(headline: string) {
  return headline.split(" ").map(word=>{
    const m=/^(.*)\[(.+)\](.*)$/.exec(word);
    return m?{lead:m[1],accent:m[2],tail:m[3]}:{lead:word,accent:"",tail:""};
  });
}
export const plainHeadline = (headline: string) => headline.replace(/[[\]]/g,"");

function Headline({text,size}:{text:string;size:number}) {
  return (
    <div style={{display:"flex",flexWrap:"wrap",columnGap:Math.round(size*.22),rowGap:0,fontFamily:"Serif",fontSize:size,fontWeight:400,lineHeight:.98,letterSpacing:-size*.035,color:ink.text}}>
      {words(text).map((w,i)=>(
        <div key={i} style={{display:"flex"}}>
          {w.lead&&<span style={{display:"flex"}}>{w.lead}</span>}
          {w.accent&&<span style={{display:"flex",fontStyle:"italic",color:ink.rust,paddingRight:Math.round(size*.03)}}>{w.accent}</span>}
          {w.tail&&<span style={{display:"flex"}}>{w.tail}</span>}
        </div>
      ))}
    </div>
  );
}

const Arrow = ({color}:{color:string}) => (
  <svg width="18" height="12" viewBox="0 0 18 12"><path d="M0 5h14.5L10.5 1.2 11.7 0 18 6l-6.3 6-1.2-1.2L14.5 7H0z" fill={color}/></svg>
);
// Small label: IBM Plex Mono, upper case, tracked. A "→" is drawn, since the font's latin cut lacks it.
function Micro({text,size=14,color=ink.muted,track=.14}:{text:string;size?:number;color?:string;track?:number}) {
  const parts=text.split("→");
  return (
    <div style={{display:"flex",alignItems:"center",fontFamily:"Mono",fontSize:size,fontWeight:500,letterSpacing:size*track,textTransform:"uppercase",color}}>
      {parts.map((part,i)=>[
        i>0&&<div key={"a"+i} style={{display:"flex",marginRight:size*(track+.45)}}><Arrow color={color}/></div>,
        <span key={i} style={{display:"flex",whiteSpace:"pre"}}>{part.trim()+(i<parts.length-1?" ":"")}</span>,
      ])}
    </div>
  );
}

// A running stitch in rust thread, drawn as separate dashes (Satori has no stroke-dasharray).
const Stitch = ({count}:{count:number}) => (
  <div style={{display:"flex",alignItems:"center",gap:6}}>
    {Array.from({length:count},(_,k)=><div key={k} style={{display:"flex",width:10,height:2,borderRadius:1,background:ink.rust,opacity:.8}}/>)}
  </div>
);

// The project-wide facts every card carries (counted 2026-12-05: 663,771 lines in crates/**/*.rs; 4,972 #[test]).
const facts = "660K+ lines of Rust · 4,900+ tests";

async function compose(id: PlateId,height: number) {
  const p:Plate=plates[id];
  const layout=p.layout??"single";
  const W=1200, margin=52, top=108;
  const panel={left:520,top,width:W-margin-520,height:height-top-70};
  const pad=8, gutter=8;
  const artW=panel.width-2*pad-2, artH=panel.height-2*pad-2;
  const cells:[number,number][]=
    layout==="pair"?[[(artW-gutter)/2,artH],[(artW-gutter)/2,artH]]:
    layout==="trio"?[[Math.floor((artW-2*gutter)/3),artH],[Math.floor((artW-2*gutter)/3),artH],[artW-2*gutter-2*Math.floor((artW-2*gutter)/3),artH]]:
    layout==="stack"?[[artW,(artH-gutter)/2],[artW,(artH-gutter)/2]]:
    layout==="inset"?[[artW,artH],[178,150]]:
    layout==="quad"?[[(artW-gutter)/2,(artH-gutter)/2],[(artW-gutter)/2,(artH-gutter)/2],[(artW-gutter)/2,(artH-gutter)/2],[(artW-gutter)/2,(artH-gutter)/2]]:
    layout==="contact"?(()=>{const big=Math.round((artH-gutter)*.6),half=(artW-gutter)/2;return [[artW,big],[half,artH-big-gutter],[half,artH-big-gutter]] as [number,number][];})():
    [[artW,artH]];
  const [renderFonts,images]=await Promise.all([fonts(),Promise.all(p.images.map((image,i)=>picture(image,Math.floor(cells[i][0]),Math.floor(cells[i][1]),layout==="single")))]);
  // Each picture in its cell, with the plate's label for it (if any) on a small paper chip at the lower left.
  const framed=images.map((img,i)=>(
    <div key={i} style={{display:"flex",position:"relative"}}>
      {img}
      {p.labels?.[i]&&<div style={{display:"flex",position:"absolute",left:8,bottom:8,padding:"4px 8px 4px 9px",borderRadius:3,border:`1px solid ${ink.rule}`,background:"rgba(255,253,248,0.94)"}}><Micro text={p.labels[i]} size={10} color={ink.text} track={.1}/></div>}
    </div>
  ));
  const plain=plainHeadline(p.headline);
  const size=plain.length<=20?92:plain.length<=26?84:plain.length<=32?78:72;
  return new ImageResponse(
    <div style={{display:"flex",position:"relative",width:W,height,overflow:"hidden",background:ink.paper,color:ink.text,fontFamily:"Sans"}}>
      <div style={{display:"flex",position:"absolute",left:margin,top:30,right:margin,height:34,alignItems:"center",justifyContent:"space-between"}}>
        <div style={{display:"flex",alignItems:"center",gap:11}}>
          <svg width="36" height="26" viewBox="0 0 36 26"><path fill="#c36842" d="M0 22L8 2h4L4 22zm8 3L17 1h6l-9 24zm10-2L26 3h4l-8 20zm8-3l6-15h4l-6 15z"/></svg>
          <span style={{display:"flex",fontSize:26,fontWeight:600,letterSpacing:-1.3,color:ink.text}}>FrankenTextiles</span>
        </div>
        <Micro text="franken-textiles.com" size={13} color={ink.muted}/>
      </div>
      <div style={{display:"flex",position:"absolute",left:margin,top:80,right:margin,height:1,background:ink.rule}}/>

      <div style={{display:"flex",position:"absolute",left:margin,top:top+6,width:panel.left-margin-40,height:height-top-6-36,flexDirection:"column",alignItems:"flex-start"}}>
        <div style={{display:"flex",alignItems:"center",gap:10}}>
          <div style={{display:"flex",width:22,height:2,background:ink.brown}}/>
          <Micro text={p.category} size={12.5} color={ink.brown}/>
        </div>
        <div style={{display:"flex",marginTop:18}}><Headline text={p.headline} size={size}/></div>
        <div style={{display:"flex",marginTop:Math.round(size*.3),fontSize:20,fontWeight:400,lineHeight:1.45,color:ink.soft}}>{p.caption}</div>
        <div style={{display:"flex",flexGrow:1}}/>
        <Stitch count={14}/>
        <div style={{display:"flex",marginTop:12}}><Micro text={facts} size={12} color={ink.muted}/></div>
      </div>

      <div style={{display:"flex",position:"absolute",left:panel.left,top:panel.top,width:panel.width,height:panel.height,padding:pad,borderRadius:8,border:`1px solid ${ink.rule}`,background:ink.card,boxShadow:"0 24px 48px -26px rgba(46,40,31,0.45)"}}>
        <div style={{display:"flex",position:"relative",flexDirection:layout==="contact"||layout==="stack"||layout==="quad"?"column":"row",gap:gutter,width:artW,height:artH}}>
          {layout==="contact"?[framed[0],<div key="row" style={{display:"flex",gap:gutter}}>{framed[1]}{framed[2]}</div>]:
            layout==="quad"?[<div key="r1" style={{display:"flex",gap:gutter}}>{framed[0]}{framed[1]}</div>,<div key="r2" style={{display:"flex",gap:gutter}}>{framed[2]}{framed[3]}</div>]:
            layout==="inset"?[framed[0],<div key="inset" style={{display:"flex",position:"absolute",left:12,top:12,padding:4,borderRadius:6,border:`1px solid ${ink.rule}`,background:ink.card,boxShadow:"0 12px 28px -8px rgba(46,40,31,0.35)"}}>{framed[1]}</div>]:
            framed}
        </div>
      </div>
      <div style={{display:"flex",position:"absolute",left:panel.left+2,top:panel.top+panel.height+18,width:panel.width,alignItems:"center",gap:12}}>
        <div style={{display:"flex",width:26,height:2,background:ink.rust}}/>
        <Micro text={p.specimen} size={12.5} color={ink.soft} track={.06}/>
      </div>
    </div>, {width:W,height,fonts:renderFonts}
  );
}

// Including the rendered bytes in the public filename invalidates social caches when art, type or layout changes.
const cache = new Map<string,Promise<{png:Buffer; filename:string}>>();
export function renderPlate(id: PlateId,height: number) {
  const key = id + "-" + height;
  let result = cache.get(key);
  if (!result) {
    result = compose(id,height).then(async response=>{
      const png=Buffer.from(await response.arrayBuffer());
      if(png.length<24 || png.readUInt32BE(16)!==1200 || png.readUInt32BE(20)!==height) throw Error("Invalid social image for "+id);
      return {png,filename:createHash("sha256").update(png).digest("hex").slice(0,16)+".png"};
    });
    cache.set(key,result);
    result.catch(()=>cache.delete(key));
  }
  return result;
}
export function describePlate(id:PlateId) {
  const p=plates[id];
  return plainHeadline(p.headline)+" "+p.specimen+".";
}
export async function imageMetadata(id:PlateId,height:number) {
  const {filename}=await renderPlate(id,height);
  return [{id:filename,alt:describePlate(id),size:{width:1200,height},contentType:"image/png"}];
}
export async function imageFile(id:PlateId,height:number) {
  const {png}=await renderPlate(id,height);
  return new Response(new Uint8Array(png),{headers:{"Content-Type":"image/png"}});
}
