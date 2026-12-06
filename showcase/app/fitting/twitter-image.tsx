import { imageFile, imageMetadata } from "../../share/image";
export const generateImageMetadata = () => imageMetadata("fitting", 600);
export default function Image() { return imageFile("fitting", 600); }
