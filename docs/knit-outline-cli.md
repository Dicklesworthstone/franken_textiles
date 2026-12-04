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

## Two lower sections joining into one panel

An outline may start with two separate lower sections and join into one continuous body. For example, replace `panel.outline_mm` with:

```json
[[-70,0],[-20,0],[-20,70],[20,70],[20,0],[90,0],[90,200],[-70,200]]
```

The drafter casts on both sections with separate carriers, then knits across their existing loops and casts on through the empty gap at the join. The second carrier retires before that joining course. The overlay and area comparison include both lower sections in their original positions. The saved graph records `hem_join_course`, `hem_left_carrier` and `hem_right_carrier`; the compiler checks these declarations against the actual stitches and parents.

This construction requires two available carriers and `rib_hem_courses: 0`. It supports one join from two lower sections into a single body, with at least one course remaining before completion. Three lower sections, a later upper split, or a join on the bind-off course are refused. The portable outline API can apply single-pass body textures after the join; its default texture zone preserves both lower sections and the joining course. Horizontal stripes require a third carrier. Fair Isle with explicit carrier passes is not yet supported on divided hems.

## Limit texture to part of a shape

Shape Studio's **First textured course** and **Last textured course** controls are optional, inclusive limits. Leaving either blank uses the engine's default for that limit. Shared shape links retain the selected range. Both the portable `knit_outline_json` API and the `ftx knit outline` CLI accept the same range as `texture_zone` alongside `texture`. They share the exact drafting and texture transformation, including preserved rib hems, divided-hem joins and independently carried upper branches.

For the studio's 110 mm tip / 65 mm valley star at 22 stitches and 30 courses per 100 mm, the following API fields produce two-row stripes on courses 9–32:

```json
{
  "texture": {
    "kind": "horizontal_stripes",
    "secondary_carrier": "6",
    "secondary_yarn_id": "contrast-yarn",
    "primary_courses": 2,
    "secondary_courses": 2
  },
  "texture_zone": { "start_course": 9, "end_course": 32 }
}
```

Add these fields to the complete outline request. The CLI writes the transformed `pattern.knit.json` and an additional `texture_report.json`, containing modified stitch counts, retained structural stitches, float warnings and any default scope decisions. Its JSON response includes the same report and the transformed document's canonical hash. The geometry-only `overlay.svg` and `fidelity.json` continue to compare stitch placement at the supplied gauge; a chosen texture requires a new physical swatch to establish its actual dimensions.

Both lower points and their course-8 join remain unchanged. This bounded range passes the hand-knitting VM for graphs drafted with either supported studio profile; whole-body stripes on the same star exceed the 12 mm child float limit when an inactive yarn returns to the narrowing arms. Drafting retains a reviewable graph and its float warnings; the independent `ftx knit verify` and `ftx knit export` checks retain that refusal. Changing the outline, gauge or range requires a fresh check. An invalid texture, incompatible zone or zone without a texture refuses before an output directory is created.

Textures also work with `--svg-path`; supplying the same outline through vertices or SVG path data produces the same transformed graph and texture diagnostics.

## Import an SVG path

To use SVG path data, omit `panel.outline_mm` from the request and either pass the path `d` value as a top-level `"svg_path"` string in `panel.json` (matching the portable `knit_outline_json` API) or save it in a text file passed to `--svg-path`. Supplying more than one geometry source (`panel.outline_mm`, `"svg_path"`, or `--svg-path`) refuses before creating `--out`. For the same panel, use `m10,-20 h40 l10,-48 H0 z`. SVG y increases downward and one path unit must correspond to one millimetre. Apply document transforms before extracting the path. The reader accepts one closed subpath made with M, L, H, V, C, S, Q, T and Z, including relative commands and repeated coordinate groups. Cubic and quadratic Béziers support curved necklines and armholes directly; smooth S and T commands reflect the preceding matching control as specified by [SVG 2 path data](https://www.w3.org/TR/SVG2/paths.html#PathData).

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
