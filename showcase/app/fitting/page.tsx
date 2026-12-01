import type { Metadata } from "next";
import FittingRoom from "../../components/fit/FittingRoom";

export const metadata: Metadata = {
  title: "Fitting the body · FrankenTextiles",
  description:
    "A child's body model fitted to more and more of a tape: from the height alone, which leaves it 75 mm small round the chest, to all 21 measurements, with every value it was not given labelled as its own guess and every one it cannot reach reported.",
  alternates: { canonical: "/fitting/" },
};

export default function FittingPage() {
  return <FittingRoom />;
}
