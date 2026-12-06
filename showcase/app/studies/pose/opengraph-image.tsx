import { imageFile, imageMetadata } from "../../../share/image";
export const generateImageMetadata = () => imageMetadata("pose", 630);
export default function Image() { return imageFile("pose", 630); }
