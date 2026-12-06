"use client";

import { useEffect, useRef, useState } from "react";
import ConstructionStudy from "../construction/ConstructionStudy";
import "../site/home.css";

// The home page's opening: the construction study's hero (what it is in one line, the construction film from
// flat pattern to sewn garment) and, under it, the numbers behind it.

// Counted from the repository on 2026-12-06 (crates/**/*.rs lines and #[test] functions).
const stats = [
  { value: 663, suffix: "K", label: "Lines of Rust", note: "Written for this project, in ten crates" },
  { value: 4969, suffix: "", label: "Tests", note: "Unit, reference and physics tests" },
  { value: 150, suffix: "", label: "Export checks", note: "Run on every pattern before you print" },
  { value: 0, suffix: " bytes", label: "Uploaded", note: "Everything runs on your own device" },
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
  return <span ref={el}>{n.toLocaleString("en-US")}<small>{suffix}</small></span>;
}

export default function Hero() {
  return <>
    <ConstructionStudy hero/>
    <div className="hm-stats" role="group" aria-label="The project in numbers">
      <dl>{stats.map(s => <div key={s.label}>
        <dt>{s.label}</dt>
        <dd><strong><Count to={s.value} suffix={s.suffix}/></strong><span>{s.note}</span></dd>
      </div>)}</dl>
    </div>
  </>;
}
