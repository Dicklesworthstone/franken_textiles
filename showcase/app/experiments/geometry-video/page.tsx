import type { Metadata } from "next";
import GeometryVideoLab from "../../../components/GeometryVideoLab";
import { siteName } from "../../../components/site/links";

export const metadata: Metadata = {
  title: `Geometry Video 2D-DCT cloth compression · ${siteName}`,
  description:
    "Pack flat 2D sewing panels into a 64×64 Geometry Video atlas and inspect live per-panel 2D-DCT frequency spectra, temporal DPCM compression, 3W×H luma packing, and zero-crack seam welding on real solver replays.",
  alternates: { canonical: "/experiments/geometry-video/" },
};

export default function GeometryVideoPage() {
  return <GeometryVideoLab />;
}
