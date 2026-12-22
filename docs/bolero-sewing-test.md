# The two-bolero sewing test: organiser's page

Nothing FrankenTextiles computes shows that a garment fits. This test compares one of its predictions with two sewn
boleros on a dress form. It takes one afternoon of sewing and 1.5 m of ordinary cotton.

The two boleros come from the same measurements. One is the reference cut. The other has sleeves 40 mm shorter, which
`ftx` rejects before anything is cut (`Sleeve length over arm length: LOW`). The test asks whether the cuffs move as far
as the drape says they will. A difference between two cuts on one form is a fair question, because an error in the
fitted body affects both cuts alike. In simulation, changing the cloth's weight, stiffness or stretch moved the hems and
cuffs by at most 1.7 mm, so the cloth does not have to be characterized first.

Give the sewist [the sewing and measuring sheet](bolero-sewing-test-sheet.html) and the two PDFs. **Do not give them
this page**: it names the short pair.

## 1. Tape the dress form

Use a form with arms, for a child 80 to 112 cm tall. If the form has no head, enter the stature its maker gives for that
size. Take each other reading three times, to the nearest millimetre: chest, waist, hip, back neck to waist, neck base, across back, shoulder length, arm
length, upper arm, hand pass (the widest girth the cuff must pass over) and crotch height. `ftx measure catalogue` says
how to take each one. A form has no age, so use the age whose chart height matches it.

If you measure a person instead, keep every file below out of any repository. The usual wearer is a young child.

## 2. Make the two patterns

These are the commands with the readings of a synthetic 920 mm wearer. Replace every number with your own.

```bash
ftx measure init --label form --stature 92.0cm --age-months 30 --out tape.json
ftx measure add tape.json --name chest --value 54.0cm --value 53.8cm --value 54.2cm --sigma 5mm
# the same line for waist, hip, back_neck_to_waist, neck_base, across_back, shoulder_length,
# arm_length, upper_arm, hand_pass and crotch_height

echo '{"sleeve_extra": -25}' > short.json
ftx draft zouave_bolero --measurements tape.json --ws cut-1 --style short.json
ftx draft zouave_bolero --measurements tape.json --ws cut-2

for i in 1 2; do
  jq ".style = \"BOLERO_$i\"" cut-$i/rounds/000/pattern.json > bolero-$i.json
  ftx round cut-$i --pattern bolero-$i.json --export --sim
done
```

`BOLERO_1` is the short pair and `BOLERO_2` is the reference. Go on only if all of this is true:

- `BOLERO_2` reports `ROUND STATUS: CONVERGED`.
- `BOLERO_1` reports `NOT_CONVERGED`, and the only failure is the sleeve length, 25 mm low.
- Both report `SIM gating flags: none`, `exports: PASS` and `measurements: READY`.
- The fitted body misses the chest reading by no more than 5 mm. The round prints its largest misses.

## 3. Freeze the prediction before anyone cuts

```bash
jq -c '{settled, gating, hem_heights_mm}' cut-*/rounds/001/sim/sim_report.json
{ ftx --version; sha256sum tape.json bolero-*.json cut-*/rounds/001/sim/sim_report.json cut-*/rounds/001/exports/*.pdf; } > frozen.txt
```

Write the prediction into `frozen.txt` too. For each side, it is the cuff height of `BOLERO_1` minus that of `BOLERO_2`.
For the synthetic wearer above:

| Height (mm, from the drape's own zero) | BOLERO_1, short | BOLERO_2, reference | Predicted change |
|---|---|---|---|
| Left cuff | 34.0 | 0.7 | +33.3 |
| Right cuff | 34.6 | 0.7 | +33.9 |
| Back hem, left and right | 103.2, 103.8 | 103.2, 103.4 | 0.0, +0.4 |
| Front hem, left and right | 102.6, 103.6 | 102.3, 103.6 | +0.3, 0.0 |

The drape's zero is not the floor. Compare changes, never these heights with a tape reading.

Print page 1 and the tiles of `BOLERO_1_A4.pdf` and `BOLERO_2_A4.pdf` (or the `LETTER` files) at 100%.

## 4. Cut coupons from the same cloth

The leftover cloth can start the first real cotton record. Fill in the shop's details and print the checklist:

```bash
echo '{"material_id":"trial-cotton-1","name":"Plain-woven cotton for the bolero trial","form":"woven",
"lot_id":"LOT","supplier_id":"SHOP","test_date":"YYYY-MM-DD","strip_width_mm":50,"strip_gauge_mm":150}' > coupon.json
ftx-materials bench-kit coupon.json --out kit.json --svg kit.svg
```

## 5. Read the result

Take these from the filled sheet:

- **observed**: average the two cuffs in each row. Then take the mean of rows 1, 4 and 5 (`BOLERO_1`) minus the mean of
  rows 2, 3 and 6 (`BOLERO_2`).
- **predicted**: the mean of the two frozen cuff changes.
- **r**: the largest minus the smallest practice wrist reading. **t**: the sewing tolerance. The sewist writes both down
  before dressing the form.

Check these first. If any one is true there is **no result**, and nothing may be filled in or estimated:

- A cuff box is empty, or `r + t` is more than 10 mm.
- The underarm seams of the two boleros do not differ by 40 mm, within `t`. The pair was not sewn as cut, or the labels
  are swapped. Only the seam lengths can show a swap. Never swap the numbers because the answer looks better.

Otherwise the prediction **agrees** if `|observed - predicted|` is at most `2 + r + t` mm, and **disagrees** if it is
more. The 2 mm covers the cloth.

A rehearsal with invented readings, `r` = 3 and `t` = 3, so the limit is 8 mm around +33.6 mm:

| Rehearsed case | Seam difference | Observed | Result |
|---|---|---|---|
| Cuffs rise as predicted | 40 mm | +31.5 mm | Agrees, 2.1 mm off |
| The cuffs do not move | 40 mm | 0 mm | Disagrees, 33.6 mm off |
| Labels swapped while sewing | -40 mm | -31.5 mm | No result until the labels are checked against the seams |
| One cuff box left empty | 40 mm | none | No result |

Type the readings into the two-cut muslin worksheet in the browser workbench (`web/index.html`). It keeps the hem and
cuff heights, the change you saw and the difference from the prediction in one file.

## What the answer means

- **Agrees**: the drape predicted how one change to one garment hangs on one form in one cloth. It does not mean the
  bolero fits. For that, read the sewist's notes and look at the photos.
- **Disagrees**: keep the sheet and the frozen files, and open an issue with the numbers. A failed prediction is as
  useful as a good one. Do not change the limit afterwards.
