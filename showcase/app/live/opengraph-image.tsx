import { imageFile, imageMetadata } from "../../share/image";
export const generateImageMetadata = () => imageMetadata("live", 630);
export default function Image() { return imageFile("live", 630); }
