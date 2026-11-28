import type { Metadata } from "next";
import DyeRegimesLab from "../../../components/DyeRegimesLab";
import { siteName } from "../../../components/site/links";

export const metadata: Metadata = {
  title: `Why flatbed photo-knitting tears & how regimes solve it · ${siteName}`,
  description:
    "Compare circular vs flatbed boustrophedon yarn-dyeing drift (0–3000 ppm), piezo DOD vs dip-bath capillary wicking, and the 5-regime Pareto frontier locally in Rust WebAssembly.",
  alternates: { canonical: "/experiments/dye-regimes/" },
};

export default function DyeRegimesPage() {
  return <DyeRegimesLab />;
}
