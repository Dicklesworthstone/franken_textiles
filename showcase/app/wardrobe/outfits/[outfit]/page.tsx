import { notFound } from "next/navigation";
import OutfitPiece, { outfitAges, outfitById } from "../../../../components/wardrobe/OutfitPiece";
import { OUTFITS } from "../../../../components/wardrobe/outfits";

type Props = { params: Promise<{ outfit: string }> };
export const dynamicParams = false;
export const generateStaticParams = () => OUTFITS.map(o => ({ outfit: o.id }));

async function outfitId({ params }: Props) {
  const { outfit } = await params;
  if (!outfitById(outfit)) notFound();
  return outfit;
}
export async function generateMetadata(props: Props) {
  const outfit = outfitById(await outfitId(props))!;
  return {
    title: `${outfit.title} · children’s costume pattern · FrankenTextiles`,
    description: `${outfit.lead} Full-size printable patterns for ${outfitAges(outfit)}.`,
    alternates: { canonical: `/wardrobe/outfits/${outfit.id}/` },
  };
}
export default async function OutfitPage(props: Props) {
  return <OutfitPiece id={await outfitId(props)} />;
}
