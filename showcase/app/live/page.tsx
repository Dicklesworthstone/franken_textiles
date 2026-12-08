import type { Metadata } from "next";
import LiveRoom from "../../components/live/LiveRoom";

export const metadata: Metadata = {
  title: "Live cloth · FrankenTextiles",
  description:
    "Pose a tailor's form by dragging any limb and watch the garment follow: a child's bolero, gathered trousers, a 1761 hussar dolman or a sundress, solved every frame on your own graphics card by a neural optimizer on the production solver's cloth model.",
  alternates: { canonical: "/live/" },
};

export default function LivePage() {
  return <LiveRoom />;
}
