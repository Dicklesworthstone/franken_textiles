// The altering page's engine steps, shared by its worker (./worker.js) and its bake script
// (scripts/bake-altering-exhibits.ts): draft the bolero for the 92 cm reference wearer, replay a list of
// alterations on it (each one the engine's own operation), then run the ordinary flat round on the result.
// `ftx` is the loaded ftx-wasm module.

export const BODY = { mode: "chart", stature_cm: 92, age_months: 30 };
export const TODAY = "2026-12-01";
const CREATED = `${TODAY}T00:00`;
const text = bytes => new TextDecoder().decode(bytes);

/** What the page draws: the drafted pieces' vertices, edges (with their chord-relative curves) and notches. */
export function drawable(patternText) {
  const pattern = JSON.parse(patternText);
  return pattern.pieces.map(p => ({ id: p.id, name: p.name, onFold: p.cut?.on_fold ?? null, vertices: p.vertices, edges: p.edges,
    notches: p.notches ?? [], grain: p.grain ?? null }));
}

/** The flat checks the page shows, from one round's page JSON. */
export function checks(page) {
  const v = page.validation ?? {};
  return { status: page.status, basis: page.basis, summary: v.summary ?? null, seams: v.seams ?? [], points: v.points ?? [],
    truing: (v.truing ?? []).filter(t => t.status !== "PASS"), errors: page.errors ?? null };
}

function round(ftx, request) {
  const r = ftx.run(JSON.stringify(request), TODAY, CREATED);
  try {
    const page = JSON.parse(r.page());
    return { page, pattern: text(r.file("pattern.json")), fit: text(r.file("fit_spec.json")) };
  } finally { r.free(); }
}

export function draft(ftx) {
  const { page, pattern, fit } = round(ftx, { body: BODY, program: "zouave_bolero", style: {} });
  return { pattern, fit, pieces: drawable(pattern), checks: checks(page) };
}

/** Applies `ops` in order to the drafted pattern, then checks the result. A refused step stops the replay
 *  and is reported with its index and the engine's message; nothing after it is applied. */
export function replay(ftx, base, ops) {
  let pattern = base.pattern;
  const why = [];
  for (const [i, op] of ops.entries()) {
    try {
      const r = JSON.parse(ftx.alter_pattern(pattern, JSON.stringify(op)));
      pattern = r.pattern_json;
      why.push(r.why);
    } catch (e) {
      return { refusedAt: i, message: String(e?.message ?? e), why };
    }
  }
  const { page } = round(ftx, { body: BODY, pattern: JSON.parse(pattern), fit_spec: JSON.parse(base.fit) });
  return { why, pieces: drawable(pattern), checks: checks(page) };
}
