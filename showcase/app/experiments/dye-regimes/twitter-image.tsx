import { imageFile, imageMetadata } from "../../../share/image";
export const generateImageMetadata = () => imageMetadata("dyeRegimes", 600);
export default function Image() { return imageFile("dyeRegimes", 600); }
