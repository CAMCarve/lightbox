//! The dialog hook: each Tool field lists only the design's routing tools that can cut its
//! operation, and a line under it shows the picked tool's data (its kind, size, and the speeds
//! and feeds the design holds for it), or with None the tools there are to pick from.
//! SolidCraft's dropdowns keep the manifest's titles; the hint is where the data shows.
//! Nothing here calls SolidCraft: `fields` takes the design's `routing.list` reply.

use crate::frame::INCH;
use crate::materials::{self, Fit, Material};
use crate::routing::{MILLS, TOOL_FIELDS};
use serde_json::{Map, Value, json};

/// A tool's speeds and feeds for one material: mm, mm/min.
#[derive(Debug, Clone, PartialEq)]
pub struct Cutting {
    pub material: String,
    pub machine: String,
    pub rpm: f64,
    pub feed: f64,
    pub plunge_feed: f64,
    pub pass_depth: f64,
}

/// A tool of the design, as the hint shows it.
#[derive(Debug, Clone, PartialEq)]
pub struct Tool {
    /// Its number on the first machine it carries one on, if any.
    pub number: Option<u32>,
    pub name: String,
    pub kind: String,
    pub diameter: f64,
    pub angle_deg: f64,
    /// Its cutting data, in the design's order.
    pub cutting: Vec<Cutting>,
}

/// The design's tools with their data, as `routing.list` holds them.
pub fn design_tools(list: &Value) -> Vec<Tool> {
    list["tools"]
        .as_array()
        .map(|ts| {
            ts.iter()
                .map(|t| {
                    let cutting = t["cutting"].as_array().into_iter().flatten().map(|c| Cutting {
                        material: c["material"].as_str().unwrap_or_default().to_string(),
                        machine: c["machine"].as_str().unwrap_or_default().to_string(),
                        rpm: c["rpm"].as_f64().unwrap_or_default(),
                        feed: c["feed"].as_f64().unwrap_or_default(),
                        plunge_feed: c["plunge_feed"].as_f64().unwrap_or_default(),
                        pass_depth: c["pass_depth"].as_f64().unwrap_or_default(),
                    });
                    Tool {
                        number: t["numbers"].as_array().and_then(|ns| ns.first()).and_then(|n| n["number"].as_u64()).map(|n| n as u32),
                        name: t["name"].as_str().unwrap_or_default().to_string(),
                        kind: t["kind"].as_str().unwrap_or_default().to_string(),
                        diameter: t["diameter"].as_f64().unwrap_or_default(),
                        angle_deg: t["angle_deg"].as_f64().unwrap_or_default(),
                        cutting: cutting.collect(),
                    }
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Lengths and feeds in the form's units.
struct Units {
    inches: bool,
}

impl Units {
    fn len(&self, mm: f64) -> String {
        if self.inches { format!("{} in", trim(mm / INCH, 4)) } else { format!("{} mm", trim(mm, 2)) }
    }
    fn feed(&self, mm_min: f64) -> String {
        if self.inches { format!("{} in/min", trim(mm_min / INCH, 1)) } else { format!("{} mm/min", trim(mm_min, 0)) }
    }
}

/// `v` to at most `places` decimals, without trailing zeros.
fn trim(v: f64, places: usize) -> String {
    let s = format!("{v:.places$}");
    if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s }
}

fn kind_words(kind: &str) -> String {
    match kind {
        "v_bit" => "V-bit".into(),
        other => other.replace('_', " "),
    }
}

/// "Ø 0.5 in, 60°" for a V-bit, "Ø 0.25 in" for the rest.
fn size(t: &Tool, u: &Units) -> String {
    if t.kind == "v_bit" { format!("Ø {}, {}°", u.len(t.diameter), trim(t.angle_deg, 1)) } else { format!("Ø {}", u.len(t.diameter)) }
}

/// The tool as the dropdown titles it: its number when it has one, then its name.
fn label(t: &Tool) -> String {
    match t.number {
        Some(n) => format!("T{n} – {}", t.name),
        None => t.name.clone(),
    }
}

/// The picked tool's line: "T5 – 60 deg V-bit · V-bit Ø 0.5 in, 60° · MDF: 18000 rpm, feed 126 in/min, plunge 37.8 in/min, pass 0.063 in".
fn describe(t: &Tool, u: &Units, material: &Material, machine: &str) -> String {
    let mut s = format!("{} · {} {}", label(t), kind_words(&t.kind), size(t, u));
    match materials::fit(&t.cutting, |c| (&c.material, &c.machine), material, machine) {
        fit @ (Fit::Own(c) | Fit::Like(c)) => {
            let material = match fit {
                _ if c.material.is_empty() => "any material".to_string(),
                Fit::Like(_) => format!("{}, which {} cuts like", c.material, material.word()),
                _ => c.material.clone(),
            };
            s.push_str(&format!(
                " · {}: {} rpm, feed {}, plunge {}, pass {}",
                material,
                trim(c.rpm, 0),
                u.feed(c.feed),
                u.feed(c.plunge_feed),
                u.len(c.pass_depth)
            ));
        }
        Fit::Missing => s.push_str(&format!(" · no cutting data for {}: G-code export refuses it until the Tool Database has some", material.word())),
        Fit::Defaults => s.push_str(" · no speeds and feeds in the design: the routing job's defaults apply"),
    }
    s
}

/// The hint's limit, bytes.
const HINT_MAX: usize = 1024;

/// The tools there are to pick, short: "T2 1/4 in end mill (Ø 0.25 in), T5 60 deg V-bit (Ø 0.5 in, 60°)".
fn listing(tools: &[&Tool], u: &Units, room: usize) -> String {
    let mut s = String::new();
    for t in tools {
        let item = format!("{} ({})", t.name, size(t, u));
        if s.len() + item.len() + 2 > room {
            s.push_str(", …");
            break;
        }
        if !s.is_empty() {
            s.push_str(", ");
        }
        s.push_str(&item);
    }
    s
}

/// The most choices SolidCraft takes from a hook for one field, and the longest title it shows;
/// a list that breaks either is ignored whole, and the field becomes a text box.
const MAX_CHOICES: usize = 256;
const TITLE_MAX: usize = 256;

/// The None choice: the form's own bit. The engraving tool has no bit to fall back to — the run
/// refuses labels without one (owner, 2026-12-16) — so its choice says what picking None means.
fn none_choice(bit_below: bool) -> Value {
    let title = if bit_below { "None: use the bit below" } else { "None: the labels need an engraving tool" };
    json!({ "const": "none", "title": title })
}

/// The design's 1/8" end mill, if it has one: the frame's bit defaults to it (owner, 2026-12-16:
/// the default should be whichever of our tools is a 1/8" end mill). The first mill — end mill or
/// bull nose — within 0.05 mm of 3.175, in the design's order.
fn eighth_mill<'a>(tools: &[&'a Tool]) -> Option<&'a Tool> {
    tools.iter().copied().find(|t| MILLS.contains(&t.kind.as_str()) && (t.diameter - 3.175).abs() <= 0.05)
}

/// A tool's choice: its name as the value, titled "T5 – 60 deg V-bit · Ø 0.5 in, 60°" on one line.
fn tool_choice(t: &Tool, u: &Units) -> Value {
    let name: String = t.name.chars().map(|c| if c.is_control() { ' ' } else { c }).collect();
    let head = match t.number {
        Some(n) => format!("T{n} – "),
        None => String::new(),
    };
    let mut title = format!("{head}{} · {}", name.trim(), size(t, u));
    if title.chars().count() > TITLE_MAX {
        title = title.chars().take(TITLE_MAX - 1).collect::<String>() + "…";
    }
    json!({ "const": t.name, "title": title })
}

/// The picked tool: by its name (the dialog's value, any casing), then by its number on a
/// machine, as a hand-picked form may hold.
fn picked<'a>(tools: &'a [Tool], value: &Value, field: &str) -> Option<&'a Tool> {
    let key = value.get(field)?.as_str()?;
    tools
        .iter()
        .find(|t| t.name.eq_ignore_ascii_case(key))
        .or_else(|| tools.iter().find(|t| t.number.is_some_and(|n| format!("T{n}").eq_ignore_ascii_case(key))))
}

/// The dialog's patches: each Tool field's choices and hint, and the frame's bit's default pick —
/// the design's 1/8" end mill while the field is untouched. The host applies a `value` patch only
/// to a field the user has not edited (`craft-plugin`'s dialog patching protects edited fields),
/// so an explicit pick — including None — is never overwritten. `values`: the form as filled in;
/// `material`: what it would cut, on `machine`.
pub fn fields(values: &Value, list: &Value, material: &Material, machine: &str) -> Value {
    let tools = design_tools(list);
    let u = Units { inches: values["units"].as_str().unwrap_or("mm") == "in" };
    let mut out = Map::new();
    for (field, kinds) in TOOL_FIELDS {
        let engrave = field == "engrave_tool";
        let fit: Vec<&Tool> = tools.iter().filter(|t| kinds.contains(&t.kind.as_str())).collect();
        if fit.is_empty() {
            let can = kinds.iter().map(|k| kind_words(k)).collect::<Vec<_>>().join(", ");
            let hint = if engrave {
                format!("No tool in the design can engrave this ({can}): add one in the Routing tab")
            } else {
                format!("No tool in the design can cut this ({can}): add one in the Routing tab, or set the bit below")
            };
            out.insert(field.to_string(), json!({ "choices": [none_choice(!engrave)], "hint": cap(hint) }));
        } else {
            // None first, then by the design's order, each titled with its name and size.
            let mut choices = vec![none_choice(!engrave)];
            choices.extend(fit.iter().take(MAX_CHOICES - 1).map(|t| tool_choice(t, &u)));
            let hint = match picked(&tools, values, field) {
                Some(t) => describe(t, &u, material, machine),
                None => {
                    let head =
                        if engrave { "None: the labels need an engraving tool. Or pick one of " } else { "None: the bit below. Or pick one of " };
                    format!("{head}{}", listing(&fit, &u, HINT_MAX - head.len()))
                }
            };
            let mut patch = json!({ "choices": choices, "hint": cap(hint) });
            // The frame's bit defaults to the design's 1/8" end mill while the field is unset or
            // at None; the engraving tool is never defaulted — the owner wants it picked.
            let unset = match values.get(field).and_then(Value::as_str) {
                None | Some("") => true,
                Some(v) => v.eq_ignore_ascii_case("none"),
            };
            if field == "finish_tool"
                && unset
                && let Some(t) = eighth_mill(&fit)
            {
                patch["value"] = json!(t.name);
            }
            out.insert(field.to_string(), patch);
        }
    }
    Value::Object(out)
}

/// A hint within SolidCraft's limit, cut at a character boundary.
fn cap(mut s: String) -> String {
    if s.len() > HINT_MAX {
        let mut end = HINT_MAX - "…".len();
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        s.truncate(end);
        s.push('…');
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The form on a job that names no material.
    fn fields(values: &Value, list: &Value) -> Value {
        super::fields(values, list, &Material::default(), "")
    }

    /// The line under a Tool field is for the material picked, never another's numbers.
    #[test]
    fn the_picked_tools_line_is_the_materials() {
        let hint = |tool: &str, material: &str| {
            let out = super::fields(&json!({ "finish_tool": tool }), &design(), &Material::find(material, &Value::Null), "My router");
            out["finish_tool"]["hint"].as_str().unwrap().to_string()
        };
        assert!(hint("1/8 in end mill", "mdf").contains("MDF: 18000 rpm"));
        let none = hint("1/8 in end mill", "Aluminium");
        assert!(none.contains("no cutting data for Aluminium") && !none.contains("18000"), "{none}");
    }

    /// A design's routing list: three tools on "My router", two with cutting data.
    fn design() -> Value {
        let cut = |mat: &str, rpm: f64, feed: f64| json!({"material": mat, "machine": "My router", "pass_depth": 1.6, "stepover": 0.4, "rpm": rpm, "feed": feed, "plunge_feed": feed / 4.0, "power_pct": 0.0, "passes": 0, "air_assist": false});
        let tool = |name: &str, kind: &str, d: f64, a: f64, n: u32, cutting: Value| json!({"id": format!("id-{name}"), "name": name, "notes": "", "kind": kind, "units": "mm", "diameter": d, "angle_deg": a, "tip_diameter": 0.0, "tip_radius": 0.0, "corner_radius": 0.0, "flutes": 2, "flute_length": 0.0, "numbers": [{"machine": "My router", "number": n}], "cutting": cutting});
        json!({
            "toolpaths": [],
            "library": null,
            "tools": [
                tool("1/8 in end mill", "end_mill", 3.175, 90.0, 2, json!([cut("Hardwood", 18000.0, 1500.0), cut("MDF", 18000.0, 3200.0)])),
                tool("60 deg V-bit", "v_bit", 12.7, 60.0, 5, json!([cut("Hardwood", 16000.0, 2540.0)])),
                tool("1/4 in end mill", "end_mill", 6.35, 90.0, 4, json!([])),
            ]
        })
    }

    #[test]
    fn tools_come_with_their_cutting_data() {
        let t = design_tools(&design());
        assert_eq!(t.iter().map(|t| t.number).collect::<Vec<_>>(), [Some(2), Some(5), Some(4)]);
        let c = &t[0].cutting[0];
        assert_eq!((c.material.as_str(), c.feed), ("Hardwood", 1500.0), "the design's first entry");
        assert!(t[2].cutting.is_empty());
    }

    #[test]
    fn each_tool_field_offers_only_end_mills() {
        let out = fields(&json!({"units": "in"}), &design());
        let sent = |f: &str| out[f]["choices"].as_array().unwrap().iter().map(|c| c["const"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        assert_eq!(sent("finish_tool"), ["none", "1/8 in end mill", "1/4 in end mill"]);
        assert_eq!(sent("rough_tool"), ["none", "1/8 in end mill", "1/4 in end mill"], "a V-bit can't cut the frame");
        assert_eq!(
            out["finish_tool"]["choices"],
            json!([
                {"const": "none", "title": "None: use the bit below"},
                {"const": "1/8 in end mill", "title": "T2 – 1/8 in end mill · Ø 0.125 in"},
                {"const": "1/4 in end mill", "title": "T4 – 1/4 in end mill · Ø 0.25 in"},
            ]),
            "each tool titled by its number, name and size in the form's units"
        );
        let mm = fields(&json!({"units": "mm"}), &design());
        assert_eq!(mm["finish_tool"]["choices"][1]["title"], "T2 – 1/8 in end mill · Ø 3.17 mm");
        let none = out["finish_tool"]["hint"].as_str().unwrap();
        assert!(none.starts_with("None: the bit below") && none.contains("1/4 in end mill (Ø 0.25 in)"), "{none}");
    }

    #[test]
    fn the_picked_tool_shows_its_data_in_the_forms_units() {
        let inch = fields(&json!({"units": "in", "finish_tool": "1/8 in end mill"}), &design());
        assert_eq!(
            inch["finish_tool"]["hint"],
            "T2 – 1/8 in end mill · end mill Ø 0.125 in · Hardwood: 18000 rpm, feed 59.1 in/min, plunge 14.8 in/min, pass 0.063 in"
        );
        let mm = fields(&json!({"units": "mm", "rough_tool": "T2"}), &design());
        assert_eq!(
            mm["rough_tool"]["hint"],
            "T2 – 1/8 in end mill · end mill Ø 3.17 mm · Hardwood: 18000 rpm, feed 1500 mm/min, plunge 375 mm/min, pass 1.6 mm",
            "a hand-written T2 picks the tool too"
        );
        let bare = fields(&json!({"finish_tool": "1/4 in end mill"}), &design());
        assert!(bare["finish_tool"]["hint"].as_str().unwrap().ends_with("the routing job's defaults apply"));
    }

    #[test]
    fn without_tools_only_none_is_offered() {
        let out = fields(&json!({}), &json!({"tools": []}));
        assert_eq!(out["finish_tool"]["choices"], json!([{"const": "none", "title": "None: use the bit below"}]));
        assert!(out["finish_tool"]["hint"].as_str().unwrap().contains("add one in the Routing tab"));
        assert_eq!(out["engrave_tool"]["choices"], json!([{"const": "none", "title": "None: the labels need an engraving tool"}]));
        assert!(out["engrave_tool"]["hint"].as_str().unwrap().contains("add one in the Routing tab"));
        assert!(out["finish_tool"].get("value").is_none() && out["engrave_tool"].get("value").is_none(), "nothing to default to");
    }

    #[test]
    fn the_frame_bit_defaults_to_the_eighth_inch_end_mill() {
        // Untouched, or explicitly at None: the hook patches the design's 1/8" end mill in —
        // the owner's default (issue CAMCarve/lightbox#3). The host applies the patch only
        // while the user has not edited the field.
        for values in [json!({}), json!({"finish_tool": "none"}), json!({"finish_tool": ""})] {
            let out = fields(&values, &design());
            assert_eq!(out["finish_tool"]["value"], "1/8 in end mill", "{values}");
        }
        // A pick — even None after a real tool — is the user's: never overwritten.
        for values in [json!({"finish_tool": "1/4 in end mill"}), json!({"finish_tool": "T4"})] {
            let out = fields(&values, &design());
            assert!(out["finish_tool"].get("value").is_none(), "{values}");
        }
        // The engraving tool is never defaulted: the owner wants it picked.
        let out = fields(&json!({}), &design());
        assert!(out["engrave_tool"].get("value").is_none());
        // No 1/8" mill in the design: nothing to default to.
        let out = fields(
            &json!({}),
            &json!({"tools": [
                {"id": "a", "name": "1/4 in end mill", "kind": "end_mill", "diameter": 6.35, "angle_deg": 90.0, "numbers": []},
                {"id": "b", "name": "60 deg V-bit", "kind": "v_bit", "diameter": 12.7, "angle_deg": 60.0, "numbers": []},
            ]}),
        );
        assert!(out["finish_tool"].get("value").is_none());
    }

    #[test]
    fn the_engrave_field_offers_only_engraving_tools() {
        let out = fields(&json!({}), &design());
        let sent = out["engrave_tool"]["choices"].as_array().unwrap();
        assert_eq!(sent[0], json!({"const": "none", "title": "None: the labels need an engraving tool"}), "the None choice says a pick is required");
        let consts: Vec<&str> = sent.iter().skip(1).map(|c| c["const"].as_str().unwrap()).collect();
        assert_eq!(consts, ["60 deg V-bit"], "end mills are not offered for the labels");
        let hint = out["engrave_tool"]["hint"].as_str().unwrap();
        assert!(hint.starts_with("None: the labels need an engraving tool"), "{hint}");
        // A tapered ball nose is an engraving tool too; the frame's fields ignore it.
        let out = fields(
            &json!({}),
            &json!({"tools": [
                {"id": "a", "name": "1/8 in end mill", "kind": "end_mill", "diameter": 3.175, "angle_deg": 90.0, "numbers": []},
                {"id": "b", "name": "1 mm tapered ball", "kind": "tapered_ball_nose", "diameter": 1.0, "angle_deg": 90.0, "numbers": []},
            ]}),
        );
        let sent = out["engrave_tool"]["choices"].as_array().unwrap();
        assert_eq!(sent[1]["const"], "1 mm tapered ball");
        let sent = out["finish_tool"]["choices"].as_array().unwrap();
        assert_eq!(sent.len(), 2, "None plus the end mill: the tapered ball nose is no mill");
        assert_eq!(sent[1]["const"], "1/8 in end mill");
    }

    #[test]
    fn a_choice_title_is_one_line_within_the_limit() {
        let u = Units { inches: true };
        let tool =
            |name: &str| Tool { number: Some(150), name: name.into(), kind: "end_mill".into(), diameter: 6.35, angle_deg: 90.0, cutting: vec![] };
        assert_eq!(tool_choice(&tool(" two\nlines "), &u)["title"], "T150 – two lines · Ø 0.25 in");
        let long = tool_choice(&tool(&"é".repeat(400)), &u);
        let title = long["title"].as_str().unwrap();
        assert!(title.chars().count() == TITLE_MAX && title.ends_with('…'), "{title}");
        assert_eq!(long["const"], "é".repeat(400), "the value is the tool's name, whole");
    }

    #[test]
    fn the_tool_fields_take_their_choices_from_the_hook() {
        // SolidCraft refuses the annotation beside `oneOf` or `enum` at install.
        let manifest: Value = serde_json::from_str(include_str!("../plugin.json")).unwrap();
        let tool = &manifest["$defs"]["tool"];
        assert_eq!(tool["x-solidcraft-choices"], "hook");
        assert!(tool.get("oneOf").is_none() && tool.get("enum").is_none());
        assert_eq!(tool["default"], "none", "a run with no tool picked uses the form's bit");
        assert_eq!(manifest["min_host_version"], "0.65.0", "the native routing commands need 0.65.0");
    }

    #[test]
    fn long_hints_are_cut_to_the_limit() {
        let s = cap("é".repeat(800));
        assert!(s.len() <= HINT_MAX && s.ends_with('…'));
    }
}
