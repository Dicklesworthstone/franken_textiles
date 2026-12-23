import "./view-controls.css";

/** How to turn, zoom and move a 3D view, worded for the pointer in use (view-controls.css shows one of the two). */
export default function DragHint({ first = "Drag to turn" }: { first?: string }) {
  return <>
    <span className="drag-hint-mouse">{first} · pinch or Ctrl/⌘ + scroll to zoom · right-drag to move</span>
    <span className="drag-hint-touch">{first} · pinch to zoom · two fingers to move</span>
  </>;
}
