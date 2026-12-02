// Vertices in millimetres, measured up from the hem. The drafter closes the polygon.
import { PREVIEW_GAUGE } from "./requests";
import { fivePointStar } from "./shapes";

export type Point = [number, number];

function mirrored(right: Point[]): Point[] {
  return [...right, ...right.slice().reverse().filter(([x]) => x !== 0).map(([x, y]): Point => [-x, y])];
}

const star = fivePointStar(110, 65);
const starHem = Math.min(...star.map(([, y]) => y));

export const outlinePresets: { name: string; points: Point[] }[] = [
  { name: "Scoop-neck front", points: mirrored([[115, 0], [124, 145], [108, 152], [98, 172], [94, 195], [94, 250], [45, 250], [40, 220], [25, 202], [0, 197]]) },
  { name: "V-neck front", points: mirrored([[115, 0], [125, 145], [104, 160], [95, 185], [95, 250], [48, 250], [0, 160]]) },
  { name: "A-line panel", points: mirrored([[140, 0], [94, 240]]) },
  { name: "Raglan front", points: mirrored([[110, 0], [121, 140], [53, 250], [0, 236]]) },
  { name: "Sleeve with cap", points: mirrored([[52, 0], [95, 169], [91, 187], [72, 201], [53, 221], [33, 239], [15, 250]]) },
  { name: "Heart", points: mirrored([[7, 0], [85, 72], [125, 116], [131, 146], [123, 172], [98, 194], [76, 200], [52, 194], [26, 174], [0, 148]]) },
  { name: "Five-point star", points: star.map(([x, y]): Point => [x, y - starHem]) },
  { name: "Three-prong crown", points: mirrored([[125, 0], [125, 145], [109, 200], [70, 110], [16, 203], [0, 220]]) },
];

export function outlineRequest(name: string, points: Point[]) {
  return {
    machine: "hand-knit",
    gauge: { ...PREVIEW_GAUGE, needle_pitch_mm: 4 },
    panel: {
      name, outline_mm: points, rib_hem_courses: 0, wearer_age_class: "child3_to14",
      cam_setting: 7, yarn_id: "merino-200tex", carrier_id: "1",
    },
  };
}
