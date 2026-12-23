"use client";
import dynamic from "next/dynamic";
import { useCallback, useEffect, useMemo, useState } from "react";
import { axes, readDress, initial, samples, round, type Arm, type Dress, type Form, type Readings } from "./form";
import { useSundressRedraft, type RedraftRequest } from "./SundressRedraftLab";
import type { View } from "./SundressScene";
import SundressSewn, {cuts, FigureFinishes, frontSkirt, looks, type DressChoice, type DressCut} from "./SundressSewn";
import solved from "../../public/exhibits/sundress/second-cut-summary.json";
import type { Finish } from "../doll/figure";
import SundressSit from "./SundressSit";
import ConstructionStudy from "../construction/ConstructionStudy";
import InlineFilm from "../InlineFilm";
import SiteHeader from "../site/SiteHeader";
import SiteFooter from "../site/SiteFooter";
import Crumbs from "../site/Crumbs";
import DragHint from "../atelier3d/DragHint";
import "./sundress.css";

const Scene=dynamic(()=>import("./SundressScene"),{ssr:false});
const Replay=dynamic(()=>import("../atelier3d/SolverDrape"),{ssr:false});
const exampleForm={...initial,bust:96.5,waist:80.5,left:solved.armDeg,right:solved.armDeg};
const solvedViews={"Full length":{target:.9,span:.95,yaw:-.32},Bodice:{target:1.22,span:.34,yaw:-.25},Back:{target:.9,span:.95,yaw:Math.PI-.32}};
const originals={dress:readDress(cuts.dress.pattern),light:readDress(cuts.light.pattern)};
const measurements=[["Stature","height",154,184,"cm"],["Body mass","weight",45,74,"kg"],["Bust girth","bust",78,108,"cm"],["Waist girth","waist",60,94,"cm"]] as const;
type Field=typeof measurements[number][1];
const blankTapes={height:"",weight:"",bust:"",waist:"",age:"",sex:""};
const validReading=(text:string,min:number,max:number)=>/^\d+(?:[.,]\d)?$/.test(text)&&Number(text.replace(",","."))>=min&&Number(text.replace(",","."))<=max;
function signed(n:number) {const v=round(n);return (v>0?"+":"")+v.toFixed(1);}

function EaseSection({dress,name,girth}:{dress:Dress;name:"bust"|"waist";girth:number}){
  const [gx,gz]=axes(dress[name]),[bx,bz]=axes(girth);
  const gap=dress[name]-girth;
  return <figure><svg viewBox="-22 -15 44 30" role="img" aria-label={name+" section, garment "+dress[name]+" centimetres, form "+girth+" centimetres."}>
    <ellipse rx={bx} ry={bz} fill={gap<0?"#c46847":"#c19169"} fillOpacity=".62" stroke={gap<0?"#923f27":"#9b6945"} strokeWidth=".35"/>
    <ellipse rx={gx} ry={gz} fill="none" stroke="#17675c" strokeWidth=".6" strokeDasharray="1.4 .65"/>
  </svg><figcaption className={gap<0?"sd-short":""}>{name==="bust"?"Bust":"Waist"} · {Math.abs(gap).toFixed(1)} cm {gap<0?"short":"ease"}</figcaption></figure>;
}

export default function SundressLab(){
  const [cut,setCut]=useState<DressCut>("dress");
  const [cloth,setCloth]=useState<string>();
  const chosen = cuts[cut];
  const [figure,setFigure]=useState<{finish:Finish}>();
  const tryOn=(finish:Finish)=>setFigure({finish});
  const selection={cut,setCut,cloth,setCloth,figure,tryOn};
  useEffect(()=>{
    if(new URLSearchParams(location.search).get("garment")==="eased")setCut("light");
    if(location.hash==="#try-on"){
      setFigure({finish:"Warm"});
      document.getElementById("try-on")?.scrollIntoView({behavior:"instant"});
    }
  },[]);
  return <><SiteHeader/><main id="main" className="sd-page">
    <Crumbs trail={[["Exhibition","/"],["Wardrobe","/sections/wardrobe/"],["The garden sundress"]]}/>
    <div className="wrap sd-wrap"><div className="sd-head"><div><p className="kicker">The fitting room</p><h1>The garden sundress<em>.</em></h1></div>
      <div className="sd-intro"><p>Follow a four-piece dress from the cutting table to a fitted Anny form. Compare two skirt cuts, then <a href="#adjustable">adjust the wearer and redraft the dress</a>.</p>
        <a href={chosen.pdf} download>Full-size sewing pattern PDF ↓</a><small>Original · A4 · {chosen.pages} pages · print at 100%</small><a href="#muslin">Compare a sewn sample</a> · <a href="/wardrobe/sundress/compare/">Compare two native drapes →</a> · <a href="/live/?garment=sundress">Pose it live →</a></div></div>
      <ConstructionStudy choices={["sundress","eased"]} value={cut==="light"?"eased":"sundress"} onSelect={garment=>setCut(garment==="eased"?"light":"dress")}/>
      <SundressSewn {...selection}/>
      <SundressSit {...selection}/>
      <SundressFitting {...selection}/>
      <PatternNotes cut={cut}/>
    </div>
  </main><SiteFooter/></>;
}

function SolvedCut({finish}:{finish:Finish}){
  const [preset,setPreset]=useState("Full length");
  const {front,back}=solved.hemRiseMm;
  return <section id="solved-redraft" className="sd-solved" aria-label="Solved second cut">
    <div className="sd-sewn-board">
      <Replay source="/exhibits/sundress/second-cut" recording={solved} look="cotton" looks={looks}
        sundressFigure={{finish}} opensFinished views={solvedViews} view={{preset}}
        label="Recorded sewing and drape of this second cut on the refitted Anny body. Drag to turn it; pinch, or hold Control or Command and scroll, to zoom."/>
      <div className="sd-viewbar"><div>{Object.keys(solvedViews).map(name=>
        <button key={name} aria-pressed={preset===name} onClick={()=>setPreset(name)}>{name}</button>)}</div>
        <a href="#adjustable">Return to the adjustable form ↑</a></div>
    </div>
    <div className="sd-controls">
      <p className="kicker">Recorded simulation · {solved.armDeg}° arms</p>
      <h2>The second cut, sewn</h2>
      <p>The recording uses the same pattern geometry, measurements and ease targets. Only the two printed waist instructions have changed since the solve. The solver refitted Anny to those targets. Its bust was {Math.abs(solved.bodyFit.chest.residual_mm).toFixed(1)} mm smaller and its waist {Math.abs(solved.bodyFit.waist.residual_mm).toFixed(1)} mm smaller.</p>
      <p><strong>Check the hem on a muslin.</strong> It rose {front} mm in front and {back} mm in back from the starting wrap. The dress is sleeveless. These shifts alone cannot tell us why it rode up.</p>
      <p>The {solved.spacingMm} mm mesh settled with no gating flags. Contact checks passed on {solved.checkedPhysicalFrames} physical frames. The earlier folding sequence illustrates placement.</p>
      <p>At 20 mm the skirt crossed the body during sewing. Shorter time steps cleared contact, but the cloth was still moving too quickly after 406 gravity steps.</p>
      <p>The cloth uses synthetic defaults. The print and skin finish affect appearance only. Changing arm angles moves the preview above.</p>
      <details><summary>Repeat the native solve</summary>
        <p>Extract the Round ZIP. Run this command in that folder with the converted Anny model and a new output directory.</p>
        <code>ftx drape pattern.json --measurements measurements.json --fit fit_spec.json --model anny-0.6.1-default.ftxbody --out second-cut {solved.solverArguments.join(" ")}</code>
        <p>Final solver residual {solved.finalResidualN.toFixed(3)} N. Edge strain ranged from {solved.edgeStrainPercent.min}% to {solved.edgeStrainPercent.max}%.</p>
      </details>
    </div>
  </section>;
}

export function SundressFitting({cut,setCut,figure,tryOn}:DressChoice){
  const [form,setForm]=useState<Form>(initial),[view,setView]=useState<View>("Full length"),[failed,setFailed]=useState(false);
  const [tape,setTape]=useState<typeof blankTapes|null>(null);
  const shape=[form.matchTapes?"tape":"sample",form.height,form.weight,form.bust,form.waist].join("/");
  const [reading,setReading]=useState<{shape:string;body:Readings}>();
  const read=useCallback((body:Readings)=>setReading({shape,body}),[shape]);
  const incomplete=tape&&!form.matchTapes;
  const ageInvalid=!!tape?.age&&(!/^\d{2,3}$/.test(tape.age)||Number(tape.age)<18||Number(tape.age)>110);
  const body=!failed&&!incomplete&&reading?.shape===shape?reading.body:null;
  const girths=body&&tape?form:body;
  const original=originals[cut];
  const [draft,setDraft]=useState<{shape:string;request:RedraftRequest}>();
  const [exampleRequested,setExampleRequested]=useState(false);
  const [compareOriginal,setCompareOriginal]=useState(false);
  const current=body&&draft?.shape===shape&&draft.request.cut===cut?draft.request:null;
  useEffect(()=>{setDraft(undefined);},[shape,cut,failed]);
  const {result,busy,error,urls}=useSundressRedraft(current);
  const checked=useMemo(()=>{
    if(result?.refusal!==null||!result.second.patternJson)return null;
    const pattern:Parameters<typeof readDress>[0]=JSON.parse(result.second.patternJson);
    const note=(id:string)=>pattern.pieces.find(p=>p.id===id)?.note;
    const front=note("skirt_front");
    return {dress:readDress(pattern),waistNote:front===note("skirt_back")?front:null};
  },[result]);
  const dress=checked&&!compareOriginal?checked.dress:original;
  const recorded=checked&&solved.settled&&!solved.gating.length&&result?.second.inputsSha256===solved.correctedPrintInputsSha256;
  function reset(privateMode:boolean){
    setDraft(undefined);setTape(privateMode?blankTapes:null);setForm(initial);setView("Full length");
  }
  function editReading(key:Field,value:string){
    const next={...tape!,[key]:value};
    setDraft(undefined);setTape(next);
    const cm=(field:Field)=>Number(next[field].replace(",","."));
    const ready=measurements.every(([,field,min,max])=>validReading(next[field],min,max));
    setForm(f=>ready?{...f,matchTapes:true,height:cm("height"),weight:cm("weight"),bust:cm("bust"),waist:cm("waist")}
      :{...initial,left:f.left,right:f.right});
  }
  const redraft=useCallback(()=>{
    if(!body||!girths||ageInvalid)return;
    setCompareOriginal(false);
    setDraft({shape,request:{cut,chestCm:round(girths.bust),waistCm:round(girths.waist),
      tape:tape?{heightCm:form.height,weightKg:form.weight,
        ageYears:tape.age?Number(tape.age):undefined,sex:tape.sex||undefined}:undefined,
      model:{weightKg:round(body.weight),tapesMm:body.tapesMm},
      reqBustEaseMm:original.bustBand[1]*10,reqWaistEaseMm:original.waistBand[1]*10}});
  },[body,cut,original,shape,girths,tape,form.height,form.weight,ageInvalid]);
  useEffect(()=>{
    if(!exampleRequested)return;
    if(failed||form!==exampleForm||cut!=="light"){setExampleRequested(false);return;}
    if(body){setExampleRequested(false);redraft();}
  },[exampleRequested,failed,form,cut,body,redraft]);
  const arm=useCallback((side:Arm,angle:number)=>setForm(p=>({...p,[side]:angle})),[]);
  const fail=useCallback(()=>setFailed(true),[]);
  return <><div className="sd-desk"><section id="adjustable" className="sd-board" aria-label="Interactive sundress">
        {!failed&&<FigureFinishes figure={figure} tryOn={tryOn}/>}
        <div className="sd-stage">{failed?<InlineFilm id="wardrobe-sundress" title="Recorded geometric sundress study" controls/>:
          <Scene form={form} dress={dress} finish={figure?.finish ?? "Linen"} view={view} onArm={arm} onError={fail} onReadings={read}/>}
          {!failed && <div className="sd-stage-caption"><i/> {incomplete?"Reference form · awaiting measurements":"Anny · geometric preview"} <span>·</span> {dress===original?"Original":"Second cut"}</div>}</div>
        {checked&&<div className="sd-compare" role="group" aria-label="Compare cuts on this form">
          <button aria-pressed={compareOriginal} onClick={()=>setCompareOriginal(true)}>Original</button>
          <button aria-pressed={!compareOriginal} onClick={()=>setCompareOriginal(false)}>Second cut</button>
          {girths&&<span>Ease {signed(dress.bust-girths.bust)} / {signed(dress.waist-girths.waist)} cm</span>}
        </div>}
        <div className="sd-viewbar"><div>{(["Full length","Bodice","Side seam"] as const).map(v=><button key={v} aria-pressed={view===v} onClick={()=>{
          setView(v);if(v==="Side seam")setForm(f=>({...f,right:Math.max(75,f.right)}));
        }} disabled={failed}>{v}</button>)}</div>
          <p>{failed?"WebGL unavailable · recorded view":<DragHint first="Drag a hand to pose · drag the ground to turn"/>}</p></div>
      </section><section className="sd-controls" aria-label="Wearer and pose">
        <div className="sd-section"><h2>Wearer</h2><button className="sd-reset" onClick={()=>reset(false)}>Reset</button></div>
        {!failed&&<div className="sd-source" role="group" aria-label="Measurement source">
          <button aria-pressed={!tape} onClick={()=>{if(tape)reset(false);}}>Sample forms</button>
          <button aria-pressed={!!tape} onClick={()=>{if(!tape)reset(true);}}>My measurements</button>
        </div>}
        {tape?<div className="sd-tapes">
          <p>Enter today’s adult measurements. Use a level tape around the bust and natural waist. Keep the ZIPs private. Reset clears these entries.</p>
          <div>{measurements.map(([label,key,min,max,unit])=><label key={key}>{label} ({unit})
            <input aria-label={label+" ("+unit+")"} type="text" inputMode="decimal" autoComplete="off" maxLength={8}
              placeholder={min+"–"+max} value={tape[key]} aria-invalid={!!tape[key]&&!validReading(tape[key],min,max)}
              onChange={e=>editReading(key,e.currentTarget.value)}/>
            <small>{min}–{max} {unit}{body&&<> · Δ {signed(body[key]-form[key])}</>}</small>
          </label>)}</div>
          <p role="status">{incomplete?"Fill all four ranges with up to one decimal place.":"Δ is preview minus input in each field’s units. The form has a limited range. The pattern uses your entered girths."}</p>
          <details><summary>Optional body check in the workbench</summary>
            <p>Include your age to refit Anny or drape with a local body model. These settings travel in both ZIPs and leave this preview unchanged.</p>
            <div className="sd-body-options">
              <label>Age (years)<input type="text" inputMode="numeric" autoComplete="off" placeholder="18–110" maxLength={3}
                value={tape.age} aria-invalid={ageInvalid} onChange={e=>{setDraft(undefined);setTape({...tape,age:e.target.value});}}/></label>
              <label>Sex for model<select value={tape.sex} onChange={e=>{setDraft(undefined);setTape({...tape,sex:e.target.value});}}>
                <option value="">Unspecified</option><option value="F">Female</option><option value="M">Male</option>
              </select></label>
            </div>
          </details>
          {ageInvalid&&<p role="alert">Enter whole years from 18 to 110 or leave age blank.</p>}
        </div>:<><div className="sd-poses" aria-label="Reference form comparisons">{samples.map(({name,bust,waist})=>
          <button key={name} disabled={failed} aria-pressed={form.bust===bust&&form.waist===waist} onClick={()=>setForm(p=>({...p,bust,waist}))}>{name}</button>)}</div>
        {measurements.map(([label,key,min,max,unit])=><label key={key}>{label} target<output>{form[key]} {unit}</output>
          <input type="range" min={min} max={max} step={key==="height"||key==="weight"?1:.5} value={form[key]} disabled={failed} aria-label={label+" target"} aria-valuetext={form[key]+" "+unit}
            onChange={e=>{const value=Number(e.currentTarget.value);setForm(p=>({...p,[key]:value}));}}/></label>)}</>}
        {/* The model's readouts hold their place until it reports, so the panel does not grow on load. The
            placeholders are as long as the text that replaces them, so narrow columns wrap the same way. */}
        {!failed&&<p className="sd-actual" data-model-mass={body?.weight.toFixed(1)}>Model {body?body.height.toFixed(1):"–––.–"} cm · {body?body.weight.toFixed(1):"––.–"} kg · hem {body?body.hem.toFixed(1):"––.–"} cm above floor</p>}
        <div className="sd-lines"><div className="sd-section"><h2>Pattern ease</h2><span>cm</span></div>
          <div className="sd-table"><span>Section</span><span>Dress</span><span>{tape?"Tape":"Model"}</span><span>Ease</span>
          {(["bust","waist"] as const).map(k=><div key={k}><strong>{k}</strong><span>{round(dress[k])}</span><span data-fitted={k}>{girths?girths[k].toFixed(1):"—"}</span><b className={girths&&dress[k]<girths[k]?"sd-negative":""}>{girths?signed(dress[k]-girths[k]):"—"}</b></div>)}</div>
          {!failed&&!incomplete&&<><p>{!girths?"Reading the bust and waist from the fitted model.":dress.bust<girths.bust||dress.waist<girths.waist?"The wearer girth exceeds the available cloth at the negative sections.":
            round(dress.bust-girths.bust)<dress.bustBand[0]||round(dress.waist-girths.waist)<dress.waistBand[0]?"Room falls below the flat pattern’s minimum ease target.":
            round(dress.bust-girths.bust)>dress.bustBand[2]||round(dress.waist-girths.waist)>dress.waistBand[2]?"Room exceeds this pattern’s ease band.":"Both girths are within this pattern’s ease band."}</p>
          <details><summary>Compare cross-sections</summary>{body&&<><div className="sd-cross"><EaseSection dress={dress} name="bust" girth={body.bust}/><EaseSection dress={dress} name="waist" girth={body.waist}/></div>
            <p>Solid ellipses represent the model tapes. Dashed lines represent the displayed cut at the same scale.</p></>}</details>
          <div className="sd-redraft">
            <div role="group" aria-label="Skirt on the adjustable form">
              <span>Skirt</span>
              <button aria-pressed={cut==="dress"} onClick={()=>setCut("dress")}>Gathered</button>
              <button aria-pressed={cut==="light"} onClick={()=>setCut("light")}>Lightly eased</button>
            </div>
            {!checked&&<><p>Use {tape?"your tape readings":"the model’s two girths"} to add {original.bustBand[1]} cm of bust ease and {original.waistBand[1]} cm of waist ease. Lengths stay fixed.</p>
              <button disabled={!body||busy||ageInvalid} onClick={redraft}>{busy?"Checking seams and files…":tape?"Redraft from my measurements":"Redraft for this form"}</button></>}
            {(error||result?.refusal)&&<p role="alert">{error||result?.refusal}</p>}
            {checked&&result&&<><p role="status">{result.unchanged?"Original already matches. ":""}{result.second.passedSeams}/{result.second.totalSeams} seams passed. Flat checks only. Verify fit with a muslin.</p>
              <a className="sd-return" href="#adjustable">Compare on the form ↑</a>
              {checked.waistNote&&<p><strong>Second cut · each skirt panel</strong><br/>{checked.waistNote}</p>}
              <div aria-label="Second cut files" role="group">
                <span>Second cut</span>
                {([["A4 PDF",urls.secondPdf],["SVG",urls.secondSvg],["JSON",urls.secondJson],["Round ZIP",urls.secondZip]] as const).map(([name,file])=>
                  file&&<a key={name} href={file.url} download={file.name}>{name} ↓</a>)}
              </div>
              {urls.secondZip&&<>
                <p>The ZIP includes {tape?"your measurements, ":""}the pattern, ease targets, model estimates and chart values. Reopen it as a saved cut.</p>
                <a href={urls.secondZip.open} target="_blank" rel="noopener">Open in pattern workbench ↗</a>
                {tape&&<p>{tape.age
                  ?"For a fresh cloth simulation, choose your local Anny body model in the workbench and select Drape this sundress. Save the worksheet afterwards to include the predictions."
                  :"To drape with a local Anny model, include age under Optional body check and redraft."}</p>}
                {urls.firstZip&&<>
                  <div><a href={urls.firstZip.compare} target="_blank" rel="noopener">Compare both cuts in workbench ↗</a></div>
                  <p>Download the two-cut muslin worksheet there. Keep the <a href={urls.firstZip.url} download={urls.firstZip.name}>original ZIP</a> for comparison. Original flat check · {result.first.status}</p>
                </>}
              </>}</>}
            {!tape&&(recorded?<div><a href="#solved-redraft"><strong>Replay this sewn second cut ↓</strong></a></div>:
              <div><button disabled={busy||exampleRequested} onClick={()=>{
                setView("Full length");setCut("light");setForm(exampleForm);setExampleRequested(true);
              }}>Load solved example</button><span>Beyond garment · lightly eased · 35°</span></div>)}
            <a href="/wardrobe/sundress/redraft/">Explore other ease targets in the sample lab →</a>
          </div></>}
        </div>
        <div className="sd-section"><h2>Arm pose</h2></div><div className="sd-poses">{([["At rest",14,19],["Reach",83,29],["Raised",115,106]] as const).map(([name,left,right])=>
          <button key={name} disabled={failed} aria-pressed={form.left===left&&form.right===right} onClick={()=>setForm(p=>({...p,left,right}))}>{name}</button>)}</div>
        <details><summary>Adjust each arm</summary>{(["left","right"] as const).map(side=><label key={side}>{side} arm<output>{form[side]}°</output><input type="range" min="4" max="125" value={form[side]} disabled={failed} aria-label={side+" arm angle"} onChange={e=>arm(side,Number(e.target.value))}/></label>)}</details>
      </section></div>{recorded&&<SolvedCut finish={figure?.finish??"Linen"}/>}</>;
}

function PatternNotes({cut}:{cut:DressCut}){
  const chosen=cuts[cut],dress=originals[cut];
  return <div className="sd-notes"><div><h2>One dress, different proportions</h2>
        <p>The flat pattern measures {dress.shoulderToWaist} cm from shoulder to waist and {dress.skirtLength} cm from waist to hem.</p>
        <p>The preview interpolates between fitted Anny shapes and five arm poses. Redrafts use the displayed model girths for samples or your entered girths for a private cut. Where cloth runs short on the model, the bodice opens to show it. This illustration does not simulate a new drape.</p>
        <p>For the sewn shapes, <a href="#sewn">compare the native cloth solves</a> of both cuts in measured cloths on the reference form.</p>
        <details><summary>Cut and sew the dress</summary><p>Original pattern · {chosen.name}. Print the cover at actual size and check the 10 cm and 4 inch squares in both directions. Assemble the {chosen.pages-1} tiles by their matching diamonds. Cut one front and one back of both bodice and skirt on the marked grain. The solid cut lines include a 10 mm seam allowance.</p>
          <p>Join the shoulder seams, bind the neckline and armholes, and sew the side seams with an opening for your chosen closure. {cut==="light"?"Ease":"Gather"} each {frontSkirt(chosen.pattern).waist} mm skirt waist to its matching 390 mm bodice waist. Join the waist, fit the closure and finish the hem.</p></details>
        <details><summary>Native solver evidence</summary><p>All eight seam checks passed for the reference pattern. In the gathered version the skirt drops as its pleats close. The solver tracks the waist corners through sewing and gravity; their motion and the waist cross-section are shown beside the replay.</p>
          <a href="/fitted-bodies/sundress.json" download>Download native body targets and outcomes ↓</a><br/><a href={`/exhibits/sundress/${cut}-summary.json`} download>Download the settled drape’s summary ↓</a><br/><a href="/sundress/drape-result.json" download>Download the earlier gathered attempt ↓</a></details></div>
        <div className="sd-links"><figure className="exhibit-film"><InlineFilm id="wardrobe-sundress" title="Garden sundress fitting-room film" controls/><figcaption>The sundress in motion</figcaption></figure>
          <a href={chosen.svg} download>Download full-scale pattern SVG ↓</a>
          <a href={`/exhibits/sundress/${cut}-pattern.json`} download>Download FrankenTextiles pattern ↓</a><a href="/sundress/fit-comparison.json" download>Three native flat checks ↓</a><a href="/media/wardrobe-sundress.mp4" download>Download fitting-room film ↓</a></div>
      </div>;
}
