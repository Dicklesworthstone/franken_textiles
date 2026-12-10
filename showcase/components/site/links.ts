// One list of destinations for the header, the mobile menu, the footer and the sitemap.
export { repo } from "../../app/studies";
export const siteName = "FrankenTextiles";
export const siteOrigin = process.env.FTX_SITE_ORIGIN ?? "https://franken-textiles.com";

// `thumb` names the entry's still under /media/index/ (made by scripts/render-exhibit-cards.mjs).
export interface SiteLink { href: string; label: string; note: string; thumb?: string }

export const exhibits: SiteLink[] = [
  { href: "/live/", thumb: "live", label: "Live cloth", note: "Drag any limb and watch the bolero, dolman, sundress, or trousers follow on your graphics card" },
  { href: "/studies/skirt/", thumb: "skirt", label: "Skirt atelier", note: "Compare two hems on fitted adult forms" },
  { href: "/studies/wrap-skirt/", thumb: "wrap-skirt", label: "Wrap skirt overlap", note: "Check front overlap, tie reach, and neutral vs seated Anny slices" },
  { href: "/measuring/", thumb: "measuring", label: "Measuring", note: "See which measurements a garment needs, measure from a photo, and find a point on a child who won't stand still" },
  { href: "/altering/", thumb: "altering", label: "Altering", note: "Lengthen, widen or ease a bolero piece and watch every seam and ease check run again" },
  { href: "/fitting/", thumb: "fitting", label: "Fitting the body", note: "Fit a child's 3D body to a tape measure, from a few readings to a full set" },
  { href: "/sections/studies/#drape-room", thumb: "drape-room", label: "Drape room", note: "Sew five flat pieces onto a fitted body" },
  { href: "/studies/pose/", thumb: "pose", label: "Posing room", note: "Drag an arm and the solver sews the bolero on again in your browser" },
  { href: "/studies/trousers/", thumb: "trousers", label: "Trouser study", note: "Bend knees, test elastic grip, and slice through sewn folds" },
  { href: "/how-it-works/#visual-fitting", thumb: "visual-fitting", label: "Visual fitting", note: "Trace rendered pixels back to flat pattern edges" },
  { href: "/sections/wardrobe/", thumb: "wardrobe", label: "Wardrobe", note: "A sundress, Swedish hussars of 1761 and 1765, and seven children’s costumes to print" },
  { href: "/wardrobe/sundress/redraft/", thumb: "redraft", label: "Sundress ease redraft", note: "Redraft the sundress after a bust or waist ease warning and pin both outlines" },
  { href: "/wardrobe/sundress/compare/", thumb: "sundress-compare", label: "Compare two dress drapes", note: "Compare two independently accepted native drapes of one fixed sundress under one camera and scale" },
  { href: "/wardrobe/hussar/embroidery/", thumb: "embroidery", label: "Hussar embroidery trace", note: "Trace registered Tajima DST stitches onto the solved 3D dolman chest" },
  { href: "/wardrobe/waistcoat/", thumb: "waistcoat", label: "1780s waistcoat", note: "Separate silk fronts, linen lining, and welt pockets from V&A 256-1880" },
  { href: "/wardrobe/waistcoat/inside-out/", thumb: "inside-out", label: "Lined garment inside out", note: "Rotate shell, facing, and lining together with invariant native seam indices" },
  { href: "/sections/studio/", thumb: "studios", label: "Studios", note: "Draft a pattern, lay it on the roll, follow the needle, or repair a seam" },
  { href: "/studies/tiling/", thumb: "tiling", label: "A4 tile assembly", note: "Assemble a real tiled A4 PDF on a virtual floor with alignment diamonds" },
  { href: "/studies/sewing/", thumb: "sewing", label: "Jacket sewing order", note: "Play all ten native sewing operations across the flat cut and 3D bolero" },
  { href: "/sections/materials/", thumb: "materials", label: "Materials", note: "Pull and twist cloth between two grips" },
  { href: "/experiments/thermal/", thumb: "thermal", label: "Thermal sandwich", note: "Stack measured neoprene & leather sheets with live steady conduction" },
  { href: "/experiments/wash/", thumb: "wash", label: "Wash & shrink", note: "Apply measured warp/weft denim shrinkage or compute a pre-wash recut" },
  { href: "/experiments/friction/", thumb: "friction", label: "Friction sled", note: "Inspect retained normal & tangential reactions across the stick-to-slip threshold" },
  { href: "/knitting/", thumb: "knitting", label: "Knitting", note: "Watch one yarn become a shaped sweater front, replay its machine program and plan a dyed yarn" },
  { href: "/experiments/dye-regimes/", thumb: "dye-regimes", label: "Dyeing regimes", note: "Compare circular vs flatbed boustrophedon yarn-dyeing drift, wicking, and 5-regime Pareto tradeoffs" },
  { href: "/experiments/multiscale-knit/", thumb: "multiscale-knit", label: "Multiscale knit bridge", note: "Link an illustrated stockinette loop to a homogenized jamming hull and a drafted toddler pullover" },
  { href: "/experiments/geometry-video/", label: "Geometry Video 2D-DCT", note: "Pack flat sewing panels into a 64×64 video atlas and inspect live per-panel 2D-DCT spectra and zero-crack seam welding" },
  { href: "/sections/studies/#studies", thumb: "drape-gallery", label: "Drape gallery", note: "Follow panels from the board to the sewn garment" },
  { href: "/sections/tracing/", thumb: "tracing", label: "Tracing", note: "Recover cut lines from a drawn pattern sheet" },
  { href: "/sections/films/", thumb: "films", label: "Films", note: "Watch the garments, material rigs and workshops" },
];

// The workbenches are plain HTML files staged into public/workbench/. Cloudflare serves them without
// the extension and redirects the .html form; `next dev` only knows the file names.
const published = process.env.NODE_ENV === "production";
export const workbench = (page: "index" | "trace" | "materials" | "photo" | "knit") =>
  published ? (page === "index" ? "/workbench/" : `/workbench/${page}`) : `/workbench/${page}.html`;

export const workbenches: SiteLink[] = [
  { href: workbench("index"), label: "Pattern drafting", note: "Draft to measurements, walk the seams, print at full scale" },
  { href: workbench("trace"), label: "Pattern tracing", note: "Turn a scanned sheet into checked pieces" },
  { href: workbench("materials"), label: "Material studies", note: "Bind cloth to a pattern and compare alternatives" },
  { href: workbench("photo"), label: "Photo measurements", note: "Measure from a photo with a sheet of paper in frame" },
  { href: workbench("knit"), label: "Knitting & dyeing", note: "Generate calibration swatches, draft shaped panels, verify Knitout/KCode, and test yarn-dyeing drift" },
];

export const project: SiteLink[] = [
  { href: "/how-it-works/", label: "How it works", note: "From a tape measure to cut cloth, step by step" },
  { href: "/get-started/", label: "Get started", note: "Open a workbench or build the command-line tool" },
];

// The named sections of the home page, in reading order: `id` is the section's anchor there. The menu's
// "On this page" list is drawn from this.
export const homeSections = [
  ["construction", "Sew it before you cut it"],
  ["live", "Draft a pattern live"],
  ["pipeline", "Tape measure to cut cloth"],
  ["garments", "Sewn in simulation"],
  ["pose", "Pose the body"],
  ["capabilities", "Everything in the box"],
  ["agent", "Built for an AI that can see"],
  ["compare", "Why it is different"],
  ["formats", "Every file format"],
  ["workbenches", "Get started"],
] as const;

// Header shows the five core destinations; the full exhibition index lives in the menu and the footer.
export const primary = exhibits.filter(item => ["Drape room", "Wardrobe", "Studios", "Materials", "Knitting", "Films"].includes(item.label));
