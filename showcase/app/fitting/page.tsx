import type { Metadata } from "next";
import FittingRoom from "../../components/fit/FittingRoom";

export const metadata: Metadata = {
  title: "Fitting the body · FrankenTextiles",
  description:
    "Watch a child's body model take shape as it is fitted to more and more of a tape, from height alone to all 21 measurements, with every value labelled by where it came from.",
  alternates: { canonical: "/fitting/" },
};

export default function FittingPage() {
  return <FittingRoom />;
}
