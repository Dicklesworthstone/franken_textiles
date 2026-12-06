import { imageFile, imageMetadata } from "../../share/image";
export const generateImageMetadata = () => imageMetadata("knitting", 630);
export default function Image() { return imageFile("knitting", 630); }
