"use client";

import { useEffect, useRef, useState } from "react";
import { ConstructionMotion, type Garment } from "../construction/ConstructionStudy";
import { repo, workbench } from "../site/links";
import "../site/home.css";

// The home page's opening: what it is in one line, the construction film (flat pattern -> sewn garment, the
// project's own solver output rendered at 4K60) in a lab frame, and the numbers behind it.

const garments: { id: Garment; label: string; spec: string; href: string; pdf: string; open?: string; edit?: string }[] = [
  { id: "sundress", label: "Sundress", spec: "4 pieces · gathered waist", href: "/wardrobe/sundress/#sewn", pdf: "/sundress/pattern-A4.pdf" },
  { id: "blue", label: "Hussar jacket", spec: "1761 dolman · braided chest", href: "/wardrobe/hussar/#native-dolman", pdf: "/patterns/hussar-blue.pdf" },
  { id: "flare", label: "Flared skirt", spec: "6 gores · 168 cm sweep", href: "/studies/skirt/?cut=flare&waist=680#skirt-atelier", pdf: "/atelier/flare.pdf" },
  { id: "ensemble", label: "Bolero & trousers", spec: "12 pieces · sewn together", href: "/sections/studies/?outfit=joint#drape-room", pdf: "/patterns/bolero.pdf" },
  { id: "bolero-full-hand", label: "Zouave bolero", spec: "5 pieces · set-in sleeves", href: "/fittings/bolero-full-hand-replay", pdf: "/fittings/bolero-full-hand-A4.pdf",
    open: "Turn it in 3D", edit: "/workbench/?sample=full-hand-bolero" },
];

// Counted from the repository on 2026-12-06 (crates/**/*.rs lines and #[test] functions).
const stats = [
  { value: 663, suffix: "K", label: "Lines of Rust", note: "hand-written, 10 crates" },
  { value: 4969, suffix: "", label: "Tests", note: "unit, oracle & physics" },
  { value: 150, suffix: "", label: "Export checks", note: "run on every pattern" },
  { value: 0, suffix: " B", label: "Uploaded", note: "everything runs on your device" },
];

function Count({ to, suffix }: { to: number; suffix: string }) {
  const [n, setN] = useState(to);
  const el = useRef<HTMLSpanElement>(null);
  useEffect(() => {
    if (!el.current || matchMedia("(prefers-reduced-motion: reduce)").matches || to === 0) return;
    let raf = 0;
    const io = new IntersectionObserver(([e]) => {
      if (!e.isIntersecting) return;
      io.disconnect();
      const t0 = performance.now();
      const step = (t: number) => {
        const k = Math.min(1, (t - t0) / 1400), eased = 1 - Math.pow(2, -10 * k);
        setN(Math.round(to * (k >= 1 ? 1 : eased)));
        if (k < 1) raf = requestAnimationFrame(step);
      };
      setN(0); raf = requestAnimationFrame(step);
    }, { threshold: 0.6 });
    io.observe(el.current);
    return () => { io.disconnect(); cancelAnimationFrame(raf); };
  }, [to]);
  return <span ref={el}>{n.toLocaleString("en-US")}{suffix}</span>;
}

export default function Hero() {
  const [garment, setGarment] = useState<Garment>("sundress");
  const g = garments.find(x => x.id === garment)!;
  return <section id="construction" className="lab-hero" aria-labelledby="hero-title">
    <div className="lab-orb lab-orb-a" aria-hidden="true"/><div className="lab-orb lab-orb-b" aria-hidden="true"/>
    <div className="wrap lab-hero-grid">
      <div className="lab-hero-copy">
        <p className="lab-chip"><span className="lab-pulse" aria-hidden="true"/>Rust engine · running in your browser</p>
        <h1 id="hero-title">Sew it before you <em>cut</em> it.</h1>
        <p className="lab-lead">FrankenTextiles drafts a sewing pattern to a body&rsquo;s measurements, checks every seam against its partner, sews
          the pieces onto a 3D body with real cloth physics, and writes the files for your printer, projector, cutter, embroidery
          or knitting machine.</p>
        <div className="lab-cta">
          <a className="lab-btn lab-btn-primary" href="#live">Draft a pattern live <span aria-hidden="true">↓</span></a>
          <a className="lab-btn" href={workbench("index")}>Open the workbench <span aria-hidden="true">↗</span></a>
          <a className="lab-btn lab-btn-ghost" href={repo} aria-label="Source code on GitHub">
            <svg viewBox="0 0 16 16" width="16" height="16" aria-hidden="true"><path fill="currentColor" d="M8 0a8 8 0 0 0-2.53 15.59c.4.07.55-.17.55-.38v-1.33c-2.23.48-2.7-1.07-2.7-1.07-.36-.93-.89-1.17-.89-1.17-.73-.5.05-.49.05-.49.8.06 1.23.83 1.23.83.72 1.23 1.88.87 2.34.67.07-.52.28-.87.5-1.07-1.78-.2-3.64-.89-3.64-3.95 0-.87.31-1.59.82-2.15-.08-.2-.36-1.02.08-2.12 0 0 .67-.22 2.2.82a7.6 7.6 0 0 1 4 0c1.53-1.04 2.2-.82 2.2-.82.44 1.1.16 1.92.08 2.12.51.56.82 1.28.82 2.15 0 3.07-1.87 3.75-3.65 3.95.29.25.54.73.54 1.48v2.19c0 .21.15.46.55.38A8 8 0 0 0 8 0Z"/></svg>
            Source</a>
        </div>
        <ul className="lab-ticks">
          <li>Free, with public source code</li><li>Nothing uploaded</li><li>A4 · Letter · A0 · projector</li>
        </ul>
      </div>
      <div className="lab-hero-film">
        <div className="lab-frame">
          <span className="lab-hud lab-hud-tl micro">Flat pattern → sewn garment</span>
          <span className="lab-hud lab-hud-tr micro"><span className="lab-pulse" aria-hidden="true"/>Contact cloth solver</span>
          <ConstructionMotion key={garment} garment={garment} hero/>
        </div>
        <div className="lab-picker" role="group" aria-label="Choose a garment">
          {garments.map(x => <button key={x.id} type="button" aria-pressed={x.id === garment} onClick={() => setGarment(x.id)}>{x.label}</button>)}
        </div>
        <p className="lab-film-note"><span className="micro">{g.spec}</span>
          <a href={g.href}>{g.open ?? "Open this garment"}<span aria-hidden="true"> →</span></a>
          {g.edit && <a href={g.edit}>Edit the draft<span aria-hidden="true"> →</span></a>}
          <a href={g.pdf} download>Pattern (PDF)<span aria-hidden="true"> ↓</span></a></p>
      </div>
    </div>
    <div className="wrap">
      <dl className="lab-stats">{stats.map(s => <div key={s.label}>
        <dt className="micro">{s.label}</dt>
        <dd><strong><Count to={s.value} suffix={s.suffix}/></strong><span>{s.note}</span></dd>
      </div>)}</dl>
    </div>
  </section>;
}
