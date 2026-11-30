import type { Metadata } from "next";
import KnittingRoom from "../../components/knit/KnittingRoom";

export const metadata: Metadata = {
  title: "Knitting · FrankenTextiles",
  description:
    "Watch one yarn become a shaped sweater front stitch by stitch, redraft it from measurements, replay its machine program on a two-bed knitting machine, and plan a dyed yarn that knits into a picture, all with the project's own engine in your browser.",
  alternates: { canonical: "/knitting/" },
};

export default function KnittingPage() {
  return <KnittingRoom />;
}
