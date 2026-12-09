// Pure wearer presets shared between the React UI (SundressRedraftLab.tsx) and the worker
// (sundress-redraft.mjs) so Next.js / Turbopack does not trace into studio-engine.mjs and
// duplicate the 21 MiB ftx_wasm_bg.wasm asset under _next/static/media/.
export const SUNDRESS_WEARERS = [
  {
    id: "close",
    label: "Close (93.5 / 77.0 cm)",
    chestCm: 93.5,
    waistCm: 77.0,
    note: "Fixed 94 / 78 cm dress falls below minimum bust (+5 mm) and waist (+10 mm) ease.",
  },
  {
    id: "beyond",
    label: "Beyond garment (96.5 / 80.5 cm)",
    chestCm: 96.5,
    waistCm: 80.5,
    note: "Model exceeds the fixed dress by 25 mm at both bust and waist (negative ease).",
  },
  {
    id: "reference",
    label: "Reference (90.0 / 72.0 cm)",
    chestCm: 90.0,
    waistCm: 72.0,
    note: "Nominal reference form: unchanged ease request matches the fixed draft 1:1.",
  },
];
