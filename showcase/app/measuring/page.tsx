import type { Metadata } from "next";
import MeasuringRoom from "../../components/measure/MeasuringRoom";

export const metadata: Metadata = {
  title: "Measuring · FrankenTextiles",
  description:
    "Which measurements a garment needs and when they are precise enough to draft from, a length read off a phone photo with a sheet of paper for scale, and a point found on a moving child from three photos, all with the project's own engine in your browser.",
  alternates: { canonical: "/measuring/" },
};

export default function MeasuringPage() {
  return <MeasuringRoom />;
}
