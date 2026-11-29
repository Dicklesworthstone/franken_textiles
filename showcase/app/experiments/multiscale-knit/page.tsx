import type { Metadata } from "next";
import MultiscaleKnitLab from "../../../components/MultiscaleKnitLab";
import { siteName } from "../../../components/site/links";

export const metadata: Metadata = {
  title: `Multiscale yarn-to-garment bridge · ${siteName}`,
  description:
    "Connect a 4-stitch Rung 1 C-IPC yarn RVE, its homogenized Rung 2 jamming hull and C011 honesty flags, and a raglan pullover drafted for a synthetic 92 cm toddler (drafted, not draped).",
  alternates: { canonical: "/experiments/multiscale-knit/" },
};

export default function MultiscaleKnitPage() {
  return <MultiscaleKnitLab />;
}
