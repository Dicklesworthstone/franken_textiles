// One list of destinations for the header, the mobile menu, the footer and the sitemap.
export { repo } from "../../app/studies";
export const siteName = "FrankenTextiles";
export const siteOrigin = process.env.FTX_SITE_ORIGIN ?? "https://franken-textiles.com";

/** The release installers (install.sh and install.ps1 at the root of the repository). */
export const install = {
  unix: "curl -fsSL https://raw.githubusercontent.com/Dicklesworthstone/franken_textiles/main/install.sh | bash",
  bodyModel: "curl -fsSL https://raw.githubusercontent.com/Dicklesworthstone/franken_textiles/main/install.sh | bash -s -- --body-model",
  windows: "irm https://raw.githubusercontent.com/Dicklesworthstone/franken_textiles/main/install.ps1 | iex",
  // `iex` cannot pass options, so the script is saved first (install.ps1's own instructions).
  windowsBodyModel: "irm https://raw.githubusercontent.com/Dicklesworthstone/franken_textiles/main/install.ps1 -OutFile ftx-install.ps1\npowershell -ExecutionPolicy Bypass -File ftx-install.ps1 -BodyModel",
};

// `thumb` names the entry's still under /media/index/ (made by scripts/render-exhibit-cards.mjs).
export interface SiteLink { href: string; label: string; note: string; thumb?: string }

/** The exhibition, by what a visitor comes for. The menu and the footer show the groups; `exhibits` is all of them. */
export const exhibitGroups: { name: string; items: SiteLink[] }[] = [
  { name: "Clothes", items: [
    { href: "/sections/wardrobe/", thumb: "wardrobe", label: "Wardrobe", note: "A sundress, two hussar uniforms and ten children’s costumes, all to print" },
    { href: "/studies/skirt/", thumb: "skirt", label: "Skirt atelier", note: "Two hems compared on fitted adult forms" },
    { href: "/studies/wrap-skirt/", thumb: "wrap-skirt", label: "Wrap skirt", note: "How far the front overlaps and the ties reach, standing and seated" },
    { href: "/studies/trousers/", thumb: "trousers", label: "Trousers", note: "Bend the knees, test the elastic, and look inside the folds" },
    { href: "/wardrobe/waistcoat/", thumb: "waistcoat", label: "1780s waistcoat", note: "Silk fronts, linen lining and welt pockets, after one in the V&A" },
    { href: "/wardrobe/waistcoat/inside-out/", thumb: "inside-out", label: "Waistcoat inside out", note: "Turn the shell, facings and lining together" },
    { href: "/wardrobe/hussar/embroidery/", thumb: "embroidery", label: "Hussar embroidery", note: "Follow the machine’s stitches across the jacket’s chest" },
    { href: "/wardrobe/sundress/redraft/", thumb: "redraft", label: "Sundress, refitted", note: "Redraft the dress after a warning at the bust or waist, and compare the outlines" },
    { href: "/wardrobe/sundress/compare/", thumb: "sundress-compare", label: "One dress, two figures", note: "The same sundress on two bodies, from one camera at one scale" },
  ] },
  { name: "Measure and draft", items: [
    { href: "/measuring/", thumb: "measuring", label: "Measuring", note: "What a garment needs, from a tape or a photo, even on a child who won’t stand still" },
    { href: "/fitting/", thumb: "fitting", label: "Fitting the body", note: "Fit a child’s 3D body to a tape measure, from a few readings to a full set" },
    { href: "/altering/", thumb: "altering", label: "Altering", note: "Lengthen, widen or ease a piece and watch every check run again" },
    { href: "/how-it-works/#visual-fitting", thumb: "visual-fitting", label: "Fitting by eye", note: "Shorten a sleeve by looking: any pixel leads back to its pattern edge" },
    { href: "/sections/tracing/", thumb: "tracing", label: "Tracing", note: "Recover the cut lines from a drawn pattern sheet" },
    { href: "/sections/studio/", thumb: "studios", label: "Studios", note: "Draft a pattern, lay it on the roll, follow the needle, or repair a seam" },
    { href: "/studies/tiling/", thumb: "tiling", label: "A4 tile assembly", note: "Lay a printed pattern’s pages together on the floor" },
  ] },
  { name: "Sew and drape", items: [
    { href: "/live/", thumb: "live", label: "Live cloth", note: "Drag any limb and watch the clothes follow on your graphics card" },
    { href: "/sections/studies/#drape-room", thumb: "drape-room", label: "Drape room", note: "Sew five flat pieces onto a fitted body" },
    { href: "/studies/pose/", thumb: "pose", label: "Posing room", note: "Drag an arm and the jacket is sewn on again, in your browser" },
    { href: "/studies/sewing/", thumb: "sewing", label: "Jacket sewing order", note: "All ten steps, on the flat pieces and on the jacket" },
    { href: "/sections/studies/#studies", thumb: "drape-gallery", label: "Drape gallery", note: "Follow the pieces from the board to the sewn garment" },
    { href: "/sections/films/", thumb: "films", label: "Films", note: "The garments, the test rigs and the workshops in motion" },
    { href: "/experiments/geometry-video/", thumb: "geometry-video", label: "Cloth as video", note: "How a moving garment is packed into a small video, and unpacked with every seam closed" },
  ] },
  { name: "Fabric", items: [
    { href: "/sections/materials/", thumb: "materials", label: "Materials", note: "Pull and twist cloth between two grips" },
    { href: "/experiments/thermal/", thumb: "thermal", label: "Thermal sandwich", note: "Stack measured sheets and read the heat through each layer" },
    { href: "/experiments/wash/", thumb: "wash", label: "Wash and shrink", note: "See what a wash takes off a piece, and cut it larger to allow for it" },
    { href: "/experiments/friction/", thumb: "friction", label: "Friction sled", note: "Pull one cloth over another until it slips" },
  ] },
  { name: "Knit and dye", items: [
    { href: "/knitting/", thumb: "knitting", label: "Knitting", note: "Watch one yarn become a shaped sweater front, then plan its colours" },
    { href: "/experiments/multiscale-knit/", thumb: "multiscale-knit", label: "From loop to pullover", note: "One knitted loop, how far it lets the fabric stretch, and a toddler’s pullover drafted from it" },
    { href: "/experiments/dye-regimes/", thumb: "dye-regimes", label: "Dyeing methods", note: "Five ways to dye a yarn along its length, compared" },
  ] },
];
export const exhibits: SiteLink[] = exhibitGroups.flatMap(group => group.items);

// The workbenches are plain HTML files staged into public/workbench/. Cloudflare serves them without
// the extension and redirects the .html form; `next dev` only knows the file names.
const published = process.env.NODE_ENV === "production";
export const workbench = (page: "index" | "trace" | "materials" | "photo" | "knit") =>
  published ? (page === "index" ? "/workbench/" : `/workbench/${page}`) : `/workbench/${page}.html`;

export const workbenches: SiteLink[] = [
  { href: workbench("index"), label: "Pattern drafting", note: "Draft to measurements, check the seams, print at full scale" },
  { href: workbench("trace"), label: "Pattern tracing", note: "Turn a scanned sheet into checked pieces" },
  { href: workbench("materials"), label: "Material studies", note: "Try several cloths on one pattern and compare them" },
  { href: workbench("photo"), label: "Photo measurements", note: "Measure from a photo with a sheet of paper in frame" },
  { href: workbench("knit"), label: "Knitting & dyeing", note: "Knit swatches and shaped panels, write the machine file, plan the dye" },
];

export const project: SiteLink[] = [
  { href: "/how-it-works/", label: "How it works", note: "From a tape measure to cut cloth, step by step" },
  { href: "/get-started/", label: "Get started", note: "Open a workbench, or install the command-line tool" },
];

// The named sections of the home page, in reading order: `id` is the section's anchor there. The menu's
// "On this page" list is drawn from this.
export const homeSections = [
  ["construction", "Sew it before you cut it"],
  ["garments", "Sewn in simulation"],
  ["live", "Draft a pattern live"],
  ["pose", "Pose the body"],
  ["pipeline", "Tape measure to cut cloth"],
  ["capabilities", "Everything in the box"],
  ["agent", "Built for an AI that can see"],
  ["compare", "Why it is different"],
  ["formats", "Every file format"],
  ["workbenches", "Get started"],
] as const;

// Header shows the six core destinations; the full exhibition index lives in the menu and the footer.
export const primary = ["Drape room", "Wardrobe", "Studios", "Materials", "Knitting", "Films"]
  .map(label => exhibits.find(item => item.label === label)!);
