// Render the wardrobe cards offline with FrankenThreeD (tested at ea372c0).
// From showcase/, pass a fresh directory and the unpacked Three.js 0.186.0
// package supported by the bridge. The interactive site stays on its own pin.
//   node scripts/render-costume-studies.mjs OUT THREE_DIR /dp/franken_threed [OUTFIT ...]
import { mkdir, readFile, writeFile } from "node:fs/promises";
import { resolve } from "node:path";
import { build } from "esbuild";
import { chromium } from "playwright-core";
import sharp from "sharp";

const [out, three, renderer, ...only] = process.argv.slice(2);
if (!renderer) throw Error("Expected OUT THREE_DIR FRANKEN_THREED [OUTFIT ...]");
const json = async path => JSON.parse(await readFile(path, "utf8"));
if ((await json(resolve(three, "package.json"))).version !== "0.186.0") throw Error("Expected Three.js r186");
const ids = only.length ? only : Object.keys(await json("components/wardrobe/outfit-data.json"));
const stage = await build({
  stdin: { loader: "tsx", resolveDir: process.cwd(), contents: `
    import { createRoot } from "react-dom/client";
    import { OUTFITS, WEARERS } from "./components/wardrobe/outfits";
    import OutfitDrape from "./components/wardrobe/OutfitDrape";
    import data from "./components/wardrobe/outfit-data.json";
    import ens from "./components/wardrobe/outfit-ensembles.json";
    import * as T from "three";
    import { createWebGLRendererClass } from "franken-threed";
    const id = location.hash.slice(1);
    const outfit = OUTFITS.find(o => o.id === id);
    const drapes = WEARERS.flatMap(w => outfit.garments.flatMap(g => {
      const d = data[id][w.id]?.[g.id]?.drape;
      return d ? [{...d, garment:g.id, name:g.name, wearer:w.id, stature:w.statureM,
        jacket:!g.lower && !g.long && !d.accessories}] : [];
    }));
    // Take the actual mounted scene, after the wardrobe has applied its cloth
    // shaders, trim and camera. No capture hook ships in the interactive site.
    const original = T.Scene.prototype.onBeforeRender;
    T.Scene.prototype.onBeforeRender = function(r,s,c) {
      if (c.isOrthographicCamera && s === this) window.frame = {scene:s, camera:c};
      original.apply(this, arguments);
    };
    window.prepare = async () => {
      T.Scene.prototype.onBeforeRender = original;
      const { scene } = window.frame;
      const Renderer = createWebGLRendererClass(T);
      const r = new Renderer({alpha:true, antialias:true});
      r.setSize(1005,960);
      await r.init();
      r.domElement.id = "study";
      document.body.prepend(r.domElement);
      r.shadowMap.enabled = true;
      r.shadowMap.type = T.PCFShadowMap;
      r.toneMapping = T.AgXToneMapping;
      r.toneMappingExposure = 1.28;
      // The stage's prefiltered studio texture belongs to its WebGL context.
      scene.environment = null;
      scene.background = new T.Color(0x44554b);
      scene.add(new T.HemisphereLight(0xfff9f0, 0xfff1ea, 1.2));
      for (const light of scene.children) if (light.isDirectionalLight && light.castShadow) {
        light.shadow.autoUpdate = light.shadow.needsUpdate = true;
      }
      window.draw = camera => r.renderAsync(scene, camera);
    };
    createRoot(document.querySelector("main")).render(<OutfitDrape outfit={outfit} drapes={drapes} ensembles={ens[id]}/>);
  ` },
  alias: { "franken-threed": resolve(renderer, "tools/ingest/three_renderer.mjs") },
  plugins: [{ name: "three-r186", setup(b) {
    b.onResolve({ filter: /^three$/ }, () => ({ path: resolve(three, "build/three.module.js") }));
    b.onResolve({ filter: /^three\/addons\// }, a => ({ path: resolve(three, "examples/jsm", a.path.slice(13)) }));
  } }],
  bundle: true, jsx: "automatic", write: false, outfile: "study.js",
  define: { "process.env.NODE_ENV": '"production"', "process.env": "{}" },
});
await mkdir(out);
const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_EXECUTABLE,
  args: ["--enable-unsafe-webgpu", "--enable-unsafe-swiftshader", "--use-angle=swiftshader",
    "--enable-features=Vulkan", "--use-vulkan=swiftshader", "--disable-dev-shm-usage"] });
try {
  for (const id of ids) {
    const page = await browser.newPage({ viewport: { width: 1040, height: 1000 }, reducedMotion: "reduce",
      userAgent: "OpenAI File Downloader, XaiImageApiFetch/1.0" });
    page.on("pageerror", e => console.error(id, e.message));
    await page.route("**/*", route => {
      const { origin, pathname } = new URL(route.request().url());
      if (origin !== "http://localhost") return route.abort();
      if (pathname === "/") return route.fulfill({ contentType: "text/html",
        body: "<style>body{margin:0}main{width:670px}.mk .mk-stage{height:730px}.mk .mk-canvas{height:640px}</style><main></main>" });
      if (!pathname.startsWith("/exhibits/outfits/")) return route.abort();
      return route.fulfill({ path: "public" + pathname });
    });
    await page.goto("http://localhost/#" + id);
    await page.addStyleTag({ content: stage.outputFiles.find(f => f.path.endsWith(".css")).text });
    await page.addScriptTag({ content: stage.outputFiles.find(f => f.path.endsWith(".js")).text });
    await page.locator('canvas[data-ready][data-pose="portrait"]').waitFor({timeout: 60000});
    await page.evaluate(() => { window.front = window.frame.camera.clone(); });
    await page.locator("[aria-label=View]").getByText("Detail", { exact: true }).click();
    await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
    await page.evaluate(() => window.prepare());
    const capture = async (front, width) => {
      await page.evaluate(full => window.draw(full ? window.front : window.frame.camera), front);
      const png = await page.locator("#study").screenshot();
      return sharp(png).resize(width, 560, { fit: "cover" }).png().toBuffer();
    };
    const full = await capture(true, 410), detail = await capture(false, 428);
    const card = await sharp({create: {width:840, height:560, channels:3, background:"#e6dfce"}})
      .composite([{input:full, left:0, top:0}, {input:detail, left:412, top:0}]).webp({quality:91}).toBuffer();
    await writeFile(resolve(out, "costume-" + id + "-study.webp"), card, {flag:"wx"});
    await page.close();
    console.log(id, card.length);
  }
} finally {
  await browser.close();
}
