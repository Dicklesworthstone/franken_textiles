// Make the small stills that stand for an exhibit elsewhere on the site:
//   cards/NAME.webp   the picture on a lab exhibit's card on the home page (840 x 560)
//   cards/costume-NAME-portrait.webp and -study.webp  a costume whole and close, on the stage's own ground and on the
//                     flat ground of the home page's costume wall (components/wardrobe/costume-wall.css)
//   index/NAME.webp   the thumbnail beside each entry of the header's index (330 x 220)
//   cards/strip-*.webp the two thumbnails under the drape room (416 px wide)
// A still is either the exhibit's own stage, captured from the served site at its defaults, or an existing
// film still cut down. Pass a new output directory; review the files, then copy cards/ and index/ into
// public/media/.
//   FTX_STUDIO_URL=http://127.0.0.1:3000 CHROMIUM_EXECUTABLE=... node scripts/render-exhibit-cards.mjs OUT_DIR
//   node scripts/render-exhibit-cards.mjs OUT_DIR home      only home/NAME.webp, from files in public/
//   ONLY=outfit-zouave,outfit-viking ...                      capture only these stages (e.g. after a re-staged drape)
import { mkdir, writeFile } from "node:fs/promises";
import { resolve } from "node:path";
import { chromium } from "playwright-core";
import sharp from "sharp";

// name, route, the element captured, the share of it kept about its centre (to leave out edge labels a 3:2
// crop would cut through), and whether it is also a card.
const captures = [
  ["waistcoat", "/wardrobe/waistcoat/", ".wc-svg", .86, true],
  ["inside-out", "/wardrobe/waistcoat/inside-out/", ".io-canvas-host canvas", 1, true],
  ["sundress-compare", "/wardrobe/sundress/compare/", ".sc-canvas-host canvas", 1, true],
  ["thermal", "/experiments/thermal/", ".th-iso-svg", 1, true],
  ["wash", "/experiments/wash/", ".ws-svg", 1, true],
  ["friction", "/experiments/friction/", ".fs-svg", 1, true],
  ["wrap-skirt", "/studies/wrap-skirt/", ".ws-svg", 1, true],
  ["tiling", "/studies/tiling/", ".tf-svg", .78, true],
  ["sewing", "/studies/sewing/", ".so-flat-svg", 1, true],
  ["drape-room", "/sections/studies/", ".dr-canvas canvas", .8, false],
  ["redraft", "/wardrobe/sundress/redraft/", ".sr-svg", 1, false],
  ["embroidery", "/wardrobe/hussar/embroidery/", "main canvas", 1, false],
  ["tracing", "/sections/tracing/", "main figure", 1, false],
  ["knitting", "/knitting/", ".kn-swatch .kn-fabric", 1, false],
  ["measuring", "/measuring/", ".ms-photo-frame", 1, false],
  ["altering", "/altering/", ".al-drawing", 1, false],
  ["fitting", "/fitting/", ".fi-canvas", 1, false],
  ["geometry-video", "/experiments/geometry-video/", ".gv-viewport-3d canvas", .72, false],
  ...["zouave", "zouave-turban", "hussar-dolman", "hussar-pelisse", "prussian-tunic", "generals-tunic",
    "dress-tunic", "viking", "landsknecht", "renaissance-dress"]
    .map(id => ["outfit-" + id, "/wardrobe/outfits/" + id + "/", ".mk-canvas canvas", 1, true]),
];
// Index entries that already have a film still or a review picture: name, source file and, where the
// picture is not near 3:2, the 3:2 part of it to use (in source pixels).
const stills = [
  ["skirt", "public/media/skirt-atelier.jpg"],
  ["trousers", "public/media/trouser-form.jpg"],
  // The second cut's studio render is 744 x 1199; this is its cuff and hand.
  ["visual-fitting", "public/fittings/sleeve-335.webp", { left: 120, top: 560, width: 600, height: 400 }],
  ["wardrobe", "public/media/wardrobe-hussar.jpg"],
  ["studios", "public/media/lab-draft.webp"],
  ["materials", "public/media/rig-cylinder.jpg"],
  // The middle of the poster, clear of its chapter label at the lower left.
  ["drape-gallery", "public/media/construction-bolero.jpg", { left: 480, top: 60, width: 2880, height: 1920 }],
  // The posing room has to sew before its stage shows a jacket, so its thumbnail is the home page's picture
  // of the raised arm (captured by hand from the page's canvas; see components/site/Home.tsx).
  ["pose", "public/media/home/pose-one-arm-up.webp", { left: 0, top: 0, width: 816, height: 544 }],
  ["films", "public/media/studio-tour.jpg"],
];
// Two links under the drape room show a 4K film still at about 100 px wide. These are the same stills at
// four times that width, so the page does not fetch and decode 3840 x 2160 for a thumbnail.
const strips = [
  ["strip-trouser-posture", "public/media/trouser-posture.jpg"],
  ["strip-rig", "public/media/rig-strip.jpg"],
];
// The home page's pictures (home/NAME.webp), 3:2 at 1440 x 960.
// A pattern drawing: an exported master SVG, the part of it to show (in its own millimetres), drawn in ink on
// paper with its hairlines thickened so they survive the reduction.
const drawings = [
  ["pattern", "public/sundress/master.svg", { left: 2, top: 640, width: 1380, height: 920 }],
];
// The two cuts of the visual fitting, as the how-it-works page shows them (4K studio renders of the
// re-run fitting, cropped to the arm).
const details = [
  ["sleeve-before", "public/fittings/sleeve-385.webp", { left: 0, top: 0, width: 744, height: 1199 }],
  ["sleeve-after", "public/fittings/sleeve-335.webp", { left: 0, top: 0, width: 744, height: 1199 }],
];
// Portraits of the sewn garments: the middle of each construction film's poster, where the form stands.
const portraits = ["sundress", "blue", "flare", "ensemble", "trousers", "bolero"];
const card = { width: 840, height: 560 }, thumb = { width: 330, height: 220 }; // both 3:2
const plate = { width: 1440, height: 960 }, portrait = { width: 960, height: 1200 };

const destination = resolve(process.argv[2]);
await mkdir(destination);
await mkdir(resolve(destination, "cards"));
await mkdir(resolve(destination, "index"));
await mkdir(resolve(destination, "home"));
const save = async (folder, name, image, quality) => {
  const bytes = await image.webp({ quality }).toBuffer();
  await writeFile(resolve(destination, folder, `${name}.webp`), bytes);
  console.log(`${folder}/${name}.webp ${bytes.length} bytes`);
};
const source = file => resolve(import.meta.dirname, "..", file);
const only = process.env.ONLY ? new Set(process.env.ONLY.split(",")) : null;

for (const [name, file, part] of only ? [] : drawings) {
  // At 72 dpi a millimetre is 72/25.4 px. Lines are dark on white, so thicken them on the negative.
  const scale = 72 / 25.4;
  const region = Object.fromEntries(Object.entries(part).map(([key, value]) => [key, Math.round(value * scale)]));
  // (sharp runs each operation at a fixed place in its pipeline whatever the call order, so each step that
  // depends on the one before is a pipeline of its own)
  const drawn = await sharp(source(file), { density: 72 }).flatten({ background: "#ffffff" }).extract(region)
    .greyscale().negate().png().toBuffer();
  const thick = await sharp(drawn).blur(3.4).linear(6.5, 0).png().toBuffer();
  const lines = await sharp(thick).negate().resize(plate.width, plate.height).toColourspace("srgb").png().toBuffer();
  // white becomes paper (#fbf8f1) and black becomes ink (#202c33)
  const paper = [251, 248, 241], ink = [32, 44, 51];
  await save("home", name, sharp(lines).linear(paper.map((p, k) => (p - ink[k]) / 255), ink), 84);
}
for (const [name, file, part] of only ? [] : details) await save("home", name, sharp(source(file)).extract(part), 92);
for (const name of only ? [] : portraits) {
  const poster = sharp(source(`public/media/construction-${name}.jpg`));
  const { width, height } = await poster.metadata();
  const cut = Math.round(height * portrait.width / portrait.height);
  await save("home", name, poster.extract({ left: Math.round((width - cut) / 2), top: 0, width: cut, height })
    .resize(portrait.width, portrait.height), 82);
}
// `home` as a second argument stops here: those pictures need no served site.
if (process.argv[3] === "home") process.exit(0);
for (const [name, file] of only ? [] : strips) await save("cards", name, sharp(source(file)).resize(416), 80);
for (const [name, file, part] of only ? [] : stills) {
  const picture = part ? sharp(source(file)).extract(part) : sharp(source(file));
  await save("index", name, picture.resize(thumb.width, thumb.height, { fit: "cover" }), 80);
}

const origin = process.env.FTX_STUDIO_URL || "http://127.0.0.1:3000";
const browser = await chromium.launch({ executablePath: process.env.CHROMIUM_EXECUTABLE || chromium.executablePath(),
  args: ["--use-angle=swiftshader", "--enable-unsafe-swiftshader", "--disable-dev-shm-usage"] });
try {
  const context = await browser.newContext({ userAgent: "OpenAI File Downloader, XaiImageApiFetch/1.0",
    viewport: { width: 1440, height: 900 }, deviceScaleFactor: 2, reducedMotion: "reduce" });
  for (const [name, route, selector, share, isCard] of captures.filter(c => !only || only.has(c[0]))) {
    const page = await context.newPage();
    page.setDefaultTimeout(120000);
    await page.goto(new URL(route, origin).href, { waitUntil: "load" });
    const stage = page.locator(selector).first();
    await stage.waitFor();
    // The 3D views' zoom buttons and drag hint sit over the canvas; a card shows the scene alone.
    await page.addStyleTag({ content: ".view-tools,.view-hint,.fi-turn,.gv-viewport-note,nextjs-portal{display:none!important}" });
    await page.evaluate(() => document.fonts.ready);
    if (name.startsWith("outfit-")) {
      // Two views of the same recording. Keep every pixel of the full height, from plume to sole.
      await page.waitForFunction(() => {
        const bar = document.querySelector(".ow-drape input[type=range]");
        return bar && !bar.disabled && bar.value === bar.max && document.querySelector('canvas[data-frame][data-pose="portrait"]');
      });
      const tag = await page.locator(".ow-drape-tag").innerText();
      if (!/^(Whole outfit|Lapped cut|Dress) ·/.test(tag)) throw Error(name + " has no complete costume on stage: " + tag);
      // The canvas is clear around the figure, so the ground behind it can change between two shots of one view.
      const portraits = async width => {
        const shots = {};
        for (const [kind, ground] of [["portrait", ""], ["study", "#44564b"]]) {
          await page.locator(".ow-drape .mk-stage").evaluate((el, colour) => { el.style.background = colour; }, ground);
          // The canvas ends part-way through a pixel, so the shot's last rows show the bar beneath it.
          const shot = sharp(await stage.screenshot()), { width: across, height: down } = await shot.metadata();
          shots[kind] = await sharp(await shot.extract({ left: 0, top: 0, width: across, height: down - 3 }).toBuffer())
            .resize(width, card.height, { fit: "cover" }).png().toBuffer();
        }
        return shots;
      };
      // Fit the actual portrait aperture, including the outermost accessories.
      const canvas = page.locator(".ow-drape .mk-canvas");
      await canvas.evaluate(el => { el.style.width = el.clientHeight * 410 / 560 + "px"; el.style.justifySelf = "center"; });
      await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
      const full = await portraits(410);
      await canvas.evaluate(el => { el.style.width = ""; el.style.justifySelf = ""; });
      await page.getByRole("group", { name: "View", exact: true }).getByRole("button", { name: "Detail" }).click();
      await page.evaluate(() => new Promise(done => requestAnimationFrame(() => requestAnimationFrame(done))));
      const detail = await portraits(428);
      for (const kind of ["portrait", "study"]) {
        // On the wall the figures stand side by side: each one's floor shadow fades out before the next begins.
        const fade = kind === "study" ? [{ left: 310, top: 488, input: Buffer.from(`<svg xmlns="http://www.w3.org/2000/svg" width="100" height="72">
          <linearGradient id="g"><stop stop-color="#44564b" stop-opacity="0"/><stop offset=".9" stop-color="#44564b"/></linearGradient>
          <rect width="100" height="72" fill="url(#g)"/></svg>`) }] : [];
        const paired = await sharp({ create: { ...card, channels: 3, background: "#e6dfce" } })
          .composite([{ input: full[kind], left: 0, top: 0 }, ...fade, { input: detail[kind], left: 412, top: 0 }]).png().toBuffer();
        await save("cards", name.replace("outfit-", "costume-") + "-" + kind, sharp(paired), 91);
        if (kind === "portrait") await save("index", name, sharp(paired).resize(thumb.width, thumb.height), 84);
      }
      await page.close();
      continue;
    }
    // The stages fill in after their data and solver results arrive; a quiet network and a pause cover both.
    await page.waitForLoadState("networkidle").catch(() => {});
    await page.waitForTimeout(4000);
    await stage.scrollIntoViewIfNeeded();
    const shot = await stage.screenshot({ type: "png" });
    // The largest 3:2 rectangle inside the kept share of the element, about its centre.
    const full = await sharp(shot).metadata();
    const cropWidth = Math.floor(Math.min(full.width * share, full.height * share * card.width / card.height));
    const cropHeight = Math.floor(cropWidth * card.height / card.width);
    const left = Math.floor((full.width - cropWidth) / 2);
    const top = Math.floor((full.height - cropHeight) / 2);
    const crop = await sharp(shot).extract({ left, top, width: cropWidth, height: cropHeight }).png().toBuffer();
    if (isCard) await save("cards", name, sharp(crop).resize(card.width, card.height), 82);
    await save("index", name, sharp(crop).resize(thumb.width, thumb.height), 80);
    await page.close();
  }
} finally {
  await browser.close();
}
