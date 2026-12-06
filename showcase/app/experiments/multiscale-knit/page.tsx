import type { Metadata } from "next";
import MultiscaleKnitLab from "../../../components/MultiscaleKnitLab";
import { siteName } from "../../../components/site/links";

export const metadata: Metadata = {
  title: `Multiscale yarn-to-garment bridge · ${siteName}`,
  description:
    "Follow knitting across three scales: a 4-stitch stockinette loop, the homogenized fabric's jamming hull, and a raglan pullover drafted for a synthetic 92 cm toddler.",
  alternates: { canonical: "/experiments/multiscale-knit/" },
};

export default function MultiscaleKnitPage() {
  return <MultiscaleKnitLab />;
}
