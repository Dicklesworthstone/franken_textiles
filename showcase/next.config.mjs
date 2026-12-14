import { dirname } from "node:path";
import { fileURLToPath } from "node:url";
import { createHash } from "node:crypto";
import { readdirSync, readFileSync } from "node:fs";
import { gunzipSync } from "node:zlib";

const media = new URL("./public/media/", import.meta.url);
const revisions = Object.fromEntries(
  readdirSync(media)
    .filter((name) => /\.(mp4|jpg)$/.test(name))
    .map((name) => {
      const bytes = readFileSync(new URL(name, media));
      return [name, createHash("sha256").update(bytes).digest("hex").slice(0, 12)];
    }),
);

// These studies fetch coordinates separately from the report shown on the page.
// Bind both to the same static build, including hosts that decode a precompressed body in transit.
const geometryAssets = {};
const sri = bytes => "sha256-" + createHash("sha256").update(bytes).digest("base64");
for (const [folder, files, allowDecoded] of [
  ["atelier", /(?:\.gz|\.ftxgv|-mesh\.json)$/, true],
  ["exhibits", /^(?:bolero|trousers)\.(?:json|bin|ftxgv|(?:assembly\.)?fp32z)$/, false],
  ["exhibits/poses", /(?:\.ftxgv|^ensemble\.(?:assembly\.)?fp32z)$/, false],
  ["exhibits/poses", /^ensemble-body\.bin\.gz$/, true],
  ["exhibits/trouser-study", /(?:\.gz|-topology\.json)$/, false],
  ["exhibits/sundress", /^dress\.(?:json|gz)$/, false],
  ["exhibits/sundress-compare", /^(?:compare\.json|slender\.(?:json|gz))$/, false],
  ["fitted-bodies", /\.(?:gz|json)$/, true],
  ["live", /^nedo-2026-12-05\.ftxnedo$/, false],
  ["live/engine", /^(?:live-engine|check-worker)\.mjs$/, false],
]) {
  const dir = new URL("./public/" + folder + "/", import.meta.url);
  for (const name of readdirSync(dir).filter(name => files.test(name))) {
    const bytes = readFileSync(new URL(name, dir));
    if (name.endsWith(".fp32z")) {
      const stem = name.replace(/(?:\.assembly)?\.fp32z$/, "");
      const source = stem === "ensemble" ? "ensemble.gz" : stem + ".bin";
      const digest = createHash("sha256").update(readFileSync(new URL(source, dir))).digest();
      // An older precision layer must never override a newer recording. Omitting
      // its integrity entry sends the player through the original FP32 route.
      if (!bytes.subarray(16, 48).equals(digest)) continue;
    }
    const representations = allowDecoded && name.endsWith(".gz") ? [bytes, gunzipSync(bytes)] : [bytes];
    geometryAssets["/" + folder + "/" + name] = representations.map(sri).join(" ");
  }
}

// The GPU and the resumed IPC session must use the same bake. Several
// fabrics have identical counts and welds but different masses and hinges.
for (const garment of ["bolero", "dolman", "sundress", "trousers"]) {
  const base = "/live/" + garment + "/";
  function bind(name, expected) {
    const path = name.startsWith("/") ? name : base + name;
    const bytes = readFileSync(new URL("./public" + path, import.meta.url));
    const raw = name.endsWith(".gz") ? gunzipSync(bytes) : bytes;
    if (!name.endsWith(".json") && createHash("sha256").update(raw).digest("hex") !== expected) {
      throw Error("Live asset differs from its bake: " + path);
    }
    geometryAssets[path] = raw === bytes ? sri(bytes) : sri(bytes) + " " + sri(raw);
    return raw;
  }
  const manifest = JSON.parse(bind("manifest.json"));
  if (manifest.garment !== garment || new Set(manifest.cloths.map(c => c.id)).size !== manifest.cloths.length) {
    throw Error("Invalid live garment selection: " + base);
  }
  bind(manifest.form.header);
  bind(manifest.form.data, manifest.form.sha256);
  for (const cloth of manifest.cloths) {
    const { source } = JSON.parse(bind(cloth.header));
    bind(cloth.data, cloth.sha256);
    if (source.session) {
      const s = source.session;
      const pattern = JSON.parse(bind(s.pattern));
      if (s.form_header !== manifest.form.header || s.form_data !== manifest.form.data ||
          source.fabric.name !== cloth.name ||
          ["name", "areal_g_m2", "bending_Nm", "tensile_N_m"].some(k => pattern.fabric[k] !== source.fabric[k])) {
        throw Error("Live session differs from its garment: " + base + cloth.header);
      }
      bind(s.state, s.state_sha256);
    }
  }
}

export default {
  output: "export",
  trailingSlash: true,
  devIndicators: false,
  env: { NEXT_PUBLIC_FILM_REVISIONS: JSON.stringify(revisions), NEXT_PUBLIC_GEOMETRY_INTEGRITY: JSON.stringify(geometryAssets) },
  turbopack: { root: dirname(fileURLToPath(import.meta.url)) },
};
