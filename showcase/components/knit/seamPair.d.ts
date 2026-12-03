import type { KnitPiece } from "./knitData";

export const DEFAULT_SEAM_TOLERANCE_MM: number;

export type SeamEdgeSide = "left" | "right" | "top" | "bottom";
export type SeamTopMode = "none" | "stretch" | "half";

export interface PieceEdgeSpec {
  edge: SeamEdgeSide;
  fromCourse?: number;
  toCourse?: number;
  stretchIndex?: number;
  topMode?: SeamTopMode;
}

export interface PieceBounds {
  minW: number;
  maxW: number;
  minC: number;
  maxC: number;
  walePitchMm: number;
  courseHeightMm: number;
  widthMm: number;
  heightMm: number;
}

export interface MeasuredSeamEdge {
  edge: SeamEdgeSide;
  mm: number;
  at: [number, number][];
  stitchCount: number;
  courseSpan: [number, number];
  stretchCount: number;
  stretchIndex: number;
  stepMm: number;
  stepUnit: "courses" | "stitches";
}

export interface SeamAgreement {
  valid: boolean;
  agrees: boolean;
  toleranceMm: number;
  aMm: number;
  bMm: number;
  diffMm: number;
  absDiffMm: number;
  easePct: number;
  stitchRatio: string;
  repair: string | null;
}

export function contiguousRuns(wales: number[]): number[][];
export function pieceBounds(piece: KnitPiece): PieceBounds;
export function courseStretches(piece: KnitPiece, targetCourse: number): number[][];
export function measurePieceEdge(piece: KnitPiece, spec: PieceEdgeSpec): MeasuredSeamEdge;
export function compareSeamPair(
  a: MeasuredSeamEdge,
  b: MeasuredSeamEdge,
  toleranceMm?: number,
  labelA?: string,
  labelB?: string,
): SeamAgreement;
