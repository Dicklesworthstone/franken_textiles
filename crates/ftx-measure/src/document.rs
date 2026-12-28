//! Whole-document evidence fusion and the explicitly synthetic reference wearer (A.6.4, A.8).

use crate::{
    NAMES, age_from_stature, canonical_name, cdc_stature, definition, fuse_one, invalid,
    make_record, normalize_record, priors_for, size_chart, unit, validate,
};
use ftx_core::{Refusal, py};
use serde_json::{Map, Value, json};
use std::collections::{BTreeMap, BTreeSet};

/// Recomputes all fused values from original records; never trusts a stale `fused` cache.
/// Disabled priors still supply sanity bounds to measured values. Explicit user priors remain
/// available, including outside the built-in chart's stature range.
///
/// A file whose `chart_priors` is `false` is always fused without them. The draft, the body check, the drape and a
/// round each fuse the records again, so a choice made in only one of them would cut for one body and drape on another.
pub fn fuse(data: &Value, use_priors: bool) -> Result<Value, Refusal> {
    let errors = validate(data);
    if !errors.is_empty() {
        return Err(invalid(format!(
            "invalid measurement file: {}",
            errors.join("; ")
        )));
    }
    let use_priors = use_priors && data["chart_priors"] != false;
    let mut grouped: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut excluded: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let mut normalized = BTreeSet::new();
    for record in data["records"].as_array().unwrap() {
        let (r, status) = normalize_record(record)?;
        let name = r["name"].as_str().unwrap().to_string();
        if status == "excluded" {
            excluded
                .entry(name)
                .or_default()
                .push(r["note"].as_str().unwrap().into());
            continue;
        }
        if status == "normalized" {
            normalized.insert(name.clone());
        }
        grouped.entry(name).or_default().push(r);
    }
    // The gate asks for the `inseam` and the `outseam`; the body fit and the drafting read `crotch_height` and
    // `waist_height`. The reference never connects them, so its size chart overrules both tapes (native
    // exceptions, `ftx-ztpt` and `ftx-9129`). The first pair is one ISO 8559-1 distance (5.1.15). The second
    // differs by the chart's own 1 cm (`priors_for`), which the reference calls uncertain, hence the extra σ (mm).
    let guess = |r: &Value| r["provenance"] == "CHART_PRIOR" || r["provenance"] == "MODEL_FIT";
    for (height, tape, step, why) in [
        (
            "crotch_height",
            "inseam",
            None,
            "from the inseam, the same distance",
        ),
        (
            "waist_height",
            "outseam",
            Some((-10.0, 10.0)),
            "from the outseam: -10 mm, σ+10 (the tape follows the hip)",
        ),
    ] {
        let own = grouped.get(height).is_some_and(|rs| !rs.iter().all(guess));
        let Some(records) = grouped.get(tape).filter(|_| !own) else {
            continue;
        };
        let taped: Vec<Value> = records
            .iter()
            .filter(|r| !guess(r))
            .map(|r| {
                let mut r = r.clone();
                r["name"] = json!(height);
                if let Some((offset, extra)) = step
                    && let (Some(value), Some(sigma)) =
                        (r["value_mm"].as_f64(), r["sigma_mm"].as_f64())
                {
                    r["value_mm"] = json!(value + offset);
                    r["sigma_mm"] = json!(ftx_core::det::hypot(sigma, extra));
                }
                let note = r["note"]
                    .as_str()
                    .map_or(String::new(), |n| format!("; {n}"));
                r["note"] = json!(format!("{why}{note}"));
                r
            })
            .collect();
        if !taped.is_empty() {
            grouped.entry(height.into()).or_default().extend(taped);
        }
    }
    let wearer = &data["wearer"];
    let age = wearer["age_months"].as_f64();
    let sex = wearer["sex"].as_str();
    let heights = grouped.get("stature").map(Vec::as_slice).unwrap_or(&[]);
    let measured: Vec<Value> = heights
        .iter()
        .filter(|r| r["provenance"] != "CHART_PRIOR")
        .cloned()
        .collect();
    let (stature, stature_source) = if !measured.is_empty() {
        (
            fuse_one("stature", &measured, None, false)?.and_then(|r| r["value_mm"].as_f64()),
            "fused stature records",
        )
    } else if let Some(p) = heights.iter().find(|r| r["provenance"] == "CHART_PRIOR") {
        (p["value_mm"].as_f64(), "stature CHART_PRIOR record")
    } else if let Some(h) = wearer["stature_mm"].as_f64() {
        (Some(h), "wearer.stature_mm")
    } else if let Some(age) = age {
        (
            Some(cdc_stature(age, sex)?.0),
            "CDC P50 for age (stature not measured)",
        )
    } else {
        (None, "none")
    };
    let (priors, notes) = match stature {
        Some(h) => match size_chart(h, wearer) {
            Ok(p) => (p, Vec::<String>::new()),
            Err(e) => (json!({}), vec![e.message]),
        },
        None => (
            json!({}),
            vec!["no stature or age: no chart priors or sanity bounds".into()],
        ),
    };
    let names = NAMES
        .into_iter()
        .map(str::to_string)
        .chain(grouped.keys().filter(|n| definition(n).is_none()).cloned());
    let mut fused = Map::new();
    for name in names {
        let records = grouped.get(&name).map(Vec::as_slice).unwrap_or(&[]);
        let mut evidence: Vec<Value> = records
            .iter()
            .filter(|r| r["provenance"] != "CHART_PRIOR")
            .cloned()
            .collect();
        let sk = format!("sigma_{}", unit(&name));
        let user_prior = records
            .iter()
            .filter(|r| r["provenance"] == "CHART_PRIOR")
            .min_by(|a, b| {
                a[&sk]
                    .as_f64()
                    .unwrap()
                    .total_cmp(&b[&sk].as_f64().unwrap())
            });
        // A numeric wearer height is explicitly supplied evidence, even without an age or charts.
        if name == "stature"
            && evidence.is_empty()
            && user_prior.is_none()
            && let Some(h) = wearer["stature_mm"].as_f64()
        {
            let mut r = make_record(
                "stature",
                h,
                10.0,
                wearer["stature_provenance"]
                    .as_str()
                    .unwrap_or("MEASURED_TAPE"),
                "wearer.stature_mm",
                None,
                "",
            )?;
            r["note"] = json!("from the wearer block");
            evidence.push(r);
        }
        let chart = priors
            .get(&name)
            .filter(|_| use_priors || !evidence.is_empty())
            .map(|p| {
                let mut p = p.clone();
                p["auto_prior"] = json!(true);
                // the reference's chart-prior observation carries the prior's notes into its source entry
                p["note"] = p["notes"].clone();
                p
            });
        let chosen = user_prior.or(chart.as_ref());
        let Some(mut entry) =
            fuse_one(&name, &evidence, chosen, use_priors || user_prior.is_some())?
        else {
            continue;
        };
        let mut flags: BTreeSet<String> = entry["flags"]
            .as_array()
            .unwrap()
            .iter()
            .map(|v| v.as_str().unwrap().into())
            .collect();
        if normalized.contains(&name) {
            flags.insert("NORMALIZED_DEFINITION".into());
        }
        if let Some(ex) = excluded.get(&name) {
            flags.insert("UNNORMALIZED_EXCLUDED".into());
            let mut notes = entry["notes"].as_array().cloned().unwrap_or_default();
            notes.extend(ex.iter().map(|n| json!(n)));
            entry["notes"] = json!(notes);
        }
        if definition(&name).is_none() {
            flags.insert("NOT_IN_CATALOGUE".into());
        }
        entry["flags"] = json!(flags);
        fused.insert(name, entry);
    }
    let mut out = data.clone();
    out["fused"] = Value::Object(fused);
    out["fusion"] = json!({"stature_for_priors_mm":stature.map(|h|py::round(h,1)),"stature_source":stature_source,
        "priors_used":use_priors&&priors.as_object().is_some_and(|p|!p.is_empty()),"z_refuse":3.0,"z_warn":2.0,"notes":notes});
    if !excluded.is_empty() {
        out["fusion"]["excluded"] = json!(excluded);
    }
    Ok(out)
}

/// The (value, one-sigma uncertainty) pair in a fused document; aliases are accepted.
#[must_use]
pub fn fused_value(data: &Value, name: &str) -> Option<(f64, f64)> {
    let name = canonical_name(name);
    let u = unit(&name);
    let r = &data["fused"][&name];
    Some((
        r[format!("value_{u}")].as_f64()?,
        r[format!("sigma_{u}")].as_f64()?,
    ))
}

/// An explicitly fictional reference wearer made solely from public priors, never tape evidence.
/// Readiness may use `READY_REFERENCE`, but still reports what a real wearer would need measured.
pub fn reference_wearer(
    stature_mm: f64,
    age_months: Option<f64>,
    sex: Option<&str>,
    label: Option<&str>,
) -> Result<Value, Refusal> {
    let mut priors = priors_for(stature_mm, age_months, sex)?;
    let age = age_months.unwrap_or(age_from_stature(stature_mm)?);
    let sigma = cdc_stature(age, sex)?.1;
    priors["stature"] = crate::priors::prior(
        "stature",
        stature_mm,
        sigma,
        "conditioning stature of the reference wearer (by definition)",
        crate::priors::CDC,
        "σ = CDC within-age SD; the value is the definition",
    )?;
    let records: Vec<Value> = NAMES.iter().map(|n| priors[n].clone()).collect();
    let mut data = json!({"schema":"fabric-measurements/1","wearer":{"label":label.map(str::to_string).unwrap_or_else(||format!("reference toddler {} cm",stature_mm/10.0)),"age_months":age_months,"stature_mm":stature_mm,"reference":true},
        "taken_on":null,"records":records,"fused":{},"notes":"Reference wearer built only from public priors (03 §1.4, §2.5); not a real child."});
    if let Some(sex) = sex {
        data["wearer"]["sex"] = json!(sex);
    }
    fuse(&data, true)
}
