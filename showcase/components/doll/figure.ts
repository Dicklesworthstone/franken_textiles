// Display colours shared by the recorded and live adult sundress.
export const skinColours = { Light: "#efc3a9", Warm: "#be825e", Deep: "#704434" };
export type Finish = "Linen" | keyof typeof skinColours;
export const finishes: readonly Finish[] = ["Linen", "Light", "Warm", "Deep"];
