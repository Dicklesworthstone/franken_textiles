//! Alteration ops against `tests/fixtures/oracle/alter/alterations.json` (captured by
//! `tools/oracle/capture_alterations.py`, spec 01 §10): slash-spread, move, true-seam, cap-ease and
//! transfer-curve on the drafted bolero and trousers of the reference wearers, a mutated bolero and the
//! error paths. The output document, its last history sentence and its structure errors must match, or
//! a refusal whose message contains the reference's (ftx names what is missing where the reference's
//! `KeyError` gives only the key).

use ftx_conformance::{Compare, fixture, fixture_dir};
use ftx_core::Refusal;
use ftx_export::pyjson::PyJson;
use ftx_pattern::Pattern;
use ftx_pattern::alter::{cap_ease, move_vertex, slash_spread, transfer_curve, true_seam};
use ftx_trace::alter_py;
use serde_json::Value;

fn run(inp: &Value) -> Result<Value, Refusal> {
    let (pat, a) = (&inp["pattern"], &inp["args"]);
    let s = |k: &str| a[k].as_str().unwrap();
    let f = |k: &str| a[k].as_f64().unwrap();
    match inp["op"].as_str().unwrap() {
        "slash-spread" => slash_spread(pat, s("piece"), s("axis"), f("at"), f("add")),
        "move" => move_vertex(pat, s("piece"), s("vertex"), f("dx"), f("dy")),
        "true-seam" => true_seam(pat, s("seam_id"), s("end")),
        "cap-ease" => {
            let seams: Vec<String> = a["seams"]
                .as_array()
                .unwrap()
                .iter()
                .map(|v| v.as_str().unwrap().to_string())
                .collect();
            cap_ease(pat, s("piece"), &seams, f("target"))
        }
        "transfer-curve" => transfer_curve(pat, &inp["source"], s("src_ref"), s("dst_ref")),
        op => panic!("unknown op {op}"),
    }
}

/// Parity exceptions (`FEATURE_PARITY.md`): a case ftx refuses where the reference writes a document
/// that changes no vertex of the piece, and a part of ftx's refusal message.
const REFUSED_WHERE_THE_REFERENCE_CHANGES_NOTHING: &[(&str, &str, &str)] = &[(
    // y=150 is above the 80 cm sleeve, whose vertices run from y=-295 to 0. The reference writes it
    // with "Slashed sleeve at y=150 mm and spread +20.0 mm to add length there."
    "slash_sleeve_length-800",
    "sleeve",
    "a slash at y=150 mm does not cross sleeve",
)];

/// A piece's vertices as numbers (the reference writes `0` back as `0.0`).
fn vertices(doc: &Value, piece: &str) -> Vec<(String, Vec<f64>)> {
    let piece = doc["pieces"]
        .as_array()
        .unwrap()
        .iter()
        .find(|p| p["id"] == piece)
        .unwrap();
    piece["vertices"]
        .as_object()
        .unwrap()
        .iter()
        .map(|(k, v)| {
            let xy = v.as_array().unwrap().iter();
            (k.clone(), xy.map(|c| c.as_f64().unwrap()).collect())
        })
        .collect()
}

#[test]
fn alterations_match_the_reference() {
    let fx = fixture("alter", "alterations");
    let mut cmp = Compare::new(0.0);
    let mut failures = Vec::new();
    let cases = fx["cases"].as_array().unwrap();
    for case in cases {
        let id = case["id"].as_str().unwrap();
        let want = &case["output"];
        if let Some(&(_, piece, part)) = REFUSED_WHERE_THE_REFERENCE_CHANGES_NOTHING
            .iter()
            .find(|(case, ..)| *case == id)
        {
            if vertices(&want["doc"], piece) != vertices(&case["input"]["pattern"], piece) {
                failures.push(format!(
                    "{id}: the reference changed {piece}; not an exception"
                ));
            }
            match run(&case["input"]) {
                Err(e) if e.message.contains(part) => {}
                Err(e) => failures.push(format!("{id}: refused with {:?}", e.message)),
                Ok(_) => failures.push(format!("{id}: wrote a document that changes nothing")),
            }
            continue;
        }
        match (run(&case["input"]), want.get("error")) {
            (Ok(doc), None) => {
                cmp.json(id, &doc, &want["doc"]);
                let why = doc["meta"]["history"]
                    .as_array()
                    .and_then(|h| h.last())
                    .map(|h| h["why"].clone());
                if why.as_ref() != Some(&want["why"]) {
                    failures.push(format!("{id}: why {why:?} vs {}", want["why"]));
                }
                let errs = Pattern::new(doc).structure_errors();
                if Value::from(errs.clone()) != want["structure_errors"] {
                    failures.push(format!(
                        "{id}: structure errors {errs:?} vs {}",
                        want["structure_errors"]
                    ));
                }
            }
            (Err(e), Some(err)) => {
                let want = err["message"].as_str().unwrap();
                if !e.message.contains(want) {
                    failures.push(format!(
                        "{id}: refused with {:?}, the reference raised {err}",
                        e.message
                    ));
                }
            }
            (Ok(_), Some(err)) => {
                failures.push(format!("{id}: no error, the reference raised {err}"))
            }
            (Err(e), None) => failures.push(format!("{id}: refused: {}", e.message)),
        }
    }
    println!("alterations: {} cases", cases.len());
    assert!(failures.is_empty(), "{}", failures.join("\n"));
    cmp.finish("alteration outputs");
}

/// The file `alter.py` writes, byte for byte: the fixture keeps each document in the reference's key order,
/// and `alter_py` lays the typed result out in it (`json.dumps(…, indent=1)`).
#[test]
fn alterations_write_the_reference_bytes() {
    let raw = std::fs::read_to_string(fixture_dir().join("alter/alterations.json")).unwrap();
    let ordered = PyJson::parse(&raw).unwrap();
    let fx = fixture("alter", "alterations");
    let Some(PyJson::List(cases)) = ordered.get("cases") else {
        panic!("no cases")
    };
    let (mut checked, mut failures) = (0, Vec::new());
    for (case, typed) in cases.iter().zip(fx["cases"].as_array().unwrap()) {
        let Some(want) = case.get("output").and_then(|o| o.get("doc")) else {
            continue;
        };
        let (id, inp) = (typed["id"].as_str().unwrap(), &typed["input"]);
        if REFUSED_WHERE_THE_REFERENCE_CHANGES_NOTHING
            .iter()
            .any(|(case, ..)| *case == id)
        {
            continue;
        }
        let (op, a) = (inp["op"].as_str().unwrap(), &inp["args"]);
        let (piece, item) = match op {
            "transfer-curve" => {
                let (p, e) = a["dst_ref"].as_str().unwrap().split_once('/').unwrap();
                (Some(p), Some(e))
            }
            "move" => (a["piece"].as_str(), a["vertex"].as_str()),
            _ => (a["piece"].as_str(), None),
        };
        let input = case.get("input").and_then(|i| i.get("pattern")).unwrap();
        let got = alter_py(input, &run(inp).unwrap(), op, piece, item).dumps(Some(1));
        let want = want.dumps(Some(1));
        if let Some((g, w)) = got.lines().zip(want.lines()).find(|(g, w)| g != w) {
            failures.push(format!("{id}: got {g:?}, want {w:?}"));
        } else if got != want {
            failures.push(format!("{id}: lengths differ"));
        }
        checked += 1;
    }
    println!("{checked} altered documents compared byte for byte");
    assert!(checked >= 16, "only {checked} cases");
    assert!(failures.is_empty(), "{}", failures.join("\n"));
}
