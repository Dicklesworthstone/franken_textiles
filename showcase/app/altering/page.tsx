import type { Metadata } from "next";
import AlterRoom from "../../components/alter/AlterRoom";

export const metadata: Metadata = {
  title: "Altering · FrankenTextiles",
  description:
    "Slash and spread, move a corner, ease a sleeve cap or true a seam on a drafted bolero, and watch every flat check run again in your browser, with the same answers as the tool it replaces.",
  alternates: { canonical: "/altering/" },
};

export default function AlteringPage() {
  return <AlterRoom />;
}
