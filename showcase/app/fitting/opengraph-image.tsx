import { imageFile, imageMetadata } from "../../share/image";
export const generateImageMetadata = () => imageMetadata("fitting", 630);
export default function Image() { return imageFile("fitting", 630); }
