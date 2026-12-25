import type { Metadata } from "next";
import DyeRegimesLab from "../../../components/DyeRegimesLab";
import { siteName } from "../../../components/site/links";

export const metadata: Metadata = {
  title: `Dyeing methods · ${siteName}`,
  description:
    "Dye one long yarn so that a picture appears as it is knitted. Compare five ways to do it, on circular and flatbed machines, in your browser.",
  alternates: { canonical: "/experiments/dye-regimes/" },
};

export default function DyeRegimesPage() {
  return <DyeRegimesLab />;
}
