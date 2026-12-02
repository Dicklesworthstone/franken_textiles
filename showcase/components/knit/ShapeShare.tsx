"use client";

import { useEffect, useRef, useState } from "react";
import { PRESETS } from "./shapes";
import { decodeShapeSession, encodeShapeSession } from "./shapeSession.mjs";

type DecodedShape = NonNullable<ReturnType<typeof decodeShapeSession>>;
export type SharedShape = DecodedShape & { yarn: Required<DecodedShape["yarn"]> };

/** A link contains authored inputs only. Opening it always asks the engine to knit them again. */
export default function ShapeShare({ state, identity, disabled, onRestore, onInvalid }: {
  state: unknown; identity: string; disabled: boolean;
  onRestore: (saved: SharedShape) => void; onInvalid: () => void;
}) {
  const callbacks = useRef({ onRestore, onInvalid });
  callbacks.current = { onRestore, onInvalid };
  const identityRef = useRef(identity);
  identityRef.current = identity;
  const [failure, setFailure] = useState<string | null>(null);
  const [shared, setShared] = useState<{ identity: string; url: string; copied: boolean } | null>(null);

  useEffect(() => {
    const restore = () => {
      try {
        const saved = decodeShapeSession(window.location.hash, PRESETS);
        if (!saved) { setFailure(null); return; }
        // The studio requires a complete yarn label. An incomplete link is refused,
        // rather than silently filling in a different label or waste allowance.
        if (saved.yarn.skein_length_m === undefined || saved.yarn.skein_weight_g === undefined ||
            saved.yarn.waste_factor_pct === undefined) {
          throw new Error("Shared shape: this link is missing its yarn label or allowance.");
        }
        callbacks.current.onRestore({ ...saved, yarn: {
          skein_length_m: saved.yarn.skein_length_m, skein_weight_g: saved.yarn.skein_weight_g,
          waste_factor_pct: saved.yarn.waste_factor_pct,
        } });
        setFailure(null);
        setShared(null);
        window.document?.getElementById("kn-shape")?.scrollIntoView({ block: "start" });
      } catch (error) {
        callbacks.current.onInvalid();
        setShared(null);
        setFailure(error instanceof Error ? error.message : String(error));
      }
    };
    restore();
    window.addEventListener("hashchange", restore);
    return () => window.removeEventListener("hashchange", restore);
  }, []);

  const copy = async () => {
    try {
      const url = new URL(window.location.href);
      url.hash = encodeShapeSession(state, PRESETS);
      const link = url.href;
      setShared({ identity, url: link, copied: false });
      setFailure(null);
      try {
        await navigator.clipboard.writeText(link);
        if (identityRef.current === identity) setShared({ identity, url: link, copied: true });
      } catch {
        // The readonly field remains available if clipboard permission is denied.
      }
    } catch (error) {
      setShared(null);
      setFailure(error instanceof Error ? error.message : String(error));
    }
  };

  const current = shared?.identity === identity ? shared : null;
  return <section className="ks-share" aria-label="Share this shape">
    <button type="button" onClick={copy} disabled={disabled}>Copy shape link</button>
    <small>The link saves this outline, gauge, yarn label and painted texture. It contains no image and no cached engine result.</small>
    {current && <div>
      <label>Shape link<input aria-label="Shape link" readOnly value={current.url} onFocus={e => e.currentTarget.select()} /></label>
      <p role="status">{current.copied ? "Shape link copied." : "Select and copy the link above."}</p>
    </div>}
    {failure && <p className="ks-tape-error" role="alert">{failure}</p>}
  </section>;
}
