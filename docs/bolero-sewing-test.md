# The two-bolero sewing test: organiser's page

Nothing FrankenTextiles computes shows that a garment fits. This test compares one of its predictions with two sewn
boleros on a dress form. It takes one afternoon of sewing and 1.5 m of ordinary cotton.

The two boleros come from the same measurements. One is the reference cut, whose sleeves are 15 mm longer than the arm.
The other's sleeves are 40 mm shorter than that, 25 mm short of the arm, and `ftx` rejects it before anything is cut
(`Sleeve length over arm length: LOW`). The test asks whether the cuffs move as far as the drape says they will. A
difference between two cuts on one form is a fair question, because an error in the fitted body affects both cuts alike.
In simulation, changing the cloth's weight, stiffness or stretch moved the hems and cuffs by at most 1.7 mm, so the cloth
does not have to be characterized first.

**Do not show this page to the sewist**: it names the short pair. Section 4 lists what to hand over.

You need a terminal (Terminal on a Mac, any Linux shell, Git Bash on Windows), [`jq`](https://jqlang.org/download/), and
`ftx` 0.1.1 or later with the body model. The README's
[install section](../README.md#install) has both commands; `ftx --version` shows what you have.

## 1. Tape the dress form

Use a form for a child 80 to 112 cm tall, with arms that straighten and swing 35° out from the body. If the form has no
head, enter the stature its maker gives for that size. If it has no legs, leave out the `crotch_height` line. Take each of
the other readings in section 2 three times, to the nearest millimetre. `ftx measure catalogue` says how. Hand pass is the
widest girth the cuff must pass over. A form has no age, so use the age whose chart height matches it.

If you measure a person instead, keep every file below out of any repository. The usual wearer is a young child.

## 2. Make the two patterns

Work in a new, empty folder. These are the readings of a synthetic 920 mm wearer. Change only the stature, the age and the
`--value` numbers. Keep `--sigma 5mm`, which says how far a tape reading can be off, and `-25`, which makes the short pair.

```bash
ftx measure init --label form --stature 92.0cm --age-months 30 --out tape.json
ftx measure add tape.json --sigma 5mm --name chest              --value 54.0cm --value 53.8cm --value 54.2cm
ftx measure add tape.json --sigma 5mm --name waist              --value 53.0cm --value 52.8cm --value 53.2cm
ftx measure add tape.json --sigma 5mm --name hip                --value 58.0cm --value 57.9cm --value 58.1cm
ftx measure add tape.json --sigma 5mm --name back_neck_to_waist --value 22.5cm --value 22.4cm --value 22.6cm
ftx measure add tape.json --sigma 5mm --name neck_base          --value 25.1cm --value 25.0cm --value 25.2cm
ftx measure add tape.json --sigma 5mm --name across_back        --value 22.6cm --value 22.5cm --value 22.7cm
ftx measure add tape.json --sigma 5mm --name shoulder_length    --value 8.0cm  --value 8.0cm  --value 8.1cm
ftx measure add tape.json --sigma 5mm --name arm_length         --value 32.0cm --value 31.9cm --value 32.1cm
ftx measure add tape.json --sigma 5mm --name upper_arm          --value 15.7cm --value 15.6cm --value 15.8cm
ftx measure add tape.json --sigma 5mm --name hand_pass          --value 14.3cm --value 14.2cm --value 14.4cm
ftx measure add tape.json --sigma 5mm --name crotch_height      --value 37.3cm --value 37.2cm --value 37.4cm

echo '{"sleeve_extra": -25}' > short.json
ftx draft zouave_bolero --measurements tape.json --ws cut-1 --style short.json
ftx draft zouave_bolero --measurements tape.json --ws cut-2

jq '.style = "BOLERO_1"' cut-1/rounds/000/pattern.json > bolero-1.json
jq '.style = "BOLERO_2"' cut-2/rounds/000/pattern.json > bolero-2.json
ftx round cut-1 --pattern bolero-1.json --export --sim
ftx round cut-2 --pattern bolero-2.json --export --sim
```

`BOLERO_1` is the short pair and `BOLERO_2` is the reference. Go on only if all of this is true:

| Look for | Round of `cut-1` | Round of `cut-2` |
|---|---|---|
| `ROUND STATUS:` | `NOT_CONVERGED` | `CONVERGED` |
| Anything marked `LOW` or `HIGH` | only `Sleeve length over arm length: LOW (residual -25.0)` | nothing |
| `SIM gating flags:` | `none` | `none` |
| Also on the `ROUND STATUS` line | `exports: PASS` and `measurements: READY` | the same |
| In the long line starting `body:`, the bracket after `chest` | between -5 and +5 | the same |

That bracket is how far the fitted body missed your chest reading, in mm. Other misses, such as `SIM body: across back
is 5.2 mm over its target`, and lines marked `advisory` do not stop the test: they affect both cuts alike.

**If a check fails or you retake any reading, start again in another new folder.** `ftx` keeps old readings and old rounds,
so repeating a command in the same folder mixes them with the new ones.

## 3. Freeze the prediction before anyone cuts

```bash
jq -c '{settled, gating, hem_heights_mm}' cut-*/rounds/001/sim/sim_report.json
{ ftx --version; sha256sum tape.json bolero-*.json cut-*/rounds/001/sim/sim_report.json cut-*/rounds/001/exports/*.pdf; } > frozen.txt
```

On a Mac without `sha256sum`, write `shasum -a 256` instead. Then type the date and the prediction into `frozen.txt`. For
each side, the prediction is the cuff height of `BOLERO_1` minus that of `BOLERO_2`. For the synthetic wearer above:

| Height (mm, from the drape's own zero) | BOLERO_1, short | BOLERO_2, reference | Predicted change |
|---|---|---|---|
| Left cuff | 34.0 | 0.7 | +33.3 |
| Right cuff | 34.6 | 0.7 | +33.9 |
| Back hem, left and right | 103.2, 103.8 | 103.2, 103.4 | 0.0, +0.4 |
| Front hem, left and right | 102.6, 103.6 | 102.3, 103.6 | +0.3, 0.0 |

The drape's zero is not the floor, and a cuff can hang below it and read negative. Compare changes, never these heights with
a tape reading.

## 4. Hand over

Give the sewist these and nothing else. The sewist prints them, so that the printer check on the sheet means something.

- [The sewing and measuring sheet](bolero-sewing-test-sheet.html).
- `cut-1/rounds/001/exports/BOLERO_1_A4.pdf` and `cut-2/rounds/001/exports/BOLERO_2_A4.pdf`, or the two `LETTER` files.
- The taped dress form, with its arms.

The sheet asks for a piece of the leftover cloth. It can start the first real cotton record. When it comes back, put the
shop's details and the date in place of the capitals and print the checklist:

```bash
echo '{"material_id":"trial-cotton-1","name":"Plain-woven cotton for the bolero trial","form":"woven",
"lot_id":"LOT","supplier_id":"SHOP","test_date":"YYYY-MM-DD","strip_width_mm":50,"strip_gauge_mm":150}' > coupon.json
ftx-materials bench-kit coupon.json --out kit.json --svg kit.svg
```

Cut two strips in each of the checklist's three directions, one to measure and one to set aside as `CHECK`.

## 5. Read the result

Take these from the filled sheet:

- **observed**: average the two cuffs in each row. Then take the mean of rows 1, 4 and 5 (`BOLERO_1`) minus the mean of
  rows 2, 3 and 6 (`BOLERO_2`).
- **predicted**: the mean of the two frozen cuff changes.
- **r**: the largest minus the smallest practice wrist reading, from the last practice. **t**: the sewing tolerance. The
  sewist writes both down before dressing the form.
- **seam difference**: average the left and right underarm seams of each bolero. Then take `BOLERO_2` minus `BOLERO_1`.
  Sewn as cut, it is +40 mm.

Check these first. If any one is true there is **no result**, and nothing may be filled in or estimated:

- A cuff box is empty, or `r + t` is more than 10 mm.
- The three rows of one bolero disagree: with the two cuffs of each row averaged, its largest and smallest differ by more
  than 10 mm.
- The seam difference is not +40 mm, within `2 + t` mm. Near -40 mm, the labels are swapped. Only the seams can show that.
  Never swap the numbers because the answer looks better.

Otherwise the prediction **agrees** if `|observed - predicted|` is at most `2 + r + t` mm, and **disagrees** if it is
more. The 2 mm covers the cloth.

A rehearsal with invented readings, `r` = 3 and `t` = 3, so the limit is 8 mm around +33.6 mm:

| Rehearsed case | Seam difference | Observed | Result |
|---|---|---|---|
| Cuffs rise as predicted | +40 mm | +31.5 mm | Agrees, 2.1 mm off |
| The cuffs do not move | +40 mm | 0 mm | Disagrees, 33.6 mm off |
| Labels swapped while sewing | -40 mm | -31.5 mm | No result. Correct the labels, then measure all six rows again on a new sheet |
| One cuff box left empty | +40 mm | none | No result |
| One bolero's three rows are 431, 479 and 453 mm | +40 mm | +33.5 mm | No result: they are 48 mm apart, so the close average is luck |

The hem boxes do not decide the result. Compare each hem's change with its frozen change in the same way, within
`2 + r + t` mm, and write that beside the result.

## What the answer means

- **Agrees**: the drape predicted how one change to one garment hangs on one form in one cloth. It does not mean the
  bolero fits. For that, read the sewist's notes and look at the photos.
- **Disagrees**: keep the sheet and the frozen files, and open an issue with the numbers. A failed prediction is as
  useful as a good one. Do not change the limit afterwards.
