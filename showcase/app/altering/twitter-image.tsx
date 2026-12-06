import { imageFile, imageMetadata } from "../../share/image";
export const generateImageMetadata = () => imageMetadata("altering", 600);
export default function Image() { return imageFile("altering", 600); }
