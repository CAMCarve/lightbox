//! The run's own bits: what a Tool field left at None cuts with. They take the speeds and feeds of
//! the starter tool of their kind and size, when there is one.
//!
//! The same file in every plugin that has such bits.

use crate::materials::{Fit, Material, fit, lacking};
use serde_json::{Value, json};

/// A bit the run owns: what a Tool field left at None cuts with.
#[derive(Debug, Clone, PartialEq)]
pub struct OwnBit {
    pub name: String,
    pub kind: String,
    pub diameter: f64,
    /// The included angle of one that has one (a V-bit).
    pub angle_deg: Option<f64>,
}

/// What [`plan_bits`] works out.
#[derive(Debug, Default, PartialEq)]
pub struct BitPlan {
    /// The `routing.tool.*` commands that give the design the bits, in order.
    pub calls: Vec<(&'static str, Value)>,
    /// The bits whose speeds and feeds it copies, each with a line saying where from.
    pub copied: Vec<(String, String)>,
    /// The bits the user should check, each with why.
    pub warnings: Vec<(String, String)>,
    /// The bits left with no cutting data for the material.
    pub lacking: Vec<String>,
}

/// The library the run's own bits take speeds and feeds from, as `routing.library.list` is asked
/// for it.
pub const STARTER: &str = "Starter tools";

/// The parameters that ask `routing.library.list` for it.
pub fn starter_library() -> Value {
    json!({ "library": STARTER })
}

impl BitPlan {
    /// Of the bits a run cuts with, `used`, the ones left with no cutting data: the run's own
    /// `bits` by this plan, the design's by `list`.
    pub fn lacking_of(&self, used: Vec<String>, bits: &[OwnBit], list: &Value, material: &Material, machine: &str) -> Vec<String> {
        let (own, picked): (Vec<_>, Vec<_>) = used.into_iter().partition(|n| bits.iter().any(|b| b.name == *n));
        let own: Vec<String> = self.lacking.iter().filter(|n| own.contains(n)).cloned().collect();
        own.into_iter().chain(lacking(picked, list, material, machine)).collect()
    }

    /// The lines of `said` about the bits a run cuts with.
    pub fn lines(said: &[(String, String)], used: &[String]) -> Vec<String> {
        said.iter().filter(|(bit, _)| used.contains(bit)).map(|(_, line)| line.clone()).collect()
    }
}

/// The numbers a cutter's entry holds.
const NUMBERS: [&str; 5] = ["pass_depth", "stepover", "rpm", "feed", "plunge_feed"];

fn same(a: &str, b: &str) -> bool {
    a.trim().to_lowercase() == b.trim().to_lowercase()
}

fn is_size(tool: &Value, bit: &OwnBit) -> bool {
    let near = |key: &str, v: f64| tool[key].as_f64().is_some_and(|t| (t - v).abs() < 1e-3);
    tool["kind"].as_str() == Some(bit.kind.as_str()) && near("diameter", bit.diameter) && bit.angle_deg.is_none_or(|a| near("angle_deg", a))
}

fn entries_of(tool: &Value) -> &[Value] {
    tool["cutting"].as_array().map_or(&[], Vec::as_slice)
}

/// Which of a tool's cutting data, as Routing lists it, a toolpath reads for `material`.
fn fit_listed<'a>(tool: &'a Value, material: &Material, machine: &str) -> Fit<'a, Value> {
    fit(entries_of(tool), |c| (c["material"].as_str().unwrap_or_default(), c["machine"].as_str().unwrap_or_default()), material, machine)
}

/// The run's own `bits` in the design `list` (a `routing.list` reply): added, or set to the form's
/// sizes. One with no cutting data for `material` takes it from the starter tool of its kind and
/// size in `library` (a `routing.library.list` reply with its `library_tools`), when there is one.
///
/// Data the bit has is the user's and is kept, but for one case: numbers copied for another size
/// don't suit this one. A bit whose size changes and whose data is all untouched starter data is
/// made again; with data of the user's own it is kept, and said.
pub fn plan_bits(bits: &[OwnBit], list: &Value, library: &Value, material: &Material, machine: &str) -> BitPlan {
    let starters = || library["library_tools"].as_array().into_iter().flatten();
    let mut plan = BitPlan::default();
    for bit in bits {
        let held = list["tools"].as_array().into_iter().flatten().find(|t| t["name"].as_str() == Some(bit.name.as_str()));
        let resized = held.is_some_and(|t| t["kind"].as_str() != Some(bit.kind.as_str()) || !is_size(t, bit));
        // Every entry as the starter tool of the bit's old size has it.
        let old = |t: &Value| OwnBit {
            name: String::new(),
            kind: t["kind"].as_str().unwrap_or_default().into(),
            diameter: t["diameter"].as_f64().unwrap_or_default(),
            angle_deg: if t["kind"] == "v_bit" { t["angle_deg"].as_f64() } else { None },
        };
        let is_copy = |t: &Value, c: &Value| {
            starters()
                .filter(|s| is_size(s, &old(t)))
                .flat_map(entries_of)
                .any(|s| s["material"] == c["material"] && NUMBERS.iter().all(|n| s[n] == c[n]))
        };
        let remake = held.is_some_and(|t| resized && !entries_of(t).is_empty() && entries_of(t).iter().all(|c| is_copy(t, c)));
        let has_data = held.is_some_and(|t| !remake && !matches!(fit_listed(t, material, machine), Fit::Missing | Fit::Defaults));
        let mut params = json!({ "kind": bit.kind, "diameter": bit.diameter });
        if let Some(a) = bit.angle_deg {
            params["angle_deg"] = json!(a);
        }
        // Only for a named material: with none, SolidCraft's defaults cut, as they always have.
        let from = starters().filter(|_| material.is_named() && !has_data).filter(|s| is_size(s, bit)).find_map(|s| {
            match fit_listed(s, material, machine) {
                Fit::Own(c) | Fit::Like(c) => Some((s, c)),
                _ => None,
            }
        });
        if let Some((tool, entry)) = from {
            for n in NUMBERS {
                params[n] = entry[n].clone();
            }
            // Under the starter entry's own material, so it says what the numbers are for.
            let of = entry["material"].as_str().unwrap_or_default();
            if !of.is_empty() {
                params["material"] = json!(of);
            }
            plan.copied.push((
                bit.name.clone(),
                format!(
                    "{} takes its speeds and feeds for {} from the starter tool {}",
                    bit.name,
                    if of.is_empty() { material.word() } else { of },
                    tool["name"].as_str().unwrap_or_default()
                ),
            ));
        } else if !has_data && material.is_named() {
            plan.lacking.push(bit.name.clone());
        }
        if held.is_some() && !remake {
            if resized && has_data {
                plan.warnings.push((
                    bit.name.clone(),
                    format!("{}'s size changed and it keeps the speeds and feeds it had: check them in the Tool Database", bit.name),
                ));
            }
            if resized || from.is_some() {
                params["tool"] = json!(bit.name);
                plan.calls.push(("routing.tool.edit", params));
            }
        } else {
            if remake {
                plan.calls.push(("routing.tool.delete", json!({ "tool": bit.name })));
                let numbers = held.and_then(|t| t["numbers"].as_array()).into_iter().flatten();
                if let Some(n) = numbers.into_iter().find(|n| same(n["machine"].as_str().unwrap_or_default(), machine)) {
                    params["number"] = n["number"].clone();
                }
            }
            params["name"] = json!(bit.name);
            plan.calls.push(("routing.tool.add", params));
        }
    }
    plan
}

#[cfg(test)]
mod tests {
    use super::*;

    fn database() -> Value {
        json!({ "materials": [
            { "id": "mdf", "name": "MDF", "category": "wood", "other_names": ["Fibreboard"], "warning": "", "cuts_like": null },
            { "id": "hdf", "name": "HDF", "category": "wood", "other_names": [], "warning": "", "cuts_like": "mdf" },
            { "id": "al", "name": "Aluminium", "category": "metal", "other_names": ["Aluminum"], "warning": "Clear the chips.", "cuts_like": null },
        ]})
    }

    fn named(name: &str) -> Material {
        Material::find(name, &database())
    }

    fn library() -> Value {
        let c = |material: &str, feed: f64| json!({ "material": material, "machine": "My router", "pass_depth": 1.6, "stepover": 0.4, "rpm": 18000.0, "feed": feed, "plunge_feed": 900.0 });
        let t = |name: &str, kind: &str, diameter: f64, angle: f64, feed: f64| json!({ "name": name, "kind": kind, "diameter": diameter, "angle_deg": angle, "cutting": [c("MDF", feed), c("Aluminium", 600.0)] });
        json!({ "library_tools": [
            t("1/8 in end mill", "end_mill", 3.175, 90.0, 3200.0),
            t("1/4 in end mill", "end_mill", 6.35, 90.0, 4060.0),
            t("60 deg V-bit", "v_bit", 12.7, 60.0, 3000.0),
            t("90 deg V-bit", "v_bit", 12.7, 90.0, 3000.0),
        ]})
    }

    fn bit(kind: &str, diameter: f64, angle_deg: Option<f64>) -> OwnBit {
        OwnBit { name: "Own".into(), kind: kind.into(), diameter, angle_deg }
    }

    /// The design with the one bit a plan's last command leaves in it.
    fn after(plan: &BitPlan) -> Value {
        let mut t = plan.calls.last().unwrap().1.clone();
        t["cutting"] = if t["feed"].is_null() { json!([]) } else { json!([t.clone()]) };
        json!({ "tools": [t] })
    }

    #[test]
    fn an_own_bit_takes_the_starter_tools_data() {
        let none = json!({ "tools": [] });
        let plan = plan_bits(&[bit("end_mill", 6.35, None)], &none, &library(), &named("MDF"), "Shop");
        let (cmd, p) = &plan.calls[0];
        assert_eq!(
            (*cmd, p["name"].as_str(), p["feed"].as_f64(), p["material"].as_str()),
            ("routing.tool.add", Some("Own"), Some(4060.0), Some("MDF"))
        );
        assert_eq!(BitPlan::lines(&plan.copied, &["Own".into()]), ["Own takes its speeds and feeds for MDF from the starter tool 1/4 in end mill"]);
        assert!(BitPlan::lines(&plan.copied, &["Other".into()]).is_empty());
        assert!(plan.lacking.is_empty());
        // What it cuts like, under that material's name.
        let like = plan_bits(&[bit("end_mill", 6.35, None)], &none, &library(), &named("HDF"), "");
        assert_eq!(like.calls[0].1["material"], "MDF");
        // The angle counts for a V-bit.
        let v = plan_bits(&[bit("v_bit", 12.7, Some(90.0))], &none, &library(), &named("MDF"), "");
        assert!(v.copied[0].1.ends_with("90 deg V-bit"));
        // Another size, kind or material, or no library, has none: the bit is added without.
        for (b, m, lib) in [
            (bit("end_mill", 3.0, None), "MDF", library()),
            (bit("ball_nose", 6.35, None), "MDF", library()),
            (bit("v_bit", 12.7, Some(45.0)), "MDF", library()),
            (bit("end_mill", 6.35, None), "Unobtainium", library()),
            (bit("end_mill", 6.35, None), "MDF", json!({ "library_tools": null })),
        ] {
            let plan = plan_bits(&[b], &none, &lib, &named(m), "");
            assert!(plan.calls[0].1["feed"].is_null() && plan.copied.is_empty());
            assert_eq!(plan.lacking, ["Own"]);
        }
        // A job that names no material keeps SolidCraft's defaults, as before.
        let plan = plan_bits(&[bit("end_mill", 6.35, None)], &none, &library(), &Material::default(), "");
        assert!(plan.calls[0].1["feed"].is_null() && plan.lacking.is_empty());
    }

    #[test]
    fn a_bits_own_data_is_kept_and_a_copy_never_stays_on_another_size() {
        let quarter = [bit("end_mill", 6.35, None)];
        let mut design = after(&plan_bits(&quarter, &json!({}), &library(), &named("MDF"), ""));
        design["tools"][0]["numbers"] = json!([{ "machine": "", "number": 7 }]);
        // The same again: nothing to do.
        assert_eq!(plan_bits(&quarter, &design, &library(), &named("MDF"), ""), BitPlan::default());
        // Another material: added beside it.
        let plan = plan_bits(&quarter, &design, &library(), &named("Aluminium"), "");
        assert_eq!((plan.calls.len(), plan.calls[0].0, plan.calls[0].1["feed"].as_f64()), (1, "routing.tool.edit", Some(600.0)));
        // Another size: the copied numbers go with the old one.
        let plan = plan_bits(&[bit("end_mill", 3.175, None)], &design, &library(), &named("MDF"), "");
        assert_eq!(plan.calls.iter().map(|c| c.0).collect::<Vec<_>>(), ["routing.tool.delete", "routing.tool.add"]);
        assert_eq!((&plan.calls[1].1["feed"], &plan.calls[1].1["number"]), (&json!(3200.0), &json!(7)));
        let plan = plan_bits(&[bit("end_mill", 3.0, None)], &design, &library(), &named("MDF"), "");
        assert!(plan.calls[1].1["feed"].is_null());
        assert_eq!(plan.lacking, ["Own"]);
        // Numbers the user set stay, and the reply says to check them.
        let mut mine = design.clone();
        mine["tools"][0]["cutting"][0]["feed"] = json!(1000.0);
        assert_eq!(plan_bits(&quarter, &mine, &library(), &named("MDF"), ""), BitPlan::default());
        let plan = plan_bits(&[bit("end_mill", 3.175, None)], &mine, &library(), &named("MDF"), "");
        assert_eq!((plan.calls.len(), plan.calls[0].0), (1, "routing.tool.edit"));
        assert!(plan.calls[0].1["feed"].is_null() && plan.warnings[0].1.contains("keeps the speeds and feeds"), "{plan:?}");
    }
}
