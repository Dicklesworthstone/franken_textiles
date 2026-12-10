//! GarmentCode JSON (`docs/spec/03` §7.11): the net sew-line shapes of every simulated instance as panels with
//! relative-curvature edges, and the seams as 1:1 stitches after splitting multi-edge sides at matched arclength
//! points (notches included), for a 3D sewing check in GarmentCode.

use std::collections::{BTreeMap, BTreeSet};

use ftx_core::curve::{abs_to_rel, curve_points, rel_to_abs};
use ftx_core::polyline::{cumulative, polyline_length};
use ftx_core::{Refusal, RefusalCode, Vec2, det, np, py};
use ftx_pattern::Instance;
use serde_json::Value;

use crate::ctx::Ctx;
use crate::pyjson::PyJson;

#[derive(Clone, Debug)]
struct Seg {
    /// 1 line, 2 quadratic, 3 cubic (the Bézier degree).
    degree: usize,
    ctrl: Vec<Vec2>,
    edge: String,
    length: f64,
    id: u64,
}

/// A Bézier in Bernstein form at parameters `ts`, summed term by term like the reference.
fn bez(ctrl: &[Vec2], ts: &[f64]) -> Vec<Vec2> {
    let k = ctrl.len() - 1;
    let pow = |x: f64, e: usize| match e {
        0 => 1.0,
        1 => x,
        2 => x * x,
        3 => det::cube(x),
        _ => det::powi(x, e as i32),
    };
    let comb =
        |n: usize, r: usize| (0..r).fold(1u64, |a, i| a * (n - i) as u64 / (i as u64 + 1)) as f64;
    ts.iter()
        .map(|&t| {
            let mut out = Vec2::ZERO;
            for (i, c) in ctrl.iter().enumerate() {
                let w = comb(k, i) * pow(t, i) * pow(1.0 - t, k - i);
                out.x += w * c.x;
                out.y += w * c.y;
            }
            out
        })
        .collect()
}

fn seg_len(s: &Seg) -> f64 {
    if s.degree == 1 {
        let d = s.ctrl[1] - s.ctrl[0];
        return (d.x * d.x + d.y * d.y).sqrt();
    }
    polyline_length(&bez(&s.ctrl, &np::linspace(0.0, 1.0, 201)))
}

struct Ids(u64);

impl Ids {
    fn next(&mut self) -> u64 {
        self.0 += 1;
        self.0
    }
}

/// Split at arclength fraction `u`: a line at that point, a Bézier at the parameter found by interpolating 801
/// samples, by de Casteljau.
fn split_seg(s: &Seg, u: f64, ids: &mut Ids) -> (Seg, Seg) {
    let mk = |degree, ctrl: Vec<Vec2>, ids: &mut Ids| {
        let mut seg = Seg {
            degree,
            ctrl,
            edge: s.edge.clone(),
            length: 0.0,
            id: ids.next(),
        };
        seg.length = seg_len(&seg);
        seg
    };
    if s.degree == 1 {
        let m = s.ctrl[0] + (s.ctrl[1] - s.ctrl[0]) * u;
        return (
            mk(1, vec![s.ctrl[0], m], ids),
            mk(1, vec![m, s.ctrl[1]], ids),
        );
    }
    let ts = np::linspace(0.0, 1.0, 801);
    let cum = cumulative(&bez(&s.ctrl, &ts));
    let t = np::interp(u * cum[cum.len() - 1], &cum, &ts);
    let mut pts = s.ctrl.clone();
    let (mut left, mut right) = (vec![pts[0]], vec![pts[pts.len() - 1]]);
    while pts.len() > 1 {
        pts = pts
            .windows(2)
            .map(|w| w[0] * (1.0 - t) + w[1] * t)
            .collect();
        left.push(pts[0]);
        right.push(pts[pts.len() - 1]);
    }
    right.reverse();
    (mk(s.degree, left, ids), mk(s.degree, right, ids))
}

fn edge_segs(inst: &Instance, eid: &str, ids: &mut Ids) -> Result<Vec<Seg>, Refusal> {
    let bad = |m: String| Refusal::new(RefusalCode::InvalidDocument, m);
    let e = inst.edge(eid).map_err(|x| bad(x.to_string()))?;
    let get = |v: &str| {
        inst.verts
            .get(v)
            .ok_or_else(|| bad(format!("{}: no vertex {v}", inst.id)))
    };
    let (p0, p1) = (get(&e.from)?, get(&e.to)?);
    if !p0.is_finite() || !p1.is_finite() {
        return Err(Refusal::new(
            RefusalCode::NonFinite,
            format!("{}: edge {eid} has non-finite endpoint", inst.id),
        ));
    }
    let kind = e
        .curve
        .as_ref()
        .map_or(Ok(ftx_core::curve::CurveKind::Line), ftx_core::Curve::kind)
        .map_err(|x| bad(x.to_string()))?;
    let mut segs = Vec::new();
    match kind {
        ftx_core::curve::CurveKind::Line => segs.push((1, vec![p0, p1])),
        ftx_core::curve::CurveKind::Quad | ftx_core::curve::CurveKind::Cubic => {
            let need = if kind == ftx_core::curve::CurveKind::Quad {
                1
            } else {
                2
            };
            let c = e
                .curve
                .as_ref()
                .map(ftx_core::Curve::controls)
                .unwrap_or_default();
            if c.len() != need {
                return Err(bad(format!(
                    "{}: edge {eid}: {} curve needs {need} control points (got {})",
                    inst.id,
                    kind.as_str(),
                    c.len()
                )));
            }
            let mut ctrl = vec![p0];
            ctrl.extend(c.iter().map(|&th| rel_to_abs(p0, p1, th)));
            ctrl.push(p1);
            segs.push((ctrl.len() - 1, ctrl));
        }
        ftx_core::curve::CurveKind::Poly => {
            let pts =
                curve_points(p0, p1, e.curve.as_ref(), 200).map_err(|x| bad(x.to_string()))?;
            segs.extend(pts.windows(2).map(|w| (1, vec![w[0], w[1]])));
        }
    }
    segs.into_iter()
        .map(|(degree, ctrl)| {
            if ctrl.iter().any(|p| !p.is_finite()) {
                return Err(Refusal::new(
                    RefusalCode::NonFinite,
                    format!("{}: edge {eid} produced non-finite curve controls", inst.id),
                ));
            }
            let mut s = Seg {
                degree,
                ctrl,
                edge: eid.to_string(),
                length: 0.0,
                id: ids.next(),
            };
            s.length = seg_len(&s);
            if !s.length.is_finite() {
                return Err(Refusal::new(
                    RefusalCode::NonFinite,
                    format!("{}: edge {eid} length is not finite", inst.id),
                ));
            }
            Ok(s)
        })
        .collect()
}

type Segs = BTreeMap<String, Vec<Seg>>;

/// Split a seam side's segments at side fractions `fr`; the side's sub-segments in order.
fn split_side(segs: &mut Segs, eids: &[String], fr: &[f64], ids: &mut Ids) -> Vec<Seg> {
    let flat: Vec<(String, Seg)> = eids
        .iter()
        .flat_map(|e| segs[e].iter().map(move |s| (e.clone(), s.clone())))
        .collect();
    let tot: f64 = flat.iter().map(|(_, s)| s.length).sum();
    if !tot.is_finite() || tot <= 0.0 {
        return flat.into_iter().map(|(_, s)| s).collect();
    }
    let mut acc = 0.0;
    let mut new: BTreeMap<String, Vec<Seg>> =
        eids.iter().map(|e| (e.clone(), Vec::new())).collect();
    for (e, s) in flat {
        let (f0, f1) = (acc / tot, (acc + s.length) / tot);
        acc += s.length;
        let local: Vec<f64> = fr
            .iter()
            .filter(|&&f| f0 + 1e-9 < f && f < f1 - 1e-9)
            .map(|&f| (f - f0) / (f1 - f0))
            .collect();
        let (mut cur, mut done) = (s, 0.0);
        for u in local {
            let uu = (u - done) / (1.0 - done);
            let (left, right) = split_seg(&cur, uu, ids);
            if let Some(v) = new.get_mut(&e) {
                v.push(left);
            }
            cur = right;
            done = u;
        }
        if let Some(v) = new.get_mut(&e) {
            v.push(cur);
        }
    }
    let mut out = Vec::new();
    for e in eids {
        let v = new.remove(e).unwrap_or_default();
        out.extend(v.iter().cloned());
        segs.insert(e.clone(), v);
    }
    out
}

/// The GarmentCode file `<S>.garmentcode.json`, its name and the manifest entry (panels, stitches, warnings).
///
/// # Errors
/// A malformed edge or curve; a stitch naming a sub-edge no panel kept (the reference raises there too).
pub fn export_garmentcode(ctx: &Ctx) -> Result<(String, String, PyJson), Refusal> {
    let pat = ctx.pattern;
    if !pat.build_errors.is_empty() {
        return Err(Refusal::new(
            RefusalCode::InvalidDocument,
            format!(
                "cannot export GarmentCode for malformed pattern: {}",
                pat.build_errors.join("; ")
            ),
        ));
    }
    let raw = pat.raw();
    let insts: Vec<&Instance> = pat
        .instances
        .iter()
        .filter(|i| raw["pieces"][i.piece_index].get("sim") != Some(&Value::Bool(false)))
        .collect();
    let mut ids = Ids(0);
    let mut segs: BTreeMap<String, Segs> = BTreeMap::new();
    for inst in &insts {
        let mut m = Segs::new();
        for e in &inst.edges {
            m.insert(e.id.clone(), edge_segs(inst, &e.id, &mut ids)?);
        }
        segs.insert(inst.id.clone(), m);
    }
    let mut warnings: Vec<String> = Vec::new();
    struct Plan {
        seam_id: String,
        ia: String,
        ea: Vec<String>,
        sa: Vec<f64>,
        ib: String,
        eb: Vec<String>,
        sb_own: Vec<f64>,
        rev: bool,
    }
    let mut plan = Vec::new();
    let seams = raw["seams"].as_array().cloned().unwrap_or_default();
    for seam in &seams {
        let sid = match seam.get("id") {
            Some(Value::String(s)) => s.clone(),
            Some(v) => v.to_string(),
            None => "None".to_string(),
        };
        let (a_ref, b_ref) = (
            seam["a"].as_str().unwrap_or(""),
            seam["b"].as_str().unwrap_or(""),
        );
        let (ia, ea) = match pat.side(a_ref) {
            Ok((i, e)) => (i, e),
            Err(err) => {
                warnings.push(format!("seam {sid}: {err}"));
                continue;
            }
        };
        let (ib, eb) = match pat.side(b_ref) {
            Ok((i, e)) => (i, e),
            Err(err) => {
                warnings.push(format!("seam {sid}: {err}"));
                continue;
            }
        };
        if !segs.contains_key(&ia.id) || !segs.contains_key(&ib.id) {
            warnings.push(format!(
                "seam {sid}: instance excluded from simulation (sim: false)"
            ));
            continue;
        }
        let bounds = |iid: &str, eids: &[String]| -> (Vec<f64>, f64) {
            let ls: Vec<f64> = eids
                .iter()
                .flat_map(|e| segs[iid][e].iter().map(|s| s.length))
                .collect();
            let tot: f64 = ls.iter().sum();
            if !tot.is_finite() || tot <= 0.0 {
                return (Vec::new(), 0.0);
            }
            let cs = np::cumsum(&ls);
            (
                cs[..cs.len().saturating_sub(1)]
                    .iter()
                    .map(|c| c / tot)
                    .collect(),
                tot,
            )
        };
        let (ba, la) = bounds(&ia.id, &ea);
        let (bb_own, lb) = bounds(&ib.id, &eb);
        if la <= 0.0 || lb <= 0.0 {
            warnings.push(format!("seam {sid}: zero-length side"));
            continue;
        }
        let rev = seam.get("reverse").is_none_or(ftx_pattern::doc::truthy);
        let na = pat.notch_fractions(a_ref).unwrap_or_default();
        let mut nb = pat.notch_fractions(b_ref).unwrap_or_default();
        if rev {
            nb = nb.iter().map(|f| 1.0 - f).collect();
            nb.sort_by(f64::total_cmp);
        }
        let (ka, kb) = if !na.is_empty() && na.len() == nb.len() {
            let mut ka = vec![0.0];
            ka.extend(&na);
            ka.push(1.0);
            let mut kb = vec![0.0];
            kb.extend(&nb);
            kb.push(1.0);
            (ka, kb)
        } else {
            (vec![0.0, 1.0], vec![0.0, 1.0])
        };
        let bb: Vec<f64> = if rev {
            let mut v: Vec<f64> = bb_own.iter().map(|f| 1.0 - f).collect();
            v.sort_by(f64::total_cmp);
            v
        } else {
            bb_own
        };
        let to_b = |f: f64| np::interp(f, &ka, &kb);
        let to_a = |f: f64| np::interp(f, &kb, &ka);
        let mut cands: Vec<(f64, f64, String)> =
            ba.iter().map(|&f| (f, to_b(f), "a".to_string())).collect();
        cands.extend(bb.iter().map(|&f| (to_a(f), f, "b".to_string())));
        cands.extend(
            ka[1..ka.len() - 1]
                .iter()
                .zip(&kb[1..kb.len() - 1])
                .map(|(&fa, &fb)| (fa, fb, "k".to_string())),
        );
        cands.sort_by(|x, y| {
            x.0.total_cmp(&y.0)
                .then(x.1.total_cmp(&y.1))
                .then(x.2.cmp(&y.2))
        });
        let tol = 0.05 / la.max(1e-9);
        let mut pairs: Vec<(f64, f64, String)> = Vec::new();
        for (fa, fb, src) in cands {
            if fa <= tol || fa >= 1.0 - tol {
                continue;
            }
            match pairs.last_mut() {
                Some(last) if (fa - last.0).abs() <= tol => {
                    let na_ = if src == "a" { fa } else { last.0 };
                    let nb_ = if src == "b" { fb } else { last.1 };
                    *last = (na_, nb_, format!("{}{src}", last.2));
                }
                _ => pairs.push((fa, fb, src)),
            }
        }
        let sa: Vec<f64> = pairs.iter().map(|p| p.0).collect();
        let aligned: Vec<f64> = pairs.iter().map(|p| p.1).collect();
        let sb_own = if rev {
            let mut v: Vec<f64> = aligned.iter().map(|f| 1.0 - f).collect();
            v.sort_by(f64::total_cmp);
            v
        } else {
            aligned
        };
        plan.push(Plan {
            seam_id: sid,
            ia: ia.id.clone(),
            ea,
            sa,
            ib: ib.id.clone(),
            eb,
            sb_own,
            rev,
        });
    }
    let mut sides: Vec<(Vec<u64>, Vec<u64>, bool)> = Vec::new();
    for p in &plan {
        let Some(ma) = segs.get_mut(&p.ia) else {
            continue;
        };
        let a = split_side(ma, &p.ea, &p.sa, &mut ids);
        let Some(mb) = segs.get_mut(&p.ib) else {
            continue;
        };
        let b = split_side(mb, &p.eb, &p.sb_own, &mut ids);
        if a.len() != b.len() {
            warnings.push(format!(
                "seam {}: could not pair sub-edges ({} vs {})",
                p.seam_id,
                a.len(),
                b.len()
            ));
            continue;
        }
        sides.push((
            a.iter().map(|s| s.id).collect(),
            b.iter().map(|s| s.id).collect(),
            p.rev,
        ));
    }
    let mut panels = Vec::new();
    let mut order = Vec::new();
    let mut edge_map = Vec::new();
    let reserved_names: BTreeSet<String> =
        insts.iter().map(|inst| inst.id.replace('.', "_")).collect();
    let has_name_collisions = reserved_names.len() != insts.len();
    let mut used_names = BTreeSet::new();
    let mut instance_map = Vec::new();
    let mut index: BTreeMap<u64, (String, usize)> = BTreeMap::new();
    let top = raw
        .get("placement3d")
        .filter(|v| v.is_object())
        .cloned()
        .unwrap_or(Value::Null);
    for inst in &insts {
        let base = inst.id.replace('.', "_");
        let name = if used_names.insert(base.clone()) {
            base
        } else {
            // Generated suffixes must not displace another physical panel's ordinary name,
            // including one encountered later in instance order.
            let mut suffix = 2usize;
            loop {
                let candidate = format!("{base}_{suffix}");
                if !reserved_names.contains(&candidate) && used_names.insert(candidate.clone()) {
                    break candidate;
                }
                suffix += 1;
            }
        };
        instance_map.push((name.clone(), PyJson::str(&inst.id)));
        let flat: Vec<&Seg> = inst
            .edges
            .iter()
            .flat_map(|e| segs[&inst.id][&e.id].iter())
            .collect();
        let n = flat.len();
        let mut verts = Vec::new();
        let mut edges = Vec::new();
        let mut emap = Vec::new();
        for (k, s) in flat.iter().enumerate() {
            verts.push(PyJson::floats(&[
                py::round(s.ctrl[0].x / 10.0, 5),
                py::round(s.ctrl[0].y / 10.0, 5),
            ]));
            let mut ed = vec![(
                "endpoints",
                PyJson::List(vec![
                    PyJson::Int(k as i64),
                    PyJson::Int(((k + 1) % n) as i64),
                ]),
            )];
            if s.degree > 1 {
                let (a, b) = (s.ctrl[0], s.ctrl[s.ctrl.len() - 1]);
                let params: Vec<PyJson> = s.ctrl[1..s.ctrl.len() - 1]
                    .iter()
                    .map(|&c| {
                        let [t, h] = abs_to_rel(a, b, c).unwrap_or([0.0, 0.0]);
                        PyJson::floats(&[py::round(t, 6), py::round(h, 6)])
                    })
                    .collect();
                ed.push((
                    "curvature",
                    PyJson::dict(vec![
                        (
                            "type",
                            PyJson::str(if s.degree == 2 { "quadratic" } else { "cubic" }),
                        ),
                        ("params", PyJson::List(params)),
                    ]),
                ));
            }
            edges.push(PyJson::dict(ed));
            emap.push(PyJson::str(&s.edge));
            index.insert(s.id, (name.clone(), k));
        }
        let piece_pl = &raw["pieces"][inst.piece_index]["placement3d"];
        let mut pl = match piece_pl {
            Value::Object(o) => o
                .get(&inst.id)
                .or_else(|| o.get(inst.side.as_str()))
                .cloned()
                .unwrap_or_else(|| piece_pl.clone()),
            _ => Value::Null,
        };
        if let Some(t) = top
            .get(&inst.id)
            .filter(|t| t.as_object().is_some_and(|o| !o.is_empty()))
        {
            pl = t.clone();
        }
        let vec3 = |key: &str, scale: f64, digits: usize| -> PyJson {
            let v: Vec<f64> = pl
                .get(key)
                .and_then(Value::as_array)
                .map(|a| a.iter().filter_map(Value::as_f64).collect())
                .unwrap_or_else(|| vec![0.0, 0.0, 0.0]);
            PyJson::floats(
                &v.iter()
                    .map(|x| {
                        if scale != 1.0 {
                            py::round(x / scale, digits)
                        } else {
                            *x
                        }
                    })
                    .collect::<Vec<_>>(),
            )
        };
        panels.push((
            name.clone(),
            PyJson::dict(vec![
                ("translation", vec3("translation", 10.0, 4)),
                ("rotation", vec3("rotation", 1.0, 0)),
                ("vertices", PyJson::List(verts)),
                ("edges", PyJson::List(edges)),
            ]),
        ));
        order.push(PyJson::str(&name));
        edge_map.push((name, PyJson::List(emap)));
    }
    let mut stitches = Vec::new();
    for (a, b, rev) in &sides {
        let k_n = a.len();
        for k in 0..k_n {
            let sb = if *rev { b[k_n - 1 - k] } else { b[k] };
            let side = |id: u64| -> Result<PyJson, Refusal> {
                let (p, e) = index.get(&id).ok_or_else(|| {
                    Refusal::new(
                        RefusalCode::InvalidDocument,
                        "a stitch names a sub-edge no panel kept",
                    )
                })?;
                Ok(PyJson::dict(vec![
                    ("panel", PyJson::str(p)),
                    ("edge", PyJson::Int(*e as i64)),
                ]))
            };
            let mut st = vec![side(a[k])?, side(sb)?];
            if !rev {
                st.push(PyJson::str("right_wrong"));
            }
            stitches.push(PyJson::List(st));
        }
    }
    let (n_panels, n_stitches, n_warnings) = (panels.len(), stitches.len(), warnings.len());
    let mut metadata = PyJson::dict(vec![
        ("source_schema", PyJson::from_value(raw.get("schema").unwrap_or(&Value::Null))),
        ("style", PyJson::str(&ctx.style)),
        ("size", PyJson::str(&ctx.size)),
        ("edge_map", PyJson::Dict(edge_map)),
        ("warnings", PyJson::List(warnings.into_iter().map(PyJson::Str).collect())),
        (
            "notes",
            PyJson::List(
                [
                    "net sew-line shapes only: no seam allowance, notches, grain, internal lines or decor",
                    "multi-edge seam sides are split at matched arclength points (incl. notches) into 1:1 stitches",
                    "poly edges become straight sub-edges; translation/rotation are zero unless placement3d is given",
                    "loops are CCW as drafted (public side toward +z for rotation 0)",
                ]
                .iter()
                .map(|s| PyJson::str(*s))
                .collect(),
            ),
        ),
    ]);
    if has_name_collisions {
        metadata.set("instance_map", PyJson::Dict(instance_map));
    }
    let spec = PyJson::dict(vec![
        (
            "pattern",
            PyJson::dict(vec![
                ("panels", PyJson::Dict(panels)),
                ("stitches", PyJson::List(stitches)),
                ("panel_order", PyJson::List(order)),
            ]),
        ),
        ("parameters", PyJson::Dict(Vec::new())),
        ("parameter_order", PyJson::List(Vec::new())),
        (
            "properties",
            PyJson::dict(vec![
                ("curvature_coords", PyJson::str("relative")),
                ("normalize_panel_translation", PyJson::Bool(false)),
                ("normalized_edge_loops", PyJson::Bool(true)),
                ("units_in_meter", PyJson::Int(100)),
            ]),
        ),
        ("fabric_pattern_export", metadata),
    ]);
    let name = format!("{}.garmentcode.json", ctx.style);
    let entry = PyJson::dict(vec![
        ("file", PyJson::str(&name)),
        ("panels", PyJson::Int(n_panels as i64)),
        ("stitches", PyJson::Int(n_stitches as i64)),
        ("warnings", PyJson::Int(n_warnings as i64)),
    ]);
    Ok((name, spec.dumps(Some(1)) + "\n", entry))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ExportOptions;
    use ftx_pattern::Pattern;

    #[test]
    fn export_garmentcode_warns_on_zero_length_seam_side_instead_of_emitting_nan() {
        let doc = serde_json::json!({
            "schema": "fabric-pattern/1",
            "style": "ZEROSEAM",
            "units": "mm",
            "meta": {"size_label": "2T", "sa_mm": 10},
            "pieces": [
                {
                    "id": "a",
                    "name": "A",
                    "vertices": {"v0": [0, 0], "v1": [0, 0], "v2": [100, 0], "v3": [100, 100]},
                    "edges": [
                        {"id": "e0", "from": "v0", "to": "v1"},
                        {"id": "e1", "from": "v1", "to": "v2"},
                        {"id": "e2", "from": "v2", "to": "v3"},
                        {"id": "e3", "from": "v3", "to": "v0"}
                    ],
                    "cut": {"qty": 1}
                },
                {
                    "id": "b",
                    "name": "B",
                    "vertices": {"v0": [0, 0], "v1": [100, 0], "v2": [100, 100], "v3": [0, 100]},
                    "edges": [
                        {"id": "e0", "from": "v0", "to": "v1"},
                        {"id": "e1", "from": "v1", "to": "v2"},
                        {"id": "e2", "from": "v2", "to": "v3"},
                        {"id": "e3", "from": "v3", "to": "v0"}
                    ],
                    "cut": {"qty": 1}
                }
            ],
            "seams": [{"id": "s_zero", "a": "a/e0", "b": "b/e0"}]
        });
        let pat = Pattern::new(doc);
        let ctx = Ctx::new(&pat, ExportOptions::default()).unwrap();
        let (_name, text, entry) = export_garmentcode(&ctx).unwrap();
        let parsed: Value = serde_json::from_str(&text).unwrap();
        let warns = parsed["fabric_pattern_export"]["warnings"]
            .as_array()
            .unwrap();
        assert!(
            warns
                .iter()
                .any(|w| w.as_str().is_some_and(|s| s.contains("zero-length"))),
            "expected zero-length warning, got {warns:?}"
        );
        assert_eq!(entry.get("stitches"), Some(&PyJson::Int(0)));
    }

    #[test]
    fn export_garmentcode_refuses_overflowing_edges_and_curve_controls() {
        let huge_edge = serde_json::json!({
            "schema": "fabric-pattern/1",
            "style": "HUGEGC",
            "units": "mm",
            "meta": {"size_label": "2T", "sa_mm": 0},
            "pieces": [{
                "id": "p",
                "name": "P",
                "vertices": {"v0": [0, 0], "v1": [1e308, 1e308], "v2": [0, 100]},
                "edges": [
                    {"id": "e0", "from": "v0", "to": "v1"},
                    {"id": "e1", "from": "v1", "to": "v2"},
                    {"id": "e2", "from": "v2", "to": "v0"}
                ],
                "cut": {"qty": 1}
            }]
        });
        let pat = Pattern::new(huge_edge);
        let ctx = Ctx::new(&pat, ExportOptions::default()).unwrap();
        let err = export_garmentcode(&ctx).unwrap_err();
        assert_eq!(err.code, RefusalCode::NonFinite);

        let huge_ctrl = serde_json::json!({
            "schema": "fabric-pattern/1",
            "style": "HUGECTRL",
            "units": "mm",
            "meta": {"size_label": "2T", "sa_mm": 0},
            "pieces": [{
                "id": "p",
                "name": "P",
                "vertices": {"v0": [0, 0], "v1": [100, 0], "v2": [50, 100]},
                "edges": [
                    {"id": "e0", "from": "v0", "to": "v1", "curve": {"type": "quad", "c": [[1e308, 1e308]]}},
                    {"id": "e1", "from": "v1", "to": "v2"},
                    {"id": "e2", "from": "v2", "to": "v0"}
                ],
                "cut": {"qty": 1}
            }]
        });
        let pat = Pattern::new(huge_ctrl);
        let ctx = Ctx::new(&pat, ExportOptions::default()).unwrap();
        let err = export_garmentcode(&ctx).unwrap_err();
        assert_eq!(err.code, RefusalCode::NonFinite);
    }

    #[test]
    fn export_garmentcode_refuses_mismatched_bezier_control_counts() {
        for (kind, controls) in [
            ("quad", serde_json::json!([])),
            (
                "quad",
                serde_json::json!([[0.25, 0.1], [0.5, 0.2], [0.75, 0.1]]),
            ),
            ("cubic", serde_json::json!([[0.5, 0.2]])),
            (
                "cubic",
                serde_json::json!([[0.2, 0.1], [0.4, 0.2], [0.6, 0.2], [0.8, 0.1]]),
            ),
        ] {
            let doc = serde_json::json!({
                "schema": "fabric-pattern/1",
                "style": "BADBEZ",
                "units": "mm",
                "meta": {"size_label": "2T", "sa_mm": 0},
                "pieces": [{
                    "id": "p",
                    "name": "P",
                    "vertices": {"v0": [0, 0], "v1": [100, 0], "v2": [50, 100]},
                    "edges": [
                        {"id": "e0", "from": "v0", "to": "v1", "curve": {"type": kind, "c": controls}},
                        {"id": "e1", "from": "v1", "to": "v2"},
                        {"id": "e2", "from": "v2", "to": "v0"}
                    ],
                    "cut": {"qty": 1}
                }]
            });
            let pat = Pattern::new(doc);
            let ctx = Ctx::new(&pat, ExportOptions::default()).unwrap();
            let err = export_garmentcode(&ctx).unwrap_err();
            assert_eq!(
                err.code,
                RefusalCode::InvalidDocument,
                "{kind} with {controls} should refuse as InvalidDocument, got {err:?}"
            );
            assert!(
                err.message.contains("control points"),
                "unexpected message: {}",
                err.message
            );
        }
        // Defense-in-depth: edge_segs itself refuses mismatched Bézier controls on an Instance.
        let mut pat = Pattern::new(serde_json::json!({
            "schema": "fabric-pattern/1",
            "style": "DIRECTBEZ",
            "units": "mm",
            "meta": {"size_label": "2T", "sa_mm": 0},
            "pieces": [{
                "id": "p",
                "name": "P",
                "vertices": {"v0": [0, 0], "v1": [100, 0], "v2": [50, 100]},
                "edges": [
                    {"id": "e0", "from": "v0", "to": "v1", "curve": {"type": "quad", "c": [[0.5, 0.2]]}},
                    {"id": "e1", "from": "v1", "to": "v2"},
                    {"id": "e2", "from": "v2", "to": "v0"}
                ],
                "cut": {"qty": 1}
            }]
        }));
        pat.instances[0].edges[0].curve = Some(ftx_core::Curve::new(
            ftx_core::curve::CurveKind::Quad,
            vec![[0.2, 0.1], [0.5, 0.2], [0.8, 0.1]],
        ));
        let ctx = Ctx::new(&pat, ExportOptions::default()).unwrap();
        let err = export_garmentcode(&ctx).unwrap_err();
        assert_eq!(err.code, RefusalCode::InvalidDocument);
        assert!(err.message.contains("control points"), "{}", err.message);
    }
}
