import { imageFile, imageMetadata } from "../../../share/image";
export const generateImageMetadata = () => imageMetadata("multiscaleKnit", 600);
export default function Image() { return imageFile("multiscaleKnit", 600); }
