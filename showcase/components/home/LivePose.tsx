"use client";

import dynamic from "next/dynamic";
import { useCallback, useEffect, useRef, useState } from "react";
import type { LiveCommand, LiveStatus } from "../live/LiveFigure";

const LiveFigure = dynamic(() => import("../live/LiveFigure"), { ssr: false });

// The home page's live figure: where the browser has WebGPU, the posable form with the bolero solved on the visitor's
// GPU starts when the section scrolls into view; until it is live (and wherever it cannot run), two poses from the
// posing room stand in. Presets only; dragging works here too, and /live/ has the whole room.
export default function LivePose() {
  const box = useRef<HTMLDivElement>(null);
  const [start, setStart] = useState(false);
  // Desktops start the figure when it scrolls into view; phones and small screens ask first (it is heavy work).
  const [offer, setOffer] = useState(false);
  const [status, setStatus] = useState<LiveStatus>({ phase: "checking" });
  const [pose, setPose] = useState("rest");
  const command = useRef<((c: LiveCommand) => void) | null>(null);
  const onStatus = useCallback((s: LiveStatus) => {
    setStatus(s);
    if (s.grabbing) setPose("");
  }, []);
  useEffect(() => {
    if (!box.current || typeof navigator === "undefined" || !("gpu" in navigator)) return;
    if (!matchMedia("(pointer: fine) and (min-width: 900px)").matches) { setOffer(true); return; }
    const io = new IntersectionObserver(([entry]) => {
      if (entry.isIntersecting) { setStart(true); io.disconnect(); }
    }, { rootMargin: "240px" });
    io.observe(box.current);
    return () => io.disconnect();
  }, []);
  const live = start && status.phase === "live";
  const gone = status.phase === "unsupported" || status.phase === "failed";
  return <div className="lb-live-figure" ref={box}>
    <div className={`lb-live-stage${live ? " is-live" : ""}`}>
      {start && !gone && <LiveFigure onStatus={onStatus} command={command} clothId="default" />}
      {!live && <div className="lb-pose-figure" role="group" aria-label="The same jacket sewn in two poses">
        <figure><img src="/media/home/pose-arms-down.webp" width={816} height={768} loading="lazy" decoding="async"
          alt="A green bolero with cream edging on a tailor's form, both arms hanging at 35 degrees."/>
          <figcaption><span className="micro">Pose A</span>Arms at 35&deg;</figcaption></figure>
        <figure><img src="/media/home/pose-one-arm-up.webp" width={816} height={768} loading="lazy" decoding="async"
          alt="The same bolero with the form's left arm raised high. The sleeve follows the arm and that side of the jacket lifts."/>
          <figcaption><span className="micro">Pose B</span>Left arm raised: the sleeve and side lift with it</figcaption></figure>
      </div>}
      {start && !live && !gone && <p className="lb-live-state micro" role="status">Starting the live figure on your graphics card&hellip;</p>}
      {offer && !start && <button type="button" className="lb-live-start" onClick={() => { setOffer(false); setStart(true); }}>
        Pose it live on this device</button>}
      {live && <p className="lb-live-state micro" role="status">{status.refine?.phase === "running"
        ? "Live · refining with production IPC…"
        : status.refine?.phase === "done"
        ? "Live · refined (production IPC) · drag the form"
        : "Live · drag the form"}</p>}
    </div>
    {live && <div className="lb-live-poses" role="group" aria-label="Poses">
      {[["rest", "Stand"], ["arms up", "Arms up"], ["wave", "Wave"], ["bend and turn", "Bend and turn"]].map(([name, label]) =>
        <button key={name} type="button" aria-pressed={pose === name}
          onClick={() => { setPose(name); command.current?.({ kind: "preset", name }); }}>{label}</button>)}
    </div>}
  </div>;
}
