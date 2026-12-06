import type { Metadata } from "next";
import SundressCompareLab from "../../../../components/sundress/SundressCompareLab";
import { siteName } from "../../../../components/site/links";

export const metadata: Metadata = {
  title: `Compare two native drapes of one fixed dress — ${siteName}`,
  description:
    "Stand one Garden Sundress on two synthetic adult forms, under one camera and at one scale, and compare how each native drape hangs.",
  alternates: { canonical: "/wardrobe/sundress/compare/" },
};

export default function SundressComparePage() {
  return <SundressCompareLab />;
}
