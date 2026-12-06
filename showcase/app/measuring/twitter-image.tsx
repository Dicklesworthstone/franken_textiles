import { imageFile, imageMetadata } from "../../share/image";
export const generateImageMetadata = () => imageMetadata("measuring", 600);
export default function Image() { return imageFile("measuring", 600); }
