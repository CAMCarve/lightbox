//! SolidCraft's "CAMCarve Lightbox Frame" plugin, ported from Mark's Lightbox Frame Creator
//! gadget for Vectric VCarve: a dialog of the frame's sizes, corner joint, panel slots and
//! add-ons that draws the four boards (and any back panel and dividers) laid flat as sketches on
//! the material's top, models them, cut and assembled, and writes the gadget's toolpaths into the
//! design with its own routing commands: drawn, timed, and editable from the Routing tab like one
//! made from its own form. Every sketch it draws is named `LF_…`, every toolpath `LF - …`; a
//! re-run deletes the last run's first.
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used, clippy::panic, clippy::unimplemented, clippy::todo))]

wit_bindgen::generate!({ world: "lightbox", path: "wit/plugin.wit" });

use craft::plugin::commands;
use craft::plugin::types::{CommandFailure, FieldFailure, PluginError};
use serde_json::{Value, json};
use std::cell::Cell;
use std::collections::HashMap;

mod font;
mod form;
mod frame;
mod geom;
mod materials;
mod model;
mod own_bits;
mod routing;
mod tools;

use frame::{Layer, Notch, Plan, Spec};
use geom::Run;
use routing::Pick;

use materials::Material;
use own_bits::BitPlan;

struct Plugin;

/// The job's machine, as `routing.list` gives it; empty when it names none.
fn machine_of(list: &Value) -> &str {
    list["machine_name"].as_str().map(str::trim).unwrap_or_default()
}

/// The manifest, for the dialog's length defaults.
/// Each dialog field's default, written with the manifest by tools/manifest.py.
const DEFAULTS: &str = include_str!("defaults.json");

const ENTRY: &str = "lightbox";

fn bad(field: &str, reason: impl Into<String>) -> PluginError {
    PluginError::InvalidInput(FieldFailure { field: field.into(), reason: reason.into() })
}

thread_local! {
    /// Host commands this run has made so far. The guard below keeps a run inside a budget
    /// even if the design holds leftovers from elsewhere.
    static CALLS: Cell<usize> = const { Cell::new(0) };
}

/// The most host commands a run makes: the count is checked against this before anything is
/// drawn, so a run that doesn't fit never starts.
const CALL_BUDGET: usize = 250;

fn run(cmd: &str, params: &Value) -> Result<Value, PluginError> {
    if CALLS.get() >= CALL_BUDGET {
        return Err(PluginError::LimitExceeded(format!("this run has made {CALL_BUDGET} host commands: build fewer frames at a time")));
    }
    CALLS.set(CALLS.get() + 1);
    let reply = commands::run(cmd, &params.to_string())?;
    serde_json::from_str(&reply)
        .map_err(|e| PluginError::CommandFailed(CommandFailure { command: cmd.into(), reason: format!("reply is not JSON: {e}") }))
}

/// The last run's sketches, model features and any toolpath's drawing, newest first: what a
/// re-run deletes. Sketches and model features are named `LF_…`; a toolpath's drawing is named
/// after its toolpath, `LF - … toolpath`.
fn last_run() -> Result<Vec<String>, PluginError> {
    let doc = run("document.inspect", &json!({ "timeline": "summary", "bodies": false }))?;
    Ok(doc["timeline"]
        .as_array()
        .map(|tl| {
            tl.iter()
                .rev()
                .filter_map(|f| f["name"].as_str())
                .filter(|n| n.starts_with(frame::PREFIX) || n.starts_with(routing::PREFIX))
                .map(String::from)
                .collect()
        })
        .unwrap_or_default())
}

/// A drawn sketch: its id and its curve ids, in the order drawn.
#[derive(Default)]
struct Drawn {
    id: u64,
    curves: Vec<String>,
}

fn curves(reply: &Value) -> Vec<String> {
    reply["created"]["curves"].as_array().map(|a| a.iter().filter_map(|c| c.as_str().map(String::from)).collect()).unwrap_or_default()
}

/// Host calls drawing takes: a create and a finish a sketch, one a run of a shape.
fn draw_calls(plan: &Plan) -> usize {
    plan.layers.iter().map(|(_, shapes)| 2 + shapes.iter().map(|s| s.runs().len()).sum::<usize>()).sum()
}

fn draw(plan: &Plan) -> Result<HashMap<Layer, Drawn>, PluginError> {
    let mut out = HashMap::new();
    for (layer, shapes) in &plan.layers {
        run("sketch.create", &json!({ "plane": "XY", "name": layer.sketch() }))?;
        let mut d = Drawn::default();
        for r in shapes.iter().flat_map(geom::Shape::runs) {
            let (cmd, params) = match r {
                Run::Lines { points, closed } => ("sketch.line", json!({ "points": points, "closed": closed })),
                Run::Arc { start, mid, end } => ("sketch.arc.three_point", json!({ "start": start, "through": mid, "end": end })),
                Run::Circle { c, r } => ("sketch.circle.center", json!({ "center": c, "radius": r })),
            };
            d.curves.extend(curves(&run(cmd, &params)?));
        }
        let done = run("sketch.finish", &json!({}))?;
        d.id = done["sketch"].as_u64().ok_or_else(|| bad("sketch.finish", "its reply has no sketch id"))?;
        out.insert(*layer, d);
    }
    Ok(out)
}

/// The toolpath phase: the job's changes (`job`, a `routing.job_setup` call, when the pieces need
/// any), the bits the run's toolpaths cut with (a Tool field that picked a design tool is that
/// tool as it is; only the form's own bits, for fields set to None, are added when the design
/// does not have them and edited to the form's sizes when it does — the Routing tab's cutting data
/// is left alone), and the toolpaths written over the drawn sketches, computed all in one wait.
/// A SolidCraft command that fails ends the whole run (and undoes it), so the counts are checked
/// against the budget before anything is drawn. Returns the toolpath names made.
fn toolpath_phase(
    job: Option<&Value>,
    tools: &BitPlan,
    cuts: &[routing::Cut],
    drawn: &HashMap<Layer, Drawn>,
    warnings: &mut Vec<String>,
) -> Result<Vec<String>, PluginError> {
    // The tools the run owns: the form's own bits, for Tool fields set to None — added when the
    // design does not have them, edited to the form's sizes when it does (the owner, 2026-12-16:
    // the run was designating LF_* tools that are not in the Tool Database even when a tool was
    // picked). A field that picked a design tool is that tool, as it is: nothing to add or edit.
    // The job, when the pieces need it changed, before the toolpaths read it.
    if let Some(job) = job {
        run("routing.job_setup", job)?;
    }
    // The bits: the form owns their sizes; what the user set beside them stays.
    for (cmd, params) in &tools.calls {
        run(cmd, params)?;
    }
    // The toolpaths, in cutting order, each over what its sketch holds: every closed shape, or
    // for the labels, the line ids the run recorded while drawing.
    let mut made = Vec::new();
    for c in cuts {
        let Some(d) = drawn.get(&c.layer) else { continue };
        let sources = match c.pick {
            Pick::Shapes => routing::all_profiles(d.id),
            Pick::Lines => {
                if d.curves.is_empty() {
                    continue;
                }
                routing::picked_curves(d.id, &d.curves)
            }
        };
        let mut params = c.params.clone();
        params["sources"] = sources;
        run(c.command, &params)?;
        made.push(c.name.clone());
    }
    // Compute them all in place, as the gadget's one-shot toolpaths were: a toolpath that
    // fails to compute is reported and left stale, not fatal — the frame stands.
    let regen = run("routing.toolpath.regenerate", &json!({ "wait": true }))?;
    if regen["running"].as_bool().unwrap_or(false) {
        warnings.push("a regeneration was already under way: the toolpaths are computed when it finishes".into());
    }
    for why in ["failed", "skipped"] {
        if let Some(entries) = regen[why].as_array() {
            for e in entries {
                let name = e["name"].as_str().unwrap_or("a toolpath");
                let why = e["why"].as_str().unwrap_or("no reason given");
                warnings.push(format!("the toolpath {name} was not computed ({why})"));
            }
        }
    }
    warnings.extend(materials::cutting_warnings(&run("routing.list", &json!({}))?, |n| made.iter().any(|m| m == n)));
    Ok(made)
}

/// Build the 3D model over the drawn sketches, and check the assembled frame's fit. A step
/// SolidCraft refuses stops the model with a warning: the drawings and toolpaths don't need it.
fn build_model(s: &Spec, plan: &Plan, bit: f64, notches: &[Vec<Notch>], warnings: &mut Vec<String>) -> Result<Value, PluginError> {
    for (cmd, params) in model::steps(s, plan, bit, notches) {
        match run(&cmd, &params) {
            Ok(_) => {}
            Err(PluginError::CommandFailed(f)) => {
                let what = params["name"].as_str().unwrap_or(&cmd).trim_start_matches(model::FEATURE).trim();
                warnings.push(format!("the 3D model stopped at {what}: {}", f.reason));
                return Ok(json!({ "bodies": [] }));
            }
            Err(e) => return Err(e),
        }
    }
    let mut out = json!({ "bodies": model::body_names(plan) });
    if s.assembled {
        let assembled = model::assembled_names(s, plan);
        let check = run("inspect.interference", &json!({ "bodies": assembled }))?;
        let overlaps: Vec<Value> = check["interferences"]
            .as_array()
            .into_iter()
            .flatten()
            .map(|i| {
                let v = i["volume_mm3"].as_f64().or_else(|| i["volume"].as_f64()).unwrap_or(0.0);
                json!({ "a": i["a"], "b": i["b"], "volume_mm3": (v * 10.0).round() / 10.0 })
            })
            .collect();
        for o in &overlaps {
            let a = o["a"].as_str().unwrap_or("?");
            let b = o["b"].as_str().unwrap_or("?");
            let why = if a.contains("Panel") || b.contains("Panel") {
                "the panel's corner reaches past the slot's stopped end into the board: notch the panel's corners to clear it"
            } else {
                "that corner doesn't close as drawn"
            };
            warnings.push(format!("assembled, {a} and {b} overlap ({} mm³): {why}", o["volume_mm3"]));
        }
        out["assembled"] = json!(assembled);
        out["overlaps"] = json!(overlaps);
    }
    Ok(out)
}

/// The field to blame when a run would take more host commands than it may: the add-on that
/// draws the most.
fn busiest(s: &Spec) -> &'static str {
    if s.labels.is_some() {
        "labels_enable"
    } else if s.marquee.is_some() {
        "marquee_count_w"
    } else if s.back.is_some() {
        "back_per_side"
    } else {
        "divider_count"
    }
}

fn build(p: &Value) -> Result<Value, PluginError> {
    let mut s = Spec::from_form(p)?;
    // The design's routing job, read once (it never fails: a design with no job lists nothing):
    // its tools are what the toolpath phase adds to or edits, and the toolpaths this plugin made
    // last run are removed by name. The tool picks are checked before anything is drawn.
    let list = run("routing.list", &json!({}))?;
    let tools = routing::design_tools(&list);
    let bits = routing::bits(&s, &tools)?;
    // The corner relief is sized from the bit that cuts the corners.
    s.bit_r = bits.finish.1 / 2.0;
    let rough = bits.rough.as_ref().map(|r| r.1);
    let fixes = if s.toolpaths {
        s.check_bits(bits.finish.1, rough)?;
        frame::settle_sizes(&mut s, bits.finish.1, rough)?
    } else {
        frame::Fixes::default()
    };
    // The design's job, as `routing.job_setup` holds it now: the pieces are laid out from its corner.
    let held = if s.toolpaths { run("routing.job_setup", &json!({}))? } else { Value::Null };
    s.job_corner = routing::job_corner(&held);
    let plan = frame::plan(&s);
    // The panels' corner bites, worked out once: the model draws the panels with them, and the
    // cut list says where they are (review #2's finding 2).
    let notches = model::panel_notches(&s);
    let (cuts, notes) = if s.toolpaths { routing::cuts(&s, &plan, &fixes, &bits) } else { (vec![], vec![]) };
    // This plugin's toolpaths from an earlier run, removed by name before this run's are made:
    // a re-run makes them all again, and a create refuses a name the job already holds. The
    // delete leaves the sketch, and the run deletes the last run's drawings with it below —
    // including a stale toolpath's drawing from an older run, named `LF - … toolpath`.
    let stale: Vec<String> = list["toolpaths"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|t| t["name"].as_str())
        .filter(|n| n.starts_with(routing::PREFIX))
        .map(String::from)
        .collect();
    let last = last_run()?;
    let database = if s.toolpaths { run("routing.material.list", &json!({}))? } else { Value::Null };
    let job = Material::of_job(&list, &database);
    let changed = if s.toolpaths { materials::picked(p, &job, &database) } else { None };
    // The tools the toolpath phase adds to or edits in the design (see [`toolpath_phase`]).
    let owned = if s.toolpaths {
        let library = run("routing.library.list", &own_bits::starter_library())?;
        own_bits::plan_bits(&routing::own_bits(&bits), &list, &library, changed.as_ref().unwrap_or(&job), machine_of(&list))
    } else {
        BitPlan::default()
    };
    // Everything the run will ask of SolidCraft, counted before it changes anything: removing the
    // last run's toolpaths and drawings, drawing, the model and its check, the Job Setup, the
    // tools the run owns and the toolpaths.
    let needed = CALLS.get()
        + stale.len()
        + last.len()
        + draw_calls(&plan)
        + if s.model { model::MAX_CALLS + 1 } else { 0 }
        + if s.toolpaths { 1 + owned.calls.len() + cuts.len() + 2 } else { 0 };
    if needed > CALL_BUDGET {
        return Err(bad(
            busiest(&s),
            format!(
                "this frame takes {needed} host commands, more than a run can make ({CALL_BUDGET}): turn off some add-ons, or use fewer holes or a smaller label height's worth of text"
            ),
        ));
    }
    let mut warnings = plan.notes.clone();
    // Cut as entered: what that leaves uncut or unsound, and what was suggested, is said.
    warnings.extend(fixes.skipped.iter().chain(&fixes.kept).cloned());
    warnings.extend(fixes.suggested.iter().map(|l| format!("Suggested, not changed: {l}")));
    if let Some(to) = &changed {
        warnings.extend(materials::change_warning(&job, to, &list, |n| n.starts_with(routing::PREFIX)));
    }
    for name in &stale {
        run("routing.toolpath.delete", &json!({ "toolpath": name }))?;
    }
    for name in &last {
        run("timeline.delete", &json!({ "feature": name }))?;
    }
    let drawn = draw(&plan)?;
    let model = if s.model { build_model(&s, &plan, bits.finish.1, &notches, &mut warnings)? } else { json!({ "bodies": [] }) };
    // The job as the pieces need it, and the form's material when it isn't the job's.
    let mut setup = if s.toolpaths { routing::job_setup_call(&s, &plan, &held) } else { None };
    if let Some(to) = &changed {
        setup.get_or_insert_with(|| json!({}))["material_name"] = json!(to.name);
    }
    warnings.extend(routing::job_warnings(&s, &plan, &held));
    warnings.extend(BitPlan::lines(&owned.warnings, &bits.names()));
    let toolpaths = if s.toolpaths { toolpath_phase(setup.as_ref(), &owned, &cuts, &drawn, &mut warnings)? } else { vec![] };
    let mut out = frame::report(&s, &plan, &notches);
    out["boards"] = json!(plan.boards.len());
    out["sketches"] = json!(plan.layers.iter().map(|(l, _)| l.sketch()).collect::<Vec<_>>());
    out["bodies"] = model["bodies"].clone();
    for k in ["assembled", "overlaps"] {
        if let Some(v) = model.get(k) {
            out[k] = v.clone();
        }
    }
    out["toolpaths"] = json!(toolpaths);
    if s.toolpaths {
        let material = changed.as_ref().unwrap_or(&job);
        out["speeds_and_feeds"] = json!(BitPlan::lines(&owned.copied, &bits.names()));
        out["material"] = json!(material.is_named().then_some(&material.name));
        out["corrections"] = json!({ "suggested": fixes.suggested, "approved": fixes.applied, "skipped": fixes.skipped, "check": fixes.kept });
        out["toolpath_notes"] = json!(notes);
    }
    out["warnings"] = json!(warnings);
    Ok(out)
}

impl exports::craft::plugin::entry::Guest for Plugin {
    fn execute(entry: String, params: String) -> Result<String, PluginError> {
        let p: Value =
            if params.trim().is_empty() { json!({}) } else { serde_json::from_str(&params).map_err(|e| bad("params", format!("not JSON: {e}")))? };
        if !p.is_object() {
            return Err(bad("params", "must be a JSON object"));
        }
        match entry.as_str() {
            ENTRY => build(&p).map(|v| v.to_string()),
            other => Err(PluginError::Unsupported(format!("unknown entry {other}"))),
        }
    }
}

/// The Suggested sizes field: shown only when the form's sizes have a better one to suggest, its
/// choices to cut them as entered or to approve exactly the changes listed under it.
fn suggested_sizes(values: &Value, designs: &[routing::DesignTool]) -> Value {
    let suggestion = Spec::from_form(values).ok().filter(|s| s.toolpaths).and_then(|s| {
        let bits = routing::bits(&s, designs).ok()?;
        frame::suggest(&s, bits.finish.1, bits.rough.as_ref().map(|r| r.1))
    });
    let as_entered = json!({ "const": frame::AS_ENTERED, "title": "Cut the sizes as entered" });
    match suggestion {
        // An approval left from other sizes stays in sight: it has to be taken back to run.
        None if form::text(values, "suggested_sizes").is_some_and(|v| v != frame::AS_ENTERED) => {
            json!({ "choices": [as_entered], "hint": "The sizes have changed and need no suggestion now: pick Cut the sizes as entered" })
        }
        None => json!({ "visible": false, "choices": [as_entered] }),
        Some(s) => json!({
            "choices": [as_entered, { "const": s.key, "title": "Use the suggested sizes" }],
            "hint": tools::cap(format!("Suggested: {}", s.lines.join(". "))),
        }),
    }
}

/// The form as it shows with a starter picked. A field nobody touched is sent with the
/// manifest's default, and shows the starter's value.
fn as_shown(values: &Value, defaults: &Value) -> Value {
    let mut p = values.clone();
    if let Some(o) = p.as_object_mut()
        && o.get("starter").and_then(Value::as_str).and_then(frame::starter_values).is_some()
    {
        o.retain(|k, v| !frame::STARTER_FIELDS.contains(&k.as_str()) || *v != defaults[k.as_str()]);
    }
    frame::with_starter(&p)
}

/// The dialog's patches that need no design: lengths in the units picked, and a starter's sizes.
fn form_patches(values: &Value, shown: &Value, defaults: &Value) -> serde_json::Map<String, Value> {
    let inches = form::text(shown, "units").unwrap_or("mm") == "in";
    let mut out = form::length_defaults(defaults, inches);
    // A starter fills in the fields nobody has (SolidCraft never replaces one that was edited).
    // They stay open to edit, and a size that isn't the starter's says so: what shows is cut.
    let starter = form::text(values, "starter").and_then(frame::starter_values);
    for field in frame::STARTER_FIELDS {
        let mut patch = out.remove(field).unwrap_or_else(|| json!({}));
        if let Some((_, v)) = starter.as_ref().and_then(|v| v.iter().find(|(k, _)| *k == field)) {
            patch["value"] = v.clone();
            if let Some(size) = v.as_str().filter(|_| shown[field] != *v) {
                patch["hint"] = json!(format!("Your size is used. The starter's is {size}: clear the field to use that"));
            }
        }
        out.insert(field.to_string(), patch);
    }
    out
}

impl exports::craft::plugin::dialog_provider::Guest for Plugin {
    /// The dialog's lengths in the units picked, a starter's sizes, and the Tool fields: the
    /// design's routing tools that can cut, and the picked one's data. It only reads the design.
    fn update_fields(entry: String, values: String) -> Result<String, PluginError> {
        if entry != ENTRY {
            return Ok("{}".into());
        }
        let sent: Value = serde_json::from_str(&values).unwrap_or_else(|_| json!({}));
        let defaults: Value = serde_json::from_str(DEFAULTS).unwrap_or_default();
        let mut values = as_shown(&sent, &defaults);
        let mut out = form_patches(&sent, &values, &defaults);
        // The hook runs as a read entry: `routing.list` never fails (a design with no job lists
        // nothing), and the Tool fields stay as the manifest has them when it cannot be read.
        let read = |cmd: &str| run(cmd, &json!({})).unwrap_or_default();
        if let Ok(list) = run("routing.list", &json!({})) {
            // The lines below describe the bit the form is about to show, not the one it was sent.
            let default = tools::default_mill(&values, &list);
            if let Some(name) = &default {
                values["finish_tool"] = json!(name);
            }
            let database = read("routing.material.list");
            let job = Material::of_job(&list, &database);
            let material = materials::picked(&values, &job, &database).unwrap_or_else(|| job.clone());
            let machine = machine_of(&list);
            if let Value::Object(tool_fields) = tools::fields(&values, &list, &material, machine) {
                out.extend(tool_fields);
            }
            if let (Some(name), Some(Value::Object(field))) = (default, out.get_mut("finish_tool")) {
                field.insert("value".into(), json!(name));
            }
            // The bits a run of the form as it stands would cut with; none while a field can't be read.
            let designs = routing::design_tools(&list);
            let (used, own) =
                Spec::from_form(&values).and_then(|s| routing::bits(&s, &designs)).map(|b| (b.names(), routing::own_bits(&b))).unwrap_or_default();
            // The starter tools are a long list to read: only a bit the run would make needs them.
            let library = if own.is_empty() { Value::Null } else { run("routing.library.list", &own_bits::starter_library()).unwrap_or_default() };
            let lacking = own_bits::plan_bits(&own, &list, &library, &material, machine).lacking_of(used, &own, &list, &material, machine);
            out.insert("suggested_sizes".into(), suggested_sizes(&values, &designs));
            out.insert("material".into(), materials::field(&job, &material, &lacking, &database));
        }
        Ok(Value::Object(out).to_string())
    }
}

export!(Plugin);

#[cfg(test)]
mod tests {
    use super::*;

    fn form_patches(values: &Value) -> serde_json::Map<String, Value> {
        let defaults: Value = serde_json::from_str(DEFAULTS).unwrap();
        super::form_patches(values, &as_shown(values, &defaults), &defaults)
    }

    #[test]
    fn the_form_asks_before_a_size_changes() {
        let none = suggested_sizes(&json!({"create_toolpaths": true}), &[]);
        assert_eq!(none["visible"], false, "nothing to suggest");
        assert_eq!(suggested_sizes(&json!({"slot1_depth": "2"}), &[])["visible"], false, "no toolpaths");
        let some = suggested_sizes(&json!({"create_toolpaths": true, "slot1_depth": "2"}), &[]);
        assert!(some.get("visible").is_none() && some.get("value").is_none(), "shown, and nothing picked for the user: {some}");
        assert_eq!(some["choices"][0]["const"], frame::AS_ENTERED);
        let stale = suggested_sizes(&json!({"create_toolpaths": true, "suggested_sizes": "slot1_depth=3.2000"}), &[]);
        assert!(stale.get("visible").is_none() && stale["hint"].is_string(), "{stale}");
        assert_eq!(some["choices"][1]["const"], "slot1_depth=3.2000");
        assert!(some["hint"].as_str().unwrap().contains("Slot 1's depth 2 mm → 3.2 mm"), "{some}");
    }

    #[test]
    fn a_starter_fills_its_fields_and_leaves_yours() {
        let out = form_patches(&json!({"starter": "11x14-portrait", "units": "mm"}));
        assert_eq!(out["inner_width"]["value"], "11 in");
        assert_eq!(out["units"]["value"], "in");
        assert!(out["inner_width"].get("enabled").is_none() && out["inner_width"].get("hint").is_none(), "open to edit");
        // A depth typed before the starter was picked: the field keeps it, the run cuts it, and
        // the line under it says what the starter has.
        let typed = json!({"starter": "a4-portrait", "slot1_depth": "5 mm", "inner_width": "300 mm"});
        assert_eq!(form_patches(&typed)["slot1_depth"]["hint"], "Your size is used. The starter's is 8 mm: clear the field to use that");
        assert_eq!(Spec::from_form(&typed).unwrap().slots[0].d, 5.0);
        assert_eq!(as_shown(&typed, &serde_json::from_str(DEFAULTS).unwrap())["inner_width"], "210 mm", "an untouched field shows the starter's");
        // Lengths with no starter value follow the starter's units.
        assert_eq!(out["origin_x"]["default"], "0.3937 in");
        let custom = form_patches(&json!({"starter": "custom"}));
        assert!(custom["inner_width"].get("value").is_none());
        assert_eq!(custom["inner_width"]["default"], "300 mm");
    }

    #[test]
    fn the_defaults_fit_the_budget() {
        let s = Spec::from_form(&json!({})).unwrap();
        let p = frame::plan(&s);
        assert!(draw_calls(&p) + model::MAX_CALLS < 80, "{}", draw_calls(&p));
        // Every add-on at its defaults, with the toolpaths on, still fits a run: the count the run
        // itself checks against the budget — the drawings, the model's worst case and its
        // interference check, the Job Setup, the tool the run owns, and the toolpaths — stays
        // under it.
        let s = Spec::from_form(&json!({
            "cable_enable": true, "mount_enable": true, "mount_type": "keyhole", "back_enable": true, "divider_enable": true,
            "corner_enable": true, "marquee_enable": true, "labels_enable": true, "engrave_tool": "T5",
            "slot2_enable": true, "slot2_setback": "20", "create_toolpaths": true,
        }))
        .unwrap();
        let p = frame::plan(&s);
        let v_bit = routing::DesignTool {
            id: "id-t5".into(),
            name: "60 deg V-bit".into(),
            kind: "v_bit".into(),
            diameter: 12.7,
            angle_deg: 60.0,
            numbers: vec![5],
        };
        let bits = routing::bits(&s, &[v_bit]).unwrap();
        let (cuts, _) = routing::cuts(&s, &p, &frame::Fixes::default(), &bits);
        // As the run counts them: draw_calls, then model::MAX_CALLS + 1 (the interference check),
        // then 1 (the Job Setup) + 1 (the tool the run owns) + cuts.len() + 2.
        let needed = draw_calls(&p) + model::MAX_CALLS + 1 + 1 + 1 + cuts.len() + 2;
        assert!(needed < CALL_BUDGET, "{needed}");
    }
}
