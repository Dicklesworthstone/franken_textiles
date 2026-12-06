import { imageFile, imageMetadata } from "../../share/image";
export const generateImageMetadata = () => imageMetadata("knitting", 600);
export default function Image() { return imageFile("knitting", 600); }
