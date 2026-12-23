//! The routing toolpaths the run asks for — the gadget's, made by the design's own routing
//! commands over the sketches the run draws: drawn, timed and editable from the Routing tab like
//! one made from its own form. Each name ends with its depth, as the gadget's did. Nothing here
//! calls SolidCraft, so it is unit-tested natively.
//!
//! Two differences from the gadget, both of the native routing: its pocket takes one tool, so
//! two-tool pocketing is two toolpaths, a roughing pocket that leaves the finishing allowance on
//! the walls and floor, then the finishing pocket; and the boards are cut free last, after every
//! pocket.

use crate::bad;
use crate::craft::plugin::types::PluginError;
use crate::frame::{Fixes, JointCut, Layer, Plan, Spec, show};
use crate::own_bits::OwnBit;
use serde_json::{Value, json};

/// Every toolpath this plugin makes is named starting with this: a re-run replaces them all.
pub const PREFIX: &str = "LF - ";

/// The tools the run owns, under names it owns, for the Tool fields set to None: added when the
/// design does not have them, edited to the form's bit when it does. The form owns the bits'
/// sizes; the Routing tab owns the cutting data beside them.
pub const FINISH_TOOL: &str = "LF_FinishBit";
pub const ROUGH_TOOL: &str = "LF_RoughBit";

/// What a toolpath picks in its sketch: its closed shapes (all of them), or its lines.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pick {
    Shapes,
    Lines,
}

/// One toolpath the run asks for: the command that makes it, its name, the sketch it cuts and
/// what in that sketch it picks, and its parameters less `sources` — the tool, the depth and the
/// form's choices, for the caller to give its sources once the sketches are drawn.
#[derive(Debug)]
pub struct Cut {
    pub command: &'static str,
    pub name: String,
    pub layer: Layer,
    pub pick: Pick,
    pub params: Value,
}

/// Holding tabs on the boards' profile, as the gadget's: 8 mm long, 3 mm thick, one every 150 mm
/// (Carvepath's spacing default, which the gadget's runs used).
const TAB_LENGTH: f64 = 8.0;
const TAB_THICKNESS: f64 = 3.0;
const TAB_SPACING: f64 = 150.0;

/// The tool kinds the frame's pockets and profile cut with: the gadget's end mills.
pub const MILLS: &[&str] = &["end_mill", "bull_nose"];

/// The tool kinds that can engrave the part labels: cutters that leave a readable line. The
/// labels are never cut with the frame's bit (owner, 2026-12-16).
pub const ENGRAVE: &[&str] = &["v_bit", "ball_nose", "tapered_ball_nose"];

/// Each Tool field of the dialog, with the tool kinds its operation takes.
pub const TOOL_FIELDS: [(&str, &[&str]); 3] = [("finish_tool", MILLS), ("rough_tool", MILLS), ("engrave_tool", ENGRAVE)];

/// One of the design's tools, as the run sees it: what a Tool field picks, and what the toolpaths
/// name.
#[derive(Debug, Clone, PartialEq)]
pub struct DesignTool {
    pub id: String,
    pub name: String,
    /// The kind in the routing commands' words: end_mill, bull_nose…
    pub kind: String,
    /// mm.
    pub diameter: f64,
    /// A V-bit's included angle, degrees.
    pub angle_deg: f64,
    /// Its numbers on the machines the design names.
    pub numbers: Vec<u32>,
}

/// The design's tools, as `routing.list` holds them (empty when the design has none: the list
/// never fails).
pub fn design_tools(list: &Value) -> Vec<DesignTool> {
    list["tools"]
        .as_array()
        .map(|ts| {
            ts.iter()
                .map(|t| DesignTool {
                    id: t["id"].as_str().unwrap_or_default().to_string(),
                    name: t["name"].as_str().unwrap_or_default().to_string(),
                    kind: t["kind"].as_str().unwrap_or_default().to_string(),
                    diameter: t["diameter"].as_f64().unwrap_or_default(),
                    angle_deg: t["angle_deg"].as_f64().unwrap_or_default(),
                    numbers: t["numbers"]
                        .as_array()
                        .map(|ns| ns.iter().filter_map(|n| n["number"].as_u64()).map(|n| n as u32).collect())
                        .unwrap_or_default(),
                })
                .collect()
        })
        .unwrap_or_default()
}

/// Tool field `field`'s tool, `key` — a design tool's name, its id, or its number on a machine —
/// checked against the kinds its toolpath takes. None: the form's bit.
fn picked_kinds<'a>(
    tools: &'a [DesignTool],
    key: &Option<String>,
    field: &str,
    kinds: &[&str],
    need: &str,
) -> Result<Option<&'a DesignTool>, PluginError> {
    let Some(key) = key else { return Ok(None) };
    // By name first, then id, then its number on a machine: a name is what the dialog offers,
    // the rest are what a hand-written form may hold.
    let t = tools
        .iter()
        .find(|t| t.name.eq_ignore_ascii_case(key))
        .or_else(|| tools.iter().find(|t| t.id == key.as_str()))
        .or_else(|| tools.iter().find(|t| t.numbers.iter().any(|n| format!("T{n}") == key.as_str())))
        .ok_or_else(|| {
            let have: Vec<String> = tools.iter().filter(|t| kinds.contains(&t.kind.as_str())).map(|t| t.name.clone()).collect();
            let have = if have.is_empty() { "none of the design's tools can".to_string() } else { format!("these can: {}", have.join(", ")) };
            bad(field, format!("there's no tool {key} in the design; {have}"))
        })?;
    if !kinds.contains(&t.kind.as_str()) {
        return Err(bad(field, format!("{} is a {}: {need}", t.name, t.kind.replace('_', " "))));
    }
    Ok(Some(t))
}

/// The tool `key` picks for the frame's pockets and profile: an end mill.
fn picked<'a>(tools: &'a [DesignTool], key: &Option<String>, field: &str) -> Result<Option<&'a DesignTool>, PluginError> {
    picked_kinds(tools, key, field, MILLS, "the frame's pockets and profile need an end mill")
}

/// The bits the run cuts with, mm: the finishing one and, with two-tool pocketing, the roughing
/// one — each a design tool's name and diameter, or the form's bit — and the engraving tool the
/// part labels are engraved with, a design tool's name. The labels always have one: a run with
/// labels refuses without one (owner, 2026-12-16: the engrave option's toolpath must name an
/// engraving tool, never the frame's bit).
#[derive(Debug, Clone, PartialEq)]
pub struct Bits {
    pub finish: (Option<String>, f64),
    pub rough: Option<(Option<String>, f64)>,
    pub engrave: Option<String>,
}

impl Bits {
    /// The tools' names: a picked one's, else the run's own.
    pub fn names(&self) -> Vec<String> {
        let own = |tool: &Option<String>, own: &str| tool.clone().unwrap_or_else(|| own.to_string());
        let mut out = vec![own(&self.finish.0, FINISH_TOOL)];
        out.extend(self.rough.as_ref().map(|(tool, _)| own(tool, ROUGH_TOOL)));
        out.extend(self.engrave.clone());
        out
    }
}

pub fn bits(s: &Spec, tools: &[DesignTool]) -> Result<Bits, PluginError> {
    let c = &s.cutting;
    let finish = picked(tools, &c.tool, "finish_tool")?;
    let finish = (finish.map(|t| t.name.clone()), finish.map_or(c.bit, |t| t.diameter));
    let rough = if c.rough {
        let r = picked(tools, &c.rough_tool, "rough_tool")?;
        Some((r.map(|t| t.name.clone()), r.map_or(c.rough_bit, |t| t.diameter)))
    } else {
        None
    };
    let engrave = if s.labels.is_some() {
        let e = picked_kinds(tools, &c.engrave_tool, "engrave_tool", ENGRAVE, "the part labels need a V-bit or ball nose")?;
        match e {
            Some(t) => Some(t.name.clone()),
            // Without toolpaths there is no engraving toolpath to name one for; with them, the
            // run refuses (owner, 2026-12-16). `Spec::check` refuses the same case first; this
            // keeps `bits` honest on its own.
            None if s.toolpaths => {
                return Err(bad("engrave_tool", "Part labels: pick an engraving tool for the labels — a V-bit or ball nose from the Tool Database"));
            }
            None => None,
        }
    } else {
        None
    };
    Ok(Bits { finish, rough, engrave })
}

/// A tool the run owns, for a Tool field set to None: its name, kind and the form's diameter.
/// The cutting data beside it is the Routing tab's.
#[derive(Debug, Clone, PartialEq)]
pub struct OwnedTool {
    pub name: &'static str,
    pub kind: &'static str,
    pub diameter: f64,
}

/// The tools the run owns that a Tool field set to None needs: the finishing bit, and the
/// roughing one with two-tool pocketing, each at the resolved bit's diameter. A field that
/// picked a design tool is the design's tool: the run neither adds nor edits its own then
/// (owner, 2026-12-16: the plugin was designating tools that are not in the Tool Database).
pub fn owned_tools(bits: &Bits) -> Vec<OwnedTool> {
    let mut out = Vec::new();
    if bits.finish.0.is_none() {
        out.push(OwnedTool { name: FINISH_TOOL, kind: "end_mill", diameter: bits.finish.1 });
    }
    if let Some((None, d)) = &bits.rough {
        out.push(OwnedTool { name: ROUGH_TOOL, kind: "end_mill", diameter: *d });
    }
    out
}

/// [`owned_tools`] as the shared bit plan takes them.
pub fn own_bits(bits: &Bits) -> Vec<OwnBit> {
    owned_tools(bits).into_iter().map(|t| OwnBit { name: t.name.into(), kind: t.kind.into(), diameter: t.diameter, angle_deg: None }).collect()
}

/// "LF - Slot 1 (Acrylic) (8.0 mm deep)": in the form's units, as the gadget named them in the job's.
pub fn depth_name(name: &str, depth: f64, inches: bool) -> String {
    // Inches to three places, or four when a sixteenth needs them (3/16 = 0.1875).
    let d = if inches {
        let v = format!("{:.4}", depth / crate::frame::INCH);
        format!("{} in", v.strip_suffix('0').unwrap_or(&v))
    } else {
        format!("{depth:.1} mm")
    };
    format!("{name} ({d} deep)")
}

/// What the pieces need of the material, mm: the layout's width and height with its margins, from
/// the job's corner, and the material's thickness.
fn needs(s: &Spec, plan: &Plan) -> (f64, f64, f64) {
    (plan.max[0] - s.job_corner.0 + s.ox, plan.max[1] - s.job_corner.1 + s.oy, s.t)
}

/// The Job Setup write, or None when the design's job needs none. A design with no job gets one at
/// the origin with the size and thickness the pieces need. A design that has one keeps its corner,
/// its thickness and its size: every other toolpath in it is placed by them. Its material only
/// grows, when the pieces don't fit on it. [`job_warnings`] says what differed. The job's type and
/// units are never given. `held` is a `routing.job_setup` read's reply.
pub fn job_setup_call(s: &Spec, plan: &Plan, held: &Value) -> Option<Value> {
    let (w, h, thickness) = needs(s, plan);
    let Some(job) = held.get("job").filter(|j| !j.is_null()) else {
        return Some(json!({ "width": w, "height": h, "thickness": thickness, "x": 0.0, "y": 0.0 }));
    };
    let (hw, hh) = (job["width"].as_f64().unwrap_or(0.0), job["height"].as_f64().unwrap_or(0.0));
    (w > hw + 1e-9 || h > hh + 1e-9).then(|| json!({ "width": w.max(hw), "height": h.max(hh) }))
}

/// The corner of the design's job, where the pieces are laid out from; the origin when it has none.
pub fn job_corner(held: &Value) -> (f64, f64) {
    let job = &held["job"];
    (job["x"].as_f64().unwrap_or(0.0), job["y"].as_f64().unwrap_or(0.0))
}

/// What the run says when the design's job is not what the pieces would have set.
pub fn job_warnings(s: &Spec, plan: &Plan, held: &Value) -> Vec<String> {
    let Some(job) = held.get("job").filter(|j| !j.is_null()) else { return Vec::new() };
    let (w, h, thickness) = needs(s, plan);
    let u = |v: f64| show(v, s.inches);
    let mut out = Vec::new();
    let (x, y) = job_corner(held);
    if x != 0.0 || y != 0.0 {
        out.push(format!("the design's job has its corner at {}, {}: the run keeps it and lays the pieces out from there", u(x), u(y)));
    }
    let stock = job["thickness"].as_f64().unwrap_or(thickness);
    if (stock - thickness).abs() > 1e-6 {
        let so = if stock > thickness {
            format!("cutting them out stops {} above the bottom of it, and they stay joined to it", u(stock - thickness))
        } else {
            format!("cutting them out goes {} below the bottom of it", u(thickness - stock))
        };
        out.push(format!(
            "the design's job has {} thick material and the pieces are {} thick: the run changes neither, so {so}. Make the two the same",
            u(stock),
            u(thickness)
        ));
    }
    let (hw, hh) = (job["width"].as_f64().unwrap_or(0.0), job["height"].as_f64().unwrap_or(0.0));
    if w > hw + 1e-9 || h > hh + 1e-9 {
        out.push(format!("the job's material grows to hold the pieces: {} x {} becomes {} x {}", u(hw), u(hh), u(w.max(hw)), u(h.max(hh))));
    }
    out
}

/// Every closed profile of a sketch, as a toolpath's source: the picks are the whole sketch.
pub fn all_profiles(sketch: u64) -> Value {
    json!([{ "type": "profiles", "sketch": sketch, "loops": [] }])
}

/// The sketch's recorded curve ids, as a toolpath's source: the lines the label engrave follows.
pub fn picked_curves(sketch: u64, curves: &[String]) -> Value {
    json!([{ "type": "curves", "sketch": sketch, "curves": curves }])
}

/// The pockets the plan has: each sketch's toolpath name and depth, in cutting order.
fn pockets(s: &Spec, plan: &Plan, fixes: &Fixes) -> Vec<(Layer, String, f64)> {
    let mut v = Vec::new();
    for (i, sl) in s.slots.iter().enumerate() {
        if sl.on && !fixes.skip_slot[i] {
            v.push((Layer::Slot(i), format!("{PREFIX}Slot {} ({})", i + 1, sl.material()), sl.d));
        }
    }
    for (cut, name) in [(JointCut::Dado, "Joint Dado"), (JointCut::Rabbet, "Joint Rabbet")] {
        v.push((Layer::Joint(cut), format!("{PREFIX}{name}"), cut.depth(s)));
    }
    v.push((Layer::Cable, format!("{PREFIX}Cable Hole"), s.t));
    if let Some(m) = &s.mount {
        v.push((Layer::Mount, format!("{PREFIX}Wall Mount"), if m.keyhole { m.depth } else { s.t }));
    }
    if let Some(b) = &s.back {
        v.push((Layer::BackHoles, format!("{PREFIX}Back Fasteners"), if b.magnets { b.magnet_depth } else { s.t }));
    }
    if let Some(d) = &s.divider {
        v.push((Layer::DividerDado, format!("{PREFIX}Divider Dado"), d.dado_depth));
    }
    v.push((Layer::Marquee, format!("{PREFIX}Marquee Bulbs"), s.t));
    v.retain(|(l, ..)| !plan.shapes(*l).is_empty());
    v
}

fn pocket(name: String, layer: Layer, depth: f64, allowance: f64, tool: &str) -> Cut {
    let params = json!({ "name": name.clone(), "tool": tool, "depth": depth, "style": "offset", "allowance": allowance, "final_pass": 0.0, "ramp_angle_deg": 0.0 });
    Cut { command: "routing.toolpath.pocket", name, layer, pick: Pick::Shapes, params }
}

fn profile(name: String, depth: f64, allowance: f64, tool: &str) -> Cut {
    // Tabs need some board under them: none on stock thinner than twice their thickness.
    let tabs = depth > 2.0 * TAB_THICKNESS;
    let mut params = json!({
        "name": name.clone(), "tool": tool, "depth": depth, "side": "outside", "direction": "climb",
        "allowance": allowance, "final_pass": 0.0, "ramp_angle_deg": 0.0,
    });
    if tabs {
        params["tab_spacing"] = json!(TAB_SPACING);
        params["tab_length"] = json!(TAB_LENGTH);
        params["tab_thickness"] = json!(TAB_THICKNESS);
    } else {
        params["tabs"] = json!(0);
    }
    Cut { command: "routing.toolpath.profile", name, layer: Layer::Outlines, pick: Pick::Shapes, params }
}

/// The run's toolpaths, in cutting order, and the notes on them: the pockets a bit can't cut, and
/// those the roughing bit can't help with (the gadget's notes).
pub fn cuts(s: &Spec, plan: &Plan, fixes: &Fixes, bits: &Bits) -> (Vec<Cut>, Vec<String>) {
    let u = |v: f64| show(v, s.inches);
    let mut v = Vec::new();
    let mut notes = Vec::new();
    let finish = &bits.finish;
    let finish_tool = finish.0.clone().unwrap_or_else(|| FINISH_TOOL.to_string());
    let a = s.cutting.allowance;
    for (layer, name, depth) in pockets(s, plan, fixes) {
        let shapes = plan.shapes(layer);
        let fit = |bit: f64, leave: f64| shapes.iter().filter(|sh| sh.pocket_width() - 2.0 * leave > bit + 1e-9).count();
        let short = name.trim_start_matches(PREFIX);
        // A pocket its bit fits nowhere in computes as a failure: left out before it is made,
        // and said (and it would undo the run if it were made).
        match fit(finish.1, 0.0) {
            0 => {
                notes.push(format!("{short}: no toolpath was made, the {} bit is too wide for every shape in it", u(finish.1)));
                continue;
            }
            n if n < shapes.len() => notes.push(format!(
                "{short}: {} of its {} shapes are narrower than the {} bit and are left uncut",
                shapes.len() - n,
                shapes.len(),
                u(finish.1)
            )),
            _ => {}
        }
        if let Some(rough) = &bits.rough {
            let rough_tool = rough.0.clone().unwrap_or_else(|| ROUGH_TOOL.to_string());
            let min_depth = a + rough.1 * 0.5;
            if fit(rough.1, a) == 0 {
                notes.push(format!("{short} is narrower than the {} roughing bit can enter: the finishing bit cuts it alone", u(rough.1)));
            } else if depth < min_depth {
                notes.push(format!(
                    "{short} ({} deep) is too shallow for the {} roughing bit to help: the finishing bit cuts it alone",
                    u(depth),
                    u(rough.1)
                ));
            } else {
                v.push(pocket(depth_name(&format!("{name} (Roughing)"), depth - a, s.inches), layer, depth - a, a, &rough_tool));
            }
        }
        v.push(pocket(depth_name(&name, depth, s.inches), layer, depth, 0.0, &finish_tool));
    }
    if let Some((_, depth)) = s.labels {
        let name = depth_name(&format!("{PREFIX}Part Labels Engrave"), depth, s.inches);
        // The engraving tool the form picked — a design tool, never the frame's bit. `bits`
        // refuses labels without one when toolpaths are on, and `cuts` only runs then, so this
        // is always Some; the `if` keeps the no-`expect` rule (lib.rs) instead.
        if let Some(tool) = &bits.engrave {
            let params = json!({ "name": name.clone(), "tool": tool, "depth": depth, "fill": "none" });
            v.push(Cut { command: "routing.toolpath.quick_engrave", name, params, layer: Layer::Labels, pick: Pick::Lines });
        }
    }
    // The boards cut free, last: roughed first when asked, leaving the profile's own allowance.
    let profile_allow = s.cutting.profile_allowance.unwrap_or(a);
    let name = format!("{PREFIX}Frame Piece Profile Cut");
    let rough_tool = bits.rough.as_ref().map(|r| r.0.clone().unwrap_or_else(|| ROUGH_TOOL.to_string()));
    match rough_tool {
        Some(tool) if s.cutting.rough_profile && profile_allow > 0.0 && !fixes.drop_profile_rough => {
            v.push(profile(depth_name(&format!("{name} (Roughing)"), s.t, s.inches), s.t, profile_allow, &tool));
            v.push(profile(depth_name(&format!("{name} (Finishing)"), s.t, s.inches), s.t, 0.0, &finish_tool));
        }
        _ => v.push(profile(depth_name(&name, s.t, s.inches), s.t, 0.0, &finish_tool)),
    }
    if bits.rough.is_some() && a > 0.0 {
        notes.push(format!("Pocket roughing leaves a {} finishing allowance for the finishing bit", u(a)));
    }
    (v, notes)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::{plan, settle_sizes};
    use serde_json::{Value, json};

    /// The design's tools the picks resolve against: a 1/8" end mill (T2) and a V-bit (T5), the
    /// set the dialog's default pick and the labels' engraving tool come from.
    fn design_tools() -> Vec<DesignTool> {
        let t = |name: &str, kind: &str, diameter, numbers: &[u32]| DesignTool {
            id: format!("id-{name}"),
            name: name.into(),
            kind: kind.into(),
            diameter,
            angle_deg: 90.0,
            numbers: numbers.into(),
        };
        vec![t("1/8 in end mill", "end_mill", 3.175, &[2]), t("60 deg V-bit", "v_bit", 12.7, &[5])]
    }

    fn run(p: Value) -> (Vec<Cut>, Vec<String>) {
        let mut s = Spec::from_form(&p).unwrap();
        let b = bits(&s, &design_tools()).unwrap();
        let f = settle_sizes(&mut s, b.finish.1, b.rough.as_ref().map(|r| r.1)).unwrap();
        let pl = plan(&s);
        cuts(&s, &pl, &f, &b)
    }

    fn names(p: Value) -> Vec<String> {
        run(p).0.iter().map(|c| c.name.clone()).collect()
    }

    #[test]
    fn the_defaults_pocket_then_cut_free() {
        assert_eq!(
            names(json!({"create_toolpaths": true, "bit_diameter": "2"})),
            [
                "LF - Slot 1 (Acrylic) (8.0 mm deep)",
                "LF - Joint Dado (9.0 mm deep)",
                "LF - Joint Rabbet (12.0 mm deep)",
                "LF - Frame Piece Profile Cut (18.0 mm deep)"
            ]
        );
    }

    #[test]
    fn inch_names_have_three_decimals_or_four_for_sixteenths() {
        let n = names(json!({"starter": "8x10-portrait", "create_toolpaths": true, "bit_diameter": "1/8"}));
        assert_eq!(n[0], "LF - Slot 1 (Acrylic) (0.3125 in deep)");
        assert_eq!(n.last().unwrap(), "LF - Frame Piece Profile Cut (0.750 in deep)");
    }

    #[test]
    fn two_tool_pocketing_roughs_then_finishes() {
        let (c, notes) = run(json!({"rough_enable": true, "rough_bit_diameter": "4", "bit_diameter": "3", "slot1_width": "6", "slot1_setback": "3"}));
        let n: Vec<&str> = c.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(n[0], "LF - Slot 1 (Acrylic) (Roughing) (7.7 mm deep)");
        assert_eq!(n[1], "LF - Slot 1 (Acrylic) (8.0 mm deep)");
        assert_eq!(c[0].params["allowance"], 0.3);
        assert_eq!(c[0].params["tool"], "LF_RoughBit", "the roughing bit the run owns");
        assert_eq!(c[1].params["tool"], "LF_FinishBit");
        assert_eq!(c[1].params["allowance"], 0.0);
        // The 6 wide dado leaves 5.4 for the 4 mm roughing bit; the rabbet 9 wide, too.
        assert!(n.contains(&"LF - Joint Dado (Roughing) (8.7 mm deep)"));
        assert!(notes.iter().any(|n| n.contains("finishing allowance")));
    }

    #[test]
    fn a_groove_the_roughing_bit_cant_enter_is_finished_alone() {
        let (c, notes) =
            run(json!({"rough_enable": true, "rough_bit_diameter": "6", "bit_diameter": "3", "slot1_width": "6.5", "slot1_setback": "3"}));
        assert_eq!(c[0].name, "LF - Slot 1 (Acrylic) (8.0 mm deep)");
        assert!(notes.iter().any(|n| n.starts_with("Slot 1 (Acrylic) is narrower than the 6 mm roughing bit")), "{notes:?}");
    }

    #[test]
    fn a_pocket_no_shape_of_takes_the_bit_is_skipped() {
        let (c, notes) = run(json!({"cable_enable": true, "cable_dia": "3", "bit_diameter": "3"}));
        assert!(c.iter().all(|c| !c.name.contains("Cable")));
        assert!(notes.iter().any(|n| n.starts_with("Cable Hole: no toolpath")));
    }

    #[test]
    fn profile_roughing_has_its_own_allowance() {
        let (c, _) = run(
            json!({"rough_enable": true, "rough_profile": true, "rough_bit_diameter": "6", "bit_diameter": "3", "profile_finish_allowance": "0.5", "slot1_width": "8", "slot1_setback": "3", "joint_type": "butt"}),
        );
        let n: Vec<&str> = c.iter().map(|c| c.name.as_str()).collect();
        assert_eq!(
            n[n.len() - 2..],
            ["LF - Frame Piece Profile Cut (Roughing) (18.0 mm deep)", "LF - Frame Piece Profile Cut (Finishing) (18.0 mm deep)"]
        );
        assert_eq!(c[c.len() - 2].params["allowance"], 0.5);
        assert_eq!(c[c.len() - 1].params["tab_length"], 8.0);
        assert_eq!(c[c.len() - 1].params["tab_thickness"], 3.0);
        assert_eq!(c[c.len() - 1].params["tab_spacing"], 150.0);
    }

    #[test]
    fn a_thin_board_is_cut_without_tabs() {
        // 5 mm of stock is thinner than twice a 3 mm tab: no tabs on the profile.
        let (c, _) = run(json!({"mat_thickness": "5", "joint_depth": "2", "tongue_thickness": "2", "slot1_enable": false}));
        let p = c.iter().find(|c| c.command == "routing.toolpath.profile").unwrap();
        assert_eq!(p.params["tabs"], 0);
        assert!(p.params.get("tab_length").is_none());
    }

    #[test]
    fn add_ons_each_get_a_toolpath() {
        let n = names(json!({
            "bit_diameter": "2", "cable_enable": true, "mount_enable": true, "mount_type": "keyhole", "back_enable": true,
            "back_fastener": "magnets", "divider_enable": true, "marquee_enable": true, "labels_enable": true, "engrave_tool": "T5",
        }));
        let short: Vec<String> = n.iter().map(|n| n.split(" (").next().unwrap().to_string()).collect();
        assert_eq!(
            short,
            [
                "LF - Slot 1",
                "LF - Joint Dado",
                "LF - Joint Rabbet",
                "LF - Cable Hole",
                "LF - Wall Mount",
                "LF - Back Fasteners",
                "LF - Divider Dado",
                "LF - Marquee Bulbs",
                "LF - Part Labels Engrave",
                "LF - Frame Piece Profile Cut"
            ]
        );
        assert!(n[4].ends_with("(6.0 mm deep)") && n[5].ends_with("(5.0 mm deep)"), "keyholes and magnets are blind");
    }

    #[test]
    fn every_cut_names_a_tool_and_picks_its_sketch() {
        let cuts = run(json!({"labels_enable": true, "bit_diameter": "2", "engrave_tool": "T5"})).0;
        for c in &cuts {
            let tool = c.params["tool"].as_str().unwrap();
            // The pockets and the profile cut with the form's bit; the labels with the engraving
            // tool the form picked (owner, 2026-12-16) — never the frame's bit.
            assert!(tool == "LF_FinishBit" || tool == "60 deg V-bit", "{tool}");
            assert!(matches!(c.pick, Pick::Shapes | Pick::Lines));
        }
        let engrave = cuts.iter().find(|c| c.command == "routing.toolpath.quick_engrave").unwrap();
        assert_eq!(engrave.params["tool"], "60 deg V-bit", "the labels are engraved with the picked engraving tool");
    }

    #[test]
    fn picked_tools_leave_their_sizes_to_the_design() {
        let t = |name: &str, kind: &str, diameter, numbers: &[u32]| DesignTool {
            id: format!("id-{name}"),
            name: name.into(),
            kind: kind.into(),
            diameter,
            angle_deg: 90.0,
            numbers: numbers.into(),
        };
        let tools = vec![t("1/8 in end mill", "end_mill", 3.175, &[2]), t("60 deg V-bit", "v_bit", 12.7, &[5])];
        let s = Spec::from_form(&json!({"finish_tool": "T2"})).unwrap();
        let b = bits(&s, &tools).unwrap();
        assert_eq!(b.finish, (Some("1/8 in end mill".into()), 3.175));
        let (c, _) = cuts(&s, &plan(&s), &Fixes::default(), &b);
        assert_eq!(c[0].params["tool"], "1/8 in end mill");
        assert!(c[0].params.get("tool_diameter").is_none(), "the tool's size is the tool's");
        // A name picks it too, any casing; a V-bit can't cut the frame.
        let s = Spec::from_form(&json!({"finish_tool": "1/8 IN End Mill"})).unwrap();
        assert_eq!(bits(&s, &tools).unwrap().finish.0.as_deref(), Some("1/8 in end mill"));
        let s = Spec::from_form(&json!({"finish_tool": "T5"})).unwrap();
        assert!(matches!(bits(&s, &tools), Err(PluginError::InvalidInput(f)) if f.field == "finish_tool"));
    }

    #[test]
    fn a_picked_tool_leaves_the_tool_database_alone() {
        // The owner (2026-12-16, CAMCarve/lightbox#3): a Tool field that picked a design tool is
        // that tool — the run neither adds nor edits its own LF_* bits then. It used to list
        // LF_FinishBit/LF_RoughBit in the Tool Database no matter what the form picked.
        let tools = design_tools();
        let s = Spec::from_form(&json!({"finish_tool": "T2", "rough_enable": true, "rough_tool": "T2"})).unwrap();
        let b = bits(&s, &tools).unwrap();
        assert!(owned_tools(&b).is_empty(), "both fields picked design tools");

        // Nothing picked: the run's own bits, at the form's diameters, as before.
        let s = Spec::from_form(&json!({"bit_diameter": "3", "rough_enable": true, "rough_bit_diameter": "6"})).unwrap();
        let b = bits(&s, &tools).unwrap();
        assert_eq!(owned_tools(&b).iter().map(|t| t.name).collect::<Vec<_>>(), ["LF_FinishBit", "LF_RoughBit"]);
    }

    #[test]
    fn labels_with_toolpaths_refuse_without_an_engraving_tool() {
        // The owner (2026-12-16): the engrave option's toolpath must name an engraving tool —
        // never the frame's bit. The form refuses first; `bits` refuses the same case on its own.
        let err = Spec::from_form(&json!({"labels_enable": true, "create_toolpaths": true})).unwrap_err();
        assert!(matches!(err, PluginError::InvalidInput(ref f) if f.field == "engrave_tool"), "{err}");
        // Labels without toolpaths: no engraving toolpath is made, so no tool is needed.
        let s = Spec::from_form(&json!({"labels_enable": true})).unwrap();
        assert!(s.labels.is_some());
        assert!(bits(&s, &[]).unwrap().engrave.is_none());
        // With toolpaths: the picked engraving tool resolves, by number or name; a mill is refused.
        let tools = design_tools();
        let s = Spec::from_form(&json!({"labels_enable": true, "create_toolpaths": true, "engrave_tool": "T5"})).unwrap();
        assert_eq!(bits(&s, &tools).unwrap().engrave.as_deref(), Some("60 deg V-bit"));
        let s = Spec::from_form(&json!({"labels_enable": true, "create_toolpaths": true, "engrave_tool": "60 deg V-bit"})).unwrap();
        assert_eq!(bits(&s, &tools).unwrap().engrave.as_deref(), Some("60 deg V-bit"));
        let s = Spec::from_form(&json!({"labels_enable": true, "create_toolpaths": true, "engrave_tool": "T2"})).unwrap();
        assert!(matches!(bits(&s, &tools), Err(PluginError::InvalidInput(f)) if f.field == "engrave_tool"), "an end mill cannot engrave the labels");
    }

    #[test]
    fn a_held_job_keeps_its_corner_thickness_and_size() {
        let s = Spec::from_form(&json!({})).unwrap();
        let pl = plan(&s);
        let (w, h, t) = needs(&s, &pl);
        // No job: the run's own, at the origin.
        for held in [json!({}), json!({ "job": null })] {
            let j = job_setup_call(&s, &pl, &held).unwrap();
            assert_eq!(j, json!({ "width": w, "height": h, "thickness": t, "x": 0.0, "y": 0.0 }));
            assert!(job_warnings(&s, &pl, &held).is_empty());
        }
        // A bigger job, elsewhere and thicker: nothing is written, and both differences are said.
        let held = json!({ "job": { "width": w + 500.0, "height": h + 500.0, "thickness": t + 6.0, "x": 50.0, "y": 30.0 } });
        assert_eq!(job_setup_call(&s, &pl, &held), None);
        assert_eq!(job_corner(&held), (50.0, 30.0));
        let said = job_warnings(&s, &pl, &held);
        assert!(said.len() == 2 && said[0].contains("corner") && said[1].contains("stay joined"), "{said:?}");
        // One too short: its height grows, and nothing else changes.
        let held = json!({ "job": { "width": w + 500.0, "height": h - 100.0, "thickness": t, "x": 0.0, "y": 0.0 } });
        assert_eq!(job_setup_call(&s, &pl, &held), Some(json!({ "width": w + 500.0, "height": h })));
        let said = job_warnings(&s, &pl, &held);
        assert!(said.len() == 1 && said[0].contains("grows"), "{said:?}");
    }

    #[test]
    fn the_pieces_are_laid_out_from_the_jobs_corner() {
        let s = Spec::from_form(&json!({})).unwrap();
        let moved = Spec { job_corner: (50.0, 30.0), ..s.clone() };
        let (a, b) = (plan(&s), plan(&moved));
        assert!((b.max[0] - a.max[0] - 50.0).abs() < 1e-9 && (b.max[1] - a.max[1] - 30.0).abs() < 1e-9);
        let ((w, h, _), (mw, mh, _)) = (needs(&s, &a), needs(&moved, &b));
        assert!((w - mw).abs() < 1e-9 && (h - mh).abs() < 1e-9, "the material they need is the same");
        assert_eq!(a.boards.len(), b.boards.len());
    }
}
