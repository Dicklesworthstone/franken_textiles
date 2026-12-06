// The home page's live drafting demo, shared by its worker (./draft-worker.js) and its bake script
// (scripts/bake-home-draft.mjs): one ordinary round of the engine (draft to a size-chart child, check every
// seam, write every export) and the summary the page draws. `ftx` is the loaded ftx-wasm module.

export const TODAY = "2026-12-05";
export const PROGRAMS = ["zouave_bolero", "zouave_trousers", "fez"];
export const STATURE = { min: 80, max: 128, start: 92 }; // the size charts cover 80-128 cm

// Typical age for a height (median growth, both sexes), so one slider sets the chart child.
const AGES = [[80, 12], [86, 18], [92, 30], [98, 36], [104, 48], [110, 60], [116, 72], [122, 84], [128, 96]];
export function ageFor(stature) {
  for (let i = 1; i < AGES.length; i++) {
    const [s0, a0] = AGES[i - 1], [s1, a1] = AGES[i];
    if (stature <= s1) return Math.round(a0 + (a1 - a0) * (stature - s0) / (s1 - s0));
  }
  return AGES[AGES.length - 1][1];
}

/** Runs the round and returns [summary, round]; the caller frees the round (it holds the export bytes). */
export function draftRound(ftx, { program, stature }) {
  const request = { body: { mode: "chart", stature_cm: stature, age_months: ageFor(stature) }, program, style: {} };
  const round = ftx.run(JSON.stringify(request), TODAY, `${TODAY}T00:00`);
  try {
    const page = JSON.parse(round.page());
    const pattern = JSON.parse(new TextDecoder().decode(round.file("pattern.json")));
    const v = page.validation ?? {};
    const summary = {
      program, stature, age_months: request.body.age_months,
      status: page.status, title: page.title,
      pieces: pattern.pieces.map(p => ({ id: p.id, name: p.name, qty: p.cut?.qty ?? p.qty ?? 1 })),
      seams: (v.seams ?? []).map(s => ({ seam: s.seam, status: s.status, a: s.len_a_mm, b: s.len_b_mm, residual: s.residual_mm })),
      points: (v.points ?? []).map(p => ({ id: p.id, label: p.label ?? p.id, status: p.status, body: p.body_mm, finished: p.finished_mm,
        ease: p.ease_mm, target: p.target_mm ?? null })),
      failing: v.summary ?? null,
      exports: { pass: !!page.exports?.pass, checks: page.exports?.checks ?? "" },
      files: (page.files ?? []).map(f => ({ name: f.name, label: f.label, bytes: f.bytes })),
      svg: page.preview_svg,
    };
    return [summary, round];
  } catch (e) { round.free(); throw e; }
}
