import { imageFile, imageMetadata } from "../../share/image";
export const generateImageMetadata = () => imageMetadata("live", 600);
export default function Image() { return imageFile("live", 600); }
