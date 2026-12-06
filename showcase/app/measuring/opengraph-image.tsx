import { imageFile, imageMetadata } from "../../share/image";
export const generateImageMetadata = () => imageMetadata("measuring", 630);
export default function Image() { return imageFile("measuring", 630); }
