import type { Metadata } from "next";
import MultiscaleKnitLab from "../../../components/MultiscaleKnitLab";
import { siteName } from "../../../components/site/links";

export const metadata: Metadata = {
  title: `From loop to pullover · ${siteName}`,
  description:
    "Start with one knitted loop, see how far it lets the fabric stretch, and end with a raglan pullover drafted for a toddler 92 cm tall.",
  alternates: { canonical: "/experiments/multiscale-knit/" },
};

export default function MultiscaleKnitPage() {
  return <MultiscaleKnitLab />;
}
