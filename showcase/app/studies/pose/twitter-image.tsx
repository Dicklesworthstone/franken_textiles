import { imageFile, imageMetadata } from "../../../share/image";
export const generateImageMetadata = () => imageMetadata("pose", 600);
export default function Image() { return imageFile("pose", 600); }
