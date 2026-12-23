export type SewingPhases = {fold:number; zip:number; sew:number; drape:number};

// Keep the same chapter positions for every cut, even when settling takes hundreds of extra steps.
export function sewingFrame(frames:readonly number[], phases:SewingPhases, percent:number) {
  const wrapped=phases.fold-1, joined=wrapped+phases.zip, sewn=joined+phases.sew, end=frames[frames.length-1];
  const target=percent<45 ? wrapped*percent/44 : percent<=70 ? joined+(sewn-joined)*(percent-45)/25 : sewn+(end-sewn)*(percent-70)/30;
  return sampleIndex(frames,phases,target);
}

// The zip is a kinematic interpolation between two different starts. Hold the independent
// wrapped panels until the first admitted welded state, then cut directly to the solver.
export function displayFrame(frame:number, phases:Pick<SewingPhases,"fold"|"zip">, firstBodyFrame=phases.fold+phases.zip-1) {
  return frame < firstBodyFrame ? Math.min(frame,phases.fold-1) : frame;
}

export function sampleIndex(frames:readonly number[],phases:Pick<SewingPhases,"fold"|"zip">,requested:number,firstBodyFrame=phases.fold+phases.zip-1) {
  const target=displayFrame(requested,phases,firstBodyFrame), board=target<phases.fold;
  let best=-1;
  for(let i=0;i<frames.length;i++){
    const f=frames[i];
    if(board ? f>=phases.fold : f<firstBodyFrame)continue;
    if(best<0||Math.abs(f-target)<Math.abs(frames[best]-target))best=i;
  }
  if(best<0)throw Error("Garment replay is missing its cut or physical frames");
  return best;
}

/** Cut a row of widths into `rows` runs, in order, so that the widest run is as narrow as it can be. */
function evenRows(widths:readonly number[],rows:number,gap:number) {
  const pack=(limit:number)=>{
    const starts=[0];let x=0;
    widths.forEach((w,i)=>{if(i>starts[starts.length-1]&&x+gap+w>limit){starts.push(i);x=w;}else x+=(i>starts[starts.length-1]?gap:0)+w;});
    return starts;
  };
  let low=Math.max(...widths),high=widths.reduce((sum,w)=>sum+w+gap,0);
  for(let k=0;k<40;k++){const mid=(low+high)/2;if(pack(mid).length<=rows)high=mid;else low=mid;}
  return pack(high);
}

// Each panel has its own interval on the horizontal axis; rows have disjoint vertical
// intervals. Recompute bounds after each bend, so even a sleeve turning sideways stays clear.
// Given the shape of the view (width over height), the pieces go into as many rows as show them
// largest there. That is settled once per shape, from the flat pieces and from `bent` (the last
// pose on the table), so no piece changes row while the panels are shaped. Without it: two rows.
export function cuttingTable(points:Float32Array,ranges:readonly (readonly number[])[],bent=points) {
  const pieces=ranges.map(([a,b])=>({a,b,left:0,right:0,bottom:0,top:0,depth:0,dx:0,dy:0})).sort((a,b)=>a.a-b.a);
  if(!pieces.length)return ()=>{};
  let low=Infinity,high=-Infinity;
  for(let i=1;i<points.length;i+=3){low=Math.min(low,points[i]);high=Math.max(high,points[i]);}
  const center=(low+high)/2;
  // Each piece's width and height, flat and bent.
  const extent=(xyz:Float32Array,p:{a:number;b:number},axis:number)=>{
    let from=Infinity,to=-Infinity;
    for(let i=p.a*3+axis;i<p.b*3;i+=3){from=Math.min(from,xyz[i]);to=Math.max(to,xyz[i]);}
    return to-from;
  };
  const poses=[points,bent].map(xyz=>pieces.map(p=>({w:extent(xyz,p,0),h:extent(xyz,p,1)})));
  const half=Math.ceil(pieces.length/2);
  let shape:number|undefined,starts=pieces.length>half?[0,half]:[0];
  function lay(aspect:number,gap:number){
    shape=aspect;let best=0;
    // Rows that suit the flat pieces, and rows that suit the bent ones; keep whichever does best over both.
    for(let rows=1;rows<=pieces.length;rows++)for(const sizes of poses){
      const cut=evenRows(sizes.map(s=>s.w),rows,gap);
      const score=poses.reduce((product,pose)=>{
        const runs=cut.map((start,k)=>pose.slice(start,cut[k+1]));
        const wide=Math.max(...runs.map(run=>run.reduce((sum,s)=>sum+s.w+gap,-gap)));
        const tall=runs.reduce((sum,run)=>sum+Math.max(...run.map(s=>s.h))+gap,-gap);
        return product*Math.min(aspect/wide,1/tall);
      },1);
      if(score>best){best=score;starts=cut;}
    }
  }
  return (xyz:Float32Array,aspect?:number,gap=.035)=>{
    if(aspect&&aspect!==shape)lay(aspect,gap);
    for(const p of pieces){
      p.left=p.bottom=Infinity;p.right=p.top=-Infinity;let near=Infinity,far=-Infinity;
      for(let i=p.a*3;i<p.b*3;i+=3){
        p.left=Math.min(p.left,xyz[i]);p.right=Math.max(p.right,xyz[i]);
        p.bottom=Math.min(p.bottom,xyz[i+1]);p.top=Math.max(p.top,xyz[i+1]);
        near=Math.min(near,xyz[i+2]);far=Math.max(far,xyz[i+2]);
      }
      p.depth=(near+far)/2;
    }
    let y=0;
    for(const [k,start] of starts.entries()){
      const row=pieces.slice(start,starts[k+1]);
      const width=row.reduce((sum,p)=>sum+p.right-p.left,0)+gap*(row.length-1);
      let x=-width/2;
      for(const p of row){p.dx=x-p.left;p.dy=y-p.top;x+=p.right-p.left+gap;}
      y-=Math.max(...row.map(p=>p.top-p.bottom))+gap;
    }
    for(const p of pieces)for(let i=p.a*3;i<p.b*3;i+=3){
      xyz[i]+=p.dx;xyz[i+1]+=p.dy+center-(y+gap)/2;xyz[i+2]-=p.depth;
    }
  };
}
