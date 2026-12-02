# Draft a flat knit panel from an outline

Save the following as `panel.json`. The outline uses millimetres with x to the right and y up. The panel name, age class, machine, yarn and gauge are explicit inputs. This example uses a synthetic gauge.

```json
{
  "machine": "hand-knit",
  "gauge": {
    "wales_per_100mm": 20,
    "courses_per_100mm": 25,
    "needle_pitch_mm": 4,
    "yarn_tex": 180,
    "relaxed_after_wash": true
  },
  "panel": {
    "name": "example",
    "wearer_age_class": "adult",
    "yarn_id": "example-yarn",
    "carrier_id": "1",
    "rib_hem_courses": 0,
    "cam_setting": 7,
    "outline_mm": [[10,20],[50,20],[60,68],[0,68]]
  }
}
```

```sh
ftx knit outline panel.json --out round-01 --json
```

Open `round-01/overlay.svg`. Each blue cell represents one stitch at the supplied gauge. The dashed polygon follows the input vertices, and the orange line marks the course with the largest reported edge error. Inspect `fidelity.json` for the target and knitted spans at each course and the count of loops held for hand finishing. The independent `ftx knit verify` and `ftx knit export` commands accept the saved `pattern.knit.json` stitch graph.

To use SVG path data, omit `panel.outline_mm` from the request and save the outline's `d` attribute value in a text file. For the same panel, use `m10,-20 h40 l10,-48 H0 z`. SVG y increases downward and one path unit must correspond to one millimetre. Apply document transforms before extracting the path. The reader accepts one closed subpath made with M, L, H, V, C, S, Q, T and Z, including relative commands and repeated coordinate groups. Cubic and quadratic Béziers support curved necklines and armholes directly; smooth S and T commands reflect the preceding matching control as specified by [SVG 2 path data](https://www.w3.org/TR/SVG2/paths.html#PathData).

```sh
ftx knit outline panel.json --svg-path front.path --out round-02 --json
```

For example, a bodice with curved armholes and a rounded neckline can use this `front.path` (with the same gauge and the `outline_mm` field omitted):

```text
M-100 0 H100 V-160 Q70 -175 70 -220 V-240 H45
Q45 -190 0 -190 Q-45 -190 -45 -240
H-70 V-220 Q-70 -175 -100 -160 Z
```

Curves are subdivided deterministically until each segment stays within 0.1 mm of its original Bézier. The JSON command response records this geometric approximation bound as `svg_flattening_max_error_mm`; `fidelity.json` compares stitches against the resulting polyline. More than 2,000 vertices or an unresolved curve after 32 subdivision levels refuses without writing an output directory. Elliptical A commands, multiple subpaths, SVG document markup and unapplied document transforms are not supported; convert arcs to Béziers or millimetre vertices before import.

Use a fresh destination for each iteration. A geometry or tolerance refusal leaves that destination uncreated. Set `panel.tolerance_mm` to change the edge-error limit. The report records the applied limit in `tolerance_mm`. Fit and machine execution require separate evidence.
