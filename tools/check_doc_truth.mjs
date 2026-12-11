#!/usr/bin/env node
// Automated doc-truth consistency, CLI/route/contract parity, and tracker health check (ftx-zqx1).
// Usage: node tools/check_doc_truth.mjs
import { execFileSync } from "node:child_process";
import { existsSync, readdirSync, readFileSync, statSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const repoRoot = resolve(dirname(fileURLToPath(import.meta.url)), "..");
let failed = 0;

function check(label, cond, detail = "") {
  if (cond) {
    console.log(`ok    ${label}`);
  } else {
    console.error(`FAIL  ${label}${detail ? `: ${detail}` : ""}`);
    failed += 1;
  }
}

function walkPageTsx(dir, acc = []) {
  for (const entry of readdirSync(dir)) {
    const full = join(dir, entry);
    const st = statSync(full);
    if (st.isDirectory()) walkPageTsx(full, acc);
    else if (entry === "page.tsx") acc.push(full);
  }
  return acc;
}

// 1. Zero broken relative markdown/image links across primary truth docs.
const docsToCheck = ["README.md", "AGENTS.md", "FEATURE_PARITY.md", "showcase/README.md"];
const linkRe = /!?\[[^\]]*\]\(([^)]+)\)|src="([^"]+)"/g;
for (const relDoc of docsToCheck) {
  const docPath = join(repoRoot, relDoc);
  const txt = readFileSync(docPath, "utf8");
  const broken = [];
  for (const m of txt.matchAll(linkRe)) {
    const raw = m[1] || m[2];
    if (!raw || /^(https?:|#|mailto:)/.test(raw)) continue;
    const target = raw.split("#")[0].split("?")[0];
    if (!target) continue;
    const resolved = resolve(dirname(docPath), target);
    if (!existsSync(resolved)) broken.push(raw);
  }
  check(`relative links valid in ${relDoc}`, broken.length === 0, broken.join(", "));
}

// 2. All 10 workspace crates carry CONTRACT.md.
const crates = [
  "ftx-core",
  "ftx-pattern",
  "ftx-body",
  "ftx-measure",
  "ftx-drape",
  "ftx-export",
  "ftx-trace",
  "ftx-cli",
  "ftx-wasm",
  "ftx-conformance",
];
for (const c of crates) {
  check(`crates/${c}/CONTRACT.md exists`, existsSync(join(repoRoot, "crates", c, "CONTRACT.md")));
}

// 3. showcase/README.md App Router route count matches actual showcase/app/**/page.tsx count.
const actualRoutes = walkPageTsx(join(repoRoot, "showcase/app")).length;
const showcaseReadme = readFileSync(join(repoRoot, "showcase/README.md"), "utf8");
check(
  `showcase/README.md states ${actualRoutes} App Router page routes`,
  showcaseReadme.includes(`${actualRoutes} App Router page routes`),
  `actual page.tsx count = ${actualRoutes}`,
);

// 4. WASM_INTERFACE_STAMP parity between crates/ftx-wasm/src/lib.rs, all 5 web workers, and CONTRACT.md.
const libRs = readFileSync(join(repoRoot, "crates/ftx-wasm/src/lib.rs"), "utf8");
const stampMatch = libRs.match(/pub const WASM_INTERFACE_STAMP: &str = "([^"]+)";/);
check("WASM_INTERFACE_STAMP present in crates/ftx-wasm/src/lib.rs", Boolean(stampMatch));
const stamp = stampMatch ? stampMatch[1] : "";
const wasmContract = readFileSync(join(repoRoot, "crates/ftx-wasm/CONTRACT.md"), "utf8");
check(`crates/ftx-wasm/CONTRACT.md quotes ${stamp}`, wasmContract.includes(stamp));
check("crates/ftx-wasm/CONTRACT.md documents ftx-wasm-manifest/1", wasmContract.includes("ftx-wasm-manifest/1"));
for (const worker of [
  "web/worker.js",
  "web/materials-worker.js",
  "web/photo-worker.js",
  "web/trace-worker.js",
  "web/knit-worker.js",
]) {
  const txt = readFileSync(join(repoRoot, worker), "utf8");
  check(`${worker} matches ${stamp}`, txt.includes(stamp));
}

// 5. Key post-Dec-9 CLI flags, geometry-video contract, bench-kit trio, and Anny/work-ledger runners documented.
const readme = readFileSync(join(repoRoot, "README.md"), "utf8");
const parity = readFileSync(join(repoRoot, "FEATURE_PARITY.md"), "utf8");
const cliContract = readFileSync(join(repoRoot, "crates/ftx-cli/CONTRACT.md"), "utf8");
const exportContract = readFileSync(join(repoRoot, "crates/ftx-export/CONTRACT.md"), "utf8");
const confContract = readFileSync(join(repoRoot, "crates/ftx-conformance/CONTRACT.md"), "utf8");

for (const flag of ["--feet", "--export-gv", "--export-y4m", "--diagnose-wrinkles", "plan-25-trio", "bench-ingest-trio"]) {
  check(`README.md documents ${flag}`, readme.includes(flag));
  check(`crates/ftx-cli/CONTRACT.md documents ${flag}`, cliContract.includes(flag));
}
for (const item of ["run_anny_tests.sh", "bench_native_g2.sh", "solver_work_ledger.rs"]) {
  check(`README.md documents ${item}`, readme.includes(item));
  check(`crates/ftx-conformance/CONTRACT.md documents ${item}`, confContract.includes(item));
}
for (const item of [".ftxgv", ".y4m", "wrinkle", "no-claim", "Parseval"]) {
  check(
    `crates/ftx-export/CONTRACT.md documents ${item}`,
    exportContract.toLowerCase().includes(item.toLowerCase()),
  );
}
for (const item of ["plan-25-trio", "ftx-9l7e", "solver_work_ledger", "ftx-wasm-manifest/1", ".ftxgv"]) {
  check(`FEATURE_PARITY.md documents ${item}`, parity.includes(item));
}

// 6. Zero oracle fixture mutations.
const oracleStatus = execFileSync("git", ["status", "--porcelain", "tests/fixtures/oracle/"], {
  cwd: repoRoot,
  encoding: "utf8",
}).trim();
check("tests/fixtures/oracle/ has zero mutations", oracleStatus === "", oracleStatus);

// 7. bv graph acyclic check (if bv available).
try {
  const insights = JSON.parse(
    execFileSync("bv", ["--robot-insights"], { cwd: repoRoot, encoding: "utf8" }),
  );
  const cycles = insights.Cycles || [];
  check("bv --robot-insights has zero dependency cycles", Array.isArray(cycles) && cycles.length === 0);
} catch (err) {
  check("bv --robot-insights executed", false, err.message);
}

process.exit(failed === 0 ? 0 : 1);
