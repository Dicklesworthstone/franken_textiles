# Draft knitting from body measurements

`ftx knit measured` turns the four canonical girths `chest`, `neck_base`, `upper_arm` and
`wrist` into a complete three-branch pullover stitch graph. The existing branched drafter forms
the body and both sleeves, joins them at the underarm, and reduces the joined yoke to the neck.
The same graph then passes through the ordinary knitting compiler, VM and export gates.
Sleeve widening uses connected split increases: an established sleeve loop is
retained at the new edge and knitted on the following round. Only the initial cuff
and body courses cast on independent loops. One plain round after the cuff provides
the first split source, while the requested sleeve length and terminal width remain
unchanged. A sleeve that needs more than one new logical wale per edge and round
refuses with a request to lengthen its shaping interval or reduce its widening.
An explicit `"garment":"beanie"` selects a ribbed tubular hat from the canonical `head`
measurement. Omission selects the original pullover format; `"garment":"pullover"` is equivalent.
Both families retain original source documents and use the same native and portable entry points.

Choose either original measurement records or an explicitly accepted body-fit report with its
matching model. The accepted route uses `PreparedPatternBody`, so it reuses that exact shape
without fitting it again. Missing model girths refuse; supplied tapes do not replace missing
anatomy. No body model is required for the measurement-record route.

## Inputs and command

Keep original evidence in a `fabric-measurements/1` document. The command recomputes fusion from
`records`; it does not trust a saved `fused` cache or accept an unexplained flat map of values.
Supply a separate design file containing the machine, relaxed gauge, explicit prior policy and
all garment decisions. For example, this small **synthetic numerical example** describes the
input format, not a physically qualified garment:

```json
{
  "machine": "hand-knit",
  "use_priors": false,
  "gauge": {
    "wales_per_100mm": 20.0,
    "courses_per_100mm": 25.0,
    "needle_pitch_mm": 4.0,
    "yarn_tex": 180.0,
    "thickness_mm": 2.0,
    "relaxed_after_wash": true
  },
  "design": {
    "name": "synthetic-measured-pullover",
    "wearer_age_class": "adult",
    "chest_ease_mm": 21.0,
    "neck_ease_mm": 10.0,
    "upper_arm_ease_mm": 21.0,
    "wrist_ease_mm": -1.0,
    "yoke_depth_mm": 40.0,
    "body_length_below_arm_mm": 80.0,
    "sleeve_length_below_arm_mm": 60.0,
    "hem_rib_courses": 2,
    "collar_rib_courses": 2,
    "cuff_rib_courses": 2,
    "cam_setting": 13.0,
    "yarn_id": "synthetic-yarn",
    "body_carrier_id": "2",
    "left_sleeve_carrier_id": "1",
    "right_sleeve_carrier_id": "3",
    "has_hood_or_neck_drawstring": false
  }
}
```

```sh
ftx knit measured --input design.json --measurements measurements.json \
  --created 2026-11-28T12:00 --out round-001
```

To reuse an accepted fitted shape, add both `--body-fit accepted.json` and `--model model.ftxbody`.
Supplying only one refuses. The original report must be accepted and match the exact model bytes.
When a measurement document or accepted report supplies age, the explicit design class must
agree: younger than 36 months uses `infant_under3`, ages three through fourteen use
`child3_to14`, and older wearers use `adult`. A wearable garment cannot use
`calibration_swatch_only` exemptions.

Production machine profiles retain the ordinary measured-swatch requirement. Supply
`--qual qualification.json --material-sha256 HEX` when applicable. `--drape-receipt receipt.json`
passes an independently sealed report through the existing exact-document/material gate.
Machine conversion refusals remain visible in the result; no successful export authorizes
hardware execution.

## Which dimensions come from the body

| Finished dimension | Body input | Explicit design contribution |
|---|---|---|
| Chest circumference | `chest` | `chest_ease_mm` |
| Neck circumference | `neck_base` | `neck_ease_mm` |
| Upper sleeve circumference | `upper_arm` | `upper_arm_ease_mm` |
| Cuff circumference | `wrist` | `wrist_ease_mm` |
| Underarm-to-hem length | None | `body_length_below_arm_mm`, including hem rib |
| Plain underarm sleeve length | None | `sleeve_length_below_arm_mm`, with cuff rib added below |
| Underarm-to-neck yoke height | None | `yoke_depth_mm`, with collar rib added above |

Ease is signed and measured around the whole circumference. Negative ease remains explicit;
an impossible result refuses instead of being silently changed. The existing drafter rounds
circumferences to integer stitch multiples and lengths to integer courses. `body_draft.json`
reports every source value, stated ease, requested dimension, actual relaxed-gauge dimension
and signed residual. It also reports total cuff-inclusive sleeve length and collar-inclusive yoke
height. Sleeves are symmetric. Shoulder-to-wrist `arm_length` is not an underarm sleeve length,
so it is never substituted for the explicit garment length.

## Ribbed beanie with a shaped crown

Use the same command and source-measurement format, with `"garment":"beanie"` and this design
object. This is a **synthetic software example** for a 480 mm head record, not a physically
qualified yarn or hat:

```json
{
  "garment": "beanie",
  "machine": "hand-knit",
  "use_priors": false,
  "gauge": {
    "wales_per_100mm": 20.0,
    "courses_per_100mm": 25.0,
    "needle_pitch_mm": 4.0,
    "yarn_tex": 100.0,
    "thickness_mm": 1.0,
    "relaxed_after_wash": true
  },
  "design": {
    "name": "synthetic-ribbed-beanie",
    "wearer_age_class": "infant_under3",
    "head_ease_mm": -21.0,
    "body_height_mm": 101.0,
    "crown_depth_mm": 91.0,
    "brim_rib_courses": 8,
    "cam_setting": 7.0,
    "yarn_id": "synthetic-100tex",
    "carrier_id": "1"
  }
}
```

The requested relaxed head circumference is 459 mm. Nearest-four-stitch quantization gives
92 stitches and 460 mm, retaining a +1 mm residual. Twenty-five body rounds give 100 mm
(−1 mm); 23 crown rounds give 92 mm (+1 mm). Eight rib rounds are included within the body.
The head measurement does not determine either height, and no separate rib contraction or
folded-brim allowance is inferred from the single supplied gauge.

The crown decreases one loop at each edge of both logical sides, merging each removed loop
into its adjacent retained loop. Every live parent is consumed exactly once. A deterministic
integer schedule distributes four-decrease rounds among plain crown rounds until eight
stitches remain. The requested crown must contain at least `(initial_stitches − 8) / 4`
rounds; a shallower crown refuses instead of silently changing its depth or overloading a hook.
Both sides use half-gauge addresses, so the total initial stitch count cannot exceed the
selected machine's needle count. Course and stitch allocation are bounded before drafting.

**The crown still needs a permanent sewn seam.** The eight final stitches receive one linked
bind-off chain, leaving a small opening. Join the four bound stitches on its front edge to the
four on its back edge, then secure and weave in the final chain and seam ends. In this example
each edge is 20 mm at the stated gauge; the remaining circumference before sewing is 40 mm.
`body_draft.json` retains `crown_requires_sewing`, exact edge length and every course's stitch
count, zone and decrease count. `instructions.txt` includes this finishing step. The graph does
not represent a closed crown or authorize a machine to sew it. Cast-on, bind-off and seam take-up
are excluded from the reported formed body/crown heights.

The ordinary compiler and VM admit the graph on hand-knit, generic V-bed and Kniterate profiles,
with the same qualification, hook-stack, racking and infant rules as other garments. A sewn crown,
rib stretch, yarn consumption and real wearer fit still require independent physical checking.
Per-stitch yarn length remains the existing geometric estimate `2.6 × blocked_wale_pitch_mm`;
it is not a measured cam-to-yarn calibration.

## Output and evidence

The new output directory contains the ordinary `pattern.knit.json`, `program.k`, `cert.json`,
charts and instructions, plus `body_draft.json`, `measurements.fused.json` and the exact original
`input.source.json` and `measurements.source.json` bytes. Accepted-fit, qualification and drape
receipt source files are retained when supplied. Reusing an existing output directory refuses.

Body girths retain either `FUSED_MEASUREMENTS` or `MODEL_FIT` basis; authored lengths retain
`GARMENT_DESIGN`. Fused inputs also retain each used record's original provenance, uncertainty,
conflict flags and ordinary measurement readiness. Allowing priors does not make them measured
or ready. The accepted route retains its model/report identity and original tape-versus-model
comparisons, with `used_to_refit:false`; absent model uncertainty remains absent. The existing
bodice and closed-cuff sleeve readiness reports remain separate from knitting compilation.
The beanie uses the existing `hat_fez` head-measurement readiness report instead of requiring
unrelated torso or sleeve tapes; the readiness result does not certify a knitted hat's stretch.

Relaxed girths do not establish head or hand passage, stretch under load, physical knitting
quality or fit on a wearer. Those limits and the compiler's ordinary finishing requirements
remain in the exported artifacts; `fit_claimed`, `physical_knitting_validated` and
`hardware_execution_authorized` remain false.

## Portable and local browser use

The portable `ftx_wasm::knit_body::knit_body_json(request_json, model_bytes)` entry uses the same
body authority, drafter and export path. Request fields are `input_json`, `measurements_json`,
optional `body_fit_json`, `qualification_json`, `material_sha256`, `drape_receipt_json`, and
optional `created`. Each JSON document is passed as its original text string. Model bytes are
a separate byte slice, empty for measurements alone. The browser wrapper exposes the same
`knit_body_json` name and returns a structured success or refusal envelope.

Successful output follows the saved-knit export contract, including `pattern_json`, file hashes,
ZIP bytes as `archive_base64`, `archive_sha256`, `vm_report`, `cert`, machine conversion status,
`drafting` and `body_source`. This computation is local. The source strings and model bytes do
not require an upload.

### Guided browser designs

In Knit Workbench Section 4, choose **Body measurements → pullover, beanie or trousers** and
**Design controls**. Select the garment, machine and wearer age group; enter your relaxed gauge,
signed circumference ease, garment lengths, rib counts and separate branch carriers. The machine-pitch
button copies the exact profile pitch without rounding. Yarn density and thickness may remain unknown.
The wash/relaxation and chart-prior choices are separate explicit declarations.

Each garment keeps its inactive controls when you switch families. Existing design JSON remains a
separate source mode and is passed unchanged, as are measurements, accepted reports and qualifications.
An edit invalidates pending or displayed export results before they can be reused. The accepted-report
and model pair remains mandatory when using model-derived girths.

**Prepare Design JSON Download** saves the exact authored input for `ftx knit measured --input`;
this action alone performs no native drafting or qualification. A successful measured export also offers
its exact design beside the complete ZIP. Use the existing native reports to inspect stitch/course
rounding, source readiness and finishing requirements. This authoring route adds no physical gauge,
measurement, qualification or wearer-fit evidence.
