//! Record construction and validation (spec 02 A.3).

use ftx_core::Refusal;
use serde_json::{Value, json};

use crate::{PROVENANCES, canonical_name, definition, invalid, unit};

// The catalogue defines positive body dimensions, while angles and application-specific values
// may be signed. Keep this domain independent of provenance, priors and presentation precision.
pub(super) fn is_length(name: &str) -> bool {
    definition(name).is_some_and(|d| d["unit"] == "mm")
}

pub(super) fn checked_value(name: &str, value: f64) -> Result<f64, Refusal> {
    Refusal::finite("measurement value", value)?;
    if is_length(name) && value <= 0.0 {
        return Err(invalid(format!("{name} must be positive")));
    }
    Ok(value)
}

/// Gregorian day ordinal (0001-01-01 = 1), or `None` for a non-ISO/invalid date.
/// No clock is consulted, so staleness checks can be deterministic.
#[must_use]
pub fn date_day(date: &str) -> Option<i64> {
    let b = date.as_bytes();
    if b.len() != 10
        || b[4] != b'-'
        || b[7] != b'-'
        || b.iter()
            .enumerate()
            .any(|(i, c)| i != 4 && i != 7 && !c.is_ascii_digit())
    {
        return None;
    }
    let y: i64 = date[..4].parse().ok()?;
    let m: usize = date[5..7].parse().ok()?;
    let d: i64 = date[8..].parse().ok()?;
    if y == 0 || !(1..=12).contains(&m) {
        return None;
    }
    let leap = y % 4 == 0 && (y % 100 != 0 || y % 400 == 0);
    let months = [
        31,
        if leap { 29 } else { 28 },
        31,
        30,
        31,
        30,
        31,
        31,
        30,
        31,
        30,
        31,
    ];
    if !(1..=months[m - 1]).contains(&d) {
        return None;
    }
    let before = y - 1;
    Some(
        before * 365 + before / 4 - before / 100
            + before / 400
            + months[..m - 1].iter().sum::<i64>()
            + d,
    )
}

/// Parses an explicitly unit-labelled length, or an angle with optional degree suffix.
/// Rejects exponents, NaNs, bare lengths, wrong dimensions and overflowing conversions.
pub fn parse_value(text: &str, measurement_unit: &str) -> Result<f64, Refusal> {
    let s = text.trim();
    let bytes = s.as_bytes();
    let mut n = usize::from(bytes.first().is_some_and(|c| *c == b'+' || *c == b'-'));
    let start = n;
    while n < bytes.len() && bytes[n].is_ascii_digit() {
        n += 1;
    }
    let mut valid = n > start;
    if n < bytes.len() && bytes[n] == b'.' {
        n += 1;
        let frac = n;
        while n < bytes.len() && bytes[n].is_ascii_digit() {
            n += 1;
        }
        valid &= n > frac;
    }
    let malformed = || {
        invalid(format!(
            "cannot read '{text}'; write e.g. 55cm, 21.5in, 550mm"
        ))
    };
    if !valid {
        return Err(malformed());
    }
    let suffix = s[n..].trim().to_lowercase();
    let factor = match (measurement_unit, suffix.as_str()) {
        ("deg", "" | "deg" | "°") => 1.0,
        ("deg", "mm" | "cm" | "m" | "in" | "inch" | "inches" | "\"") => {
            return Err(invalid(format!("'{text}': an angle, give degrees")));
        }
        ("mm", "mm") => 1.0,
        ("mm", "cm") => 10.0,
        ("mm", "m") => 1000.0,
        ("mm", "in" | "inch" | "inches" | "\"") => 25.4,
        ("mm", "") => {
            return Err(invalid(format!(
                "'{text}': give a unit (mm, cm, in) — tape numbers are ambiguous without one"
            )));
        }
        _ => return Err(malformed()),
    };
    let value = s[..n].parse::<f64>().map_err(|_| malformed())? * factor;
    Refusal::finite("measurement value", value)
}

/// Makes a canonical record. Unlike the reference's unchecked constructor, refuses invalid numbers.
pub fn make_record(
    name: &str,
    value: f64,
    sigma: f64,
    provenance: &str,
    method: &str,
    definition_id: Option<&str>,
    notes: &str,
) -> Result<Value, Refusal> {
    let name = canonical_name(name);
    if name.is_empty() {
        return Err(invalid("measurement needs a name"));
    }
    checked_value(&name, value)?;
    Refusal::finite("measurement sigma", sigma)?;
    if sigma <= 0.0 {
        return Err(invalid("measurement sigma must be > 0"));
    }
    if !PROVENANCES.contains(&provenance) {
        return Err(invalid(format!(
            "provenance must be one of {}",
            PROVENANCES.join("|")
        )));
    }
    let u = unit(&name);
    let did = definition_id.or_else(|| definition(&name).and_then(|d| d["definition_id"].as_str()));
    let mut record = json!({"name": name, "definition_id": did,
        "provenance": provenance, "method": method, "notes": notes});
    record[format!("value_{u}")] = json!(value);
    record[format!("sigma_{u}")] = json!(sigma);
    Ok(record)
}

/// How far the body model's predictions miss measured adults: (name, women, men), root mean square in mm.
///
/// 100 women and 100 men drawn from the public ANSUR II survey (US Army, 2010 to 2012), each fitted from
/// stature, weight, chest, waist and hip and again from stature and weight alone; the larger miss counts, and
/// chest, waist and hip are from the second fit (2026-12-25, `ftx-napu`). Rows the adult chart lacks also count
/// the fits with a chart made without these people, with and without a weight; where it has a row, its own
/// spread is stated and these numbers serve only an adult it does not cover. The survey tapes the waist at the
/// navel, and has no upper arm or across back by the catalogue's definition: those two compare with 0.93 of
/// the flexed biceps girth and 1.07 of the breadth between the shoulder points. No other population was tried.
const ADULT_MISS_MM: [(&str, f64, f64); 19] = [
    ("chest", 78.0, 50.0),
    ("waist", 75.0, 69.0),
    ("hip", 72.0, 79.0),
    ("waist_height", 21.0, 25.0),
    ("crotch_height", 55.0, 32.0),
    ("thigh", 34.0, 33.0),
    ("calf", 22.0, 43.0),
    ("ankle", 22.0, 32.0),
    ("upper_arm", 33.0, 36.0),
    ("wrist", 21.0, 16.0),
    ("arm_length", 51.0, 33.0),
    ("knee_height", 34.0, 47.0),
    ("back_neck_to_waist", 28.0, 26.0),
    ("neck_base", 22.0, 29.0),
    ("head", 35.0, 20.0),
    ("shoulder_length", 22.0, 19.0),
    ("across_back", 48.0, 38.0),
    ("total_crotch_length", 75.0, 67.0),
    ("outseam", 22.0, 25.0),
];

/// [`ADULT_MISS_MM`] for this wearer, the larger of the two when the sex is not given.
fn adult_miss(wearer: &Value, name: &str) -> Option<f64> {
    if wearer["age_months"].as_f64()? < crate::priors::ADULT_MONTHS {
        return None;
    }
    let (_, women, men) = ADULT_MISS_MM.iter().find(|row| row.0 == name)?;
    crate::priors::keys(wearer["sex"].as_str())
        .iter()
        .map(|key| if *key == "F" { *women } else { *men })
        .reduce(f64::max)
}

/// Anny predictions for untargeted dimensions and dimensions targeted only by a chart during
/// record fusion. Explicit fused-only targets remain supplied targets. The caller passes the
/// current measurement file used to fit, the available tape readings in mm and the fitted names.
pub fn model_fit_records<'a>(
    measurements: &Value,
    readings: impl Iterator<Item = (&'a str, Option<f64>)>,
    target_names: impl Iterator<Item = &'a str>,
) -> Vec<Value> {
    let wearer = &measurements["wearer"];
    let stature = wearer["stature_mm"]
        .as_f64()
        .or_else(|| measurements["fused"]["stature"]["value_mm"].as_f64());
    let priors = stature.and_then(|h| crate::size_chart(h, wearer).ok());
    let targets: Vec<_> = target_names.collect();
    // Fusion groups repeats by provenance and method, including records from older CLI versions.
    let method = format!(
        "ftx body: Anny 0.6.1 fitted to {} tape measurements",
        targets.len()
    );
    readings
        .filter_map(|(name, value)| {
            let value = value?;
            let targeted = targets.contains(&name);
            if targeted {
                let fused = &measurements["fused"][name];
                let chart_only = measurements["records"].is_array()
                    && !(name == "stature" && wearer["stature_mm"].is_number())
                    && fused["primary_provenance"] == "CHART_PRIOR"
                    && fused["flags"]
                        .as_array()
                        .is_some_and(|f| f.iter().any(|v| v == "PRIOR_ONLY"));
                if !chart_only {
                    return None;
                }
            }
            let (sigma, note) = match priors.as_ref().and_then(|p| p[name]["sigma_mm"].as_f64()) {
                Some(sigma) => (
                    sigma,
                    "σ = the population spread at this stature and age (chart prior)",
                ),
                None => match adult_miss(wearer, name) {
                    Some(sigma) => (
                        sigma,
                        "σ = how far such predictions missed 100 women and 100 men (ANSUR II survey)",
                    ),
                    None => (
                        12.0,
                        "σ = the catalogue's MODEL_FIT default (no chart prior here); not a measured error",
                    ),
                },
            };
            let mut record = make_record(
                name,
                (value * 10.0).round() / 10.0,
                sigma,
                "MODEL_FIT",
                &method,
                None,
                note,
            )
            .ok()?;
            if targeted {
                record["fit_target_provenance"] = json!("CHART_PRIOR");
            }
            Some(record)
        })
        .collect()
}

/// Ordered structural errors; booleans are not accepted as numbers. Fused values are recomputed.
#[must_use]
pub fn validate(data: &Value) -> Vec<String> {
    let mut errors = Vec::new();
    if !data.is_object() {
        return vec!["top level must be a JSON object".into()];
    }
    if data["schema"] != "fabric-measurements/1" {
        errors.push("schema must be 'fabric-measurements/1'".into());
    }
    if !data["wearer"].is_object() {
        errors.push("wearer must be an object".into());
    } else {
        for key in ["age_months", "stature_mm"] {
            let v = &data["wearer"][key];
            if !v.is_null() && !v.as_f64().is_some_and(f64::is_finite) {
                errors.push(format!("wearer.{key} must be a number or null"));
            } else if key == "stature_mm"
                && let Some(value) = v.as_f64()
                && let Err(error) = checked_value("stature", value)
            {
                errors.push(format!("wearer.{key}: {}", error.message));
            } else if key == "age_months"
                && let Some(value) = v.as_f64()
                && value < 0.0
            {
                errors.push("wearer.age_months must be >= 0".into());
            }
        }
    }
    if !data["taken_on"].is_null() && data["taken_on"].as_str().and_then(date_day).is_none() {
        errors.push("taken_on must be YYYY-MM-DD or null".into());
    }
    if data.get("chart_priors").is_some_and(|v| !v.is_boolean()) {
        errors.push("chart_priors must be true or false".into());
    }
    if let Some(records) = data["records"].as_array() {
        for (i, r) in records.iter().enumerate() {
            let Some(name) = r["name"]
                .as_str()
                .map(canonical_name)
                .filter(|n| !n.is_empty())
            else {
                errors.push(format!("records[{i}]: needs a name"));
                continue;
            };
            let u = unit(&name);
            let vk = format!("value_{u}");
            let sk = format!("sigma_{u}");
            let prefix = format!("records[{i}] {name}");
            if r.get(&vk).is_none() {
                let hint = if u == "deg" && r.get("value_mm").is_some() {
                    format!(" ({name} is an angle: use value_deg/sigma_deg)")
                } else {
                    String::new()
                };
                errors.push(format!("{prefix}: missing {vk}{hint}"));
                continue;
            }
            if !r[&vk].as_f64().is_some_and(f64::is_finite) {
                errors.push(format!("{prefix}: {vk} must be a finite number"));
            } else if let Some(value) = r[&vk].as_f64()
                && let Err(error) = checked_value(&name, value)
            {
                errors.push(format!("{prefix}: {}", error.message));
            }
            if !r[&sk].as_f64().is_some_and(|s| s.is_finite() && s > 0.0) {
                errors.push(format!("{prefix}: {sk} must be > 0"));
            }
            if !r["provenance"]
                .as_str()
                .is_some_and(|p| PROVENANCES.contains(&p))
            {
                errors.push(format!(
                    "{prefix}: provenance must be one of {}",
                    PROVENANCES.join("|")
                ));
            }
        }
    } else {
        errors.push("records must be a list".into());
    }
    if data.get("fused").is_some_and(|v| !v.is_object()) {
        errors.push("fused must be an object".into());
    }
    errors
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_predicted_adult_dimension_carries_its_measured_error() {
        let sigma = |age: f64, sex: Value, stature: f64, name: &str| {
            let file = json!({"wearer": {"age_months": age, "sex": sex, "stature_mm": stature}});
            let records =
                model_fit_records(&file, [(name, Some(400.0))].into_iter(), [].into_iter());
            assert_eq!(records[0]["provenance"], "MODEL_FIT");
            records[0]["sigma_mm"].as_f64().unwrap()
        };
        assert_eq!(sigma(400.0, json!("F"), 1650.0, "waist"), 75.0);
        assert_eq!(sigma(400.0, json!("male"), 1780.0, "waist"), 69.0);
        // Without a sex, the larger miss.
        assert_eq!(sigma(400.0, Value::Null, 1700.0, "outseam"), 25.0);
        // Where the adult chart has a row, its spread; taller than anybody surveyed, the measured miss.
        assert_eq!(sigma(400.0, json!("F"), 1650.0, "arm_length"), 17.9);
        assert_eq!(sigma(400.0, json!("F"), 1900.0, "arm_length"), 51.0);
        // The survey has no knee girth, and nobody under 18 was checked.
        assert_eq!(sigma(400.0, json!("F"), 1650.0, "knee"), 12.0);
        assert_eq!(sigma(215.0, json!("F"), 1650.0, "chest"), 12.0);
        // A child on the size chart keeps the chart's spread.
        let chart =
            crate::priors_for(1000.0, Some(48.0), None).unwrap()["chest"]["sigma_mm"].clone();
        assert_eq!(json!(sigma(48.0, Value::Null, 1000.0, "chest")), chart);
        // Every row names a dimension of the catalogue, once.
        for (i, row) in ADULT_MISS_MM.iter().enumerate() {
            assert!(
                definition(row.0).is_some_and(|d| d["unit"] == "mm"),
                "{}",
                row.0
            );
            assert!(ADULT_MISS_MM[..i].iter().all(|other| other.0 != row.0));
        }
    }

    #[test]
    fn validate_rejects_negative_age_months_and_allows_newborn_zero() {
        let negative = json!({
            "schema": "fabric-measurements/1",
            "wearer": {"age_months": -3.0, "stature_mm": 920.0},
            "records": []
        });
        let errs = validate(&negative);
        assert!(
            errs.iter().any(|e| e.contains("wearer.age_months")),
            "expected wearer.age_months error, got {errs:?}"
        );

        let newborn = json!({
            "schema": "fabric-measurements/1",
            "wearer": {"age_months": 0.0, "stature_mm": 500.0},
            "records": []
        });
        assert!(validate(&newborn).is_empty());
    }
}
