// Execute the actual compiled browser WASM and production web/knit-worker.js under Node.
// Build web/pkg first (./tools/build_web.sh), then:
//   node --experimental-vm-modules tools/check_knit_wasm.cjs
// Optional: set FTX_WASM_PKG to point to an alternate wasm-bindgen --target web directory.
// This verifies live compiled WASM exports, worker wiring, lossless cross-section handoffs,
// structured refusals, and Four-Claims honesty flags (not browser DOM layout or physical fit).
const assert = require('node:assert/strict');
const {createHash} = require('node:crypto');
const fs = require('node:fs');
const path = require('node:path');
const {pathToFileURL} = require('node:url');
const vm = require('node:vm');
const zlib = require('node:zlib');

const root = path.resolve(__dirname, '..');
const sha256 = (value) => createHash('sha256').update(value).digest('hex');

(async () => {
  const pkg = process.env.FTX_WASM_PKG ? path.resolve(process.env.FTX_WASM_PKG) : path.join(root, 'web/pkg');
  const wasmPath = path.join(pkg, 'ftx_wasm_bg.wasm');
  const jsPath = path.join(pkg, 'ftx_wasm.js');
  assert(fs.existsSync(wasmPath) && fs.existsSync(jsPath), `Rebuild web/pkg: missing ${wasmPath} or ${jsPath}`);

  const wasmBytes = fs.readFileSync(wasmPath);
  const wasmGzipBytes = zlib.gzipSync(wasmBytes, {level: 6}).length;

  const ftx = await import(pathToFileURL(jsPath).href);
  ftx.initSync({module: wasmBytes});

  const requiredExports = [
    'wasm_interface_stamp',
    'knit_swatch_json',
    'knit_panel_preview_json',
    'knit_inspect_json',
    'knit_export_json',
    'knit_shape_json',
    'knit_outline_json',
    'knit_body_json',
    'knit_surface_json',
    'knit_drape_json',
    'knit_pullover_json',
    'knit_shell_json',
    'knit_anny_shell_json',
    'dye_optimize_json',
    'dye_export_json',
    'dye_swatch_json',
  ];
  for (const name of requiredExports) {
    assert.equal(typeof ftx[name], 'function', `Rebuild web/pkg: missing WASM export ${name}`);
  }

  // Evaluate the real production web/knit-worker.js linked against the compiled WASM module.
  const posted = [];
  const context = vm.createContext({
    Uint8Array,
    TextEncoder,
    WebAssembly,
    JSON,
    Error,
    URL,
    Promise,
    self: {},
    postMessage: (msg) => posted.push(msg),
  });
  const exportNames = [...new Set(['default', ...Object.keys(ftx)])];
  const synthetic = new vm.SyntheticModule(exportNames, function () {
    // initSync already initialized the compiled WASM module; default init resolves cleanly.
    this.setExport('default', async () => ftx);
    for (const [name, value] of Object.entries(ftx)) {
      if (name !== 'default') this.setExport(name, value);
    }
  }, {context});
  const workerSource = fs.readFileSync(path.join(root, 'web/knit-worker.js'), 'utf8');
  const workerModule = new vm.SourceTextModule(workerSource, {
    context,
    initializeImportMeta: (meta) => {
      meta.url = 'https://local.invalid/knit-worker.js';
    },
  });
  await workerModule.link(() => synthetic);
  await workerModule.evaluate();
  // Drain microtask queue for worker boot ready message.
  await new Promise((resolve) => setImmediate(resolve));

  assert.equal(posted.length, 1, `Expected single worker boot message, got ${JSON.stringify(posted)}`);
  assert.equal(posted[0].type, 'ready', `Worker boot failed (stamp/export mismatch?): ${JSON.stringify(posted[0])}`);

  let seq = 0;
  const send = async (msg) => {
    const request = ++seq;
    const before = posted.length;
    await context.self.onmessage({data: {...msg, request}});
    assert.equal(posted.length, before + 1, `Expected one reply for ${msg.type}`);
    const reply = posted.at(-1);
    assert.equal(reply.request, request);
    return reply;
  };
  const sendOk = async (msg) => {
    const reply = await send(msg);
    assert.equal(reply.type, 'result', `${msg.type} failed: ${JSON.stringify(reply)}`);
    return reply.result;
  };
  const sendRefusal = async (msg) => {
    const reply = await send(msg);
    assert.equal(reply.type, 'refusal', `Expected refusal for ${msg.type}, got ${JSON.stringify(reply)}`);
    assert.equal(typeof reply.code, 'string');
    assert.equal(typeof reply.message, 'string');
    return reply;
  };
  const unpackZip = (b64, label, expectedFiles) => {
    const buf = Buffer.from(b64, 'base64');
    assert(buf.length >= 22 && buf[0] === 0x50 && buf[1] === 0x4b && buf[2] === 0x03 && buf[3] === 0x04,
      `${label}: invalid ZIP archive header`);
    // Parse standard local file headers (method 0 stored or method 8 deflate) and verify SHA-256 manifest.
    const entries = new Map();
    let off = 0;
    while (off + 30 <= buf.length && buf.readUInt32LE(off) === 0x04034b50) {
      const method = buf.readUInt16LE(off + 8);
      const compLen = buf.readUInt32LE(off + 18);
      const nameLen = buf.readUInt16LE(off + 26);
      const extraLen = buf.readUInt16LE(off + 28);
      const nameStart = off + 30;
      const name = buf.subarray(nameStart, nameStart + nameLen).toString('utf8');
      const dataStart = nameStart + nameLen + extraLen;
      const rawData = buf.subarray(dataStart, dataStart + compLen);
      const data = method === 0 ? rawData : method === 8 ? zlib.inflateRawSync(rawData) : null;
      assert(data !== null, `${label}/${name}: unsupported ZIP compression method ${method}`);
      entries.set(name, data);
      off = dataStart + compLen;
    }
    if (Array.isArray(expectedFiles)) {
      assert.equal(entries.size, expectedFiles.length, `${label}: ZIP entry count mismatch`);
      for (const file of expectedFiles) {
        const data = entries.get(file.name);
        assert(data, `${label}: missing ZIP entry ${file.name}`);
        assert.equal(data.length, file.bytes, `${label}/${file.name}: byte length mismatch`);
        assert.equal(sha256(data), file.sha256, `${label}/${file.name}: SHA-256 mismatch`);
      }
    }
    return entries;
  };

  // The outline worker returns the exact graph that its row-by-row comparison describes.
  const outlineRequest = {
    machine: 'hand-knit',
    gauge: {wales_per_100mm: 20, courses_per_100mm: 25, needle_pitch_mm: 4, relaxed_after_wash: true},
    panel: {
      name: 'square', wearer_age_class: 'adult', outline_mm: [[0, 0], [40, 0], [40, 40], [0, 40]],
      rib_hem_courses: 0, cam_setting: 7, yarn_id: 'merino-200tex', carrier_id: '1',
    },
  };
  const outline = await sendOk({type: 'outline', payload: outlineRequest});
  assert.equal(outline.fidelity.formed_courses, 10);
  assert.equal(outline.fidelity.max_wales, 8);
  assert.equal(outline.fidelity.area_overlap, 1);
  assert.equal(outline.fidelity.max_edge_error_mm, 0);
  assert.equal(outline.stitch_count, JSON.parse(outline.pattern_json).stitches.length);
  assert.equal(outline.fit_claimed, false);
  assert.equal(outline.hardware_execution_authorized, false);
  const crossed = {...outlineRequest.panel, outline_mm: [[0, 0], [40, 40], [40, 0], [0, 40]]};
  await sendRefusal({type: 'outline', payload: {...outlineRequest, panel: crossed}});

  // Curved Bezier SVG path outline (exact Section 2b curved_scoop_bodice_svg preset) flattens and drafts cleanly.
  const curvedSvgPath = 'M -110 0 L 110 0 Q 102 -75 116 -145 C 102 -156 94 -174 94 -240 L 45 -240 Q 32 -192 0 -192 Q -32 -192 -45 -240 L -94 -240 C -94 -174 -102 -156 -116 -145 Q -102 -75 -110 0 Z';
  const curvedPanel = {
    name: 'curved_scoop_bodice_svg',
    wearer_age_class: 'child3_to14',
    rib_hem_courses: 0,
    cam_setting: 7,
    yarn_id: 'merino-200tex',
    carrier_id: '1',
  };
  const curvedOutline = await sendOk({
    type: 'outline',
    payload: {
      machine: 'kniterate-7e',
      gauge: {wales_per_100mm: 22, courses_per_100mm: 30, needle_pitch_mm: 25.4 / 7, relaxed_after_wash: false},
      panel: curvedPanel,
      svg_path: curvedSvgPath,
    },
  });
  assert.equal(curvedOutline.svg_flattening_max_error_mm, 0.1);
  assert(Array.isArray(curvedOutline.flattened_outline_mm) && curvedOutline.flattened_outline_mm.length > 10,
    'curved SVG path must return flattened_outline_mm vertices');
  assert(curvedOutline.fidelity.formed_courses > 40);
  assert.equal(curvedOutline.fit_claimed, false);
  assert.equal(curvedOutline.hardware_execution_authorized, false);
  await sendRefusal({
    type: 'outline',
    payload: {
      machine: 'kniterate-7e',
      gauge: {wales_per_100mm: 22, courses_per_100mm: 30, needle_pitch_mm: 25.4 / 7, relaxed_after_wash: false},
      panel: {...curvedPanel, outline_mm: [[0, 0], [40, 0], [40, 40], [0, 40]]},
      svg_path: curvedSvgPath,
    },
  });

  // 1. Swatch (Kniterate 7E) -> exact KCode read-back verification + replay into knit_export_json.
  const kniterateSwatch = await sendOk({
    type: 'swatch',
    payload: {
      machine: 'kniterate-7e',
      yarn_id: 'merino-200tex',
      needles: 16,
      courses_per_zone: 6,
      cam_settings: [5.0, 7.0],
    },
  });
  assert.equal(kniterateSwatch.machine_executable, false);
  assert.equal(kniterateSwatch.cert.hardware_execution_authorized, false);
  assert.equal(kniterateSwatch.cert.physical_knitting_validated, false);
  assert(kniterateSwatch.kc_text.startsWith('HOME\nRACK:0\n'));
  assert.equal(kniterateSwatch.kcode_verification.schema, 'ftx-kniterate-readback/1');
  assert.equal(kniterateSwatch.kcode_verification.hardware_execution_authorized, false);
  assert.equal(kniterateSwatch.kcode_verification.program_sha256, kniterateSwatch.knitout_sha256);
  assert.equal(kniterateSwatch.kcode_verification.kc_sha256, kniterateSwatch.kc_sha256);
  assert.equal(kniterateSwatch.kcode_verification.takedown.physical_takedown_calibrated, false);
  assert(kniterateSwatch.chart_svg.includes('<svg') && kniterateSwatch.chart_svg.includes('xmlns="http://www.w3.org/2000/svg"'),
    'swatch chart_svg must declare W3C SVG namespace');
  assert.equal(typeof kniterateSwatch.pattern_json, 'string');

  // Inspect the original saved source through both the worker and compiled binding.
  const inspectSource = kniterateSwatch.pattern_json;
  const inspectDoc = JSON.parse(inspectSource);
  const inspectPayload = {
    pattern_json: inspectSource,
    options: {
      machines: ['kniterate-7e', 'hand-knit', 'brother-kh930-ayab'],
      skein_length_m: 100,
      waste_factor_pct: 10,
      actual_gauge: {
        ...inspectDoc.gauge,
        wales_per_100mm: inspectDoc.gauge.wales_per_100mm * 1.25,
        courses_per_100mm: inspectDoc.gauge.courses_per_100mm * 0.8,
        relaxed_after_wash: true,
      },
    },
  };
  const inspection = await sendOk({type: 'inspect', payload: inspectPayload});
  const directInspection = JSON.parse(ftx.knit_inspect_json(JSON.stringify(inspectPayload)));
  assert.equal(directInspection.ok, true);
  assert.deepEqual(inspection, directInspection.result);
  assert.equal(inspection.report.schema, 'ftx-knit-inspect/1');
  assert.equal(inspection.report.pattern_sha256, kniterateSwatch.pattern_sha256);
  assert.equal(inspectPayload.pattern_json, inspectSource);
  assert.equal(kniterateSwatch.pattern_json, inspectSource);
  assert.equal(inspection.report.machine_compatibility.length, 3);
  assert.equal(inspection.report.machine_compatibility[0].hardware_compatible, true);
  assert.equal(inspection.report.machine_compatibility[0].estimated_time.software_estimate_only, true);
  assert.equal(inspection.report.machine_compatibility[1].hardware_compatible, true);
  assert.equal(inspection.report.machine_compatibility[1].estimated_time, undefined);
  assert(
    inspection.report.machine_compatibility[1].advisories.some((a) => a.includes('hand knitting: knit and wash a swatch')),
    'hand-knit row must state the stitch/row gauge to swatch to',
  );
  assert.equal(inspection.report.machine_compatibility[2].hardware_compatible, false);
  assert.equal(inspection.report.machine_compatibility[2].estimated_time, undefined);
  assert(Math.abs(inspection.report.gauge_drift.width_delta_pct + 20) < 1e-9);
  assert(Math.abs(inspection.report.gauge_drift.height_delta_pct - 25) < 1e-9);
  assert.equal(inspection.report.yarn_bom.total_weight_g, undefined, 'Unknown yarn tex must not produce a mass estimate');
  assert.equal(typeof inspection.text, 'string');
  for (const flag of ['hardware_execution_authorized', 'physical_knitting_validated', 'fit_claimed']) {
    assert.equal(inspection[flag], false, `inspect.${flag}`);
    assert.equal(inspection.report[flag], false, `inspect.report.${flag}`);
  }
  for (const [payload, expected] of [
    [{pattern_json: '{broken'}, 'invalid_document'],
    [{pattern_json: inspectSource, qualification_json: '{broken'}, 'invalid_document'],
    [{pattern_json: inspectSource, options: {machines: ['unknown-machine']}}, 'invalid_document'],
    [{pattern_json: inspectSource, options: {skein_length_m: 0}}, 'out_of_range'],
  ]) {
    const refused = await sendRefusal({type: 'inspect', payload});
    assert.equal(refused.code, expected);
  }

  // 2. Swatch (Brother KH-930 AYAB) -> PNG + manual checklist + instructions + schedule.
  const ayabSwatch = await sendOk({
    type: 'swatch',
    payload: {
      machine: 'brother-kh930-ayab',
      yarn_id: 'cotton-150tex',
      needles: 12,
      courses_per_zone: 6,
      cam_settings: [6.0],
    },
  });
  assert.equal(ayabSwatch.machine_executable, false);
  assert.equal(ayabSwatch.ayab_checklist.automated_needle_selection, false);
  const pngBytes = Buffer.from(ayabSwatch.ayab_png_base64, 'base64');
  assert.deepEqual([...pngBytes.subarray(0, 4)], [0x89, 0x50, 0x4e, 0x47], 'AYAB PNG header');
  assert(ayabSwatch.ayab_instructions_text.length > 0 && ayabSwatch.ayab_schedule_csv.length > 0);

  // 3. Shaped panel preview (neckline + shoulder short rows + connected split increases).
  const panel = await sendOk({
    type: 'panel',
    payload: {
      machine: 'kniterate-7e',
      gauge: {
        wales_per_100mm: 22.0,
        courses_per_100mm: 30.0,
        needle_pitch_mm: 25.4 / 7.0,
        yarn_tex: 200.0,
        relaxed_after_wash: false,
      },
      shoulder_short_row_pairs: 2,
      connected_increases: true,
      panel: {
        name: 'wasm_panel_check',
        wearer_age_class: 'adult',
        hem_width_mm: 220,
        chest_width_mm: 260,
        length_mm: 280,
        armhole_depth_mm: 85,
        armhole_inset_total_mm: 30,
        neck_width_mm: 90,
        neck_depth_mm: 35,
        rib_hem_courses: 4,
        cam_setting: 7.0,
        yarn_id: 'merino-200tex',
        carrier_id: '1',
        has_hood_or_neck_drawstring: false,
      },
    },
  });
  assert.equal(panel.fit_claimed, false);
  assert.equal(panel.svg_checks_passed, true);
  assert.equal(panel.metadata.neckline_construction, 'held_center_tuck_anchored_shoulders');
  assert.equal(panel.metadata.increase_construction, 'connected_split_increases');
  assert(panel.chart_svg.includes('<svg') && panel.chart_svg.includes('xmlns="http://www.w3.org/2000/svg"'),
    'panel chart_svg must declare W3C SVG namespace');

  // 3b. Section 2 panel texture_zone forwards explicit course bounds and refuses orphan texture_zone.
  const zonedPanel = await sendOk({
    type: 'panel',
    payload: {
      machine: 'kniterate-7e',
      gauge: {
        wales_per_100mm: 22.0,
        courses_per_100mm: 30.0,
        needle_pitch_mm: 25.4 / 7.0,
        yarn_tex: 200.0,
        relaxed_after_wash: false,
      },
      texture: {
        kind: 'horizontal_stripes',
        secondary_carrier: '3',
        secondary_yarn_id: 'merino-contrast',
        primary_courses: 2,
        secondary_courses: 2,
      },
      texture_zone: { start_course: 7, end_course: 24 },
      panel: {
        name: 'wasm_panel_zoned_check',
        wearer_age_class: 'adult',
        hem_width_mm: 180,
        chest_width_mm: 180,
        length_mm: 160,
        armhole_depth_mm: 55,
        armhole_inset_total_mm: 18,
        neck_width_mm: 0,
        neck_depth_mm: 0,
        rib_hem_courses: 4,
        cam_setting: 7.0,
        yarn_id: 'merino-200tex',
        carrier_id: '1',
        has_hood_or_neck_drawstring: false,
      },
    },
  });
  assert(zonedPanel.texture_report && zonedPanel.texture_report.modified_stitches > 0,
    'zoned horizontal_stripes panel must return a populated texture_report');
  const orphanZoneRefusal = await sendRefusal({
    type: 'panel',
    payload: {
      machine: 'kniterate-7e',
      gauge: {
        wales_per_100mm: 22.0,
        courses_per_100mm: 30.0,
        needle_pitch_mm: 25.4 / 7.0,
        yarn_tex: 200.0,
        relaxed_after_wash: false,
      },
      texture_zone: { start_course: 7, end_course: 24 },
      panel: {
        name: 'wasm_panel_orphan_zone',
        wearer_age_class: 'adult',
        hem_width_mm: 180,
        chest_width_mm: 180,
        length_mm: 160,
        armhole_depth_mm: 55,
        armhole_inset_total_mm: 18,
        neck_width_mm: 0,
        neck_depth_mm: 0,
        rib_hem_courses: 4,
        cam_setting: 7.0,
        yarn_id: 'merino-200tex',
        carrier_id: '1',
        has_hood_or_neck_drawstring: false,
      },
    },
  });
  assert.equal(orphanZoneRefusal.code, 'invalid_document');
  assert(orphanZoneRefusal.message.includes('texture_zone requires a texture'));

  // 3c. Live inspect catches Brother AYAB tuck blocker and Kniterate fractional cam KCode advisory,
  //     and live knit_surface_json classifies hand-knit garter purls (kind=1) and plated carriers (contrast=1).
  const wafflePanel = await sendOk({
    type: 'panel',
    payload: {
      machine: 'brother-kh930-ayab',
      gauge: {
        wales_per_100mm: 22.0,
        courses_per_100mm: 30.0,
        needle_pitch_mm: 4.5,
        yarn_tex: 200.0,
        relaxed_after_wash: false,
      },
      texture: { kind: 'waffle_tuck' },
      panel: {
        name: 'wasm_waffle_ayab_check',
        wearer_age_class: 'adult',
        hem_width_mm: 120,
        chest_width_mm: 120,
        length_mm: 120,
        armhole_depth_mm: 0,
        armhole_inset_total_mm: 0,
        neck_width_mm: 0,
        neck_depth_mm: 0,
        rib_hem_courses: 0,
        cam_setting: 6.0,
        yarn_id: 'merino-200tex',
        carrier_id: 'A',
        has_hood_or_neck_drawstring: false,
      },
    },
  });
  const waffleInspect = await sendOk({
    type: 'inspect',
    payload: {
      pattern_json: wafflePanel.pattern_json,
      options: { machines: ['brother-kh930-ayab'] },
    },
  });
  assert.equal(waffleInspect.report.machine_compatibility[0].hardware_compatible, false);
  assert(
    waffleInspect.report.machine_compatibility[0].blockers.some((b) => b.includes('Brother AYAB') && b.includes('tuck')),
    `expected Brother AYAB tuck blocker, got ${JSON.stringify(waffleInspect.report.machine_compatibility[0].blockers)}`,
  );

  const fracSwatch = await sendOk({
    type: 'swatch',
    payload: {
      machine: 'kniterate-7e',
      yarn_id: 'merino-200tex',
      needles: 8,
      courses_per_zone: 4,
      cam_settings: [7.5],
    },
  });
  const fracInspect = await sendOk({
    type: 'inspect',
    payload: {
      pattern_json: fracSwatch.pattern_json,
      options: { machines: ['kniterate-7e'] },
    },
  });
  assert.equal(fracInspect.report.machine_compatibility[0].hardware_compatible, true);
  assert(
    fracInspect.report.machine_compatibility[0].advisories.some((a) => a.includes('fractional cam settings')),
    `expected Kniterate fractional cam advisory, got ${JSON.stringify(fracInspect.report.machine_compatibility[0].advisories)}`,
  );

  const handGarter = await sendOk({
    type: 'panel',
    payload: {
      machine: 'hand-knit',
      gauge: {
        wales_per_100mm: 20.0,
        courses_per_100mm: 25.0,
        needle_pitch_mm: 4.0,
        yarn_tex: 200.0,
        relaxed_after_wash: true,
      },
      texture: { kind: 'garter' },
      panel: {
        name: 'wasm_hand_garter_plated',
        wearer_age_class: 'adult',
        hem_width_mm: 120,
        chest_width_mm: 120,
        length_mm: 120,
        armhole_depth_mm: 0,
        armhole_inset_total_mm: 0,
        neck_width_mm: 0,
        neck_depth_mm: 0,
        rib_hem_courses: 0,
        cam_setting: 7.0,
        yarn_id: 'merino-200tex',
        carrier_id: '1',
        has_hood_or_neck_drawstring: false,
      },
    },
  });
  const garterDoc = JSON.parse(handGarter.pattern_json);
  const platedTarget = garterDoc.stitches.find((s) => s.kind === 'knit');
  assert(platedTarget, 'hand-knit garter panel must contain knit stitches');
  platedTarget.carrier_ids = ['1', '2'];
  const garterSurface = await sendOk({
    type: 'surface',
    payload: { pattern_json: JSON.stringify(garterDoc) },
  });
  assert(garterSurface.kinds.includes(1) && garterSurface.kinds.includes(0),
    'hand-knit garter surface must emit both purl (1) and knit (0) vertex kinds');
  const platedIdx = garterSurface.stitch_ids.indexOf(platedTarget.id);
  assert(platedIdx >= 0 && garterSurface.contrast[platedIdx] === 1,
    'plated multi-carrier stitch must emit contrast=1 in knit_surface_json');

  // 4. Four-piece seamed pullover (hand-knit).
  const pullover = await sendOk({
    type: 'pullover',
    payload: {
      machine: 'hand-knit',
      spec: {
        name: 'wasm_pullover_check',
        wearer_age_class: 'child3_to14',
        chest_girth_mm: 560,
        hem_girth_mm: 520,
        body_length_mm: 320,
        armhole_depth_mm: 120,
        sleeve_length_mm: 240,
        cuff_girth_mm: 150,
        neck_width_mm: 120,
        front_neck_depth_mm: 0.0,
        back_neck_depth_mm: 0.0,
        body_rib_courses: 0,
        cuff_rib_courses: 0,
        cam_setting: 7.0,
        yarn_id: 'merino-200tex',
        carrier_id: '1',
        max_seam_length_mismatch_mm: 6.0,
        has_hood_or_neck_drawstring: false,
      },
      gauge: {
        wales_per_100mm: 20.0,
        courses_per_100mm: 25.0,
        needle_pitch_mm: 4.0,
        yarn_tex: 180.0,
        thickness_mm: 2.0,
        relaxed_after_wash: true,
      },
    },
  });
  for (const flag of ['machine_executable', 'hardware_execution_authorized', 'physical_knitting_validated', 'fit_claimed']) {
    assert.equal(pullover[flag], false, `pullover.${flag}`);
  }
  unpackZip(pullover.archive_base64, 'pullover', pullover.files);
  assert.equal(Object.keys(pullover.pieces).length, 4);
  assert(pullover.seam_count > 0);

  // 5. Saved pattern export replay (exact swatch pattern_json -> knit_export_json).
  const savedExport = await sendOk({
    type: 'export',
    payload: {
      machine: 'kniterate-7e',
      pattern_json: kniterateSwatch.pattern_json,
    },
  });
  for (const flag of ['machine_executable', 'hardware_execution_authorized', 'physical_knitting_validated', 'fit_claimed']) {
    assert.equal(savedExport[flag], false, `export.${flag}`);
  }
  unpackZip(savedExport.archive_base64, 'export', savedExport.files);
  const kcodeEntry = savedExport.files.find((f) => f.name === 'program.kc');
  assert(kcodeEntry, 'saved Kniterate swatch export must contain program.kc');
  assert.equal(savedExport.kcode_verification.kc_sha256, kcodeEntry.sha256);
  assert.equal(savedExport.kcode_verification.program_sha256, savedExport.cert.program_sha256);

  // 6. Explicit 3D anatomical shell extraction (knit_shell_json) + digest verification.
  const prismVertices = [];
  for (const z of [0.0, 1.0]) {
    for (const [x, y] of [[-0.1, -0.1], [0.1, -0.1], [0.1, 0.1], [-0.1, 0.1]]) {
      prismVertices.push([x, y, z]);
    }
  }
  const prismTriangles = [];
  for (let a = 0; a < 4; a++) {
    const b = (a + 1) % 4;
    prismTriangles.push([a, b, b + 4], [a, b + 4, a + 4]);
  }
  prismTriangles.push([0, 2, 1], [0, 3, 2], [4, 5, 6], [4, 6, 7]);
  const shellRes = await sendOk({
    type: 'shell_explicit',
    source_json: JSON.stringify({
      vertices_m: prismVertices,
      triangles: prismTriangles,
      spec: {
        cuts: [
          {name: 'hem', is_start: true, keep_positive: true, section: {kind: 'plane', origin_m: [0, 0, 0.2], normal: [0, 0, 1]}},
          {name: 'neck', is_start: false, keep_positive: false, section: {kind: 'plane', origin_m: [0, 0, 0.8], normal: [0, 0, 1]}},
        ],
        radial_offsets_m: Array.from({length: 8}, () => 0.0),
        min_clearance_m: 0.0,
        allow_negative_ease: false,
      },
    }),
  });
  for (const flag of ['hardware_execution_authorized', 'physical_knitting_validated', 'fit_claimed']) {
    assert.equal(shellRes[flag], false, `shell.${flag}`);
  }
  assert.equal(sha256(shellRes.shell_json), shellRes.shell_sha256);
  assert.equal(shellRes.boundary_rings.length, 2);
  assert(shellRes.vertices > 0 && shellRes.triangles > 0);

  // 7. 3D shell -> shaped knitting (knit_shape_json) for both static fixture and Section 8 handoff.
  const shapeConfig = {
    name: 'wasm-annular-check',
    wearer_age_class: 'adult',
    yarn_id: 'synthetic-yarn',
    carrier_id: '1',
    cam_setting: 13.0,
    max_idt_flips: 1024,
    has_hood_or_neck_drawstring: false,
  };
  const shapeGauge = {
    wales_per_100mm: 20.0,
    courses_per_100mm: 25.0,
    needle_pitch_mm: 4.0,
    yarn_tex: 180.0,
    thickness_mm: 2.0,
    relaxed_after_wash: true,
  };
  const annularShell = fs.readFileSync(path.join(root, 'tests/fixtures/knit/synthetic-annular-shell.json'), 'utf8');
  const shapeRes = await sendOk({
    type: 'shape',
    payload: {
      machine: 'hand-knit',
      shell_json: annularShell,
      config: shapeConfig,
      gauge: shapeGauge,
      created: '2026-11-29T12:00',
    },
  });
  for (const flag of ['machine_executable', 'hardware_execution_authorized', 'physical_knitting_validated', 'fit_claimed']) {
    assert.equal(shapeRes[flag], false, `shape.${flag}`);
  }
  const shapeEntries = unpackZip(shapeRes.archive_base64, 'shape', shapeRes.files);
  assert.equal(shapeRes.shape.course_count, 20);
  assert.equal(typeof shapeRes.pattern_json, 'string', 'knit_shape_json must return exact pattern_json');
  assert.equal(shapeRes.pattern_json, shapeEntries.get('pattern.knit.json').toString('utf8'));

  const handoffShapeRes = await sendOk({
    type: 'shape',
    payload: {
      machine: 'hand-knit',
      shell_json: shellRes.shell_json,
      config: {...shapeConfig, name: 'wasm-section8-handoff'},
      gauge: shapeGauge,
      created: '2026-11-29T12:00',
    },
  });
  assert.equal(handoffShapeRes.source_file_sha256, shellRes.shell_sha256);
  const handoffEntries = unpackZip(handoffShapeRes.archive_base64, 'shape-handoff', handoffShapeRes.files);
  assert.equal(handoffShapeRes.pattern_json, handoffEntries.get('pattern.knit.json').toString('utf8'));
  assert(handoffShapeRes.shape.course_count > 0);

  // 8. Programmed continuous yarn dyeing (gaussian_capillary + lifted porous_yarn_pde).
  const dyePixels = Array.from({length: 16}, (_, idx) => (idx < 8 ? [34, 118, 188] : [224, 166, 48]));
  const dyeBase = {
    machine: 'piezo-cmyk',
    wearer_age_class: 'calibration_swatch_only',
    regime: 'regime1_a_stripes',
    width: 4,
    height: 4,
    srgb_u8: dyePixels,
    grid: [4, 4],
    is_circular: false,
    drift_eps: 0.002,
    drift_sigma_eta: 0.01,
    wick_mm: 1.5,
    max_iters: 6,
  };
  const dyeGauss = await sendOk({
    type: 'dye',
    payload: {...dyeBase, transport_model: {model: 'gaussian_capillary'}},
  });
  assert.equal(dyeGauss.stage1_transport_model, 'gaussian_capillary_surrogate');
  assert.equal(dyeGauss.hardware_execution_authorized, false);
  assert.equal(dyeGauss.physical_dyeing_validated, false);
  assert.deepEqual(dyeGauss.grid, [4, 4]);
  assert.equal(dyeGauss.predicted_stitch_srgb.length, 16);
  assert(Number.isFinite(dyeGauss.delta_e00_p50) && Number.isFinite(dyeGauss.delta_e00_p95) && Number.isFinite(dyeGauss.gamut_floor_delta_e00));
  assert(typeof dyeGauss.program_json === 'string' && dyeGauss.program_json.trim().length > 0);
  assert(typeof dyeGauss.uncertainty_receipt_json === 'string' && dyeGauss.uncertainty_receipt_json.trim().length > 0);
  assert(typeof dyeGauss.cert_json === 'string' && dyeGauss.cert_json.trim().length > 0);

  const dyePorous = await sendOk({
    type: 'dye',
    payload: {...dyeBase, transport_model: {model: 'porous_yarn_pde', n_steps: 4, total_time_s: 1.0}},
  });
  assert.equal(dyePorous.stage1_transport_model, 'lifted_fs_transport_porous_pde');
  assert.equal(dyePorous.hardware_execution_authorized, false);
  assert.equal(dyePorous.physical_dyeing_validated, false);
  assert.equal(dyePorous.predicted_stitch_srgb.length, 16);
  assert(Number.isFinite(dyePorous.delta_e00_p50) && Number.isFinite(dyePorous.delta_e00_p95));

  // 9. Exp-4 calibration swatch kit (dye_swatch), Regime III inline dancer handoff, and dye_export.
  const dyeSwatch = await sendOk({
    type: 'dye_swatch',
    payload: {
      machine: 'piezo-cmyk',
      yarn_id: 'cotton-120tex',
      created: '2026-11-29T12:00',
    },
  });
  assert.equal(dyeSwatch.zip_name, 'exp4-dye-swatch.zip');
  assert.equal(dyeSwatch.not_for_garment_wear, true);
  for (const flag of ['hardware_execution_authorized', 'physical_dyeing_validated', 'fit_claimed']) {
    assert.equal(dyeSwatch[flag], false, `dye_swatch.${flag}`);
  }
  const dyeSwatchEntries = unpackZip(dyeSwatch.archive_base64, 'dye_swatch', dyeSwatch.files);
  assert(typeof dyeSwatch.qualification_template_json === 'string' && dyeSwatch.qualification_template_json.trim().length > 0);

  // Build a custom Regime III dancer-arm machine JSON from the real piezo profile and couple it to swatch Knitout.
  const inlineMachine = JSON.parse(dyeSwatchEntries.get('dye_machine.json').toString('utf8'));
  inlineMachine.id = 'wasm-custom-inline-piezo';
  inlineMachine.has_optical_fiducial_sensor = true;
  inlineMachine.accumulator = {
    capacity_m: 4.0,
    initial_buffer_preload_m: 2.0,
    target_buffer_m: 2.0,
    dancer_kp_s_inv: 2.0,
    min_fill_fraction: 0.05,
    max_fill_fraction: 0.95,
  };
  const inlineMachineJson = JSON.stringify(inlineMachine);
  const dyeRegime3Underfed = await sendOk({
    type: 'dye',
    payload: {
      ...dyeBase,
      machine_json: inlineMachineJson,
      regime: 'regime3_inline_dancer',
      knitout_text: kniterateSwatch.knitout_text,
      knit_machine: 'kniterate-7e',
      transport_model: {model: 'gaussian_capillary'},
    },
  });
  assert.equal(dyeRegime3Underfed.machine, 'wasm-custom-inline-piezo');
  assert.equal(dyeRegime3Underfed.fit_claimed, false);
  assert.equal(dyeRegime3Underfed.hardware_execution_authorized, false);
  assert.equal(dyeRegime3Underfed.physical_dyeing_validated, false);
  assert(Number.isInteger(dyeRegime3Underfed.regime3_intake_events) && dyeRegime3Underfed.regime3_intake_events > 0);
  assert(dyeRegime3Underfed.program && typeof dyeRegime3Underfed.program.regime3_intake_timeline === 'object');

  // Exporting a Regime III program whose Knitout consumes more yarn than programmed + preloaded must refuse.
  const starvationRefusal = await sendRefusal({
    type: 'dye_export',
    payload: {
      machine: 'piezo-cmyk',
      machine_json: inlineMachineJson,
      program_json: dyeRegime3Underfed.program_json,
      uncertainty_receipt_json: dyeRegime3Underfed.uncertainty_receipt_json,
      created: '2026-11-29T12:00',
    },
  });
  assert.equal(starvationRefusal.code, 'material_process_hazard');

  // With sufficient accumulator preload covering the Knitout intake, Regime III dye_export succeeds and binds the custom rig.
  const bufferedMachine = {
    ...inlineMachine,
    accumulator: {
      ...inlineMachine.accumulator,
      capacity_m: 6.0,
      initial_buffer_preload_m: 3.0,
      target_buffer_m: 3.0,
    },
  };
  const bufferedMachineJson = JSON.stringify(bufferedMachine);
  const dyeRegime3 = await sendOk({
    type: 'dye',
    payload: {
      ...dyeBase,
      machine_json: bufferedMachineJson,
      regime: 'regime3_inline_dancer',
      knitout_text: kniterateSwatch.knitout_text,
      knit_machine: 'kniterate-7e',
      transport_model: {model: 'gaussian_capillary'},
    },
  });
  const dyeExport = await sendOk({
    type: 'dye_export',
    payload: {
      machine: 'piezo-cmyk',
      machine_json: bufferedMachineJson,
      program_json: dyeRegime3.program_json,
      uncertainty_receipt_json: dyeRegime3.uncertainty_receipt_json,
      created: '2026-11-29T12:00',
    },
  });
  assert.equal(dyeExport.zip_name, 'dye-export.zip');
  assert.equal(dyeExport.machine, 'wasm-custom-inline-piezo');
  for (const flag of ['hardware_execution_authorized', 'physical_dyeing_validated', 'fit_claimed']) {
    assert.equal(dyeExport[flag], false, `dye_export.${flag}`);
  }
  unpackZip(dyeExport.archive_base64, 'dye_export', dyeExport.files);

  // 10. Structured fail-closed refusals across remaining exports (shell_anny, drape, measured, dye Regime III).
  const tubeRefusal = await sendRefusal({
    type: 'shell_anny',
    model_bytes: new Uint8Array(),
    accepted_report_json: '{}',
    payload: {
      region: 'tube',
      ease: {torso_radial_mm: 12, limb_radial_mm: 8, min_clearance_mm: 2, allow_negative_ease: false},
      pose: 'drape',
      skinning: 'lbs',
    },
  });
  assert.equal(tubeRefusal.code, 'invalid_document');

  const negEaseRefusal = await sendRefusal({
    type: 'shell_anny',
    model_bytes: new Uint8Array(),
    accepted_report_json: '{}',
    payload: {
      region: 'left_sleeve',
      ease: {torso_radial_mm: 12, limb_radial_mm: -2, min_clearance_mm: 2, allow_negative_ease: false},
      pose: 'drape',
      skinning: 'lbs',
    },
  });
  assert.equal(negEaseRefusal.code, 'out_of_range');

  const badRung1Refusal = await sendRefusal({
    type: 'drape',
    model_bytes: new Uint8Array(),
    payload: {
      pattern_json: '{}',
      material_json: '{}',
      measurements_json: '{}',
      audit_patch_rung1: 'collar',
    },
  });
  assert.equal(badRung1Refusal.code, 'invalid_document');

  const badSkinningRefusal = await sendRefusal({
    type: 'drape',
    model_bytes: new Uint8Array(),
    payload: {
      pattern_json: '{}',
      material_json: '{}',
      measurements_json: '{}',
      skinning: 'bogus',
    },
  });
  assert.equal(badSkinningRefusal.code, 'invalid_document');

  const badMeasuredRefusal = await sendRefusal({
    type: 'measured',
    model_bytes: new Uint8Array(),
    payload: {},
  });
  assert.equal(badMeasuredRefusal.code, 'invalid_document');

  const badRegime3Refusal = await sendRefusal({
    type: 'dye',
    payload: {...dyeBase, regime: 'regime3_inline_dancer'},
  });
  assert.equal(badRegime3Refusal.code, 'invalid_document');

  const misplacedKnitoutRefusal = await sendRefusal({
    type: 'dye',
    payload: {...dyeBase, regime: 'regime1_a_stripes', knitout_text: kniterateSwatch.knitout_text},
  });
  assert.equal(misplacedKnitoutRefusal.code, 'invalid_document');

  // 11. Real KnitDoc stitch-map dyeing (9413d34b) + fail-fast optics/hardware guards (900feff4).
  const dyeFromKnitDoc = await sendOk({
    type: 'dye',
    payload: {
      ...dyeBase,
      pattern_json: kniterateSwatch.pattern_json,
      transport_model: {model: 'gaussian_capillary'},
    },
  });
  assert.match(dyeFromKnitDoc.knit_pattern_sha256, /^[a-f0-9]{64}$/);
  assert(Number.isInteger(dyeFromKnitDoc.mapped_stitches) && dyeFromKnitDoc.mapped_stitches > 0);
  assert.equal(dyeFromKnitDoc.source_yarn_run.run_id, 0);
  assert.equal(dyeFromKnitDoc.aspect_ratio_stretch_bound, 1.0);
  assert.equal(dyeFromKnitDoc.predicted_stitch_srgb.length, dyeFromKnitDoc.grid[0] * dyeFromKnitDoc.grid[1]);
  assert.equal(dyeFromKnitDoc.hardware_execution_authorized, false);
  assert.equal(dyeFromKnitDoc.physical_dyeing_validated, false);
  assert.equal(dyeFromKnitDoc.fit_claimed, false);

  const ageMismatchRefusal = await sendRefusal({
    type: 'dye',
    payload: {
      ...dyeBase,
      wearer_age_class: 'adult',
      pattern_json: kniterateSwatch.pattern_json,
    },
  });
  assert.equal(ageMismatchRefusal.code, 'verification_mismatch');

  const strayRunIdRefusal = await sendRefusal({
    type: 'dye',
    payload: {...dyeBase, yarn_run_id: 0},
  });
  assert.equal(strayRunIdRefusal.code, 'invalid_document');

  const strayReceiptRefusal = await sendRefusal({
    type: 'dye',
    payload: {...dyeBase, drape_receipt_json: '{}'},
  });
  assert.equal(strayReceiptRefusal.code, 'invalid_document');

  const badReceiptRefusal = await sendRefusal({
    type: 'dye',
    payload: {...dyeBase, pattern_json: kniterateSwatch.pattern_json, drape_receipt_json: '{}'},
  });
  assert.equal(badReceiptRefusal.code, 'invalid_document');

  // Fail-fast guards (900feff4) must refuse >4 primaries and missing Regime II/III hardware before pattern_json parsing.
  const fivePrimaryMachine = structuredClone(inlineMachine);
  fivePrimaryMachine.id = 'wasm-five-primary';
  fivePrimaryMachine.primaries.push({...fivePrimaryMachine.primaries[0], id: 'extra'});
  const fivePrimaryRefusal = await sendRefusal({
    type: 'dye',
    payload: {
      ...dyeBase,
      machine_json: JSON.stringify(fivePrimaryMachine),
      pattern_json: '{',
    },
  });
  assert.equal(fivePrimaryRefusal.code, 'unqualified_process');

  const sensorlessR2Refusal = await sendRefusal({
    type: 'dye',
    payload: {
      ...dyeBase,
      regime: 'regime2_fiducial_synced',
      pattern_json: '{',
    },
  });
  assert.equal(sensorlessR2Refusal.code, 'machine_state_infeasible');

  const noAccumR3Refusal = await sendRefusal({
    type: 'dye',
    payload: {
      ...dyeBase,
      machine: 'dip-3bath',
      regime: 'regime3_inline_dancer',
      knitout_text: kniterateSwatch.knitout_text,
      knit_machine: 'kniterate-7e',
      pattern_json: '{',
    },
  });
  assert.equal(noAccumR3Refusal.code, 'machine_state_infeasible');

  // 12. Real target motif PNG decoding (e5b6dd3a): feed compiled AYAB PNG into dye_optimize_json.
  const {width: _w, height: _h, srgb_u8: _px, ...dyeNoInlinePixels} = dyeBase;
  const dyeFromPng = await sendOk({
    type: 'dye',
    payload: {
      ...dyeNoInlinePixels,
      target_image_base64: ayabSwatch.ayab_png_base64,
      transport_model: {model: 'gaussian_capillary'},
    },
  });
  assert.equal(dyeFromPng.target_image_sha256, sha256(pngBytes));
  assert.equal(dyeFromPng.target_image_dimensions.length, 2);
  assert(dyeFromPng.target_image_dimensions[0] > 0 && dyeFromPng.target_image_dimensions[1] > 0);
  assert.equal(dyeFromPng.target_preview_grid.length, 2);
  assert.equal(
    dyeFromPng.target_preview_srgb.length,
    dyeFromPng.target_preview_grid[0] * dyeFromPng.target_preview_grid[1],
  );
  assert.equal(dyeFromPng.is_circular, false);
  assert.equal(dyeFromPng.uses_machine_spectra, false);
  assert.equal(dyeFromPng.hardware_execution_authorized, false);
  assert.equal(dyeFromPng.physical_dyeing_validated, false);
  assert.equal(dyeFromPng.fit_claimed, false);

  // 13. Five-primary custom 31-node K/S spectra machine (38bbf9ae / 9e622989) + fail-fast guards.
  const partialKsMachine = structuredClone(inlineMachine);
  partialKsMachine.id = 'wasm-partial-ks';
  partialKsMachine.primaries = partialKsMachine.primaries.slice(0, 3);
  partialKsMachine.primaries[0].k_spectrum = Array(31).fill(1.0);
  partialKsMachine.primaries[0].s_spectrum = Array(31).fill(0.0);
  const partialKsRefusal = await sendRefusal({
    type: 'dye',
    payload: {
      ...dyeBase,
      machine_json: JSON.stringify(partialKsMachine),
      pattern_json: '{',
    },
  });
  assert.equal(partialKsRefusal.code, 'invalid_document');

  const wrongLenKsMachine = structuredClone(inlineMachine);
  wrongLenKsMachine.id = 'wasm-wrong-len-ks';
  for (const p of wrongLenKsMachine.primaries) {
    p.k_spectrum = Array(15).fill(1.0);
    p.s_spectrum = Array(15).fill(0.0);
  }
  const wrongLenKsRefusal = await sendRefusal({
    type: 'dye',
    payload: {
      ...dyeBase,
      machine_json: JSON.stringify(wrongLenKsMachine),
      pattern_json: '{',
    },
  });
  assert.equal(wrongLenKsRefusal.code, 'invalid_document');

  const fiveKsMachine = structuredClone(fivePrimaryMachine);
  fiveKsMachine.id = 'wasm-five-primary-ks';
  fiveKsMachine.primaries.forEach((p, idx) => {
    p.k_spectrum = Array.from({length: 31}, (_, i) => {
      if (idx === 0) return i >= 18 ? 8.0 : 0.2; // cyan
      if (idx === 1) return i >= 8 && i <= 18 ? 8.0 : 0.2; // magenta
      if (idx === 2) return i <= 10 ? 8.0 : 0.2; // yellow
      if (idx === 3) return 4.5; // black
      return i <= 14 ? 10.0 : 0.3; // orange spot primary
    });
    p.s_spectrum = Array(31).fill(0.0);
  });
  const fiveKsRes = await sendOk({
    type: 'dye',
    payload: {
      ...dyeBase,
      machine_json: JSON.stringify(fiveKsMachine),
      width: 2,
      height: 2,
      srgb_u8: [
        [210, 130, 50],
        [210, 130, 50],
        [35, 130, 185],
        [35, 130, 185],
      ],
      max_iters: 4,
      transport_model: {model: 'gaussian_capillary'},
    },
  });
  assert.equal(fiveKsRes.uses_machine_spectra, true);
  assert.equal(fiveKsRes.program.segments[0].doses.length, 5);
  assert(fiveKsRes.controller_gcode.includes('P4='), '5-primary controller_gcode must emit P4=');
  assert.equal(fiveKsRes.hardware_execution_authorized, false);
  assert.equal(fiveKsRes.physical_dyeing_validated, false);
  assert.equal(fiveKsRes.fit_claimed, false);

  // 14. Section 4 shaped KnitDoc handed into Section 6 dye_optimize_json (9c8ff662).
  const shapedAgeMismatchRefusal = await sendRefusal({
    type: 'dye',
    payload: {
      ...dyeBase,
      pattern_json: shapeRes.pattern_json,
      max_iters: 4,
      transport_model: {model: 'gaussian_capillary'},
    },
  });
  assert.equal(shapedAgeMismatchRefusal.code, 'verification_mismatch');

  const dyeFromShaped = await sendOk({
    type: 'dye',
    payload: {
      ...dyeBase,
      wearer_age_class: 'adult',
      pattern_json: shapeRes.pattern_json,
      max_iters: 4,
      transport_model: {model: 'gaussian_capillary'},
    },
  });
  assert.equal(dyeFromShaped.knit_pattern_sha256, shapeRes.pattern_sha256);
  // Shaped sleeve KnitDoc is circular; dye_optimize_json must preserve its topology over dyeBase.is_circular=false.
  assert.equal(dyeFromShaped.is_circular, true);
  assert.equal(dyeFromShaped.uses_machine_spectra, false);
  assert.equal(dyeFromShaped.hardware_execution_authorized, false);
  assert.equal(dyeFromShaped.physical_dyeing_validated, false);
  assert.equal(dyeFromShaped.fit_claimed, false);

  const imageConflictRefusal = await sendRefusal({
    type: 'dye',
    payload: {
      ...dyeBase,
      target_image_base64: ayabSwatch.ayab_png_base64,
    },
  });
  assert.equal(imageConflictRefusal.code, 'invalid_document');

  const badImageB64Refusal = await sendRefusal({
    type: 'dye',
    payload: {
      ...dyeNoInlinePixels,
      target_image_base64: 'AB==',
    },
  });
  assert.equal(badImageB64Refusal.code, 'invalid_document');

  const missingTargetRefusal = await sendRefusal({
    type: 'dye',
    payload: {...dyeNoInlinePixels},
  });
  assert.equal(missingTargetRefusal.code, 'invalid_document');

  const corruptImageRefusal = await sendRefusal({
    type: 'dye',
    payload: {
      ...dyeNoInlinePixels,
      target_image_base64: Buffer.from('not-a-png').toString('base64'),
    },
  });
  assert.equal(corruptImageRefusal.code, 'invalid_document');

  const oversizedInlineRefusal = await sendRefusal({
    type: 'dye',
    payload: {
      ...dyeNoInlinePixels,
      width: 65,
      height: 1,
      srgb_u8: Array.from({length: 65}, () => [35, 130, 185]),
    },
  });
  assert.equal(oversizedInlineRefusal.code, 'budget_exceeded');

  // 15. KnitDrapeSettings adaptive_barrier + time_subdivision live WASM validation (refuses invalid bounds before model loading).
  const badAdaptiveBarrierRefusal = await sendRefusal({
    type: 'drape',
    payload: {
      pattern_json: kniterateSwatch.pattern_json,
      material_json: '{}',
      measurements_json: '{}',
      settings: {
        sew_steps: 2,
        drape_steps: 4,
        max_settle_steps: 0,
        step_s: 0.01,
        newton_tolerance_m_s: 0.001,
        self_contact: true,
        adaptive_barrier: {
          target_gap_fraction: 0.5,
          min_gap_fraction: 0.05,
          growth_factor: 2.0,
          membrane_floor_scale: 1e-5,
          kappa_min: 100.0,
          kappa_max: 10.0,
        },
        time_subdivision: true,
      },
    },
    model_bytes: new Uint8Array(),
  });
  assert.equal(badAdaptiveBarrierRefusal.code, 'out_of_range');

  const validAdaptiveBarrierReachesMaterialCheck = await sendRefusal({
    type: 'drape',
    payload: {
      pattern_json: kniterateSwatch.pattern_json,
      material_json: '{}',
      measurements_json: '{}',
      settings: {
        sew_steps: 2,
        drape_steps: 4,
        max_settle_steps: 0,
        step_s: 0.01,
        newton_tolerance_m_s: 0.001,
        self_contact: true,
        adaptive_barrier: {
          target_gap_fraction: 0.5,
          min_gap_fraction: 0.05,
          growth_factor: 2.0,
          membrane_floor_scale: 1e-5,
          kappa_min: 1e-3,
          kappa_max: 1e5,
        },
        time_subdivision: true,
      },
    },
    model_bytes: new Uint8Array(),
  });
  assert.equal(validAdaptiveBarrierReachesMaterialCheck.code, 'invalid_document');
  assert.match(validAdaptiveBarrierReachesMaterialCheck.message, /knit material selection/);

  // 16. Blank material_sha256 fail-closed refusals on knit_export_json and knit_pullover_json.
  const blankMatExportRefusal = await sendRefusal({
    type: 'export',
    payload: {
      machine: 'hand-knit',
      pattern_json: kniterateSwatch.pattern_json,
      material_sha256: '   ',
    },
  });
  assert.equal(blankMatExportRefusal.code, 'invalid_document');

  const blankMatPulloverRefusal = await sendRefusal({
    type: 'pullover',
    payload: {
      machine: 'hand-knit',
      material_sha256: '   ',
      spec: {
        name: 'wasm_pullover_blank_mat',
        wearer_age_class: 'child3_to14',
        chest_girth_mm: 560,
        hem_girth_mm: 520,
        body_length_mm: 320,
        armhole_depth_mm: 120,
        sleeve_length_mm: 240,
        cuff_girth_mm: 150,
        neck_width_mm: 120,
        front_neck_depth_mm: 0.0,
        back_neck_depth_mm: 0.0,
        body_rib_courses: 0,
        cuff_rib_courses: 0,
        cam_setting: 7.0,
        yarn_id: 'merino-200tex',
        carrier_id: '1',
        max_seam_length_mismatch_mm: 6.0,
        has_hood_or_neck_drawstring: false,
      },
      gauge: {
        wales_per_100mm: 20.0,
        courses_per_100mm: 25.0,
        needle_pitch_mm: 4.0,
        yarn_tex: 180.0,
        thickness_mm: 2.0,
        relaxed_after_wash: true,
      },
    },
  });
  assert.equal(blankMatPulloverRefusal.code, 'invalid_document');

  // 17. Section 1 Swatch -> Section 6 Regime 3 live round-trip (pattern_json + knitout_text, plus hand-knit-4.0mm header inference).
  const swatchRegime3 = await sendOk({
    type: 'dye',
    payload: {
      ...dyeBase,
      machine_json: bufferedMachineJson,
      regime: 'regime3_inline_dancer',
      pattern_json: kniterateSwatch.pattern_json,
      knitout_text: kniterateSwatch.knitout_text,
      knit_machine: 'kniterate-7e',
      transport_model: {model: 'gaussian_capillary'},
    },
  });
  assert.equal(swatchRegime3.knit_pattern_sha256, kniterateSwatch.pattern_sha256);
  assert(Number.isInteger(swatchRegime3.regime3_intake_events) && swatchRegime3.regime3_intake_events > 0);
  assert.equal(swatchRegime3.hardware_execution_authorized, false);
  assert.equal(swatchRegime3.physical_dyeing_validated, false);

  const handKnitSwatch = await sendOk({
    type: 'swatch',
    payload: {
      machine: 'hand-knit',
      yarn_id: 'merino-200tex',
      needles: 10,
      courses_per_zone: 6,
      cam_settings: [7.0],
    },
  });
  const handKnitRegime3Inferred = await sendOk({
    type: 'dye',
    payload: {
      ...dyeBase,
      machine_json: bufferedMachineJson,
      regime: 'regime3_inline_dancer',
      pattern_json: handKnitSwatch.pattern_json,
      knitout_text: handKnitSwatch.knitout_text,
      transport_model: {model: 'gaussian_capillary'},
    },
  });
  assert.equal(handKnitRegime3Inferred.knit_pattern_sha256, handKnitSwatch.pattern_sha256);
  assert(Number.isInteger(handKnitRegime3Inferred.regime3_intake_events) && handKnitRegime3Inferred.regime3_intake_events > 0);

  // 18. Four-piece seamed pullover with shaped front and back neck drops.
  const shapedNeckPullover = await sendOk({
    type: 'pullover',
    payload: {
      machine: 'hand-knit',
      spec: {
        name: 'wasm_pullover_shaped_neck',
        wearer_age_class: 'child3_to14',
        chest_girth_mm: 560,
        hem_girth_mm: 520,
        body_length_mm: 320,
        armhole_depth_mm: 120,
        sleeve_length_mm: 240,
        cuff_girth_mm: 150,
        neck_width_mm: 120,
        front_neck_depth_mm: 36.0,
        back_neck_depth_mm: 12.0,
        body_rib_courses: 0,
        cuff_rib_courses: 0,
        cam_setting: 7.0,
        yarn_id: 'merino-200tex',
        carrier_id: '1',
        max_seam_length_mismatch_mm: 6.0,
        has_hood_or_neck_drawstring: false,
      },
      gauge: {
        wales_per_100mm: 20.0,
        courses_per_100mm: 25.0,
        needle_pitch_mm: 4.0,
        yarn_tex: 180.0,
        thickness_mm: 2.0,
        relaxed_after_wash: true,
      },
    },
  });
  for (const flag of ['machine_executable', 'hardware_execution_authorized', 'physical_knitting_validated', 'fit_claimed']) {
    assert.equal(shapedNeckPullover[flag], false, `shapedNeckPullover.${flag}`);
  }
  unpackZip(shapedNeckPullover.archive_base64, 'shapedNeckPullover', shapedNeckPullover.files);
  assert.equal(Object.keys(shapedNeckPullover.pieces).length, 4);
  assert(shapedNeckPullover.seam_count > 0);

  // 19. Parameterized hand-knit-<pitch>mm resolution + Regime 3 inference and orphan dye_export material_sha256 refusal.
  const handKnit5Swatch = await sendOk({
    type: 'swatch',
    payload: {
      machine: 'hand-knit-5.0mm',
      yarn_id: 'merino-200tex',
      needles: 10,
      courses_per_zone: 6,
      cam_settings: [7.0],
    },
  });
  assert.equal(handKnit5Swatch.machine.id, 'hand-knit-5.0mm');
  assert.equal(handKnit5Swatch.machine.needle_pitch_mm, 5);
  const handKnit5Regime3 = await sendOk({
    type: 'dye',
    payload: {
      ...dyeBase,
      machine_json: bufferedMachineJson,
      regime: 'regime3_inline_dancer',
      pattern_json: handKnit5Swatch.pattern_json,
      knitout_text: handKnit5Swatch.knitout_text,
      transport_model: {model: 'gaussian_capillary'},
    },
  });
  assert.equal(handKnit5Regime3.knit_pattern_sha256, handKnit5Swatch.pattern_sha256);
  assert(Number.isInteger(handKnit5Regime3.regime3_intake_events) && handKnit5Regime3.regime3_intake_events > 0);

  const clampedHandKnitRefusal = await sendRefusal({
    type: 'swatch',
    payload: {
      machine: 'hand-knit-0.5mm',
      yarn_id: 'merino-200tex',
      needles: 10,
      courses_per_zone: 6,
      cam_settings: [7.0],
    },
  });
  assert.equal(clampedHandKnitRefusal.code, 'unknown_parameter');

  const bogusHandKnitRefusal = await sendRefusal({
    type: 'swatch',
    payload: {
      machine: 'hand-knit-bogus',
      yarn_id: 'merino-200tex',
      needles: 10,
      courses_per_zone: 6,
      cam_settings: [7.0],
    },
  });
  assert.equal(bogusHandKnitRefusal.code, 'unknown_parameter');

  const orphanDyeMatRefusal = await sendRefusal({
    type: 'dye_export',
    payload: {
      machine: 'piezo-cmyk',
      program_json: dyeSwatch.program_json,
      material_sha256: 'a'.repeat(64),
    },
  });
  assert.equal(orphanDyeMatRefusal.code, 'invalid_document');

  // 20. KnitDrapeSettings solver-control parity, browser solver work budget, and fail-fast pre-model material/solver validation.
  const coupledKnitMaterialJson = fs.readFileSync(
    path.join(root, 'tests/fixtures/materials/synthetic-coupled-knit.json'),
    'utf8',
  );
  const overBudgetIluRefusal = await sendRefusal({
    type: 'drape',
    payload: {
      pattern_json: kniterateSwatch.pattern_json,
      material_json: coupledKnitMaterialJson,
      measurements_json: '{}',
      settings: {
        sew_steps: 2,
        drape_steps: 4,
        max_settle_steps: 0,
        step_s: 0.01,
        newton_tolerance_m_s: 0.001,
        self_contact: true,
        newton_strategy: {kind: 'adaptive_ilu', pcg_iters: 257, max_shifts: 4},
      },
    },
    model_bytes: new Uint8Array(),
  });
  assert.equal(overBudgetIluRefusal.code, 'budget_exceeded');

  const badIntegratorRefusal = await sendRefusal({
    type: 'drape',
    payload: {
      pattern_json: kniterateSwatch.pattern_json,
      material_json: coupledKnitMaterialJson,
      measurements_json: '{}',
      settings: {
        sew_steps: 2,
        drape_steps: 4,
        max_settle_steps: 0,
        step_s: 0.01,
        newton_tolerance_m_s: 0.001,
        self_contact: true,
        integrator: {kind: 'generalized_alpha', rho_inf: 1.5},
      },
    },
    model_bytes: new Uint8Array(),
  });
  assert.equal(badIntegratorRefusal.code, 'out_of_range');

  const badDampingRefusal = await sendRefusal({
    type: 'drape',
    payload: {
      pattern_json: kniterateSwatch.pattern_json,
      material_json: coupledKnitMaterialJson,
      measurements_json: '{}',
      settings: {
        sew_steps: 2,
        drape_steps: 4,
        max_settle_steps: 0,
        step_s: 0.01,
        newton_tolerance_m_s: 0.001,
        self_contact: true,
        damping: {rayleigh_membrane_s: -0.01},
      },
    },
    model_bytes: new Uint8Array(),
  });
  assert.equal(badDampingRefusal.code, 'out_of_range');

  const hysteresisGaConflictRefusal = await sendRefusal({
    type: 'drape',
    payload: {
      pattern_json: kniterateSwatch.pattern_json,
      material_json: coupledKnitMaterialJson,
      measurements_json: '{}',
      settings: {
        sew_steps: 2,
        drape_steps: 4,
        max_settle_steps: 0,
        step_s: 0.01,
        newton_tolerance_m_s: 0.001,
        self_contact: true,
        integrator: {kind: 'generalized_alpha', rho_inf: 0.5},
      },
    },
    model_bytes: new Uint8Array(),
  });
  assert.equal(hysteresisGaConflictRefusal.code, 'invalid_document');
  assert.match(hysteresisGaConflictRefusal.message, /ImplicitEuler/);

  const mismatchedMatDoc = JSON.parse(kniterateSwatch.pattern_json);
  mismatchedMatDoc.metadata = {...(mismatchedMatDoc.metadata || {}), material_sha256: '0'.repeat(64)};
  const mismatchedMatPreflightRefusal = await sendRefusal({
    type: 'drape',
    payload: {
      pattern_json: JSON.stringify(mismatchedMatDoc),
      material_json: coupledKnitMaterialJson,
      measurements_json: '{}',
      settings: {
        sew_steps: 2,
        drape_steps: 4,
        max_settle_steps: 0,
        step_s: 0.01,
        newton_tolerance_m_s: 0.001,
        self_contact: true,
        newton_strategy: {kind: 'adaptive_ilu', pcg_iters: 64, max_shifts: 4},
        damping: {rayleigh_membrane_s: 0.002},
      },
    },
    model_bytes: new Uint8Array(),
  });
  assert.equal(mismatchedMatPreflightRefusal.code, 'verification_mismatch');

  // 24. Textured panel previews (seed, waffle_tuck, linen_slip, stranded_fair_isle with float trapping)
  //     and live multi-machine inspection of the textured result via web/knit-worker.js.
  const texturedPanel = await sendOk({
    type: 'panel',
    payload: {
      machine: 'hand-knit',
      gauge: {
        wales_per_100mm: 24.0,
        courses_per_100mm: 32.0,
        needle_pitch_mm: 4.0,
        yarn_tex: 200.0,
        thickness_mm: 1.6,
        relaxed_after_wash: true,
      },
      texture: {
        kind: 'stranded_fair_isle',
        secondary_carrier: '2',
        secondary_yarn_id: 'merino-navy',
        motif_rows: ['#.......#.......', '.#.......#......'],
        tile_wales: true,
        tile_courses: true,
        trap_long_floats: true,
      },
      panel: {
        name: 'wasm_fair_isle_panel',
        wearer_age_class: 'infant_under3',
        hem_width_mm: 100.0,
        chest_width_mm: 100.0,
        length_mm: 50.0,
        armhole_depth_mm: 0.0,
        armhole_inset_total_mm: 0.0,
        neck_width_mm: 0.0,
        neck_depth_mm: 0.0,
        rib_hem_courses: 0,
        cam_setting: 4.0,
        yarn_id: 'merino-cream',
        carrier_id: '1',
        has_hood_or_neck_drawstring: false,
      },
    },
  });
  assert.equal(texturedPanel.svg_checks_passed, true);
  assert.equal(texturedPanel.texture_report.texture_name, 'stranded_fair_isle');
  assert(texturedPanel.texture_report.trapped_float_cells > 0);
  assert(texturedPanel.texture_report.max_float_mm <= 12.0);
  assert(texturedPanel.chart_svg.includes('id="carrier-legend"'));
  assert(texturedPanel.instructions_text.includes('## Pattern summary and yarn estimate'));
  assert(texturedPanel.instructions_text.includes('## Condensed row-by-row guide'));
  const texturedInspect = await sendOk({
    type: 'inspect',
    payload: {
      pattern_json: texturedPanel.pattern_json,
      options: {
        skein_length_m: 100.0,
        waste_factor_pct: 10.0,
        machines: ['hand-knit', 'kniterate-7e'],
      },
    },
  });
  assert.equal(texturedInspect.report.yarn_bom.entries.length, 2);
  assert.equal(texturedInspect.report.machine_compatibility.length, 2);
  assert.equal(texturedInspect.report.machine_compatibility[0].hardware_compatible, true);

  // 25. Live Brother KH-930 AYAB 2-color Fair Isle export (ftx-n4ao):
  //     trapped infant Fair Isle panel -> export ZIP with automated_needle_selection=true,
  //     KC-I+MC passes, synchronized preselect/engage/disengage stops, and untrapped child refusal.
  const kh930MatSha = 'b'.repeat(64);
  const kh930SwatchForQual = await sendOk({
    type: 'swatch',
    payload: {
      machine: 'brother-kh930-ayab',
      yarn_id: 'merino-cream',
      needles: 12,
      courses_per_zone: 4,
      cam_settings: [6.0],
    },
  });
  const kh930QualObj = {
    id: 'wasm-kh930-fi-qual',
    material_sha256: kh930MatSha,
    machine_sha256: kh930SwatchForQual.cert.machine_sha256,
    yarn_lot_id: 'merino-cream',
    was_washed_and_blocked: true,
    wales_per_100mm: 22.5,
    courses_per_100mm: 30.0,
    thickness_mm: 1.6,
    cam_stitch_setting: 6.0,
    evidence: 'measured',
    source: {
      reference: 'local:wasm-kh930-fi-test',
      accessed_on: '2026-11-30',
      note: 'synthetic live WASM test only',
    },
    method: 'washed flat',
    conditioning: {},
    allow_estimates: false,
  };
  const kh930QualJson = JSON.stringify(kh930QualObj);
  const ayabFairIslePanel = await sendOk({
    type: 'panel',
    payload: {
      machine: 'brother-kh930-ayab',
      swatch: {qualification_json: kh930QualJson, material_sha256: kh930MatSha},
      texture: {
        kind: 'stranded_fair_isle',
        secondary_carrier: 'B',
        secondary_yarn_id: 'merino-navy',
        motif_rows: ['#......#', '.#......'],
        tile_wales: true,
        tile_courses: true,
        trap_long_floats: true,
      },
      panel: {
        name: 'wasm_ayab_fair_isle',
        wearer_age_class: 'infant_under3',
        hem_width_mm: 72.0,
        chest_width_mm: 72.0,
        length_mm: 35.0,
        armhole_depth_mm: 0.0,
        armhole_inset_total_mm: 0.0,
        neck_width_mm: 0.0,
        neck_depth_mm: 0.0,
        rib_hem_courses: 0,
        cam_setting: 6.0,
        yarn_id: 'merino-cream',
        carrier_id: 'A',
        has_hood_or_neck_drawstring: false,
      },
    },
  });
  assert.equal(ayabFairIslePanel.texture_report.texture_name, 'stranded_fair_isle');
  assert(ayabFairIslePanel.texture_report.trapped_float_cells > 0);
  assert(ayabFairIslePanel.texture_report.max_float_mm <= 12.0);
  const ayabFairIsleExport = await sendOk({
    type: 'export',
    payload: {
      machine: 'brother-kh930-ayab',
      pattern_json: ayabFairIslePanel.pattern_json,
      qualification_json: kh930QualJson,
      material_sha256: kh930MatSha,
      created: '2026-11-30T12:00',
    },
  });
  const ayabZipFiles = unpackZip(
    ayabFairIsleExport.archive_base64,
    'ayab-fair-isle',
    ayabFairIsleExport.files,
  );
  const ayabChecklist = JSON.parse(ayabZipFiles.get('ayab_session_checklist.json').toString('utf8'));
  assert.equal(ayabChecklist.automated_needle_selection, true);
  assert.equal(ayabChecklist.automated_carriage_control, false);
  assert(ayabChecklist.passes.some((p) => p.carriage_mode === 'KC-I+MC' && p.feeder === 'A+B'));
  const ayabActions = ayabChecklist.operator_steps.map((s) => s.action);
  assert(ayabActions.includes('preselect_kc_i'));
  assert(ayabActions.includes('engage_fair_isle_kc_mc'));
  assert(ayabActions.includes('disengage_fair_isle_kc_mc'));
  assert(ayabZipFiles.get('pattern_ayab.png').subarray(0, 8).equals(Buffer.from([137, 80, 78, 71, 13, 10, 26, 10])));
  assert(ayabZipFiles.get('ayab_instructions.txt').toString('utf8').includes('2-COLOR FAIR ISLE'));

  // Untrapped infant Fair Isle (> 12 mm float) must refuse fail-closed in live WASM too.
  const untrappedAyabRefusal = await sendRefusal({
    type: 'panel',
    payload: {
      machine: 'brother-kh930-ayab',
      swatch: {qualification_json: kh930QualJson, material_sha256: kh930MatSha},
      texture: {
        kind: 'stranded_fair_isle',
        secondary_carrier: 'B',
        secondary_yarn_id: 'merino-navy',
        motif_rows: ['#......#', '.#......'],
        tile_wales: true,
        tile_courses: true,
        trap_long_floats: false,
      },
      panel: {
        name: 'wasm_ayab_fair_isle_untrapped',
        wearer_age_class: 'infant_under3',
        hem_width_mm: 72.0,
        chest_width_mm: 72.0,
        length_mm: 35.0,
        armhole_depth_mm: 0.0,
        armhole_inset_total_mm: 0.0,
        neck_width_mm: 0.0,
        neck_depth_mm: 0.0,
        rib_hem_courses: 0,
        cam_setting: 6.0,
        yarn_id: 'merino-cream',
        carrier_id: 'A',
        has_hood_or_neck_drawstring: false,
      },
    },
  });
  assert.equal(untrappedAyabRefusal.code, 'material_process_hazard');

  // 26. Live measured pullover with configurable rib_kind and anchored back-neck short rows (ftx-77e0)
  //     built directly through web/knit-body-design.js and compiled via knit_body_json.
  const {buildBodyKnitInput} = await import(path.join(root, 'web/knit-body-design.js'));
  const shapedBodyInput = buildBodyKnitInput({
    garment: 'pullover',
    machine: 'hand-knit-5.0mm',
    use_priors: false,
    name: 'wasm_seed_shortrow_pullover',
    wearer_age_class: 'infant_under3',
    cam_setting: '5.0',
    yarn_id: 'merino-worsted',
    wales_per_100mm: '18',
    courses_per_100mm: '24',
    needle_pitch_mm: '5.0',
    yarn_tex: '250',
    thickness_mm: '2.2',
    relaxed_after_wash: true,
    chest_ease_mm: '40',
    neck_ease_mm: '20',
    upper_arm_ease_mm: '20',
    wrist_ease_mm: '10',
    yoke_depth_mm: '100',
    body_length_below_arm_mm: '150',
    sleeve_length_below_arm_mm: '130',
    hem_rib_courses: '4',
    collar_rib_courses: '4',
    cuff_rib_courses: '4',
    rib_kind: 'seed',
    back_neck_short_row_pairs: '2',
    body_carrier_id: '2',
    left_sleeve_carrier_id: '1',
    right_sleeve_carrier_id: '3',
    has_hood_or_neck_drawstring: false,
  });
  assert.equal(shapedBodyInput.design.rib_kind, 'seed');
  assert.equal(shapedBodyInput.design.back_neck_short_row_pairs, 2);
  const shapedBodyRes = await sendOk({
    type: 'measured',
    model_bytes: new Uint8Array(),
    payload: {
      input_json: JSON.stringify(shapedBodyInput),
      measurements_json: JSON.stringify({
        schema: 'fabric-measurements/1',
        wearer: {age_months: 24},
        records: [
          {name: 'chest', value_mm: 520, sigma_mm: 4.0, provenance: 'MEASURED_TAPE', method: 'synthetic test tape'},
          {name: 'neck_base', value_mm: 240, sigma_mm: 4.0, provenance: 'MEASURED_TAPE', method: 'synthetic test tape'},
          {name: 'upper_arm', value_mm: 160, sigma_mm: 4.0, provenance: 'MEASURED_TAPE', method: 'synthetic test tape'},
          {name: 'wrist', value_mm: 110, sigma_mm: 4.0, provenance: 'MEASURED_TAPE', method: 'synthetic test tape'},
        ],
      }),
    },
  });
  const shapedBodyZip = unpackZip(shapedBodyRes.archive_base64, 'shaped-body-pullover', shapedBodyRes.files);
  const shapedDoc = JSON.parse(shapedBodyZip.get('pattern.knit.json').toString('utf8'));
  assert.equal(shapedDoc.metadata.rib_kind, 'seed');
  assert.equal(shapedDoc.metadata.back_neck_short_row_pairs, '2');
  assert(shapedDoc.short_row_turns.length >= 4 && shapedDoc.short_row_turns.every((t) => t.anchored === true));

  // 27. Live panel with StitchTexture::Rib2x2 plus four-piece seamed pullover (rib_2x2 + seed, and infant open-neck Fair Isle).
  const rib2x2Panel = await sendOk({
    type: 'panel',
    payload: {
      machine: 'hand-knit',
      gauge: {
        wales_per_100mm: 20.0,
        courses_per_100mm: 25.0,
        needle_pitch_mm: 4.0,
        yarn_tex: 180.0,
        thickness_mm: 2.0,
        relaxed_after_wash: true,
      },
      texture: {kind: 'rib_2x2'},
      panel: {
        name: 'wasm_rib2x2_panel',
        wearer_age_class: 'adult',
        hem_width_mm: 80.0,
        chest_width_mm: 80.0,
        length_mm: 48.0,
        armhole_depth_mm: 0.0,
        armhole_inset_total_mm: 0.0,
        neck_width_mm: 0.0,
        neck_depth_mm: 0.0,
        rib_hem_courses: 0,
        cam_setting: 7.0,
        yarn_id: 'merino-200tex',
        carrier_id: '1',
        has_hood_or_neck_drawstring: false,
      },
    },
  });
  assert.equal(rib2x2Panel.texture_report.texture_name, 'rib_2x2');
  assert(rib2x2Panel.texture_report.modified_stitches > 0);

  const texturedPullover = await sendOk({
    type: 'pullover',
    payload: {
      machine: 'hand-knit',
      spec: {
        name: 'wasm_seed_rib2x2_pullover',
        wearer_age_class: 'child3_to14',
        chest_girth_mm: 560,
        hem_girth_mm: 520,
        body_length_mm: 320,
        armhole_depth_mm: 120,
        sleeve_length_mm: 240,
        cuff_girth_mm: 150,
        neck_width_mm: 120,
        front_neck_depth_mm: 16,
        back_neck_depth_mm: 0,
        body_rib_courses: 4,
        cuff_rib_courses: 4,
        rib_kind: 'rib_2x2',
        body_texture: {kind: 'seed'},
        cam_setting: 7.0,
        yarn_id: 'merino-200tex',
        carrier_id: '1',
        max_seam_length_mismatch_mm: 6.0,
        has_hood_or_neck_drawstring: false,
      },
      gauge: {
        wales_per_100mm: 20.0,
        courses_per_100mm: 25.0,
        needle_pitch_mm: 4.0,
        yarn_tex: 180.0,
        thickness_mm: 2.0,
        relaxed_after_wash: true,
      },
    },
  });
  for (const flag of ['machine_executable', 'hardware_execution_authorized', 'physical_knitting_validated', 'fit_claimed']) {
    assert.equal(texturedPullover[flag], false, `texturedPullover.${flag}`);
  }
  const texturedPulloverZip = unpackZip(texturedPullover.archive_base64, 'textured-pullover', texturedPullover.files);
  assert.equal(Object.keys(texturedPullover.pieces).length, 4);
  assert.equal(texturedPullover.seam_count, 10);
  for (const role of ['front', 'back', 'left_sleeve', 'right_sleeve']) {
    const pieceEntry = [...texturedPulloverZip.keys()].find((k) => k.endsWith(`${role}/pattern.knit.json`));
    assert(pieceEntry, `textured pullover ZIP must contain ${role}/pattern.knit.json`);
    const pieceDoc = JSON.parse(texturedPulloverZip.get(pieceEntry).toString('utf8'));
    assert.equal(pieceDoc.metadata.rib_kind, 'rib_2x2');
    assert.equal(pieceDoc.metadata.stitch_texture, 'seed');
  }

  const infantFairIslePullover = await sendOk({
    type: 'pullover',
    payload: {
      machine: 'hand-knit',
      spec: {
        name: 'wasm_infant_fair_isle_pullover',
        wearer_age_class: 'infant_under3',
        chest_girth_mm: 560,
        hem_girth_mm: 520,
        body_length_mm: 320,
        armhole_depth_mm: 120,
        sleeve_length_mm: 240,
        cuff_girth_mm: 150,
        neck_width_mm: 120,
        front_neck_depth_mm: 16,
        back_neck_depth_mm: 0,
        body_rib_courses: 4,
        cuff_rib_courses: 4,
        body_texture: {
          kind: 'stranded_fair_isle',
          secondary_carrier: '3',
          secondary_yarn_id: 'merino-contrast',
          motif_rows: ['#.....#.', '.#.....#'],
          tile_wales: true,
          tile_courses: true,
          trap_long_floats: true,
        },
        cam_setting: 7.0,
        yarn_id: 'merino-200tex',
        carrier_id: '1',
        max_seam_length_mismatch_mm: 6.0,
        has_hood_or_neck_drawstring: false,
      },
      gauge: {
        wales_per_100mm: 20.0,
        courses_per_100mm: 25.0,
        needle_pitch_mm: 4.0,
        yarn_tex: 180.0,
        thickness_mm: 2.0,
        relaxed_after_wash: true,
      },
    },
  });
  const fiPulloverZip = unpackZip(infantFairIslePullover.archive_base64, 'infant-fi-pullover', infantFairIslePullover.files);
  for (const role of ['front', 'back', 'left_sleeve', 'right_sleeve']) {
    const pieceEntry = [...fiPulloverZip.keys()].find((k) => k.endsWith(`${role}/pattern.knit.json`));
    assert(pieceEntry, `infant Fair Isle pullover ZIP must contain ${role}/pattern.knit.json`);
    const pieceDoc = JSON.parse(fiPulloverZip.get(pieceEntry).toString('utf8'));
    assert.equal(pieceDoc.metadata.stitch_texture, 'stranded_fair_isle');
  }

  // 28. Live measured beanie (rib_2x2) and trousers (garter) built via web/knit-body-design.js.
  const ribbedBeanieInput = buildBodyKnitInput({
    garment: 'beanie',
    machine: 'hand-knit-5.0mm',
    use_priors: false,
    name: 'wasm_rib2x2_beanie',
    wearer_age_class: 'infant_under3',
    cam_setting: '5.0',
    yarn_id: 'merino-worsted',
    wales_per_100mm: '20',
    courses_per_100mm: '25',
    needle_pitch_mm: '5.0',
    yarn_tex: '200',
    thickness_mm: '2.0',
    relaxed_after_wash: true,
    head_ease_mm: '-20',
    body_height_mm: '96',
    crown_depth_mm: '88',
    brim_rib_courses: '6',
    rib_kind: 'rib_2x2',
    carrier_id: '1',
  });
  assert.equal(ribbedBeanieInput.design.rib_kind, 'rib_2x2');
  const beanieRes = await sendOk({
    type: 'measured',
    model_bytes: new Uint8Array(),
    payload: {
      input_json: JSON.stringify(ribbedBeanieInput),
      measurements_json: JSON.stringify({
        schema: 'fabric-measurements/1',
        wearer: {age_months: 24},
        records: [
          {name: 'head', value_mm: 480, sigma_mm: 4.0, provenance: 'MEASURED_TAPE', method: 'synthetic test tape'},
        ],
      }),
    },
  });
  const beanieZip = unpackZip(beanieRes.archive_base64, 'rib2x2-beanie', beanieRes.files);
  const beanieDoc = JSON.parse(beanieZip.get('pattern.knit.json').toString('utf8'));
  assert.equal(beanieDoc.metadata.rib_kind, 'rib_2x2');
  assert.equal(beanieDoc.metadata.tube_structure, 'half_gauge_rib_2x2');

  const garterTrousersInput = buildBodyKnitInput({
    garment: 'trousers',
    machine: 'hand-knit-4.0mm',
    use_priors: false,
    name: 'wasm_garter_trousers',
    wearer_age_class: 'adult',
    cam_setting: '4.0',
    yarn_id: 'merino-dk',
    wales_per_100mm: '20',
    courses_per_100mm: '25',
    needle_pitch_mm: '4.0',
    yarn_tex: '120',
    thickness_mm: '2.0',
    relaxed_after_wash: true,
    waist_ease_mm: '10',
    hip_ease_mm: '20',
    thigh_ease_mm: '20',
    ankle_ease_mm: '0',
    leg_length_below_crotch_mm: '80',
    crotch_to_hip_mm: '40',
    hip_to_waist_mm: '40',
    cuff_rib_courses: '2',
    waist_rib_courses: '4',
    rib_kind: 'garter',
    left_leg_carrier: '1',
    right_leg_carrier: '2',
  });
  assert.equal(garterTrousersInput.design.rib_kind, 'garter');
  const trousersRes = await sendOk({
    type: 'measured',
    model_bytes: new Uint8Array(),
    payload: {
      input_json: JSON.stringify(garterTrousersInput),
      measurements_json: JSON.stringify({
        schema: 'fabric-measurements/1',
        wearer: {age_months: 360},
        records: [
          {name: 'waist', value_mm: 150, sigma_mm: 4.0, provenance: 'MEASURED_TAPE', method: 'synthetic test tape'},
          {name: 'hip', value_mm: 180, sigma_mm: 4.0, provenance: 'MEASURED_TAPE', method: 'synthetic test tape'},
          {name: 'thigh', value_mm: 100, sigma_mm: 4.0, provenance: 'MEASURED_TAPE', method: 'synthetic test tape'},
          {name: 'ankle', value_mm: 80, sigma_mm: 4.0, provenance: 'MEASURED_TAPE', method: 'synthetic test tape'},
        ],
      }),
    },
  });
  const trousersZip = unpackZip(trousersRes.archive_base64, 'garter-trousers', trousersRes.files);
  const trousersDoc = JSON.parse(trousersZip.get('pattern.knit.json').toString('utf8'));
  assert.equal(trousersDoc.metadata.rib_kind, 'garter');

  // 29. Section 2 panel rib_kind + open-neck Fair Isle, Section 3 Brother KH-930 Fair Isle pullover,
  //     and Section 7 inspection of unbranched vs divided-hem outline panels.
  const openNeckRib2x2FairIsle = await sendOk({
    type: 'panel',
    payload: {
      machine: 'hand-knit',
      gauge: {
        wales_per_100mm: 20.0,
        courses_per_100mm: 25.0,
        needle_pitch_mm: 4.0,
        yarn_tex: 180.0,
        thickness_mm: 2.0,
        relaxed_after_wash: true,
      },
      rib_kind: 'rib_2x2',
      texture: {
        kind: 'stranded_fair_isle',
        secondary_carrier: '3',
        secondary_yarn_id: 'merino-contrast',
        motif_rows: ['#.#.', '.#.#'],
        tile_wales: true,
        tile_courses: true,
        trap_long_floats: true,
      },
      panel: {
        name: 'wasm_open_neck_rib2x2_fi',
        wearer_age_class: 'child3_to14',
        hem_width_mm: 160.0,
        chest_width_mm: 160.0,
        length_mm: 120.0,
        armhole_depth_mm: 0.0,
        armhole_inset_total_mm: 0.0,
        neck_width_mm: 40.0,
        neck_depth_mm: 24.0,
        rib_hem_courses: 4,
        cam_setting: 7.0,
        yarn_id: 'merino-200tex',
        carrier_id: '1',
        has_hood_or_neck_drawstring: false,
      },
    },
  });
  assert.equal(openNeckRib2x2FairIsle.metadata.rib_kind, 'rib_2x2');
  assert.equal(openNeckRib2x2FairIsle.metadata.stitch_texture, 'stranded_fair_isle');
  await sendOk({
    type: 'export',
    payload: {
      machine: 'hand-knit',
      pattern_json: openNeckRib2x2FairIsle.pattern_json,
    },
  });

  const brotherPulloverQual = {
    ...kh930QualObj,
    id: 'wasm-kh930-pullover-qual',
    yarn_lot_id: 'merino-180tex',
    wales_per_100mm: 100.0 / 4.5,
    courses_per_100mm: 100.0 / 3.6,
    thickness_mm: 2.0,
    cam_stitch_setting: 6.0,
  };
  const brotherPullover = await sendOk({
    type: 'pullover',
    payload: {
      machine: 'brother-kh930-ayab',
      qualification_json: JSON.stringify(brotherPulloverQual),
      material_sha256: kh930MatSha,
      spec: {
        name: 'wasm_brother_ayab_fi_pullover',
        wearer_age_class: 'child3_to14',
        chest_girth_mm: 216,
        hem_girth_mm: 216,
        body_length_mm: 108,
        armhole_depth_mm: 36,
        sleeve_length_mm: 57.6,
        cuff_girth_mm: 72,
        neck_width_mm: 36,
        front_neck_depth_mm: 0,
        back_neck_depth_mm: 0,
        body_rib_courses: 0,
        cuff_rib_courses: 0,
        body_texture: {
          kind: 'stranded_fair_isle',
          secondary_carrier: 'B',
          secondary_yarn_id: 'merino-contrast',
          motif_rows: ['#.#.', '.#.#'],
          tile_wales: true,
          tile_courses: true,
          trap_long_floats: true,
        },
        cam_setting: 6.0,
        yarn_id: 'merino-180tex',
        carrier_id: 'A',
        max_seam_length_mismatch_mm: 8.0,
        has_hood_or_neck_drawstring: false,
      },
      gauge: {
        wales_per_100mm: 100.0 / 4.5,
        courses_per_100mm: 100.0 / 3.6,
        needle_pitch_mm: 4.5,
        yarn_tex: 180.0,
        thickness_mm: 2.0,
        relaxed_after_wash: true,
      },
    },
  });
  const brotherZip = unpackZip(brotherPullover.archive_base64, 'brother-fi-pullover', brotherPullover.files);
  for (const role of ['front', 'back', 'left_sleeve', 'right_sleeve']) {
    const pieceEntry = [...brotherZip.keys()].find((k) => k.endsWith(`${role}/pattern.knit.json`));
    assert(pieceEntry, `Brother pullover ZIP must contain ${role}/pattern.knit.json`);
    const pieceDoc = JSON.parse(brotherZip.get(pieceEntry).toString('utf8'));
    assert.equal(pieceDoc.metadata.bind_off_mode, 'manual_flatbed_bind_off');
    assert.equal(pieceDoc.metadata.stitch_texture, 'stranded_fair_isle');
  }
  assert(
    [...brotherZip.keys()].some((k) => k.endsWith('.png')),
    'Brother Fair Isle pullover ZIP must emit 1-bit AYAB needle-selection PNGs'
  );

  // Inspect unbranched outline (supported dimensions + gauge drift) vs divided-hem outline (unsupported).
  const flatOutline = await sendOk({
    type: 'outline',
    payload: {
      machine: 'kniterate-7e',
      gauge: {
        wales_per_100mm: 20.0,
        courses_per_100mm: 25.0,
        needle_pitch_mm: 25.4 / 7.0,
        yarn_tex: 200.0,
        relaxed_after_wash: true,
      },
      panel: {
        name: 'wasm_flat_outline',
        wearer_age_class: 'child3_to14',
        outline_mm: [[-40, 0], [40, 0], [50, 60], [-50, 60]],
        rib_hem_courses: 0,
        cam_setting: 7.0,
        yarn_id: 'merino-200tex',
        carrier_id: '1',
      },
    },
  });
  const flatInspect = await sendOk({
    type: 'inspect',
    payload: {
      pattern_json: flatOutline.pattern_json,
      options: {
        machines: ['kniterate-7e'],
        actual_gauge: {
          wales_per_100mm: 18.0,
          courses_per_100mm: 24.0,
          needle_pitch_mm: 25.4 / 7.0,
          yarn_tex: 200.0,
          relaxed_after_wash: true,
        },
      },
    },
  });
  assert.equal(flatInspect.report.dimensions.finished_dimensions_supported, true);
  assert.equal(flatInspect.report.dimensions.course_count, flatOutline.fidelity.formed_courses);
  assert(
    flatInspect.report.gauge_drift && Number.isFinite(flatInspect.report.gauge_drift.width_delta_mm),
    'unbranched outline inspection must report numeric gauge drift'
  );

  const dividedOutline = await sendOk({
    type: 'outline',
    payload: {
      machine: 'kniterate-7e',
      gauge: {
        wales_per_100mm: 20.0,
        courses_per_100mm: 25.0,
        needle_pitch_mm: 25.4 / 7.0,
        yarn_tex: 200.0,
        relaxed_after_wash: true,
      },
      panel: {
        name: 'wasm_divided_outline',
        wearer_age_class: 'child3_to14',
        outline_mm: [[-50, 0], [-15, 0], [-15, 40], [15, 40], [15, 0], [50, 0], [50, 100], [-50, 100]],
        rib_hem_courses: 0,
        cam_setting: 7.0,
        yarn_id: 'merino-200tex',
        carrier_id: '1',
      },
    },
  });
  const dividedInspect = await sendOk({
    type: 'inspect',
    payload: {
      pattern_json: dividedOutline.pattern_json,
      options: {
        machines: ['kniterate-7e'],
        actual_gauge: {
          wales_per_100mm: 18.0,
          courses_per_100mm: 24.0,
          needle_pitch_mm: 25.4 / 7.0,
          yarn_tex: 200.0,
          relaxed_after_wash: true,
        },
      },
    },
  });
  assert.equal(dividedInspect.report.dimensions.finished_dimensions_supported, false);
  assert.equal(dividedInspect.report.gauge_drift, undefined);

  // Live 3D stitch-centre surface mesher (no body): panel + divided-hem + exact verbatim result_json + refusals.
  for (const [label, source] of [
    ['unbranched_outline', flatOutline],
    ['divided_hem_outline', dividedOutline],
  ]) {
    const surfacePayload = { pattern_json: source.pattern_json };
    const surfaceReply = await send({ type: 'surface', payload: surfacePayload });
    assert.equal(surfaceReply.type, 'result', `${label} surface failed: ${JSON.stringify(surfaceReply)}`);
    const directSurfaceRaw = ftx.knit_surface_json(JSON.stringify(surfacePayload));
    const directSurface = JSON.parse(directSurfaceRaw);
    assert.equal(directSurface.ok, true);
    assert.deepEqual(surfaceReply.result, directSurface.result);
    assert.equal(typeof surfaceReply.result_json, 'string', `${label}: worker must forward verbatim result_json`);
    assert.equal(
      `{"ok":true,"result":${surfaceReply.result_json}}`,
      directSurfaceRaw,
      `${label}: forwarded result_json must match Rust knit_surface_json bytes verbatim`
    );
    const s = surfaceReply.result;
    assert.equal(s.schema, 'ftx-knit-surface/1');
    assert.equal(s.topology, 'panel');
    assert.equal(s.boundary_loop_count, 1);
    assert(s.vertex_count > 10 && s.triangle_count > 10 && s.area_m2 > 0);
    assert.equal(s.positions_m.length, s.vertex_count);
    assert.equal(s.kinds.length, s.vertex_count);
    assert.equal(s.contrast.length, s.vertex_count);
    for (const flag of ['hardware_execution_authorized', 'physical_knitting_validated', 'fit_claimed']) {
      assert.equal(s[flag], false, `${label} surface.${flag}`);
    }
  }
  for (const [payload, expected] of [
    [{ pattern_json: '{broken' }, 'invalid_document'],
    [{ pattern_json: flatOutline.pattern_json, max_vertices: 0 }, 'invalid_document'],
    [{ pattern_json: flatOutline.pattern_json, max_vertices: 10 }, 'budget_exceeded'],
  ]) {
    const refused = await sendRefusal({ type: 'surface', payload });
    assert.equal(refused.code, expected);
  }

  console.log(
    `check_knit_wasm.cjs: OK (stamp=${ftx.wasm_interface_stamp()}, ${requiredExports.length} exports verified live via web/knit-worker.js, ` +
    `wasm=${(wasmBytes.length / (1024 * 1024)).toFixed(2)} MiB raw / ${(wasmGzipBytes / (1024 * 1024)).toFixed(2)} MiB gzip, ` +
    `live workflows including saved-pattern inspection, structured refusals and ZIP SHA-256 manifests passed)`
  );
})().catch((err) => {
  console.error(err);
  process.exit(1);
});
