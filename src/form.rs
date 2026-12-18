//! Reading the dialog form: its values as numbers in mm, leniently — a JSON number, a
//! decimal, a fraction or mixed number ("3/4", "1 1/2"), or text with its own unit
//! ("19 mm", "3/4 in", `3/4"`), which then wins over the form's units. Nothing here calls
//! SolidCraft, so it is unit-tested natively (`cargo test`).

use crate::{bad, craft::plugin::types::PluginError};
use serde_json::Value;

/// A length field in mm: `default_mm` when missing or blank; else the value read in the
/// form's units (`k` mm each), unless it carries its own unit, which then wins.
pub fn length_mm(p: &Value, key: &str, default_mm: f64, k: f64) -> Result<f64, PluginError> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(default_mm),
        Some(Value::String(t)) if t.trim().is_empty() => Ok(default_mm),
        Some(Value::String(t)) => match parse_amount(t) {
            Some((v, Some(u))) => Ok(v * u),
            Some((v, None)) => Ok(v * k),
            None => Err(bad(key, format!("can't read \"{}\": type a number, a fraction such as 3/4, or add a unit (19 mm, 3/4 in)", t.trim()))),
        },
        Some(v) => v.as_f64().filter(|x| x.is_finite()).map(|x| x * k).ok_or_else(|| bad(key, "must be a number")),
    }
}

/// A plain number field (counts): `default` when missing or blank, else the number.
pub fn num(p: &Value, key: &str, default: f64) -> Result<f64, PluginError> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::String(t)) if t.trim().is_empty() => Ok(default),
        Some(Value::String(t)) => {
            t.trim().parse::<f64>().ok().filter(|x| x.is_finite()).ok_or_else(|| bad(key, format!("can't read \"{}\": type a number", t.trim())))
        }
        Some(v) => v.as_f64().filter(|x| x.is_finite()).ok_or_else(|| bad(key, "must be a number")),
    }
}

/// A checkbox: `default` when missing, null or blank; else true or false, from a JSON
/// boolean, a number (0 is false) or text ("true", "yes", "on", "1", and their opposites).
pub fn flag(p: &Value, key: &str, default: bool) -> Result<bool, PluginError> {
    match p.get(key) {
        None | Some(Value::Null) => Ok(default),
        Some(Value::Bool(b)) => Ok(*b),
        Some(Value::Number(n)) => n.as_f64().map(|v| v != 0.0).ok_or_else(|| bad(key, "must be a checkbox")),
        Some(Value::String(t)) => match t.trim().to_ascii_lowercase().as_str() {
            "" => Ok(default),
            "true" | "1" | "yes" | "on" => Ok(true),
            "false" | "0" | "no" | "off" => Ok(false),
            _ => Err(bad(key, format!("can't read \"{}\": it must be a checkbox", t.trim()))),
        },
        Some(_) => Err(bad(key, "must be a checkbox")),
    }
}

pub fn text<'a>(p: &'a Value, key: &str) -> Option<&'a str> {
    p.get(key).and_then(Value::as_str).map(str::trim).filter(|s| !s.is_empty())
}

/// A dropdown's value: one of `allowed` (case-insensitive), `default` when missing; the
/// allowed spelling is returned.
pub fn one_of(p: &Value, key: &str, default: &str, allowed: &[&str]) -> Result<String, PluginError> {
    let v = text(p, key).unwrap_or(default).to_ascii_lowercase();
    allowed
        .iter()
        .find(|a| a.eq_ignore_ascii_case(&v))
        .map(|a| (*a).to_string())
        .ok_or_else(|| bad(key, format!("must be one of {}", allowed.join(", "))))
}

/// "3/4 in", "1 1/2", "19 mm", `3/4"` → (value, the unit in mm when one is written).
/// Units: mm; in, inch, inches or a closing quote. Whitespace-separated parts add up, so
/// "1 1/2" is 1.5.
pub fn parse_amount(text: &str) -> Option<(f64, Option<f64>)> {
    const IN: f64 = 25.4;
    let t = text.trim().to_lowercase().replace(',', ".");
    let (num, unit) = if let Some(n) = t.strip_suffix("mm") {
        (n, Some(1.0))
    } else if let Some(n) =
        t.strip_suffix("inches").or_else(|| t.strip_suffix("inch")).or_else(|| t.strip_suffix("in")).or_else(|| t.strip_suffix('"'))
    {
        (n, Some(IN))
    } else {
        (t.as_str(), None)
    };
    let mut total = 0.0;
    let mut any = false;
    for part in num.split_whitespace() {
        let v = match part.split_once('/') {
            Some((a, b)) => {
                let (a, b) = (a.trim().parse::<f64>().ok()?, b.trim().parse::<f64>().ok()?);
                if b == 0.0 {
                    return None;
                }
                a / b
            }
            None => part.trim().parse::<f64>().ok()?,
        };
        total += v;
        any = true;
    }
    (any && total.is_finite()).then_some((total, unit))
}

/// The dialog's length fields shown in the units picked: each field whose default (of `defaults`,
/// the manifest's) is a
/// length with its unit ("300 mm"), as a hook `default`: as written in its own units, converted
/// in the other ("11.811 in"). SolidCraft changes only the fields still showing their default, so
/// switching Units converts those and leaves what the user typed as typed.
pub fn length_defaults(defaults: &Value, inches: bool) -> serde_json::Map<String, Value> {
    let mut out = serde_json::Map::new();
    for (key, default) in defaults.as_object().into_iter().flatten() {
        let Some(text) = default.as_str() else { continue };
        let Some((v, Some(unit))) = parse_amount(text) else { continue };
        let shown = if (inches && unit == 25.4) || (!inches && unit == 1.0) {
            text.to_string()
        } else if inches {
            format!("{} in", trim(v * unit / 25.4, 4))
        } else {
            format!("{} mm", trim(v * unit, 2))
        };
        out.insert(key.clone(), serde_json::json!({ "default": shown }));
    }
    out
}

/// `v` to at most `places` decimals, without trailing zeros.
fn trim(v: f64, places: usize) -> String {
    let s = format!("{v:.places$}");
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The hook reads the defaults from their own small file, as the whole manifest costs it half
    /// its fuel: the two must agree.
    fn defaults() -> Value {
        let manifest: Value = serde_json::from_str(include_str!("../plugin.json")).unwrap();
        let props = manifest["runtime"]["entries"][0]["input_schema"]["properties"].as_object().unwrap().clone();
        let of_manifest: serde_json::Map<String, Value> = props.into_iter().filter_map(|(k, v)| v.get("default").cloned().map(|d| (k, d))).collect();
        let file: Value = serde_json::from_str(crate::DEFAULTS).unwrap();
        assert_eq!(file, Value::Object(of_manifest), "run tools/manifest.py");
        file
    }

    #[test]
    fn lengths_follow_the_units_picked() {
        let m = defaults();
        let inch = length_defaults(&m, true);
        assert_eq!(inch["inner_width"]["default"], "11.811 in");
        assert_eq!(inch["mat_thickness"]["default"], "0.7087 in");
        let mm = length_defaults(&m, false);
        assert_eq!(mm["inner_width"]["default"], "300 mm", "mm show the manifest's own text");
        for key in ["units", "joint_type", "finger_count", "slot1_enable", "back_per_side", "profile_finish_allowance"] {
            assert!(!mm.contains_key(key), "{key} has no length default");
        }
        // Every length the dialog has is converted, and each reads back as the same size.
        for (key, v) in &mm {
            let (a, ua) = parse_amount(v["default"].as_str().unwrap()).unwrap();
            let (b, ub) = parse_amount(inch[key]["default"].as_str().unwrap()).unwrap();
            assert!((a * ua.unwrap() - b * ub.unwrap()).abs() < 0.006, "{key}");
        }
        assert!(mm.len() >= 50, "{} lengths", mm.len());
        assert!(length_defaults(&Value::Null, false).is_empty());
    }
    use serde_json::json;

    #[test]
    fn lengths_take_fractions_and_units() {
        let p = json!({"a": "3/4", "b": "1 1/2", "c": "19 mm", "d": "3/4 in", "e": 0.75, "f": "", "g": "3/4x", "h": null});
        let mm = |key: &str| length_mm(&p, key, 5.0, 25.4).unwrap();
        assert!((mm("a") - 19.05).abs() < 1e-9);
        assert!((mm("b") - 38.1).abs() < 1e-9);
        assert!((mm("c") - 19.0).abs() < 1e-9, "a written unit wins over the form's");
        assert!((mm("d") - 19.05).abs() < 1e-9);
        assert!((mm("e") - 19.05).abs() < 1e-9);
        assert_eq!(mm("f"), 5.0, "empty keeps the default");
        assert_eq!(mm("h"), 5.0);
        assert!(length_mm(&p, "g", 5.0, 25.4).is_err());
        assert_eq!(length_mm(&p, "missing", 7.0, 1.0).unwrap(), 7.0);
    }

    #[test]
    fn inches_form_scales_plain_numbers() {
        let p = json!({"w": 24, "k": "1/2"});
        assert!((length_mm(&p, "w", 0.0, 25.4).unwrap() - 609.6).abs() < 1e-9);
        assert!((length_mm(&p, "k", 0.0, 25.4).unwrap() - 12.7).abs() < 1e-9);
    }

    #[test]
    fn counts_read_as_numbers() {
        let p = json!({"a": 3, "b": "4", "c": "", "d": "x"});
        assert_eq!(num(&p, "a", 1.0).unwrap(), 3.0);
        assert_eq!(num(&p, "b", 1.0).unwrap(), 4.0);
        assert_eq!(num(&p, "c", 2.0).unwrap(), 2.0);
        assert!(num(&p, "d", 2.0).is_err());
    }

    #[test]
    fn checkboxes_read_loosely() {
        let p = json!({"a": true, "b": "yes", "c": 0, "d": "", "e": "off", "f": "maybe", "g": null});
        assert!(flag(&p, "a", false).unwrap());
        assert!(flag(&p, "b", false).unwrap());
        assert!(!flag(&p, "c", true).unwrap());
        assert!(flag(&p, "d", true).unwrap(), "blank keeps the default");
        assert!(!flag(&p, "d", false).unwrap());
        assert!(!flag(&p, "e", true).unwrap());
        assert!(flag(&p, "g", true).unwrap());
        assert!(!flag(&p, "missing", false).unwrap());
        assert!(flag(&p, "f", false).is_err());
    }

    #[test]
    fn dropdowns_take_their_allowed_spellings() {
        let p = json!({"a": "right", "b": "RIGHT"});
        assert_eq!(one_of(&p, "a", "left", &["Left", "Right"]).unwrap(), "Right");
        assert_eq!(one_of(&p, "b", "left", &["Left", "Right"]).unwrap(), "Right");
        assert_eq!(one_of(&p, "missing", "Left", &["Left", "Right"]).unwrap(), "Left");
        let q = json!({"d": "middle"});
        assert!(one_of(&q, "d", "Left", &["Left", "Right"]).is_err());
    }
}
