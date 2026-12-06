import type { Metadata } from "next";
import InsideOutLab from "../../../../components/InsideOutLab";
import { siteName } from "../../../../components/site/links";

export const metadata: Metadata = {
  title: `Turn a lined garment inside out — ${siteName}`,
  description:
    "Turn the shell, plain silk facing, linen lining and pocket bags of V&A 256-1880 together, then separate the layers to see what sits underneath.",
  alternates: { canonical: "/wardrobe/waistcoat/inside-out/" },
};

export default function InsideOutPage() {
  return <InsideOutLab />;
}
