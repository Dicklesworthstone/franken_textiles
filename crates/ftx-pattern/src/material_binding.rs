//! Atomic source-piece and explicit interface substitutions. No geometry, role or friction is guessed.

use std::collections::{BTreeMap, BTreeSet};

use ftx_core::{Refusal, RefusalCode, receipt::sha256_hex};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

use crate::material_catalog::Selection;
use crate::material_friction::Interface;
use crate::{Pattern, textile_import};

mod elastic;

/// Exact authored physical casing targets, including the single legacy waistband convention.
/// Discovery does not require cloth mechanics or promote an unqualified existing band.
///
/// # Errors
/// Invalid pattern, ambiguous casing declarations, unknown or inactive physical instances.
pub fn elastic_casing_targets(pattern: &Pattern) -> Result<Vec<String>, Refusal> {
    let errors = pattern.structure_errors();
    if !errors.is_empty() {
        return Err(invalid(errors.join("; ")));
    }
    let solved = &pattern.raw()["meta"]["solved"];
    if ["elastic_casings", "elastic_cut_mm", "elastic_material"]
        .iter()
        .all(|key| solved.get(*key).is_none())
    {
        return Ok(Vec::new());
    }
    Ok(elastic::targets(pattern)?.into_keys().collect())
}

/// Explicit edits against the original pattern; omitted pieces retain their existing selections.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Changes {
    /// Must be `ftx-material-bindings/1`.
    pub schema: String,
    /// Replace the pattern default, without replacing explicitly assigned pieces.
    #[serde(default)]
    pub default: Option<Selection>,
    /// Exact source-piece IDs (not instance IDs or cutting labels) to replace.
    #[serde(default)]
    pub pieces: BTreeMap<String, Selection>,
    /// Explicit complete replacement for fabric.interfaces. Omitted/null preserves the original;
    /// an empty list clears it. Entries use the existing Interface contract but retain their raw
    /// number representation, order and omitted defaults for exact source replay.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub interfaces: Option<Vec<Value>>,
    /// Replace finished bands on exact physical casing instances, not their surrounding cloth.
    /// Only existing explicit casings or the one legacy waistband can be addressed; no lengths,
    /// load scopes or topology are created. An empty map preserves previous binding semantics.
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub elastic_casings: BTreeMap<String, Selection>,
}

fn invalid(message: impl Into<String>) -> Refusal {
    Refusal::new(RefusalCode::InvalidDocument, message)
}

fn hash(value: &Value) -> Result<String, Refusal> {
    Ok(sha256_hex(
        &serde_json::to_vec(value).map_err(|e| invalid(e.to_string()))?,
    ))
}

fn put(fabric: &mut Value, selection: &Selection) -> Result<(), Refusal> {
    let object = fabric
        .as_object_mut()
        .ok_or_else(|| invalid("fabric must be an object"))?;
    // Only the explicitly replaced physical coefficients/selectors change. Keep interface evidence,
    // role and all other authored metadata; downstream consumers must still validate their scope.
    for key in ["areal_g_m2", "tensile_N_m", "bending_Nm", "material_id"] {
        object.remove(key);
    }
    object.insert(
        "material".into(),
        serde_json::to_value(selection).map_err(|e| invalid(e.to_string()))?,
    );
    Ok(())
}

/// A validated pool of unordered, exact-snapshot observations shared across substitutions.
/// Keep the original records in input order so replay preserves numbers and omitted defaults.
pub struct InterfacePool<'a> {
    entries: Vec<([String; 2], &'a Value)>,
}

impl<'a> InterfacePool<'a> {
    /// Validate the entire pool, even observations that no candidate ends up using.
    /// Permission for estimates and coverage of the active sheets remain consumer checks.
    ///
    /// # Errors
    /// Oversized pool, malformed observation, invalid digest, duplicate or same-sheet pair.
    pub fn new(pairs: &'a [Value]) -> Result<Self, Refusal> {
        if pairs.len() > 2016 {
            return Err(Refusal::new(
                RefusalCode::BudgetExceeded,
                "material interface pool exceeds 2016 pairs",
            ));
        }
        let mut seen = BTreeSet::new();
        let mut entries = Vec::with_capacity(pairs.len());
        for raw in pairs {
            let interface = Interface::parse(raw)?;
            interface.validate_observation()?;
            let mut materials = interface.materials;
            if materials.iter().any(|h| {
                h.len() != 64 || !h.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
            }) {
                return Err(invalid(
                    "interfaces need exact lowercase SHA-256 snapshot identities",
                ));
            }
            materials.sort();
            if materials[0] == materials[1] || !seen.insert(materials.clone()) {
                return Err(invalid(
                    "duplicate or same-sheet interface; diagonals belong to the sheet record",
                ));
            }
            entries.push((materials, raw));
        }
        Ok(Self { entries })
    }
}

impl Changes {
    /// Stage one qualified band on exact authored casings while retaining other pending edits.
    /// Resolve all retained and replaced bands atomically and freeze their complete selections.
    ///
    /// # Errors
    /// Missing, duplicate or unknown targets, unsupported band evidence, or ordinary binding refusal.
    pub fn with_elastic_casings(
        &self,
        pattern: &Pattern,
        selection: &Selection,
        targets: &[String],
    ) -> Result<Self, Refusal> {
        if targets.is_empty() || targets.len() > 64 {
            return Err(invalid("choose 1..64 existing physical casings"));
        }
        let available: BTreeSet<_> = elastic_casing_targets(pattern)?.into_iter().collect();
        let mut unique = BTreeSet::new();
        for id in targets {
            if !unique.insert(id) || !available.contains(id) {
                return Err(invalid(format!(
                    "duplicate or unknown physical casing target {id}"
                )));
            }
        }
        let band =
            crate::material_elastic::ElasticBand::resolve(&textile_import::catalog()?, selection)?;
        let mut staged = self.clone();
        for id in targets {
            staged
                .elastic_casings
                .insert(id.clone(), band.frozen_selection());
        }
        let bound = staged.apply(pattern)?;
        staged.elastic_casings = serde_json::from_value(bound["frozen_elastic_casings"].clone())
            .map_err(|e| invalid(e.to_string()))?;
        Ok(staged)
    }

    /// Stage one exact material pair while retaining every other effective interface observation.
    /// A supplied pending table takes precedence over the original pattern table, including an
    /// explicitly empty table. Existing pairs require separate replacement consent. Raw JSON
    /// values retain their number representation; no material selection or coefficient is inferred.
    ///
    /// # Errors
    /// Invalid or duplicate interfaces, unapproved replacement, an exceeded pair budget, or any
    /// refusal from applying the final material selections and interface table to the pattern.
    pub fn with_interface(
        &self,
        pattern: &Pattern,
        raw: &Value,
        replace_existing: bool,
    ) -> Result<Self, Refusal> {
        let incoming = Interface::parse(raw)?;
        incoming.validate_observation()?;
        let mut key = incoming.materials;
        key.sort();
        let mut pairs = match &self.interfaces {
            Some(pairs) => pairs.clone(),
            None => match pattern.raw()["fabric"].get("interfaces") {
                None | Some(Value::Null) => Vec::new(),
                Some(Value::Array(pairs)) => pairs.clone(),
                Some(_) => return Err(invalid("existing fabric.interfaces must be a list")),
            },
        };
        if pairs.len() > 2016 {
            return Err(invalid("material interface budget exceeded"));
        }
        let mut found = None;
        let mut seen = BTreeSet::new();
        for (index, existing) in pairs.iter().enumerate() {
            let pair = Interface::parse(existing)?;
            pair.validate_observation()?;
            let mut existing_key = pair.materials;
            existing_key.sort();
            if existing_key[0] == existing_key[1] || !seen.insert(existing_key.clone()) {
                return Err(invalid(
                    "duplicate or same-sheet interface in the effective table",
                ));
            }
            if existing_key == key {
                found = Some(index);
            }
        }
        if let Some(index) = found {
            if !replace_existing {
                return Err(invalid(
                    "this material pair already has an observation; explicit replace_existing is required",
                ));
            }
            pairs[index] = raw.clone();
        } else {
            if pairs.len() == 2016 {
                return Err(invalid("material interface budget exceeded"));
            }
            pairs.push(raw.clone());
        }
        let mut staged = self.clone();
        staged.interfaces = Some(pairs);
        // The ordinary authority checks every final assigned hash, including retained pairs.
        staged.apply(pattern)?;
        Ok(staged)
    }

    /// Apply named changes and freeze EVERY effective source selection, including untouched pieces.
    /// Missing mechanical data does not prevent choosing a material for a supported other consumer.
    /// A uniform change never erases a pre-existing lining/cuff selection. Pair evidence is preserved
    /// unless its complete replacement is supplied explicitly; hashes and coefficients are not inferred.
    ///
    /// # Errors
    /// Invalid schema/pattern, ambiguous or unknown piece IDs, invalid units/evidence/digest locks,
    /// missing effective selections, stale/duplicate/malformed supplied interfaces or exceeded
    /// source-piece/interface budgets. Estimate admission and pair coverage remain consumer checks.
    /// Inputs are never mutated.
    pub fn apply(&self, pattern: &Pattern) -> Result<Value, Refusal> {
        self.bind(pattern, None).map(|(report, _)| report)
    }

    /// Replace the interface table with all and only the supplied observations whose endpoints
    /// are both assigned to source pieces after substitution. On success the changes contain the
    /// exact selected table (including an explicit empty table) for ordinary standalone replay.
    ///
    /// # Errors
    /// Refuses competing replacement tables or any error from [`Self::apply`]. On failure the
    /// changes and original pattern are left untouched.
    pub fn apply_with_interface_pool(
        &mut self,
        pattern: &Pattern,
        pool: &InterfacePool<'_>,
    ) -> Result<Value, Refusal> {
        if self.interfaces.is_some() {
            return Err(invalid(
                "choose either an interface pool or an explicit interface table",
            ));
        }
        let (report, selected) = self.bind(pattern, Some(pool))?;
        self.interfaces = selected;
        Ok(report)
    }

    fn bind(
        &self,
        pattern: &Pattern,
        pool: Option<&InterfacePool<'_>>,
    ) -> Result<(Value, Option<Vec<Value>>), Refusal> {
        if self.schema != "ftx-material-bindings/1"
            || self.pieces.len() > 4096
            || self.elastic_casings.len() > 64
            // Existing contact authority supports at most 64 distinct materials / 2016 pairs.
            || self.interfaces.as_ref().is_some_and(|v| v.len() > 2016)
        {
            return Err(invalid(
                "unsupported material binding schema or piece/interface budget",
            ));
        }
        let errors = pattern.structure_errors();
        if !errors.is_empty() {
            return Err(invalid(errors.join("; ")));
        }
        let source = pattern.raw();
        let pieces = source["pieces"]
            .as_array()
            .ok_or_else(|| invalid("pattern needs source pieces"))?;
        if pieces.is_empty() || pieces.len() > 4096 {
            return Err(invalid("material binding needs 1..4096 source pieces"));
        }
        let mut ids = BTreeSet::new();
        for p in pieces {
            let id = p["id"]
                .as_str()
                .ok_or_else(|| invalid("piece ID must be text"))?;
            if !ids.insert(id) {
                return Err(invalid("ambiguous repeated source piece ID"));
            }
        }
        for id in self.pieces.keys() {
            if !ids.contains(id.as_str()) {
                return Err(invalid(format!("unknown source piece {id}")));
            }
        }
        let catalog = textile_import::catalog()?;
        let mut raw = source.clone();
        if let Some(selection) = &self.default {
            let frozen = catalog.resolve(selection)?.frozen_selection();
            let fabric = raw
                .as_object_mut()
                .unwrap()
                .entry("fabric")
                .or_insert(json!({}));
            put(fabric, &frozen)?;
        }
        for (id, selection) in &self.pieces {
            let frozen = catalog.resolve(selection)?.frozen_selection();
            let piece = raw["pieces"]
                .as_array_mut()
                .unwrap()
                .iter_mut()
                .find(|p| p["id"] == *id)
                .unwrap();
            let fabric = piece
                .as_object_mut()
                .unwrap()
                .entry("fabric")
                .or_insert(json!({}));
            put(fabric, &frozen)?;
        }
        // An assembled outfit can have complete piece assignments without a shared default.
        // Every inheriting piece must still resolve below, including cutting-only pieces.
        if raw.get("fabric").is_some_and(|fabric| !fabric.is_object()) {
            return Err(invalid("fabric must be an object"));
        }
        if let Some(default) = textile_import::resolve_fabric(&raw["fabric"])? {
            put(&mut raw["fabric"], &default.frozen_selection())?;
        }
        let candidate = Pattern::new(raw.clone());
        let mut assignments = Vec::new();
        let mut material_hashes = BTreeSet::new();
        for (i, original) in pieces.iter().enumerate() {
            let selected =
                textile_import::resolve_fabric(textile_import::piece_fabric(&candidate, i)?)?
                    .ok_or_else(|| invalid("every effective piece needs a material selection"))?;
            if raw["pieces"][i].get("fabric").is_some() {
                put(
                    &mut raw["pieces"][i]["fabric"],
                    &selected.frozen_selection(),
                )?;
            }
            assignments.push(json!({"piece_id":original["id"], "material_id":selected.material().id,
                "material_sha256":selected.sha256(), "inherited_default":raw["pieces"][i].get("fabric").is_none()}));
            material_hashes.insert(selected.sha256().to_owned());
        }
        let selected = pool.map(|pool| {
            pool.entries
                .iter()
                .filter(|(pair, _)| pair.iter().all(|hash| material_hashes.contains(hash)))
                .map(|(_, raw)| (*raw).clone())
                .collect::<Vec<_>>()
        });
        if let Some(interfaces) = &self.interfaces {
            for (pair, _) in InterfacePool::new(interfaces)?.entries {
                for hash in pair {
                    if !material_hashes.contains(&hash) {
                        return Err(invalid(format!(
                            "interface names unassigned or stale material snapshot {hash}"
                        )));
                    }
                }
            }
        }
        if let Some(interfaces) = selected.as_ref().or(self.interfaces.as_ref()) {
            raw["fabric"]["interfaces"] = Value::Array(interfaces.clone());
        }
        let bands = if self.elastic_casings.is_empty() {
            None
        } else {
            Some(elastic::apply(
                pattern,
                &mut raw,
                &self.elastic_casings,
                &catalog,
            )?)
        };
        // Retain Rust's numerical JSON representation through JavaScript. Parsing/stringifying a
        // geometry coordinate such as -0.0 or 1.0 in JS can change a source-bound report's identity.
        let pattern_json = serde_json::to_string(&raw).map_err(|e| invalid(e.to_string()))?;
        let mut report = json!({"schema":"ftx-bound-material-pattern/1", "source_pattern_sha256":hash(source)?,
        "pattern_sha256":hash(&raw)?, "pattern":raw, "pattern_json":pattern_json,"pieces":assignments,
        "geometry_changed":false, "physical_validation_claim":false,
        "note":if self.interfaces.is_some() || selected.is_some() {
            "Only fabric selections and the explicitly supplied complete interface table changed. Geometry and roles were not rewritten; each consumer must validate its own inputs."
        } else {
            "Only fabric selections changed. Geometry, roles and pair-friction evidence were not rewritten; each consumer must validate its own inputs."
        }});
        if let Some(bands) = bands {
            report["frozen_elastic_casings"] =
                serde_json::to_value(bands).map_err(|e| invalid(e.to_string()))?;
            report["note"] = json!(
                "Named finished bands and declared sheet/interface selections were frozen. Casing lengths, load scopes, geometry and roles were not rewritten; each consumer validates its own inputs. Band properties are not sheet properties or added mass."
            );
        }
        Ok((report, selected))
    }
}
