---
name: visual-pattern-fitting
description: Revise a sewing pattern from a garment brief or visual reference by inspecting FrankenTextiles drape stills, identifying the visible pattern panel, editing the flat cut, and comparing dressed rounds.
---

# Visual pattern fitting

Keep the wearer's brief in view. “Expose the wrist while keeping a full sleeve” is a decision you
can make from the pictures and the flat dimensions. A solver can tell you that the garment settled
even while the sleeve covers the fingers. Each verdict in `round.json` answers a different question.

From the repository root, build `ftx` with `cargo build --release -p ftx-cli --bin ftx` and put
`target/release` on your PATH. The simulator needs the locally converted Anny model described in
`tools/body-model/PIN.md`. Use a private workspace for a real wearer.

## See the garment

```sh
ftx round "$work" --pattern pattern.json --measurements measurements.json --fit fit_spec.json \
  --stills --res 840x620 --self-contact-mm 2 --note "Inspect the cuff relative to the hand" --json
```

Use the returned `result.dir` relative to the workspace. A round can exit 2 and still have
inspectable pictures. Read its `basis`, `sim.gating`, `sim.advisory` and `rendering.status`.
For a refused solve with saved diagnostics, open `sim/refused/still_front.png` and read
`sim.refusal`. The image shows the state associated with the failure. Use the same `inspect-pixel`
command below on that image to trace an edge. The result retains the refusal, phase and accepted
step count when recorded. Older archives can still be compared visually.

Read `sim.refusal.repairs` in order before changing any solver option. When the solve stopped
before its first sewing step and the start is at fault, the second repair begins "This start is
the relaxation checkpoint" or "Before any sewing step this start was already strained". It says
whether the drape began from an earlier, more strained checkpoint (the fully relaxed start had
cloth layers crossing or touching), and which pieces are stretched 15 % or more, each with its
nearest pattern edge, for example `sleeve.L (3.3 % of it, nearest its edge hem)`. That is a cut
or pose problem. Open `sim/refused/still_strain_front.png`, find the red region, and shorten or
widen the piece at that edge. A time step or iteration budget does not change the start.

The current default is `--hands convex`. Check `hand_collider` in the saved report, especially
for older recordings. With `wrist`, `palm` or `knuckle`, the collision surface can omit part
of the displayed hand. If cloth crosses it, read the repair naming `--hands full` and look for
the magenta mark in `sim/refused/`. The archived wrist runs crossed the hand at frame 87.

Only for a convergence refusal with no such repair, try a smaller `--time-step-s` from the start
and increase `--sew` and `--drape` proportionally to preserve the physical durations. For a
tighter dynamic solve, lower `--newton-tol-m-s` and compare the reported force residuals as well
as the images.

For `intersecting_start`, follow the first repair to the stills it names. If cloth crosses cloth
at contact admission, `sim/refused/still_front.png` shows the rejected untangled start. Yellow
marks the area around the first pair of crossing faces. The repair names the panel instances,
and `inspect-pixel` on that PNG reports phase `start`, zero accepted steps, and the two source
face indices in `refused_pose.crossing_faces`.

Earlier failures can leave the placement preview in `sim/refused/start/`. Cloth inside the body
is magenta and cloth crossing cloth is yellow. `sim/refused/placement.json` gives each piece's
angles, heights and radius. Layers that only touch or cloth inside the clearance distance can
leave both colours absent. If the posed body failed admission, change the pose first. A pixel hit
in the preview reports phase `placement` and zero accepted steps. Older starts without a map
support body and background picks. While you adjust placements, `ftx place pattern.json
--measurements measurements.json --out NEW_DIR` writes the preview without running the solve.
A joint outfit uses the same paths and names each piece `garment::piece`.

For a completed solve, open the current round's `sim/still_front.png`
as an image, then a second angle or strain view as the question requires. `preview.svg` shows
the flat pieces and construction diagnostics. `report.html` in the workspace ties the evidence together.

Pick a pixel **on the original PNG** where the garment shape matters. If your image viewer resizes
it, convert the display coordinates back to the PNG dimensions. For example:

```sh
ftx inspect-pixel "$work/rounds/000" --view front --pixel 597,415 --json
```

For a garment hit, `hit.instance` distinguishes the physical left and right panels.
`hit.piece`, `hit.nearest_edge.source_edge` and both named endpoints refer to the editable
`pattern.json`. Read `posed_distance_mm`: a point in the middle of a wide panel can be far from
any boundary. A nearby edge in a fold can be close in space without causing the fold. A body hit
is useful evidence when checking where the cloth ends.

A plain `ftx drape --out DIR` without a round reads the same way. It writes no stills of a finished
run: draw them with `ftx render DIR` (a refused drape already has its own under `DIR/refused/`), then
run `ftx inspect-pixel DIR --view front --pixel X,Y --pattern PATTERN.json`. Without `--pattern` it
reads the absolute path the drape recorded, else `DIR/../pattern.json` (as `ftx round` — and legacy `fab round` — keeps its
`rounds/NNN/sim`); when neither is there, the refusal names the path the drape recorded. The answer
names the file it read.

## Change the cut and inspect it again

State what you see and what you expect one edit to change. For measured drafts, changing the style
parameter and redrafting also rebuilds related curves and markings. For an authored piece,
`ftx alter move`, `slash-spread`, `true-seam` and `cap-ease` operate on named geometry. Write a
fresh candidate. Review connected seams, notches and trim affected by the edit.

A gathered seam (`gather_ratio` well away from 1) sews, but the solver's cloth resists shortening
as strongly as stretching, so the cloth below it can stand away from the body like a shelf. If the
sewn garment would pleat there, declare `gather_relief_mm` and `gather_compression` on that seam
(`docs/spec/04-simulation-vectorize-cli.md` §5.4). The drape report lists the band under
`gather_relief`. Both numbers are authored, with no measured source.

```sh
ftx round "$work" --pattern revised/pattern.json --stills --res 840x620 --self-contact-mm 2 \
  --note "Shortened sleeves; compare cuff and hand in front and side views" --json
```

Keep body, pose, fabric, solver options and workspace fit contract fixed when judging a cut
change. Use a shared camera so an edited hem or sleeve cannot shift the wearer in the frame.
To see two native views alongside the same flat panel at a common scale, run:

```sh
python3 .agents/skills/visual-pattern-fitting/scripts/compare_rounds.py \
  "$work/rounds/000" "$work/rounds/001" --instance sleeve.L --shared-camera \
  --out "$work/sleeve-comparison.svg"
```

Open the self-contained SVG. The two renders use the baseline camera and raster size. A crop
is in baseline PNG pixels and applies to both renders. The comparison labels whether the posed
body geometry matches and keeps the new PNGs beside the SVG in a directory ending in `.views`.
The view uses the baseline field of view, so look at the original views as well if a change
extends beyond the frame. Leave off `--shared-camera` to read an archive that only has original
stills. Use the original PNGs for `inspect-pixel` on each round.

Shared-camera comparisons check the recorded frames of completed drapes against the displayed
body and cloth. The displayed garment must match the last recorded frame at PC2 precision.
Treat a crossing as a failed contact check even if the archived solver report shows no gating
flags. Missing, mismatched or unsupported recordings show the check as unavailable.

Each side is labelled with the evidence it shows. “Refused start”
shows the pre-sewn placement before dynamics. “Refused pose” shows the state recorded by a failed
solve. Both retain the original refusal code.
For a vision tool that accepts raster images, use a new `.png`
output path with Node and the showcase dependencies installed. The outlines are aligned at their top centres.
Inspect the new images even when the flat verdict improves. Retain a revision if it advances
the brief and its construction checks support it. A competing silhouette can start from any
saved `rounds/NNN/pattern.json`. Use `--export` on the chosen candidate for full-size files.
Questions of comfort or real fit go back to the sewist with the relevant views and a specific
wearing check.

## Reproduce the sleeve example

The public-prior draft fixture has the same measurements as the 920 mm, 30-month reference.
Set `work` to a new local directory. The long cut returns exit 2. Keep that round and continue
with the inspection and shorter cut.

```sh
mkdir -p "$work"
jq '.cases[] | select(.id=="zouave_bolero-920") | .input.measurements' \
  tests/fixtures/oracle/draft/programs.json > "$work/measurements.json"
printf '%s\n' '{"sleeve_extra":65}' > "$work/long.json"
ftx draft zouave_bolero --measurements "$work/measurements.json" --style "$work/long.json" --out "$work/long"
ftx round "$work" --pattern "$work/long/pattern.json" --fit "$work/long/fit_spec.json" \
  --measurements "$work/measurements.json" --as-of 2026-10-13 --stills --res 840x620 --self-contact-mm 2 --hands convex
ftx inspect-pixel "$work/rounds/000" --view front --pixel 597,415 --json
ftx viewer "$work/rounds/000/sim" --check-contact --view front --json
printf '%s\n' '{"sleeve_extra":15}' > "$work/shorter.json"
ftx draft zouave_bolero --measurements "$work/measurements.json" --style "$work/shorter.json" --out "$work/shorter"
ftx round "$work" --pattern "$work/shorter/pattern.json" --as-of 2026-10-13 \
  --stills --res 840x620 --self-contact-mm 2 --hands convex --note "Check cuff clearance after shortening the sleeve by 50 mm"
ftx viewer "$work/rounds/001/sim" --check-contact --view front --json
```

Expect a failed flat check on the longer sleeve. Read `sim.gating` even when all replay frames
pass. In the [December 15 comparison](../../../docs/reality-check-2026-10-20.md#2026-12-15-project-reality-check)
using `ftx measure reference --stature-mm 920 --age-months 30`, both convex-hand runs cleared
49 replay frames. The 385 mm cut reached only 0.591 mm of the required 1.5 mm body offset.
The 335 mm cut reached 1.5 mm and passed its flat check.

**Earlier collider trials.** The original archive failed the flat sleeve-length check at 385 mm.
Full-body replay checks find crossings in both archived wrist-collider runs at frame 87. A 335 mm
run with `--hands knuckle` passed the flat check and all 49 recorded physical frames. For the 385 mm cut,
its cuff is 170 mm round and ends over the open hand, which is 174 to 180 mm round at the thumb
and knuckles. With `--hands knuckle` it is refused at its start (`intersecting_start`, cloth
crossing cloth). The pictures under `sim/refused/` are the untangled start that was rejected, with
the crossing cloth marked yellow at the right cuff, and the second repair names `sleeve.R` as
stretched there (5.1 % of it, nearest its edge `under_f`). Shortening the sleeve, as above, is
the repair.

`--hands full` keeps the whole hand in the collider, so the collider and the displayed hand are
one surface. The 335 mm sleeve drapes with it as it does with `knuckle`. It does not rescue the
long sleeve: a 385 mm sleeve widened to a 207.7 mm cuff is refused at its start with it, because
the sleeve end lies across the open fingers and `ftx place` shows sleeve vertices inside the hand.

These earlier length limits apply to this synthetic body and placement. With `--hands full` it drapes up to 360 mm,
41 mm beyond the wrist landmark and short of the thumb's tip, and is refused at its start from
361 mm. With `--hands knuckle` it drapes up to 342 mm. `ftx place` reports the 350 to 360 mm
sleeves as crossing the displayed hand in its start preview, and they drape: that preview is not
untangled, so treat a crossing there as a reason to drape, not as a refusal. Tilting the wrap axis
toward the hand (`frame_rotation`) or widening its cylinder did not start the 385 mm sleeve, with
a 201.7 mm or a 230 mm cuff.

## Reproduce the 355 mm full-hand replay

Use a new `work` directory and point `model` to the pinned Anny 0.6.1 conversion. This cut has a
355 mm sleeve and a 201.7 mm cuff. The nominal 10° thumb-base rotations are authored in the source
joint frames. The fit checks still use the same reference measurements.

```sh
mkdir -p "$work"
jq -S '.cases[] | select(.id=="zouave_bolero-920") | .input.measurements' \
  tests/fixtures/oracle/draft/programs.json > "$work/measurements.json"
printf '%s\n' '{"sleeve_extra":35,"cuff_ease":59}' > "$work/style.json"
thumbs='{"left_rotation_vector_rad":[0.11641167,-0.010614,-0.12960467],"right_rotation_vector_rad":[0.11641167,0.010614,0.12960467]}'

ftx draft zouave_bolero --measurements "$work/measurements.json" --style "$work/style.json" --out "$work/cut"
ftx validate "$work/cut/pattern.json" --fit "$work/cut/fit_spec.json" --measurements "$work/measurements.json"
ftx drape "$work/cut/pattern.json" --fit "$work/cut/fit_spec.json" --measurements "$work/measurements.json" \
  --model "$model" --out "$work/sim" --hands full --arm-deg 35 --thumb-pose "$thumbs" \
  --spacing-mm 12 --self-contact-mm 2 --sew 12 --drape 36 --time-subdivision --res 840x620
ftx viewer "$work/sim" --check-contact --view front
ftx viewer "$work/sim" --pattern "$work/cut/pattern.json" --out "$work/bolero-full-hand-replay.html"
ftx export a4 "$work/cut/pattern.json" --out "$work/print"
ftx check "$work/print"
```

The full-display audit covers the accepted start, 12 sewn states and 36 gravity states. Open the
replay at the flat board, step through the seam join and turn the final garment to inspect both cuffs.
The paper pattern in `print/` uses the cut from the replay. Print at 100% and measure the calibration
square before cutting fabric. A sewn sample is needed to confirm fit.
