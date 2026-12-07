import type { Metadata } from "next";
import LiveRoom from "../../components/live/LiveRoom";

export const metadata: Metadata = {
  title: "Live cloth · FrankenTextiles",
  description:
    "Pose a child's form by dragging any limb and watch the bolero follow, solved every frame on your own graphics card by a neural optimizer on the production solver's cloth model.",
  alternates: { canonical: "/live/" },
};

export default function LivePage() {
  return <LiveRoom />;
}
