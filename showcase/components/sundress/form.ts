import type gathered from "../../public/exhibits/sundress/dress-pattern.json";
import native from "../../public/sundress/fit-comparison.json";

// Convert the checked native millimetre pattern and validation report into scene centimetres.
const cm = (mm:number) => mm/10;
type Report = typeof native.runs[number];
function point(run:Report,id:"bust"|"waist"){
  const found=run.points.find(p=>p.id===id);
  if(!found)throw Error("Sundress validation is missing the "+id+" section.");
  return found;
}
const bustCheck=point(native.runs[0],"bust"),waistCheck=point(native.runs[0],"waist");
export const samples=native.runs.map(run=>({name:run.form,bust:cm(point(run,"bust").body_mm),waist:cm(point(run,"waist").body_mm)}));
export const initial = { height: 168, bust:samples[0].bust, waist:samples[0].waist, weight:52, left: 14, right: 19 };
export type Form = typeof initial & {matchTapes?:boolean};
export type Arm = "left" | "right";
export type Readings = Pick<Form,"height"|"weight"|"bust"|"waist"> & {hem:number;tapesMm:Record<string,number>};
export const round=(n:number)=>Math.round(n*10)/10;

// Archived F10 messages attribute any hem rise to a sleeve, even on this
// sleeveless dress. Use the recorded section for the human-readable note.
export function sundressNote(flag:string, rise:{front:number;back:number}){
  return flag.startsWith("the body rides up ")
    ? `The front hem settled ${rise.front} mm above its starting height, and the back hem settled ${rise.back} mm above its starting height.`
    : flag;
}

type Piece = typeof gathered.pieces[number];
function profile(piece:Piece,ids:string[]){
  const v:Record<string,number[]|undefined>=piece.vertices;
  const edges:readonly {id:string;from:string;to:string;curve?:{c:number[][]}}[]=piece.edges;
  const poly:number[][]=[];
  for(const edge of edges.filter(e=>ids.includes(e.id))){
    const a=v[edge.from]!,d=v[edge.to]!,dx=d[0]-a[0],dy=d[1]-a[1];
    if(poly.length===0)poly.push(a);
    if(edge.curve){
      const [b,c]=edge.curve.c.map(([t,h])=>[a[0]+dx*t-dy*h,a[1]+dy*t+dx*h]);
      for(let i=1;i<=42;i++){
        const t=i/42,s=1-t;
        poly.push([0,1].map(k=>s**3*a[k]+3*s*s*t*b[k]+3*s*t*t*c[k]+t**3*d[k]));
      }
    }else poly.push(d);
  }
  return poly;
}

// Both cuts and the symmetric redraft share the same panel construction. Read
// their actual seam lines, including the cubic waist shaping below the bust.
export function readDress(pattern:Pick<typeof gathered,"pieces">){
  const piece=(id:string)=>pattern.pieces.find(p=>p.id===id)!;
  const bodice=[piece("bodice_front"),piece("bodice_back")];
  const skirts=[piece("skirt_front"),piece("skirt_back")];
  const tops=bodice.map(p=>({
    poly:profile(p,["arm_R","strap_outer_R","shoulder_R","strap_inner_R","neck_R"]),
    halfWidth:p.vertices.ur![0],
  }));
  const sides=bodice.map(p=>profile(p,["side_lower_R"]));
  const rows=Array.from({length:19},(_,i)=>cm(2*sides.reduce((sum,side)=>{
    const j=side.findIndex(q=>q[1]>=i*10);
    if(j===0)return sum+side[0][0];
    const a=side[j-1],b=side[j];
    return sum+a[0]+(b[0]-a[0])*(i*10-a[1])/(b[1]-a[1]);
  },0)));
  const front=bodice[0].vertices,skirt=skirts[0].vertices;
  return { tops,rows,bust:rows[18],waist:rows[0],
    bustBand:bustCheck.target_mm.map(cm),waistBand:waistCheck.target_mm.map(cm),
    gatheredEdge:cm(skirts.reduce((s,p)=>s+p.vertices.wr[0]-p.vertices.wl[0],0)),
    hem:cm(skirts.reduce((s,p)=>s+p.vertices.hr![0]-p.vertices.hl![0],0)),
    shoulderToWaist:cm(front.rt![1]-front.wr[1]),skirtLength:cm(skirt.wr[1]-skirt.hr![1]) };
}
export type Dress = ReturnType<typeof readDress>;
export function bodiceGirth({rows,bust}:Dress,y:number){
  if(y>=18)return bust-Math.max(0,y-23.5)*.7;
  const i=Math.floor(y);
  return rows[i]+(rows[i+1]-rows[i])*(y-i);
}
export function skirtGirth(dress:Dress,t:number){
  return dress.waist+(dress.gatheredEdge-dress.waist)*(1-Math.exp(-t/.115))+(dress.hem-dress.gatheredEdge)*t;
}
export function cutPosition(a:number,{tops}:Dress){
  const isFront=Math.cos(a)>=0,edge=tops[isFront?0:1],x=Math.asin(Math.min(1,Math.abs(Math.sin(a))))/(Math.PI/2)*edge.halfWidth;
  return {x:cm(x)*Math.sign(Math.sin(a)),isFront};
}
export function neckline(a:number,dress:Dress){
  const {x,isFront}=cutPosition(a,dress),xx=Math.abs(x)*10,{poly}=dress.tops[isFront?0:1];
  let height=235;
  for(let i=1;i<poly.length;i++){
    const p=poly[i-1],q=poly[i];if(xx<Math.min(p[0],q[0])-.0001||xx>Math.max(p[0],q[0])+.0001)continue;
    const t=Math.abs(q[0]-p[0])<1e-6?0:(xx-p[0])/(q[0]-p[0]);
    height=Math.max(height,p[1]+(q[1]-p[1])*t);
  }
  return cm(height);
}

// Scale a polygonal ellipse to its specified girth. The same section is used for the model and dress.
const unitSections = new Map<number, number>();
export function axes(girth: number, ratio = .71) {
  let perimeter = unitSections.get(ratio);
  if (perimeter === undefined) {
    perimeter=0;
    for (let i = 0; i < 96; i++) {
      const t = i*2*Math.PI/96, u = (i+1)*2*Math.PI/96;
      perimeter += Math.hypot(Math.sin(t)-Math.sin(u), ratio*(Math.cos(t)-Math.cos(u)));
    }
    unitSections.set(ratio,perimeter);
  }
  return [girth/perimeter, ratio*girth/perimeter] as const;
}
