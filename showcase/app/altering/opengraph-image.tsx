import { imageFile, imageMetadata } from "../../share/image";
export const generateImageMetadata = () => imageMetadata("altering", 630);
export default function Image() { return imageFile("altering", 630); }
