//! The frame, as the gadget makes it: the form read into a [`Spec`] (in mm) and checked, the
//! fixes it offers made, and the [`Plan`]: the four boards laid flat on the sheet with their
//! corner joints, panel slots and add-ons, each kind of cut in its own sketch. Nothing here calls
//! SolidCraft, so it is unit-tested natively.
//!
//! On the sheet, a board runs along X from its base corner; Y is its depth, the back face at its
//! base; the material's top is its inside face, where every pocket is cut from.

use crate::bad;
use crate::craft::plugin::types::PluginError;
use crate::font;
use crate::form::{flag, length_mm, num, one_of, text};
use crate::geom::{P, Shape, inside_corners, keyhole, polygon, rect, relief_reach, relieve, rounded_rect};
use serde_json::{Value, json};

pub const INCH: f64 = 25.4;

/// The corner joints, in the gadget's order: (form value, name, what it is).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Joint {
    Butt,
    Rabbet,
    DadoThrough,
    DadoBlind,
    TdThrough,
    TdHalf,
    TdBlind,
    Box,
    HalfLap,
    Mt,
}

pub const JOINTS: [(Joint, &str, &str, &str); 10] = [
    (Joint::Butt, "butt", "Butt", "Butt: no joinery; ends butt and are glued/fastened (alignment only)."),
    (Joint::Rabbet, "rabbet", "Rabbet", "Rabbet: L-shaped rabbet on the receiving ends; the mating ends butt in."),
    (
        Joint::DadoThrough,
        "dado_through",
        "Through dado",
        "Through dado: full-width slot (= material thickness) cut full depth; the mating board's full end inserts (visible on both edges).",
    ),
    (
        Joint::DadoBlind,
        "dado_blind",
        "Stopped (blind) dado",
        "Stopped dado: the dado stops short of the front face; the mating end is notched to clear it (hidden on the lit face).",
    ),
    (Joint::TdThrough, "td_through", "Through tongue & dado", "Through tongue & dado: a groove plus a matching tongue, running edge to edge."),
    (Joint::TdHalf, "td_half", "Half-blind tongue & dado", "Half-blind tongue & dado: groove + tongue, stopped short of the front face."),
    (Joint::TdBlind, "td_blind", "Blind tongue & dado", "Blind tongue & dado: groove + tongue, hidden on both the front and back faces."),
    (Joint::Box, "box", "Box / finger joint", "Box / finger: interlocking square fingers on both mating ends."),
    (
        Joint::HalfLap,
        "half_lap",
        "Half-lap (corner lap)",
        "Half-lap: half of each mating end's depth runs on to the corner, so the ends overlap there.",
    ),
    (Joint::Mt, "mortise_tenon", "Mortise & tenon", "Mortise & tenon: a localized tenon on the insert end into a mortise pocket."),
];

impl Joint {
    fn entry(self) -> &'static (Joint, &'static str, &'static str, &'static str) {
        JOINTS.iter().find(|j| j.0 == self).unwrap_or(&JOINTS[5])
    }
    pub fn name(self) -> &'static str {
        self.entry().2
    }
    pub fn reference(self) -> &'static str {
        self.entry().3
    }
    pub fn plain_dado(self) -> bool {
        matches!(self, Joint::DadoThrough | Joint::DadoBlind)
    }
    pub fn tongue(self) -> bool {
        matches!(self, Joint::TdThrough | Joint::TdHalf | Joint::TdBlind | Joint::Mt)
    }
    /// It seats the mating board an engagement depth into the receiving one.
    pub fn has_dado(self) -> bool {
        self.plain_dado() || self.tongue()
    }
}

/// What a slot's panel is made of.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Panel {
    Acrylic,
    Plywood,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Slot {
    pub on: bool,
    /// What it holds; None: nothing, an open channel (for an LED strip, or wires).
    pub panel: Option<Panel>,
    pub w: f64,
    pub d: f64,
    pub sb: f64,
    /// Through: the groove runs out past both ends of the board, through any fingers or tongues
    /// in its band. Else stopped: it leaves the minimum web of wood at the board's ends.
    pub through: bool,
}

impl Slot {
    /// What its sketch and toolpath are named for: its panel, or the channel it is.
    pub fn material(&self) -> &'static str {
        match self.panel {
            Some(Panel::Acrylic) => "Acrylic",
            Some(Panel::Plywood) => "Plywood",
            None => "Channel",
        }
    }

    /// It holds a panel: one to draw, to list, and to seat.
    pub fn holds_panel(&self) -> bool {
        self.on && self.panel.is_some()
    }
}

/// One of the four boards: a receiving (full-span) one or an inserting one, the first or second.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Which {
    pub receiving: bool,
    pub second: bool,
}

impl Which {
    /// Its place in the layout, 0 to 3: the receiving boards first.
    pub fn index(self) -> usize {
        (if self.receiving { 0 } else { 2 }) + usize::from(self.second)
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Cable {
    pub board: Which,
    pub dia: f64,
    pub along: f64,
    pub depth_pos: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Mount {
    pub keyhole: bool,
    pub board: Which,
    pub count: u32,
    pub inset: f64,
    pub dia: f64,
    pub slot: f64,
    pub travel: f64,
    pub depth_pos: f64,
    pub depth: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Back {
    pub inset_fit: bool,
    pub thickness: f64,
    pub magnets: bool,
    pub screw_dia: f64,
    pub inset: f64,
    pub per_side: u32,
    pub magnet_dia: f64,
    pub magnet_depth: f64,
    pub clearance: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Divider {
    pub vertical: bool,
    pub count: u32,
    pub dado: bool,
    pub dado_depth: f64,
    pub front_setback: f64,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Marquee {
    pub dia: f64,
    pub inset: f64,
    pub cw: u32,
    pub ch: u32,
}

/// The toolpaths' settings. Tool keys are the design's Tool Database tools ("T5"), None for the
/// form's own bit.
#[derive(Debug, Clone, PartialEq)]
pub struct Cutting {
    pub tool: Option<String>,
    pub bit: f64,
    pub rough: bool,
    pub rough_tool: Option<String>,
    pub rough_bit: f64,
    /// The engraving tool the part labels are engraved with: a design tool's name. Required with
    /// the labels and toolpaths on (owner, 2026-12-16): the labels are never cut with the
    /// frame's bit.
    pub engrave_tool: Option<String>,
    pub allowance: f64,
    pub rough_profile: bool,
    /// None: the pocket allowance.
    pub profile_allowance: Option<f64>,
    /// The suggested sizes the user approved, as [`Suggestion::key`] writes them; None: every size
    /// is cut as entered.
    pub approved: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Spec {
    pub inches: bool,
    pub iw: f64,
    pub ih: f64,
    /// Frame depth (the boards' width) and material thickness.
    pub d: f64,
    pub t: f64,
    /// The top and bottom boards receive (span the full width); else the sides do.
    pub recv_top_bottom: bool,
    pub joint: Joint,
    /// Joint engagement depth, tongue or tenon thickness, blind stop, tenon width, fingers.
    pub e: f64,
    pub tt: f64,
    pub stop: f64,
    pub tw: f64,
    pub nf: u32,
    pub slots: [Slot; 6],
    pub min_web: f64,
    pub gap: f64,
    /// The job's corner, which the pieces are laid out from, mm. The design's, not the form's.
    pub job_corner: (f64, f64),
    pub ox: f64,
    pub oy: f64,
    pub cable: Option<Cable>,
    pub mount: Option<Mount>,
    pub back: Option<Back>,
    pub divider: Option<Divider>,
    /// Outer corners: chamfered (else rounded), and their size.
    pub corner: Option<(bool, f64)>,
    pub marquee: Option<Marquee>,
    /// Engraved labels: height and depth.
    pub labels: Option<(f64, f64)>,
    pub cutlist: bool,
    pub sheet: Option<(f64, f64)>,
    pub model: bool,
    pub assembled: bool,
    pub toolpaths: bool,
    /// Corner relief: dogbones in the joints' inside corners, and pockets run past the board's
    /// edges, so a round bit leaves no wood where a square part seats.
    pub relief: bool,
    /// The finishing bit's radius, which the relief is sized from: the form's bit until the run
    /// knows the Tool Database tool's.
    pub bit_r: f64,
    pub cutting: Cutting,
}

/// The starter sizes: the gadget's starter presets. Each sets the frame's sizes, slots, joint
/// sizes and layout, as the gadget's file did; the rest of the form is left as it is.
pub struct Starter {
    pub key: &'static str,
    /// Its title in the dialog's Starter list (tools/manifest.py), checked against it by a test.
    #[cfg_attr(not(test), allow(dead_code))]
    pub title: &'static str,
    pub inches: bool,
    pub iw: f64,
    pub ih: f64,
    pub depth: f64,
    pub thickness: f64,
    /// Joint depth, tongue thickness and blind stop, when not the defaults.
    pub joint: Option<(f64, f64, f64)>,
    pub backer: bool,
}

const fn metric(key: &'static str, title: &'static str, iw: f64, ih: f64, depth: f64, joint: Option<(f64, f64, f64)>) -> Starter {
    Starter { key, title, inches: false, iw, ih, depth, thickness: 18.0, joint, backer: true }
}

const fn imperial(key: &'static str, title: &'static str, iw: f64, ih: f64, depth: f64) -> Starter {
    Starter { key, title, inches: true, iw, ih, depth, thickness: 0.75, joint: None, backer: true }
}

const BIG: Option<(f64, f64, f64)> = Some((10.0, 6.0, 10.0));

pub const STARTERS: [Starter; 18] = [
    metric("a4-portrait", "A4 lightbox, portrait (210 × 297 mm)", 210.0, 297.0, 50.0, None),
    metric("a4-landscape", "A4 lightbox, landscape (297 × 210 mm)", 297.0, 210.0, 50.0, None),
    metric("letter-portrait", "US Letter lightbox, portrait (216 × 279 mm)", 216.0, 279.0, 50.0, None),
    metric("letter-landscape", "US Letter lightbox, landscape (279 × 216 mm)", 279.0, 216.0, 50.0, None),
    Starter {
        key: "square-200",
        title: "Square, 200 × 200 mm",
        inches: false,
        iw: 200.0,
        ih: 200.0,
        depth: 40.0,
        thickness: 15.0,
        joint: Some((7.0, 5.0, 8.0)),
        backer: false,
    },
    metric("large-400x300", "Large, 400 × 300 mm", 400.0, 300.0, 60.0, BIG),
    metric("a1-portrait", "A1 movie poster, portrait (594 × 841 mm)", 594.0, 841.0, 70.0, BIG),
    metric("a1-landscape", "A1 movie poster, landscape (841 × 594 mm)", 841.0, 594.0, 70.0, BIG),
    metric("b2-portrait", "B2 movie poster, portrait (500 × 707 mm)", 500.0, 707.0, 70.0, BIG),
    metric("b2-landscape", "B2 movie poster, landscape (707 × 500 mm)", 707.0, 500.0, 70.0, BIG),
    imperial("8x10-portrait", "8 × 10 in photo, portrait", 8.0, 10.0, 2.0),
    imperial("8x10-landscape", "8 × 10 in photo, landscape", 10.0, 8.0, 2.0),
    imperial("11x14-portrait", "11 × 14 in art, portrait", 11.0, 14.0, 2.0),
    imperial("11x14-landscape", "11 × 14 in art, landscape", 14.0, 11.0, 2.0),
    imperial("16x20-portrait", "16 × 20 in poster, portrait", 16.0, 20.0, 2.5),
    imperial("16x20-landscape", "16 × 20 in poster, landscape", 20.0, 16.0, 2.5),
    imperial("27x40-portrait", "27 × 40 in movie poster, portrait", 27.0, 40.0, 3.0),
    imperial("27x40-landscape", "27 × 40 in movie poster, landscape", 40.0, 27.0, 3.0),
];

/// The fields a starter sets.
pub const STARTER_FIELDS: [&str; 31] = [
    "units",
    "inner_width",
    "inner_height",
    "frame_depth",
    "mat_thickness",
    "slot1_width",
    "slot1_depth",
    "slot1_setback",
    "slot2_enable",
    "slot2_width",
    "slot2_depth",
    "slot2_setback",
    "slot3_width",
    "slot3_depth",
    "slot3_setback",
    "slot4_width",
    "slot4_depth",
    "slot4_setback",
    "slot5_width",
    "slot5_depth",
    "slot5_setback",
    "slot6_width",
    "slot6_depth",
    "slot6_setback",
    "panel_min_web",
    "joint_depth",
    "tongue_thickness",
    "blind_stop",
    "tenon_width",
    "piece_gap",
    "finish_allowance",
];

/// What starter `key` sets: each field's value, lengths with their unit.
pub fn starter_values(key: &str) -> Option<Vec<(&'static str, Value)>> {
    let s = STARTERS.iter().find(|s| s.key == key)?;
    let u = if s.inches { "in" } else { "mm" };
    let len = |v: f64| json!(format!("{} {u}", trim(v, 4)));
    // The rest as the gadget's defaults: in mm, or its imperial base for an inch starter. The
    // acrylic's grooves are a little wider than the gadget's, so a 1/8 in end mill can cut them.
    let (e, tt, stop) = s.joint.unwrap_or(if s.inches { (0.375, 0.25, 0.375) } else { (9.0, 6.0, 8.0) });
    let rest: [(&str, f64, f64); 22] = [
        ("slot1_width", 3.2, 0.13),
        ("slot1_depth", 8.0, 0.3125),
        ("slot1_setback", 5.0, 0.1875),
        ("slot2_width", 6.0, 0.25),
        ("slot2_depth", 8.0, 0.3125),
        ("slot2_setback", 30.0, 1.25),
        ("slot3_width", 3.2, 0.13),
        ("slot3_depth", 8.0, 0.3125),
        ("slot3_setback", 15.0, 0.5),
        ("slot4_width", 3.2, 0.13),
        ("slot4_depth", 8.0, 0.3125),
        ("slot4_setback", 22.0, 0.875),
        ("slot5_width", 3.2, 0.13),
        ("slot5_depth", 8.0, 0.3125),
        ("slot5_setback", 39.0, 1.625),
        ("slot6_width", 3.2, 0.13),
        ("slot6_depth", 8.0, 0.3125),
        ("slot6_setback", 46.0, 1.9),
        ("panel_min_web", 3.0, 0.125),
        ("tenon_width", 20.0, 0.75),
        ("piece_gap", 10.0, 0.5),
        ("finish_allowance", 0.3, 0.012),
    ];
    let mut v = vec![
        ("units", json!(u)),
        ("inner_width", len(s.iw)),
        ("inner_height", len(s.ih)),
        ("frame_depth", len(s.depth)),
        ("mat_thickness", len(s.thickness)),
        ("slot2_enable", json!(s.backer)),
        ("joint_depth", len(e)),
        ("tongue_thickness", len(tt)),
        ("blind_stop", len(stop)),
    ];
    v.extend(rest.iter().map(|(k, mm, inch)| (*k, len(if s.inches { *inch } else { *mm }))));
    Some(v)
}

/// The form with the picked starter's values where it has none: a size that was entered stays.
pub fn with_starter(p: &Value) -> Value {
    let mut p = p.clone();
    if let Some(vals) = text(&p, "starter").and_then(starter_values)
        && let Some(o) = p.as_object_mut()
    {
        for (k, v) in vals {
            if o.get(k).is_none_or(|e| e.is_null() || e.as_str().is_some_and(|t| t.trim().is_empty())) {
                o.insert(k.to_string(), v);
            }
        }
    }
    p
}

/// `v` to at most `places` decimals, without trailing zeros.
pub fn trim(v: f64, places: usize) -> String {
    let s = format!("{v:.places$}");
    let s = if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_string() } else { s };
    if s == "-0" { "0".into() } else { s }
}

/// A length in the form's units, for messages: "8 mm", "0.315 in".
pub fn show(mm: f64, inches: bool) -> String {
    if inches { format!("{} in", trim(mm / INCH, 4)) } else { format!("{} mm", trim(mm, 2)) }
}

fn count(p: &Value, key: &str, default: f64) -> Result<u32, PluginError> {
    let v = num(p, key, default)?;
    if v.fract() != 0.0 || !(0.0..=1000.0).contains(&v) {
        return Err(bad(key, "must be a whole number"));
    }
    Ok(v as u32)
}

fn tool_key(p: &Value, key: &str) -> Option<String> {
    // "auto" is the End mill's before the form has filled in its default: none picked.
    text(p, key).filter(|t| !["none", "auto"].iter().any(|n| t.eq_ignore_ascii_case(n))).map(|t| t.to_ascii_uppercase())
}

impl Spec {
    /// Read and check the form: lengths in the form's units unless written with their own; the
    /// gadget's checks, each a form error on its field. The checks that need the bit are in
    /// [`Spec::check_bits`].
    pub fn from_form(p: &Value) -> Result<Spec, PluginError> {
        let p = &with_starter(p);
        let inches = one_of(p, "units", "mm", &["mm", "in"])? == "in";
        let k = if inches { INCH } else { 1.0 };
        let len = |key: &str, mm: f64| length_mm(p, key, mm, k);
        let joint_key = one_of(p, "joint_type", "td_half", &JOINTS.map(|j| j.1))?;
        let joint = JOINTS.iter().find(|j| j.1 == joint_key).map_or(Joint::TdHalf, |j| j.0);
        let slot = |i: usize, on: bool, panel: &str, w: f64, d: f64, sb: f64| -> Result<Slot, PluginError> {
            let f = |s: &str| format!("slot{i}_{s}");
            Ok(Slot {
                on: flag(p, &f("enable"), on)?,
                panel: match one_of(p, &f("material"), panel, &["acrylic", "plywood", "none"])?.as_str() {
                    "plywood" => Some(Panel::Plywood),
                    "acrylic" => Some(Panel::Acrylic),
                    _ => None,
                },
                w: len(&f("width"), w)?,
                d: len(&f("depth"), d)?,
                sb: len(&f("setback"), sb)?,
                through: flag(p, &f("through"), false)?,
            })
        };
        let which = |board: &str, which: &str| -> Result<Which, PluginError> {
            Ok(Which {
                receiving: one_of(p, board, "receiving", &["receiving", "inserting"])? == "receiving",
                second: one_of(p, which, "first", &["first", "second"])? == "second",
            })
        };
        let cable = if flag(p, "cable_enable", false)? {
            Some(Cable {
                board: which("cable_board", "cable_which")?,
                dia: len("cable_dia", 8.0)?,
                along: len("cable_along", 30.0)?,
                depth_pos: len("cable_depthpos", 25.0)?,
            })
        } else {
            None
        };
        let mount = if flag(p, "mount_enable", false)? {
            Some(Mount {
                keyhole: one_of(p, "mount_type", "round", &["round", "keyhole"])? == "keyhole",
                board: which("mount_board", "mount_which")?,
                count: one_of(p, "mount_count", "2", &["1", "2"])?.parse().unwrap_or(2),
                inset: len("mount_inset", 40.0)?,
                dia: len("mount_dia", 8.0)?,
                slot: len("mount_slot", 4.0)?,
                travel: len("mount_travel", 10.0)?,
                depth_pos: len("mount_depthpos", 10.0)?,
                depth: len("mount_depth", 6.0)?,
            })
        } else {
            None
        };
        let back = if flag(p, "back_enable", false)? {
            Some(Back {
                inset_fit: one_of(p, "back_fit", "overlay", &["overlay", "inset"])? == "inset",
                thickness: len("back_thickness", 6.0)?,
                magnets: one_of(p, "back_fastener", "screws", &["screws", "magnets"])? == "magnets",
                screw_dia: len("back_screw_dia", 4.0)?,
                inset: len("back_inset", 12.0)?,
                per_side: count(p, "back_per_side", 2.0)?,
                magnet_dia: len("magnet_dia", 10.0)?,
                magnet_depth: len("magnet_depth", 5.0)?,
                clearance: len("back_clearance", 0.5)?,
            })
        } else {
            None
        };
        let divider = if flag(p, "divider_enable", false)? {
            Some(Divider {
                vertical: one_of(p, "divider_orient", "horizontal", &["horizontal", "vertical"])? == "vertical",
                count: count(p, "divider_count", 1.0)?,
                dado: one_of(p, "divider_fit", "dado", &["dado", "butt"])? == "dado",
                dado_depth: len("divider_dado_depth", 6.0)?,
                front_setback: len("divider_front_setback", 0.0)?,
            })
        } else {
            None
        };
        let corner = if flag(p, "corner_enable", false)? {
            Some((one_of(p, "corner_type", "radius", &["radius", "chamfer"])? == "chamfer", len("corner_size", 10.0)?))
        } else {
            None
        };
        let marquee = if flag(p, "marquee_enable", false)? {
            Some(Marquee {
                dia: len("marquee_dia", 12.0)?,
                inset: len("marquee_inset", 15.0)?,
                cw: count(p, "marquee_count_w", 6.0)?,
                ch: count(p, "marquee_count_h", 4.0)?,
            })
        } else {
            None
        };
        let labels = if flag(p, "labels_enable", false)? { Some((len("label_height", 12.0)?, len("label_depth", 1.0)?)) } else { None };
        let sheet = if flag(p, "sheet_enable", false)? { Some((len("sheet_width", 1220.0)?, len("sheet_length", 2440.0)?)) } else { None };
        let profile_allowance = match text(p, "profile_finish_allowance") {
            None => None,
            Some(_) => Some(len("profile_finish_allowance", 0.0)?),
        };
        let rough = flag(p, "rough_enable", false)?;
        let bit = len("bit_diameter", 3.0)?;
        let s = Spec {
            inches,
            iw: len("inner_width", 300.0)?,
            ih: len("inner_height", 200.0)?,
            d: len("frame_depth", 50.0)?,
            t: len("mat_thickness", 18.0)?,
            recv_top_bottom: one_of(p, "dado_side", "sides", &["top_bottom", "sides"])? == "top_bottom",
            joint,
            e: len("joint_depth", 9.0)?,
            tt: len("tongue_thickness", 6.0)?,
            stop: len("blind_stop", 8.0)?,
            tw: len("tenon_width", 20.0)?,
            nf: count(p, "finger_count", 5.0)?,
            slots: [
                slot(1, true, "acrylic", 3.2, 8.0, 5.0)?,
                slot(2, false, "plywood", 6.0, 8.0, 30.0)?,
                slot(3, false, "acrylic", 3.2, 8.0, 15.0)?,
                slot(4, false, "acrylic", 3.2, 8.0, 22.0)?,
                slot(5, false, "acrylic", 3.2, 8.0, 39.0)?,
                slot(6, false, "acrylic", 3.2, 8.0, 46.0)?,
            ],
            min_web: len("panel_min_web", 3.0)?,
            gap: len("piece_gap", 10.0)?,
            job_corner: (0.0, 0.0),
            ox: len("origin_x", 10.0)?,
            oy: len("origin_y", 10.0)?,
            cable,
            mount,
            back,
            divider,
            corner,
            marquee,
            labels,
            cutlist: flag(p, "cutlist_enable", true)?,
            sheet,
            model: flag(p, "create_model", true)?,
            assembled: flag(p, "model_assembled", true)?,
            toolpaths: flag(p, "create_toolpaths", false)?,
            relief: flag(p, "corner_relief", true)?,
            bit_r: bit / 2.0,
            cutting: Cutting {
                tool: tool_key(p, "finish_tool"),
                bit,
                rough,
                rough_tool: tool_key(p, "rough_tool"),
                rough_bit: len("rough_bit_diameter", 6.0)?,
                engrave_tool: tool_key(p, "engrave_tool"),
                allowance: len("finish_allowance", 0.3)?,
                rough_profile: rough && flag(p, "rough_profile", false)?,
                profile_allowance,
                approved: text(p, "suggested_sizes").filter(|v| !v.eq_ignore_ascii_case(AS_ENTERED)).map(String::from),
            },
        };
        s.check()?;
        Ok(s)
    }

    fn show(&self, mm: f64) -> String {
        show(mm, self.inches)
    }

    /// The receiving and inserting boards' lengths, without their joints' ends.
    pub fn lengths(&self) -> (f64, f64) {
        let (along, between) = if self.recv_top_bottom { (self.iw, self.ih) } else { (self.ih, self.iw) };
        match self.joint {
            // Both boards' ends interlock at the corner: each is the length between, its fingers
            // (or half its depth) running on the thickness to the corner.
            Joint::Box | Joint::HalfLap => (along, between),
            // The inserting boards' ends seat in the rabbets, the lip's thickness short of the corner.
            Joint::Rabbet => (along + 2.0 * self.t, between + 2.0 * (self.t - self.tt)),
            _ => (along + 2.0 * self.t, between),
        }
    }

    /// The back panel's size: over the frame's outside, or inside its opening less the clearance.
    pub fn back_size(&self, b: &Back) -> (f64, f64) {
        if b.inset_fit { (self.iw - 2.0 * b.clearance, self.ih - 2.0 * b.clearance) } else { (self.iw + 2.0 * self.t, self.ih + 2.0 * self.t) }
    }

    /// The gadget's checks that need no bit.
    fn check(&self) -> Result<(), PluginError> {
        let s = self;
        let u = |v: f64| s.show(v);
        let c = &s.cutting;
        if c.allowance < 0.0 {
            return Err(bad("finish_allowance", "Finishing allowance can't be negative"));
        }
        if c.profile_allowance.is_some_and(|a| a < 0.0) {
            return Err(bad(
                "profile_finish_allowance",
                "Profile finishing allowance can't be negative: leave it blank to use the finishing allowance",
            ));
        }
        if c.rough_profile && s.toolpaths {
            let eff = c.profile_allowance.unwrap_or(c.allowance);
            if eff >= s.gap / 2.0 {
                let (field, which, fix) = match c.profile_allowance {
                    None => (
                        "finish_allowance",
                        "The finishing allowance, which the profile uses,",
                        "set a smaller profile finishing allowance, reduce the finishing allowance, or widen the gap",
                    ),
                    Some(_) => ("profile_finish_allowance", "The profile finishing allowance", "reduce it or widen the gap"),
                };
                return Err(bad(
                    field,
                    format!(
                        "{which} ({}) must be less than half the gap between pieces ({}): it is left on both pieces facing each gap, so the roughing pass takes about twice it out of the gap; {fix}",
                        u(eff),
                        u(s.gap / 2.0)
                    ),
                ));
            }
        }
        if s.iw <= 0.0 {
            return Err(bad("inner_width", "Inner width must be more than 0"));
        }
        if s.ih <= 0.0 {
            return Err(bad("inner_height", "Inner height must be more than 0"));
        }
        if s.d <= 0.0 {
            return Err(bad("frame_depth", "Frame depth must be more than 0"));
        }
        if s.t <= 0.0 {
            return Err(bad("mat_thickness", "Material thickness must be more than 0"));
        }
        if s.gap < 0.0 {
            return Err(bad("piece_gap", "The gap between pieces can't be negative"));
        }
        for (i, sl) in s.slots.iter().enumerate().filter(|(_, sl)| sl.on) {
            let n = i + 1;
            if sl.w <= 0.0 {
                return Err(bad(&format!("slot{n}_width"), format!("Slot {n}: the width must be more than 0")));
            }
            if sl.d <= 0.0 {
                return Err(bad(&format!("slot{n}_depth"), format!("Slot {n}: the dado depth must be more than 0")));
            }
            if sl.sb < 0.0 || sl.sb + sl.w > s.d {
                return Err(bad(&format!("slot{n}_setback"), format!("Slot {n}: setback + width must fit in the frame depth ({})", u(s.d))));
            }
            // A through slot's groove runs the board's whole length: at the material's thickness
            // or deeper it would cut the board in two, no board left. A stopped slot keeps its
            // end webs even when its groove is too deep, so only through slots are refused here.
            if sl.through && sl.d >= s.t {
                return Err(bad(
                    &format!("slot{n}_depth"),
                    format!(
                        "Slot {n}: a through slot runs the board's whole length, so at {} deep it would cut the board in two: reduce its depth to less than the material thickness ({})",
                        u(sl.d),
                        u(s.t)
                    ),
                ));
            }
        }
        if s.min_web < 0.0 {
            return Err(bad("panel_min_web", "Minimum web thickness can't be negative"));
        }
        // The stopped slots are stopped dados: each leaves the minimum web at the board's ends, so
        // every board must run further than twice the web along their run, ends included. A
        // through slot needs no web at its ends — it runs out past them.
        if s.slots.iter().any(|sl| sl.on && !sl.through) {
            let (l_recv, l_ins) = self.lengths();
            for (l, receiving) in [(l_recv, true), (l_ins, false)] {
                let (lb, _) = end(self, l, receiving, true);
                let (rb, _) = end(self, l, receiving, false);
                let span = rb.iter().map(|b| b.x).fold(l, f64::max) - lb.iter().map(|b| b.x).fold(0.0, f64::min);
                if span <= 2.0 * s.min_web {
                    return Err(bad(
                        "panel_min_web",
                        format!(
                            "A stopped slot leaves the minimum web of {} at each end, but a board is only {} long: reduce the minimum web, or make the frame larger",
                            u(s.min_web),
                            u(span)
                        ),
                    ));
                }
            }
        }
        for i in 0..6 {
            for j in i + 1..6 {
                let (a, b) = (&s.slots[i], &s.slots[j]);
                if !(a.on && b.on) {
                    continue;
                }
                let gap = if a.sb <= b.sb { b.sb - (a.sb + a.w) } else { a.sb - (b.sb + b.w) };
                let field = format!("slot{}_setback", j + 1);
                if gap < 0.0 {
                    return Err(bad(
                        &field,
                        format!("Slots {} and {} overlap: change their setbacks or widths so the grooves don't cross", i + 1, j + 1),
                    ));
                }
                if gap < s.min_web - 1e-9 {
                    return Err(bad(
                        &field,
                        format!(
                            "The wall between slots {} and {} is only {}, under the minimum web thickness of {}: increase a setback or reduce a width",
                            i + 1,
                            j + 1,
                            u(gap),
                            u(s.min_web)
                        ),
                    ));
                }
            }
        }
        let j = s.joint;
        if j.has_dado() && (s.e <= 0.0 || s.e >= s.t) {
            return Err(bad("joint_depth", "Joint depth (the engagement) must be more than 0 and less than the material thickness"));
        }
        if j.tongue() && (s.tt <= 0.0 || s.tt >= s.t) {
            return Err(bad("tongue_thickness", "Tongue/tenon thickness must be more than 0 and less than the material thickness"));
        }
        if j == Joint::Rabbet && (s.tt <= 0.0 || s.tt >= s.t) {
            return Err(bad(
                "tongue_thickness",
                "Tongue/tenon thickness sets the rabbet's lip: it must be more than 0 and less than the material thickness",
            ));
        }
        if matches!(j, Joint::TdHalf | Joint::DadoBlind) && (s.stop <= 0.0 || s.stop >= s.d) {
            return Err(bad("blind_stop", "Blind stop must be more than 0 and less than the frame depth"));
        }
        if j == Joint::TdBlind && (s.stop <= 0.0 || 2.0 * s.stop >= s.d) {
            return Err(bad("blind_stop", "Blind stop must be more than 0 and less than half the frame depth"));
        }
        if j == Joint::Mt && (s.tw <= 0.0 || s.tw >= s.d) {
            return Err(bad("tenon_width", "Tenon width must be more than 0 and less than the frame depth"));
        }
        if j == Joint::Box && !(1..=50).contains(&s.nf) {
            return Err(bad("finger_count", "Finger count must be 1 to 50"));
        }
        // The add-ons, each checked only when it is on.
        let (l_recv, l_ins) = s.lengths();
        let board_len = |w: Which| if w.receiving { l_recv } else { l_ins };
        if let Some(c) = &s.cable {
            if c.dia <= 0.0 {
                return Err(bad("cable_dia", "Cable hole: the diameter must be more than 0"));
            }
            let (r, len) = (c.dia / 2.0, board_len(c.board));
            if c.along - r < 0.0 || c.along + r > len {
                return Err(bad(
                    "cable_along",
                    format!(
                        "Cable hole: its position along the board ({}) must keep the {} hole on the board ({} long)",
                        u(c.along),
                        u(c.dia),
                        u(len)
                    ),
                ));
            }
            if c.depth_pos - r < 0.0 || c.depth_pos + r > s.d {
                return Err(bad("cable_depthpos", format!("Cable hole: its depth position must keep the hole in the frame depth ({})", u(s.d))));
            }
        }
        if let Some(m) = &s.mount {
            let len = board_len(m.board);
            if m.dia <= 0.0 {
                return Err(bad("mount_dia", "Wall mount: the hole or head diameter must be more than 0"));
            }
            let r = m.dia / 2.0;
            if m.count >= 2 && (m.inset - r < 0.0 || m.inset + r > len) {
                return Err(bad("mount_inset", format!("Wall mount: the inset from the ends must keep the holes on the board ({} long)", u(len))));
            }
            if m.depth_pos - r < 0.0 {
                return Err(bad("mount_depthpos", "Wall mount: the depth position must keep the hole at least its radius from the back face"));
            }
            if m.depth_pos + r > s.d {
                return Err(bad(
                    "mount_depthpos",
                    format!("Wall mount: the depth position must keep the head or hole in the frame depth ({})", u(s.d)),
                ));
            }
            if m.keyhole {
                if m.slot <= 0.0 {
                    return Err(bad("mount_slot", "Keyhole: the slot width must be more than 0"));
                }
                if m.travel <= 0.0 {
                    return Err(bad("mount_travel", "Keyhole: the slot travel must be more than 0"));
                }
                if m.slot >= m.dia {
                    return Err(bad("mount_slot", "Keyhole: the slot width must be less than the head diameter"));
                }
                if m.depth <= 0.0 || m.depth >= s.t {
                    return Err(bad("mount_depth", "Keyhole: the pocket depth must be more than 0 and less than the material thickness"));
                }
                if m.depth_pos + m.travel + m.slot / 2.0 > s.d {
                    return Err(bad("mount_travel", format!("Keyhole: depth position + travel must keep the slot in the frame depth ({})", u(s.d))));
                }
                // (ours) The slot must leave the head, or the outline crosses itself.
                let leaves = (r * r - (m.slot / 2.0).powi(2)).sqrt();
                if m.travel <= leaves {
                    return Err(bad("mount_travel", format!("Keyhole: the slot travel must take the slot past the head: more than {}", u(leaves))));
                }
            }
        }
        if let Some(b) = &s.back {
            if b.thickness <= 0.0 {
                return Err(bad("back_thickness", "Back panel: the thickness must be more than 0"));
            }
            if b.inset <= 0.0 {
                return Err(bad("back_inset", "Back panel: the fastener inset must be more than 0"));
            }
            let (bw, bh) = s.back_size(b);
            if bw <= 0.0 || bh <= 0.0 {
                return Err(bad("back_clearance", "Back panel: the clearance is too big for the opening"));
            }
            if 2.0 * b.inset >= bw || 2.0 * b.inset >= bh {
                return Err(bad("back_inset", "Back panel: the fastener inset is too big for the panel"));
            }
            if b.magnets {
                if b.magnet_dia <= 0.0 {
                    return Err(bad("magnet_dia", "Back panel: the magnet diameter must be more than 0"));
                }
                if b.inset < b.magnet_dia / 2.0 {
                    return Err(bad(
                        "back_inset",
                        format!(
                            "Back panel: the fastener inset must be at least the magnet's radius ({}) so the pocket stays on the panel",
                            u(b.magnet_dia / 2.0)
                        ),
                    ));
                }
                if b.magnet_depth <= 0.0 || b.magnet_depth >= s.t {
                    return Err(bad("magnet_depth", "Back panel: the magnet pocket depth must be more than 0 and less than the material thickness"));
                }
            } else {
                if b.screw_dia <= 0.0 {
                    return Err(bad("back_screw_dia", "Back panel: the screw diameter must be more than 0"));
                }
                if b.inset < b.screw_dia / 2.0 {
                    return Err(bad(
                        "back_inset",
                        format!(
                            "Back panel: the fastener inset must be at least the screw's radius ({}) so the hole stays on the panel",
                            u(b.screw_dia / 2.0)
                        ),
                    ));
                }
                if !(1..=50).contains(&b.per_side) {
                    return Err(bad("back_per_side", "Back panel: screws per side must be 1 to 50"));
                }
            }
        }
        if let Some(d) = &s.divider {
            if !(1..=20).contains(&d.count) {
                return Err(bad("divider_count", "Divider/shelf: the count must be 1 to 20"));
            }
            if d.front_setback < 0.0 || d.front_setback >= s.d {
                return Err(bad("divider_front_setback", "Divider/shelf: the front setback must be 0 or more and less than the frame depth"));
            }
            if d.dado && (d.dado_depth <= 0.0 || d.dado_depth >= s.t) {
                return Err(bad("divider_dado_depth", "Divider/shelf: the dado depth must be more than 0 and less than the material thickness"));
            }
        }
        if let Some((_, size)) = s.corner {
            if matches!(j, Joint::Box | Joint::HalfLap) {
                return Err(bad(
                    "corner_enable",
                    "Outer corners can't be rounded or chamfered with the box/finger joint or the half-lap (both boards make the corner): turn it off or pick another joint",
                ));
            }
            if size <= 0.0 {
                return Err(bad("corner_size", "Outer corner: the size must be more than 0"));
            }
            if 2.0 * size > s.d {
                return Err(bad("corner_size", format!("Outer corner: the size must be at most half the frame depth ({})", u(s.d / 2.0))));
            }
        }
        if let Some(m) = &s.marquee {
            if m.dia <= 0.0 {
                return Err(bad("marquee_dia", "Marquee bulbs: the hole diameter must be more than 0"));
            }
            if m.inset <= 0.0 {
                return Err(bad("marquee_inset", "Marquee bulbs: the edge inset must be more than 0"));
            }
            if m.inset < m.dia / 2.0 {
                return Err(bad(
                    "marquee_inset",
                    format!("Marquee bulbs: the edge inset must be at least the hole's radius ({}) so the holes stay on the face", u(m.dia / 2.0)),
                ));
            }
            if !(1..=100).contains(&m.cw) {
                return Err(bad("marquee_count_w", "Marquee bulbs: 1 to 100 a side"));
            }
            if !(1..=100).contains(&m.ch) {
                return Err(bad("marquee_count_h", "Marquee bulbs: 1 to 100 a side"));
            }
            let (mw, mh) = (s.iw + 2.0 * s.t, s.ih + 2.0 * s.t);
            if 2.0 * m.inset + m.dia >= mw || 2.0 * m.inset + m.dia >= mh {
                return Err(bad("marquee_inset", "Marquee bulbs: the edge inset is too big for the face"));
            }
        }
        if let Some((h, d)) = s.labels {
            if h <= 0.0 {
                return Err(bad("label_height", "Part labels: the text height must be more than 0"));
            }
            if d <= 0.0 || d >= s.t {
                return Err(bad("label_depth", "Part labels: the engraving depth must be more than 0 and less than the material thickness"));
            }
            // The owner (2026-12-16): with the engrave option, the user must then pick an
            // engraving tool for that toolpath — the labels are never cut with the frame's bit.
            // Without toolpaths there is no engraving toolpath to name one for.
            if s.toolpaths && s.cutting.engrave_tool.is_none() {
                return Err(bad("engrave_tool", "Part labels: pick an engraving tool for the labels — a V-bit or ball nose from the Tool Database"));
            }
        }
        if let Some((w, l)) = s.sheet
            && (w <= 0.0 || l <= 0.0)
        {
            return Err(bad("sheet_width", "Sheet size: the width and length must be more than 0"));
        }
        Ok(())
    }

    /// The gadget's checks on the bits (mm): the finishing bit `bit` and the roughing bit `rough`
    /// when the pockets are roughed. Only for a run with toolpaths.
    pub fn check_bits(&self, bit: f64, rough: Option<f64>) -> Result<(), PluginError> {
        let s = self;
        let u = |v: f64| s.show(v);
        let j = s.joint;
        let tool_field = if s.cutting.tool.is_some() { "finish_tool" } else { "bit_diameter" };
        if bit <= 0.0 {
            return Err(bad(tool_field, "The bit's diameter must be more than 0"));
        }
        if let Some(r) = rough {
            let field = if s.cutting.rough_tool.is_some() { "rough_tool" } else { "rough_bit_diameter" };
            if r <= 0.0 {
                return Err(bad(field, "The roughing bit's diameter must be more than 0"));
            }
            if r < bit {
                return Err(bad(
                    field,
                    format!(
                        "The roughing bit ({}) is smaller than the finishing bit ({}): a roughing bit should be the same size or bigger, to clear the pocket for the finishing one. Swap them, or turn roughing off",
                        u(r),
                        u(bit)
                    ),
                ));
            }
            let a = s.cutting.allowance;
            if a > 0.0 {
                // The tightest groove and shallowest pocket that will be cut.
                let widths: Vec<f64> = s.slots.iter().filter(|sl| sl.on).map(|sl| sl.w).collect();
                let mut depths: Vec<f64> = s.slots.iter().filter(|sl| sl.on).map(|sl| sl.d).collect();
                if j.has_dado() {
                    depths.push(s.e);
                }
                if j == Joint::Rabbet || j.tongue() {
                    depths.push(s.t - s.tt);
                }
                let min_w = widths.iter().copied().reduce(f64::min);
                let min_d = depths.iter().copied().reduce(f64::min);
                if let Some(w) = min_w {
                    if a >= w / 2.0 {
                        return Err(bad(
                            "finish_allowance",
                            format!(
                                "The finishing allowance ({}) must be less than half the narrowest groove ({}, half of {}): it is left on both walls, so the roughing pass takes about twice it out of the groove's width",
                                u(a),
                                u(w / 2.0),
                                u(w)
                            ),
                        ));
                    }
                    if r > w - 2.0 * a {
                        return Err(bad(
                            field,
                            format!(
                                "The roughing bit ({}) is wider than the channel the roughing pass has in the narrowest groove ({}: the groove's {} less the {} allowance on both walls). Reduce the allowance or pick a smaller roughing bit",
                                u(r),
                                u(w - 2.0 * a),
                                u(w),
                                u(a)
                            ),
                        ));
                    }
                }
                if let Some(d) = min_d
                    && a >= d
                {
                    return Err(bad(
                        "finish_allowance",
                        format!(
                            "The finishing allowance ({}) must be less than the shallowest pocket ({}), or the roughing pass leaves the floor uncut",
                            u(a),
                            u(d)
                        ),
                    ));
                }
            }
        }
        // A pocket needs to be wider than its bit (the gadget allowed as wide; the cut can't clear that).
        if j.has_dado() && s.e <= bit {
            return Err(bad("joint_depth", format!("Joint depth must be more than the bit's diameter ({}) so the pockets can be cut", u(bit))));
        }
        if j.plain_dado() && s.t <= bit {
            return Err(bad(
                "mat_thickness",
                format!("Material thickness must be more than the bit's diameter ({}) so the full-width dado can be cut", u(bit)),
            ));
        }
        if j.tongue() && s.tt <= bit {
            return Err(bad(
                "tongue_thickness",
                format!("Tongue/tenon thickness must be more than the bit's diameter ({}) so the pockets can be cut", u(bit)),
            ));
        }
        if j == Joint::Mt && s.tw <= bit {
            return Err(bad("tenon_width", format!("Tenon width must be more than the bit's diameter ({}) so the mortise can be cut", u(bit))));
        }
        if j == Joint::Box && s.d / (2.0 * s.nf as f64) < bit {
            return Err(bad("finger_count", "Too many fingers for this frame depth: each finger must be at least the bit's diameter wide"));
        }
        // Between two fingers, both roots' dogbones.
        let (r, at) = dogbone(bit / 2.0);
        let need = 2.0 * relief_reach(r, at);
        if s.relief && j == Joint::Box && s.d / (2.0 * s.nf as f64) < need {
            return Err(bad(
                "finger_count",
                format!(
                    "Too many fingers for corner relief with this bit: each finger must be at least {} wide. Use fewer fingers, or turn Dogbone corner relief off",
                    u(need)
                ),
            ));
        }
        Ok(())
    }
}

/// The Suggested sizes field's value for cutting every size as entered.
pub const AS_ENTERED: &str = "as_entered";

/// What the sizes mean for the toolpaths, before anything is drawn: the changes suggested, the
/// ones the user approved, the toolpaths that can't be made, and the problems cut as they are.
#[derive(Debug, Default, Clone, PartialEq)]
pub struct Fixes {
    /// Changes the user hasn't approved: nothing was changed.
    pub suggested: Vec<String>,
    /// Changes made, because the user approved exactly these.
    pub applied: Vec<String>,
    pub skipped: Vec<String>,
    pub kept: Vec<String>,
    pub skip_slot: [bool; 6],
    pub drop_profile_rough: bool,
}

/// Better sizes for the form as it stands: the changes in words, and the key that names exactly
/// them. An approval is the key, so it never carries over to other sizes.
#[derive(Debug, Clone, PartialEq)]
pub struct Suggestion {
    pub key: String,
    pub lines: Vec<String>,
    sized: Spec,
}

/// The gadget's auto-correct as a suggestion: a groove no wider than the bit, one too deep or too
/// shallow for its panel, a gap too narrow for the profile's roughing bit. It changes nothing:
/// the sizes are the user's. None when there is nothing to suggest.
pub fn suggest(s: &Spec, bit: f64, rough: Option<f64>) -> Option<Suggestion> {
    let inches = s.inches;
    let u = |v: f64| show(v, inches);
    // The rounding grid: 0.01 mm or 0.001 in, in the form's units.
    let unit = if inches { INCH } else { 1.0 };
    let m = if inches { 1000.0 } else { 100.0 };
    let up = |v: f64| (v / unit * m - 1e-9).ceil() / m * unit;
    let down = |v: f64| (v / unit * m + 1e-9).floor() / m * unit;
    let mut to = s.clone();
    let (mut keys, mut lines) = (Vec::new(), Vec::new());
    for i in 0..6 {
        if !to.slots[i].on {
            continue;
        }
        let n = i + 1;
        let entered = s.slots[i].clone();
        // A widened groove must fit the frame depth and keep the minimum web to every other slot.
        let fits = |s: &Spec, w: f64| {
            let a = &s.slots[i];
            if a.sb + w > s.d {
                return false;
            }
            s.slots.iter().enumerate().filter(|(j, b)| *j != i && b.on).all(|(_, b)| {
                let g = if a.sb <= b.sb { b.sb - (a.sb + w) } else { a.sb - (b.sb + b.w) };
                g >= s.min_web - 1e-9
            })
        };
        // (1) No wider than the bit: no pocket can cut it (the pocket needs room for the bit).
        if entered.w <= bit + 1e-9 {
            let target = if up(bit) > bit + 1e-9 { up(bit) } else { up(bit) + unit / m };
            if !fits(&to, target) {
                continue;
            }
            to.slots[i].w = target;
            keys.push(format!("slot{n}_width={target:.4}"));
            lines.push(format!("Slot {n}'s width {} → {}, so the {} bit fits", u(entered.w), u(target), u(bit)));
        }
        // The deepest a groove may go: the minimum web left under it, and never through the board.
        let deepest = down(s.t - s.min_web);
        let deepest = if deepest < s.t - 1e-9 { deepest } else { 0.0 };
        let (target, why) = if entered.d >= s.t || s.t - entered.d < s.min_web - 1e-9 {
            // (2) Too deep: through the board, or less than the minimum web under it.
            (deepest, format!("to keep the {} minimum web under it", u(s.min_web)))
        } else if entered.panel.is_some() && entered.d < to.slots[i].w {
            // (3) Shallower than its panel is thick: the panel may not stay seated.
            (to.slots[i].w.min(deepest).max(entered.d), format!("so its {} panel seats", u(to.slots[i].w)))
        } else {
            continue;
        };
        if target > 0.0 && (target - entered.d).abs() > 1e-9 {
            to.slots[i].d = target;
            keys.push(format!("slot{n}_depth={target:.4}"));
            lines.push(format!("Slot {n}'s depth {} → {}, {why}", u(entered.d), u(target)));
        }
    }
    // The profile runs its bits down the gaps between the pieces: the finishing bit, and the
    // roughing one in its roughing pass.
    let gap = match rough.filter(|r| roughs_into_the_next_piece(s, *r)) {
        Some(r) => Some((up(r * 1.1).max(up(bit)), "roughing")),
        None => (bit > s.gap + 1e-9).then(|| (up(bit), "finishing")),
    };
    if let Some((gap, which)) = gap {
        to.gap = gap;
        keys.push(format!("piece_gap={gap:.4}"));
        lines.push(format!("The gap between pieces {} → {}, so the {which} bit clears the next piece", u(s.gap), u(gap)));
    }
    (!keys.is_empty()).then(|| Suggestion { key: keys.join(";"), lines, sized: to })
}

fn roughs_into_the_next_piece(s: &Spec, rough: f64) -> bool {
    s.cutting.rough_profile && s.cutting.profile_allowance.unwrap_or(s.cutting.allowance) > 0.0 && rough > s.gap
}

/// The sizes a run with toolpaths cuts: as entered, or the suggested ones when the user approved
/// exactly those. An approval of anything else is refused. Then what those sizes mean: an
/// uncuttable groove's toolpath is skipped and said, and a cuttable problem is cut as it is and
/// said.
pub fn settle_sizes(s: &mut Spec, bit: f64, rough: Option<f64>) -> Result<Fixes, PluginError> {
    let mut f = Fixes::default();
    let suggestion = suggest(s, bit, rough);
    match (s.cutting.approved.take(), suggestion) {
        (None, Some(sg)) => f.suggested = sg.lines,
        (None, None) => {}
        (Some(key), Some(sg)) if key == sg.key => {
            *s = sg.sized;
            s.cutting.approved = None;
            f.applied = sg.lines;
        }
        (Some(_), _) => {
            return Err(bad(
                "suggested_sizes",
                "The sizes have changed since these were suggested: look at the suggestion again, or cut the sizes as entered",
            ));
        }
    }
    let inches = s.inches;
    let u = |v: f64| show(v, inches);
    for (i, sl) in s.slots.iter().enumerate().filter(|(_, sl)| sl.on) {
        let n = i + 1;
        if sl.w <= bit + 1e-9 {
            f.skip_slot[i] = true;
            f.skipped.push(format!(
                "Slot {n}'s groove ({}) is no wider than the {} bit: no toolpath was made for it (a pocket needs a groove wider than its bit). Widen the slot or use a smaller bit",
                u(sl.w),
                u(bit)
            ));
        } else if sl.d >= s.t {
            f.skip_slot[i] = true;
            f.skipped.push(format!(
                "Slot {n}'s groove ({} deep) reaches the {} material thickness: no toolpath was made for it (it would cut through the board). Reduce its depth",
                u(sl.d),
                u(s.t)
            ));
        } else if s.t - sl.d < s.min_web - 1e-9 {
            f.kept.push(format!(
                "Slot {n}'s groove ({} deep) leaves only {} under it, less than the {} minimum web: it is cut, but may break through in use",
                u(sl.d),
                u(s.t - sl.d),
                u(s.min_web)
            ));
        } else if sl.panel.is_some() && sl.d < sl.w {
            f.kept.push(format!(
                "Slot {n}'s groove is only {} deep, less than the {} panel: it is cut, but the panel may not stay seated",
                u(sl.d),
                u(sl.w)
            ));
        }
    }
    if bit > s.gap + 1e-9 {
        f.kept.push(format!(
            "The gap between pieces ({}) is narrower than the {} finishing bit: cutting a piece out cuts into the next one",
            u(s.gap),
            u(bit)
        ));
    }
    if let Some(r) = rough.filter(|r| roughs_into_the_next_piece(s, *r)) {
        f.drop_profile_rough = true;
        f.skipped.push(format!(
            "The profile's roughing pass was skipped: the {} roughing bit is wider than the {} gap between pieces and would cut into the next one. The finishing bit cuts the profile alone; widen the gap or use a smaller roughing bit to rough it",
            u(r),
            u(s.gap)
        ));
    }
    Ok(f)
}

/// The joint pockets: a groove or mortise, the rabbet that thins a tongue (or a rabbet joint's
/// seat), a half-lap.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum JointCut {
    Dado,
    Rabbet,
}

impl JointCut {
    pub fn depth(self, s: &Spec) -> f64 {
        match self {
            JointCut::Dado => s.e,
            JointCut::Rabbet => s.t - s.tt,
        }
    }
}

/// One band of a board's end: from `y0` to `y1` of its depth, the end at `x` along it.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Band {
    pub y0: f64,
    pub y1: f64,
    pub x: f64,
}

/// A joint pocket on a board, board-local: its rectangle.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Pocket {
    pub cut: JointCut,
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
    /// Which sides lie on the board's edge or end, or open onto air: its left, right, bottom
    /// and top. The others are walls.
    pub open: [bool; 4],
}

/// Bands covering the depth 0..`d`: the protruding or notched ones, the gaps between them at `base`.
fn bands(d: f64, base: f64, prot: &[Band]) -> Vec<Band> {
    let mut out = Vec::new();
    let mut y = 0.0;
    for p in prot {
        if p.y0 > y + 1e-9 {
            out.push(Band { y0: y, y1: p.y0, x: base });
        }
        out.push(*p);
        y = p.y1;
    }
    if y < d - 1e-9 {
        out.push(Band { y0: y, y1: d, x: base });
    }
    if out.is_empty() {
        out.push(Band { y0: 0.0, y1: d, x: base });
    }
    out
}

/// Where a joint's feature runs across the board's depth.
fn yspan(s: &Spec) -> (f64, f64) {
    match s.joint {
        Joint::TdHalf | Joint::DadoBlind => (0.0, s.d - s.stop),
        Joint::TdBlind => (s.stop, s.d - s.stop),
        Joint::Mt => (s.d * 0.5 - s.tw * 0.5, s.d * 0.5 + s.tw * 0.5),
        _ => (0.0, s.d),
    }
}

/// One end of a board of length `l` (`left`: the end at 0): its outline bands and its pockets,
/// board-local. A receiving board takes the groove, dado or rabbet; an inserting one the tongue,
/// tenon or end.
pub fn end(s: &Spec, l: f64, receiving: bool, left: bool) -> (Vec<Band>, Vec<Pocket>) {
    let (t, d, tt, e) = (s.t, s.d, s.tt, s.e);
    let base = if left { 0.0 } else { l };
    let at_end = if left { 0.0 } else { l - t };
    let out = |by: f64| if left { -by } else { l + by };
    let mut pockets = Vec::new();
    // The end side of a pocket at the board's end is open, the side towards the board a wall.
    let ends = |open_y0: bool, open_y1: bool| if left { [true, false, open_y0, open_y1] } else { [false, true, open_y0, open_y1] };
    let b = match s.joint {
        Joint::Butt => bands(d, base, &[]),
        Joint::Rabbet => {
            if receiving {
                pockets.push(Pocket { cut: JointCut::Rabbet, x: at_end, y: 0.0, w: t, h: d, open: ends(true, true) });
            }
            bands(d, base, &[])
        }
        Joint::Box | Joint::HalfLap => {
            // Fingers the thickness long, alternating between the boards; a half-lap is one each:
            // the receiving board's back half, the inserting board's front half.
            let nf = if s.joint == Joint::HalfLap { 1 } else { s.nf };
            let nb = 2 * nf as usize;
            let hb = d / nb as f64;
            let prot: Vec<Band> = (0..nb)
                .filter(|k| if receiving { k % 2 == 0 } else { k % 2 == 1 })
                .map(|k| Band { y0: k as f64 * hb, y1: (k + 1) as f64 * hb, x: out(t) })
                .collect();
            bands(d, base, &prot)
        }
        Joint::DadoThrough | Joint::DadoBlind => {
            // The mating board's whole end seats in a full-width dado.
            let (ya, yb) = yspan(s);
            if receiving {
                pockets.push(Pocket { cut: JointCut::Dado, x: at_end, y: ya, w: t, h: yb - ya, open: ends(ya < 1e-9, yb > d - 1e-9) });
                bands(d, base, &[])
            } else {
                bands(d, base, &[Band { y0: ya, y1: yb, x: out(e) }])
            }
        }
        _ => {
            // Tongue and dado, and mortise and tenon: a tongue thinned by a rabbet from the inside
            // face, so it is left on the outer face; the groove is under it, at the board's end.
            let (ya, yb) = yspan(s);
            if receiving {
                let gx = if left { 0.0 } else { l - tt };
                pockets.push(Pocket { cut: JointCut::Dado, x: gx, y: ya, w: tt, h: yb - ya, open: ends(ya < 1e-9, yb > d - 1e-9) });
                bands(d, base, &[])
            } else {
                let px = if left { -e } else { l };
                // On the tongue: open at its end and both its sides, a wall at the shoulder.
                pockets.push(Pocket { cut: JointCut::Rabbet, x: px, y: ya, w: e, h: yb - ya, open: ends(true, true) });
                bands(d, base, &[Band { y0: ya, y1: yb, x: out(e) }])
            }
        }
    };
    (b, pockets)
}

/// A dogbone's radius is the bit's and this; its centre is this nearer the corner than the bit's
/// radius, so it reaches twice this past the corner. Room for the bit, for the circle drawn as
/// segments and for the toolpath's own step.
pub const RELIEF_CLEAR: f64 = 0.1;

/// A dogbone for a bit of radius `bit_r`: its radius, and its centre's distance from the corner.
pub fn dogbone(bit_r: f64) -> (f64, f64) {
    (bit_r + RELIEF_CLEAR, (bit_r - RELIEF_CLEAR).max(bit_r / 2.0))
}

/// A bite out of a panel's edge, so the panel's corners clear a stopped slot's ends: a rectangle
/// in the panel's own coordinates (from the panel's lower-left corner, mm), and the edge it is
/// taken from — 0 bottom, 1 right, 2 top, 3 left. The model draws the panel with its bites, and
/// the cut list says where they are (review #2's finding 2).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Notch {
    pub x0: f64,
    pub y0: f64,
    pub x1: f64,
    pub y1: f64,
    pub edge: u8,
}

/// How far a pocket runs past the board's edge, over the bit's radius.
const RUN_PAST: f64 = 0.25;

/// A pocket rectangle at `x`, `y`, `w` × `h`, relieved: its open sides run past the edge by the
/// bit's radius, its corners between two walls get dogbones. `relief`: the dogbones' radius and
/// how far past; None: the plain rectangle.
fn relieved(x: f64, y: f64, w: f64, h: f64, open: [bool; 4], relief: Option<((f64, f64), f64)>, left: &mut usize) -> Shape {
    let Some(((r, at), past)) = relief else { return rect(x, y, w, h) };
    let by = |o: bool| if o { past } else { 0.0 };
    let (x0, x1, y0, y1) = (x - by(open[0]), x + w + by(open[1]), y - by(open[2]), y + h + by(open[3]));
    let pts = [[x0, y0], [x1, y0], [x1, y1], [x0, y1]];
    let marks = [!open[0] && !open[2], !open[1] && !open[2], !open[1] && !open[3], !open[0] && !open[3]];
    if !marks.contains(&true) {
        return Shape::Poly(pts.to_vec());
    }
    let (p, n) = relieve(&pts, &marks, r, at);
    *left += n;
    Shape::Poly(p)
}

/// The outline of a board from its two ends' bands, at `base` on the sheet; with `relief`,
/// dogbones in its inside corners (the roots of its tongues and fingers).
fn relieved_outline(base: P, lb: &[Band], rb: &[Band], relief: Option<((f64, f64), f64)>, left: &mut usize) -> Shape {
    let o = outline(base, lb, rb);
    match (o, relief) {
        (Shape::Poly(pts), Some(((r, at), _))) => {
            let marks = inside_corners(&pts);
            if !marks.contains(&true) {
                return Shape::Poly(pts);
            }
            let (p, n) = relieve(&pts, &marks, r, at);
            *left += n;
            Shape::Poly(p)
        }
        (o, _) => o,
    }
}

/// The outline of a board from its two ends' bands, at `base` on the sheet.
fn outline(base: P, left: &[Band], right: &[Band]) -> Shape {
    let mut pts: Vec<P> = Vec::new();
    for b in left {
        pts.push([base[0] + b.x, base[1] + b.y0]);
        pts.push([base[0] + b.x, base[1] + b.y1]);
    }
    for b in right.iter().rev() {
        pts.push([base[0] + b.x, base[1] + b.y1]);
        pts.push([base[0] + b.x, base[1] + b.y0]);
    }
    polygon(&pts)
}

/// The sketches the plan draws, in drawing order.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Layer {
    Outlines,
    Slot(usize),
    Joint(JointCut),
    Cable,
    Mount,
    BackHoles,
    DividerDado,
    Marquee,
    Labels,
}

impl Layer {
    /// Its sketch's name. Every one starts `LF_`: a re-run deletes them and draws them again.
    pub fn sketch(self) -> String {
        match self {
            Layer::Outlines => "LF_Outlines".into(),
            Layer::Slot(i) => format!("LF_Slot{}", i + 1),
            Layer::Joint(JointCut::Dado) => "LF_JointDado".into(),
            Layer::Joint(JointCut::Rabbet) => "LF_JointRabbet".into(),
            Layer::Cable => "LF_CableHole".into(),
            Layer::Mount => "LF_WallMount".into(),
            Layer::BackHoles => "LF_BackFasteners".into(),
            Layer::DividerDado => "LF_DividerDado".into(),
            Layer::Marquee => "LF_MarqueeBulbs".into(),
            Layer::Labels => "LF_PartLabels".into(),
        }
    }
}

pub const PREFIX: &str = "LF_";

/// A board on the sheet: its name, length without its joints' ends, and where it starts.
#[derive(Debug, Clone, PartialEq)]
pub struct Board {
    pub name: String,
    /// 0, 1: receiving; 2, 3: inserting; None: an extra board (back panel, divider).
    pub frame: Option<usize>,
    pub l: f64,
    pub base: P,
}

/// What the run draws.
#[derive(Debug, Clone, PartialEq)]
pub struct Plan {
    pub boards: Vec<Board>,
    /// Each sketch with its shapes, in drawing order; empty ones left out.
    pub layers: Vec<(Layer, Vec<Shape>)>,
    /// The layout's far corner: the largest X and Y anything reaches.
    pub max: P,
    /// What the run should say about the drawing: corners left without relief.
    pub notes: Vec<String>,
}

impl Plan {
    pub fn shapes(&self, layer: Layer) -> &[Shape] {
        self.layers.iter().find(|(l, _)| *l == layer).map(|(_, s)| s.as_slice()).unwrap_or_default()
    }
}

/// The four boards' names: the receiving pair, then the inserting pair.
pub fn board_names(s: &Spec) -> [&'static str; 4] {
    if s.recv_top_bottom { ["Top", "Bottom", "Left", "Right"] } else { ["Left", "Right", "Top", "Bottom"] }
}

/// Lay the frame out, as the gadget does: the four boards one above another from the job's corner, a
/// gap apart, then the back panel, the dividers and the marquee face above them.
pub fn plan(s: &Spec) -> Plan {
    let (l_recv, l_ins) = s.lengths();
    let (t, d, gap) = (s.t, s.d, s.gap);
    let (ox, oy) = (s.job_corner.0 + s.ox, s.job_corner.1 + s.oy);
    // The left ends' protrusions, so everything stays right of the corner.
    let pro = match s.joint {
        Joint::Box | Joint::HalfLap => t,
        j if j.has_dado() => s.e,
        _ => 0.0,
    };
    let base_x = ox + pro;
    let relief = s.relief.then_some((dogbone(s.bit_r), s.bit_r + RUN_PAST));
    let mut unrelieved = 0;
    let mut outlines = Vec::new();
    let mut slots: [Vec<Shape>; 6] = Default::default();
    let mut joints: [Vec<Shape>; 2] = Default::default();
    let (mut cable, mut mount, mut holes, mut dados, mut marquee, mut labels) = (vec![], vec![], vec![], vec![], vec![], vec![]);
    let mut boards = Vec::new();
    let mut max = [ox, oy];
    let names = board_names(s);
    // Divider dadoes: spaced evenly across the opening, on the boards the dividers seat in.
    let shelf_depth = d - s.divider.as_ref().map_or(0.0, |v| v.front_setback);
    let mut div_at = Vec::new();
    let mut div_seat = [false; 4];
    if let Some(v) = &s.divider {
        // A shelf spans the width and seats in the sides; a divider spans the height and seats
        // in the top and bottom.
        let seat_receiving = s.recv_top_bottom == v.vertical;
        let along = if v.vertical { s.iw } else { s.ih };
        let off = if seat_receiving { t } else { 0.0 };
        div_at = (1..=v.count).map(|k| off + k as f64 / (v.count + 1) as f64 * along).collect();
        let seats = if seat_receiving { [0, 1] } else { [2, 3] };
        for i in seats {
            div_seat[i] = true;
        }
    }
    for i in 0..4 {
        let receiving = i < 2;
        let l = if receiving { l_recv } else { l_ins };
        let base = [base_x, oy + i as f64 * (d + gap)];
        let (lb, lp) = end(s, l, receiving, true);
        let (rb, rp) = end(s, l, receiving, false);
        // The receiving boards make the frame's outer corners, which can be softened.
        outlines.push(match s.corner {
            Some((chamfer, size)) if receiving => rounded_rect(base[0], base[1], l, d, size, chamfer),
            _ => relieved_outline(base, &lb, &rb, relief, &mut unrelieved),
        });
        // The panel slots: a stopped one is a stopped dado, stopping the minimum web of wood
        // short of the board's ends — its tongues and fingers included — so it never runs through
        // to a workpiece's end. A through one runs out past both ends, with corner relief or
        // without: a round bit that stopped at the end would leave wood in its corners.
        for (k, sl) in s.slots.iter().enumerate().filter(|(_, sl)| sl.on) {
            let (from, to) = if sl.through {
                let past = s.bit_r + RUN_PAST;
                (lb.iter().map(|b| b.x).fold(0.0, f64::min) - past, rb.iter().map(|b| b.x).fold(l, f64::max) + past)
            } else {
                (lb.iter().map(|b| b.x).fold(0.0, f64::min) + s.min_web, rb.iter().map(|b| b.x).fold(l, f64::max) - s.min_web)
            };
            slots[k].push(rect(base[0] + from, base[1] + sl.sb, to - from, sl.w));
        }
        if let Some(c) = s.cable.as_ref().filter(|c| c.board.index() == i) {
            cable.push(Shape::Circle { c: [base[0] + c.along, base[1] + c.depth_pos], r: c.dia / 2.0 });
        }
        if let Some(m) = s.mount.as_ref().filter(|m| m.board.index() == i) {
            let y = base[1] + m.depth_pos;
            let xs = if m.count <= 1 { vec![base[0] + l / 2.0] } else { vec![base[0] + m.inset, base[0] + l - m.inset] };
            for x in xs {
                mount.push(if m.keyhole { keyhole([x, y], m.dia / 2.0, m.slot, m.travel) } else { Shape::Circle { c: [x, y], r: m.dia / 2.0 } });
            }
        }
        if s.divider.as_ref().is_some_and(|v| v.dado) && div_seat[i] {
            // From the back edge (open) to the shelf's front: a wall with dogbones when it is set back.
            let open_front = shelf_depth >= d - 1e-9;
            for at in &div_at {
                dados.push(relieved(base[0] + at - t / 2.0, base[1], t, shelf_depth, [false, false, true, open_front], relief, &mut unrelieved));
            }
        }
        if let Some((h, _)) = s.labels {
            labels.extend(font::centred(names[i], [base[0] + l / 2.0, base[1] + d / 2.0], h));
        }
        for p in lp.iter().chain(&rp) {
            let k = match p.cut {
                JointCut::Dado => 0,
                JointCut::Rabbet => 1,
            };
            joints[k].push(relieved(base[0] + p.x, base[1] + p.y, p.w, p.h, p.open, relief, &mut unrelieved));
        }
        max[0] = max[0].max(base[0] + l + pro);
        boards.push(Board { name: names[i].into(), frame: Some(i), l, base });
    }
    let mut next_y = oy + 4.0 * (d + gap);
    // The removable back panel: an extra board with its ring of screw holes or magnet pockets.
    if let Some(b) = &s.back {
        let (bw, bh) = s.back_size(b);
        let (bx, by) = (ox, next_y);
        outlines.push(rect(bx, by, bw, bh));
        let ins = b.inset;
        if b.magnets {
            let r = b.magnet_dia / 2.0;
            for (x, y) in [(bx + ins, by + ins), (bx + bw - ins, by + ins), (bx + ins, by + bh - ins), (bx + bw - ins, by + bh - ins)] {
                holes.push(Shape::Circle { c: [x, y], r });
            }
        } else {
            holes.extend(ring([bx, by], bw, bh, ins, b.per_side, b.per_side, b.screw_dia / 2.0));
        }
        if let Some((h, _)) = s.labels {
            labels.extend(font::centred("BACK", [bx + bw / 2.0, by + bh / 2.0], h));
        }
        max[0] = max[0].max(bx + bw);
        boards.push(Board { name: "Back Panel".into(), frame: None, l: bw, base: [bx, by] });
        next_y = by + bh + gap;
    }
    // The dividers or shelves: each an extra board, its ends in the dadoes when seated.
    if let Some(v) = &s.divider {
        let span = if v.vertical { s.ih } else { s.iw };
        let len = span + if v.dado { 2.0 * v.dado_depth } else { 0.0 };
        for k in 1..=v.count {
            let (x, y) = (ox, next_y);
            outlines.push(rect(x, y, len, shelf_depth));
            let name = if v.vertical { format!("Divider {k}") } else { format!("Shelf {k}") };
            if let Some((h, _)) = s.labels {
                labels.extend(font::centred(&name.to_uppercase().replace("IDER", ""), [x + len / 2.0, y + shelf_depth / 2.0], h));
            }
            max[0] = max[0].max(x + len);
            boards.push(Board { name, frame: None, l: len, base: [x, y] });
            next_y = y + shelf_depth + gap;
        }
    }
    // The marquee face: a board the size of the frame's face, with its ring of bulb holes through it.
    if let Some(m) = &s.marquee {
        let (mw, mh) = (s.iw + 2.0 * t, s.ih + 2.0 * t);
        let (mx, my) = (ox, next_y);
        outlines.push(rect(mx, my, mw, mh));
        marquee.extend(ring([mx, my], mw, mh, m.inset, m.cw, m.ch, m.dia / 2.0));
        if let Some((h, _)) = s.labels {
            labels.extend(font::centred("MARQUEE", [mx + mw / 2.0, my + mh / 2.0], h));
        }
        max[0] = max[0].max(mx + mw);
        boards.push(Board { name: "Marquee Face".into(), frame: None, l: mw, base: [mx, my] });
        next_y = my + mh + gap;
    }
    max[1] = next_y - gap;
    let mut layers = vec![(Layer::Outlines, outlines)];
    layers.extend(slots.into_iter().enumerate().map(|(i, v)| (Layer::Slot(i), v)));
    layers.extend([JointCut::Dado, JointCut::Rabbet].into_iter().zip(joints).map(|(c, v)| (Layer::Joint(c), v)));
    layers.extend([
        (Layer::Cable, cable),
        (Layer::Mount, mount),
        (Layer::BackHoles, holes),
        (Layer::DividerDado, dados),
        (Layer::Marquee, marquee),
        (Layer::Labels, labels),
    ]);
    layers.retain(|(_, v)| !v.is_empty());
    let mut notes = Vec::new();
    if unrelieved > 0 {
        notes.push(format!(
            "{unrelieved} inside corners have no dogbone: the walls beside them are too short for one the bit's size. Pare those corners square by hand"
        ));
    }
    Plan { boards, layers, max, notes }
}

/// A ring of holes round a `w` × `h` face at `at`, `inset` in from its edges: `nw` along the
/// bottom and top (one: in the middle), `nh` up the sides, the corners shared.
fn ring(at: P, w: f64, h: f64, inset: f64, nw: u32, nh: u32, r: f64) -> Vec<Shape> {
    let mut out = Vec::new();
    let spread = |n: u32, k: u32, from: f64, span: f64| {
        if n == 1 { from + span / 2.0 } else { from + inset + (k - 1) as f64 * ((span - 2.0 * inset) / (n - 1) as f64) }
    };
    for k in 1..=nw {
        let x = spread(nw, k, at[0], w);
        out.push(Shape::Circle { c: [x, at[1] + inset], r });
        out.push(Shape::Circle { c: [x, at[1] + h - inset], r });
    }
    for k in 1..=nh {
        if nh > 1 && (k == 1 || k == nh) {
            continue;
        }
        let y = spread(nh, k, at[1], h);
        out.push(Shape::Circle { c: [at[0] + inset, y], r });
        out.push(Shape::Circle { c: [at[0] + w - inset, y], r });
    }
    out
}

/// The run's report on the frame: the joint, each board's machining, the cut list and the sheet
/// check, sizes in the form's units. `notches`: the panel corner bites, per slot — the cut list
/// says where a panel's corners are bitten so it clears its stopped slots (review #2's finding 2).
pub fn report(s: &Spec, plan: &Plan, notches: &[Vec<Notch>]) -> Value {
    let u = |v: f64| show(v, s.inches);
    let j = s.joint;
    // Each pair's overall length, its tongues or fingers included: the stock it is cut from.
    let overall = |i: usize| {
        plan.shapes(Layer::Outlines).get(i).map_or(0.0, |o| {
            let (lo, hi) = o.bbox();
            hi[0] - lo[0]
        })
    };
    let (l_recv, l_ins) = (overall(0), overall(2));
    let names = board_names(s);
    let rabbet = s.t - s.tt;
    let half = s.d / 2.0;
    let term = match j {
        Joint::TdThrough | Joint::DadoThrough => "through: visible on both edges".to_string(),
        Joint::TdHalf | Joint::DadoBlind => format!("stops {} short of the front face", u(s.stop)),
        Joint::TdBlind => format!("hidden {} on both front and back", u(s.stop)),
        Joint::Mt => format!("central tenon {} wide", u(s.tw)),
        _ => String::new(),
    };
    let receiving = match j {
        Joint::Butt => "plain end (no joinery)".to_string(),
        Joint::Rabbet => format!("rabbet {} wide × {} deep at each end, leaving a {} lip", u(s.t), u(rabbet), u(s.tt)),
        Joint::DadoThrough | Joint::DadoBlind => format!("full-width dado {} wide × {} deep at each end", u(s.t), u(s.e)),
        Joint::Mt => format!("open mortise {} wide × {} tall × {} deep at each end, against the outer face", u(s.tt), u(s.tw), u(s.e)),
        Joint::Box => format!("interlocking fingers ({} per end), full thickness", s.nf),
        Joint::HalfLap => format!("back half ({}) runs on {} to the corner at each end", u(half), u(s.t)),
        _ => format!("groove {} wide × {} deep at each end, against the outer face (open at the end)", u(s.tt), u(s.e)),
    };
    let inserting = match j {
        Joint::Butt => "plain end (no joinery)".to_string(),
        Joint::Rabbet => format!("plain end, seating {} into the rabbet at each end", u(rabbet)),
        Joint::DadoThrough | Joint::DadoBlind => format!("full-thickness end projecting {}", u(s.e)),
        Joint::Mt => format!("tenon {} thick × {} wide on the outer face, projecting {} (rabbet {} deep)", u(s.tt), u(s.tw), u(s.e), u(rabbet)),
        Joint::Box => format!("interlocking fingers ({} per end), full thickness", s.nf),
        Joint::HalfLap => format!("front half ({}) runs on {} to the corner at each end", u(half), u(s.t)),
        _ => format!("tongue {} thick on the outer face, projecting {} (rabbet {} deep from the inside face)", u(s.tt), u(s.e), u(rabbet)),
    };
    let pair = |a: &str, b: &str| format!("{a}/{b}");
    let mut out = json!({
        "joint": j.name(),
        "joint_reference": j.reference(),
        "receiving": { "boards": pair(names[0], names[1]), "length": u(l_recv), "machining": receiving },
        "inserting": { "boards": pair(names[2], names[3]), "length": u(l_ins), "machining": inserting },
    });
    if !term.is_empty() {
        out["joint_ends"] = json!(term);
    }
    if s.cutlist {
        let size = |a: f64, b: f64, c: f64| format!("{} × {} × {}", trim_len(a, s.inches), trim_len(b, s.inches), u(c));
        let mut list = vec![
            json!({ "part": format!("{} board", pair(names[0], names[1])), "qty": 2, "size": size(l_recv, s.d, s.t) }),
            json!({ "part": format!("{} board", pair(names[2], names[3])), "qty": 2, "size": size(l_ins, s.d, s.t) }),
        ];
        for (i, sl) in s.slots.iter().enumerate().filter(|(_, sl)| sl.holds_panel()) {
            // The panel's corners are bitten clear of the stopped slots' ends: the cut list says
            // where, so the panel is cut to fit as drawn (review #2's finding 2).
            let notched = notch_note(s, notches.get(i).map_or(&[][..], |v| v.as_slice()));
            let note = if notched.is_empty() {
                "about: the opening plus twice the groove depth".to_string()
            } else {
                format!("about: the opening plus twice the groove depth; notched: {notched}")
            };
            list.push(json!({
                "part": format!("Panel {} ({})", i + 1, sl.material()),
                "qty": 1,
                "size": size(s.iw + 2.0 * sl.d, s.ih + 2.0 * sl.d, sl.w),
                "note": note,
            }));
        }
        if let Some(b) = &s.back {
            let (bw, bh) = s.back_size(b);
            list.push(json!({ "part": "Back panel", "qty": 1, "size": size(bw, bh, b.thickness), "note": format!("drawn at {}; cut it from your back stock", u(s.t)) }));
        }
        if let Some(v) = &s.divider {
            let len = if v.vertical { s.ih } else { s.iw } + if v.dado { 2.0 * v.dado_depth } else { 0.0 };
            list.push(json!({ "part": if v.vertical { "Divider" } else { "Shelf" }, "qty": v.count, "size": size(len, s.d - v.front_setback, s.t) }));
        }
        if s.marquee.is_some() {
            list.push(json!({ "part": "Marquee face", "qty": 1, "size": size(s.iw + 2.0 * s.t, s.ih + 2.0 * s.t, s.t), "note": "the bulb holes go through it" }));
        }
        out["cut_list"] = json!(list);
    }
    if let Some((sw, sl)) = s.sheet {
        let (lw, lh) = (plan.max[0] - s.job_corner.0 - s.ox, plan.max[1] - s.job_corner.1 - s.oy);
        let fits = (lw <= sw && lh <= sl) || (lw <= sl && lh <= sw);
        out["sheet"] = json!({
            "layout": format!("{} × {}", trim_len(lw, s.inches), u(lh)),
            "sheet": format!("{} × {}", trim_len(sw, s.inches), u(sl)),
            "used_percent": (lw * lh / (sw * sl) * 1000.0).round() / 10.0,
            "fits": fits,
        });
    }
    out
}

/// The cut list's note on a panel's corner bites, in the form's units: each bite's edge, size
/// and where along it. Empty when the panel needs no bites — its corners clear the stopped
/// slots' ends as they are (review #2's finding 2).
fn notch_note(s: &Spec, notches: &[Notch]) -> String {
    let u = |v: f64| show(v, s.inches);
    let names = ["bottom", "right", "top", "left"];
    let mut out: Vec<String> = Vec::new();
    for edge in 0..4u8 {
        // The bites on this edge, ordered along it: by x for the bottom and top edges, by y for
        // the sides. Each is (its extent along the edge's start, its end, its depth into the
        // panel).
        let mut bites: Vec<(f64, f64, f64)> = notches
            .iter()
            .filter(|n| n.edge == edge)
            .map(|n| match edge {
                0 | 2 => (n.x0, n.x1, n.y1 - n.y0),
                _ => (n.y0, n.y1, n.x1 - n.x0),
            })
            .collect();
        if bites.is_empty() {
            continue;
        }
        bites.sort_by(|a, b| a.0.total_cmp(&b.0));
        let corner = if edge == 0 || edge == 2 { "left" } else { "bottom" };
        for (p0, p1, depth) in bites {
            out.push(format!("{} edge: {} × {} bite, {} to {} from the {} corner", names[edge as usize], u(p1 - p0), u(depth), u(p0), u(p1), corner));
        }
    }
    out.join("; ")
}

/// A length in the form's units, without its unit.
fn trim_len(mm: f64, inches: bool) -> String {
    if inches { trim(mm / INCH, 4) } else { trim(mm, 2) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn spec(p: Value) -> Spec {
        Spec::from_form(&p).unwrap()
    }

    fn field(r: Result<Spec, PluginError>) -> String {
        match r {
            Err(PluginError::InvalidInput(f)) => f.field,
            other => panic!("{other:?}"),
        }
    }

    fn bbox(shapes: &[Shape]) -> (P, P) {
        shapes
            .iter()
            .map(Shape::bbox)
            .fold(([f64::MAX; 2], [f64::MIN; 2]), |(lo, hi), (a, b)| ([lo[0].min(a[0]), lo[1].min(a[1])], [hi[0].max(b[0]), hi[1].max(b[1])]))
    }

    #[test]
    fn the_defaults_are_the_gadgets() {
        let s = spec(json!({}));
        assert_eq!((s.iw, s.ih, s.d, s.t, s.joint, s.recv_top_bottom), (300.0, 200.0, 50.0, 18.0, Joint::TdHalf, false));
        assert!(s.slots[0].on && !s.slots[1].on && !s.slots[2].on && !s.slots[3].on && !s.slots[4].on && !s.slots[5].on);
        // Slots 4 to 6: off, acrylic, 3.2 wide, 8 deep, their setbacks spread out, and stopped.
        for (k, sb) in [(3, 22.0), (4, 39.0), (5, 46.0)] {
            let sl = &s.slots[k];
            assert!(!sl.on && sl.panel == Some(Panel::Acrylic) && !sl.through && (sl.w, sl.d, sl.sb) == (3.2, 8.0, sb), "slot {}", k + 1);
        }
        assert!(s.slots.iter().all(|sl| !sl.through), "every slot starts stopped");
        assert!(!s.toolpaths && s.model);
        // Sides receive: 200 + 2 × 18 long; the top and bottom fit between, 300.
        assert_eq!(s.lengths(), (236.0, 300.0));
    }

    #[test]
    fn half_blind_tongue_and_dado_boards() {
        let s = spec(json!({"corner_relief": false}));
        let p = plan(&s);
        assert_eq!(p.boards.iter().map(|b| b.name.as_str()).collect::<Vec<_>>(), ["Left", "Right", "Top", "Bottom"]);
        let outlines = p.shapes(Layer::Outlines);
        // Receiving boards: plain rectangles from x = origin + engagement.
        assert_eq!(outlines[0].bbox(), rect(19.0, 10.0, 236.0, 50.0).bbox());
        assert!(matches!(&outlines[0], Shape::Poly(p) if p.len() == 4));
        // Inserting boards: a tongue 9 out at each end, stopped 8 short of the front face.
        let (lo, hi) = outlines[2].bbox();
        assert_eq!((lo, hi), ([10.0, 130.0], [328.0, 180.0]));
        let Shape::Poly(pts) = &outlines[2] else { panic!() };
        assert_eq!(pts.len(), 8, "{pts:?}");
        // Grooves at the receiving boards' very ends, 6 wide, under the tongues: the rabbets thin
        // the tongues from the inside face, leaving them on the outer face.
        let dado = p.shapes(Layer::Joint(JointCut::Dado));
        assert_eq!(dado.len(), 4);
        assert_eq!(dado[0], rect(19.0, 10.0, 6.0, 42.0));
        assert_eq!(dado[1], rect(19.0 + 236.0 - 6.0, 10.0, 6.0, 42.0));
        let rabbet = p.shapes(Layer::Joint(JointCut::Rabbet));
        assert_eq!(rabbet.len(), 4);
        assert_eq!(rabbet[0], rect(10.0, 130.0, 9.0, 42.0));
        assert_eq!(JointCut::Rabbet.depth(&s), 12.0);
        // Slot 1 on every board: a stopped dado, 5 from the back, 3 wide, stopping the minimum
        // web's worth (3) short of the board's ends, the tongues included.
        assert_eq!(p.shapes(Layer::Slot(0)).len(), 4);
        assert_eq!(p.shapes(Layer::Slot(0))[3], rect(13.0, 195.0, 312.0, 3.2));
        assert_eq!(p.max, [19.0 + 300.0 + 9.0, 10.0 + 4.0 * 60.0 - 10.0]);
    }

    #[test]
    fn the_cut_list_gives_each_boards_overall_length() {
        let len = |p: Value| {
            let s = spec(p);
            let r = report(&s, &plan(&s), &[]);
            (r["cut_list"][0]["size"].as_str().unwrap().to_string(), r["cut_list"][1]["size"].as_str().unwrap().to_string())
        };
        assert_eq!(len(json!({})), ("236 × 50 × 18 mm".into(), "318 × 50 × 18 mm".into()), "the tongues included");
        assert_eq!(len(json!({"joint_type": "box"})), ("236 × 50 × 18 mm".into(), "336 × 50 × 18 mm".into()), "the fingers included");
        assert_eq!(len(json!({"joint_type": "rabbet"})), ("236 × 50 × 18 mm".into(), "324 × 50 × 18 mm".into()));
        assert_eq!(len(json!({"joint_type": "butt"})), ("236 × 50 × 18 mm".into(), "300 × 50 × 18 mm".into()));
    }

    #[test]
    fn relief_cuts_the_inside_corners_out_for_the_bit() {
        let s = spec(json!({"joint_type": "td_blind"}));
        assert!(s.relief);
        let p = plan(&s);
        let (r, at) = dogbone(1.5);
        // The tongue's two roots, on each inserting board's ends: four dogbones a board.
        let ins = p.shapes(Layer::Outlines)[2].clone();
        let Shape::Poly(pts) = &ins else { panic!() };
        assert_eq!(pts.len(), 12 - 4 + 4 * 17, "12 corners, the 4 inside ones each a half circle of 17 points");
        // The blind groove: open at the board's end (run past it by the bit's radius and a
        // quarter), its two inside corners dogboned.
        let dado = &p.shapes(Layer::Joint(JointCut::Dado))[0];
        let (lo, hi) = dado.bbox();
        assert!((lo[0] - (19.0 - 1.75)).abs() < 1e-9, "past the end: {lo:?}");
        let beyond = r - at / std::f64::consts::SQRT_2;
        // (Drawn as segments, within 0.5 % of the radius.)
        assert!((hi[0] - (25.0 + beyond)).abs() < 5e-3, "the dogbones reach past the wall: {hi:?}");
        assert!((lo[1] - (10.0 + 8.0 - beyond)).abs() < 5e-3, "and past the stop: {lo:?}");
        // The rabbet that thins the tongue has no corner between two walls: it runs past the
        // tongue's end and sides.
        let rabbet = &p.shapes(Layer::Joint(JointCut::Rabbet))[0];
        assert!(matches!(rabbet, Shape::Poly(q) if q.len() == 4));
        assert_eq!(rabbet.bbox(), ([10.0 - 1.75, 130.0 + 8.0 - 1.75], [19.0, 130.0 + 42.0 + 1.75]));
        // The panel slots are stopped dados: the minimum web of wood at each end.
        assert_eq!(p.shapes(Layer::Slot(0))[0].bbox(), ([22.0, 15.0], [252.0, 18.2]));
        assert!(p.notes.is_empty());
        // Off: the plain rectangles.
        let s = spec(json!({"joint_type": "td_blind", "corner_relief": false}));
        assert_eq!(plan(&s).shapes(Layer::Joint(JointCut::Dado))[0], rect(19.0, 18.0, 6.0, 34.0));
    }

    #[test]
    fn relief_sizes_from_the_bit_and_needs_room_between_fingers() {
        let mut s = spec(json!({"joint_type": "box", "finger_count": "5"}));
        // 5 mm fingers: room for two dogbones of a 3 mm bit (4.49 mm), not of a 4 mm one.
        assert!(s.check_bits(3.0, None).is_ok());
        assert!(matches!(s.check_bits(4.0, None), Err(PluginError::InvalidInput(f)) if f.field == "finger_count"));
        s.bit_r = 2.0;
        let p = plan(&s);
        assert!(!p.notes.is_empty(), "the corners too tight are left, and said");
        s.relief = false;
        assert!(s.check_bits(4.0, None).is_ok());
        // Divider dadoes set back from the front get dogbones at the front; through ones don't.
        let s = spec(json!({"divider_enable": true, "divider_front_setback": "5"}));
        assert!(matches!(&plan(&s).shapes(Layer::DividerDado)[0], Shape::Poly(q) if q.len() > 4));
        let s = spec(json!({"divider_enable": true}));
        assert!(matches!(&plan(&s).shapes(Layer::DividerDado)[0], Shape::Poly(q) if q.len() == 4));
    }

    #[test]
    fn box_joint_fingers_alternate() {
        let s = spec(json!({"joint_type": "box", "finger_count": "2", "corner_relief": false}));
        let p = plan(&s);
        let o = p.shapes(Layer::Outlines);
        let Shape::Poly(recv) = &o[0] else { panic!() };
        let Shape::Poly(ins) = &o[2] else { panic!() };
        // Two fingers each end on a receiving board (bands 0 and 2), out by the thickness.
        assert_eq!(recv.len(), 16);
        assert_eq!(ins.len(), 16);
        // Both boards are the length between the corners, the fingers running on to the corner.
        assert_eq!(s.lengths(), (200.0, 300.0));
        assert_eq!(o[0].bbox(), ([10.0, 10.0], [10.0 + 18.0 + 200.0 + 18.0, 60.0]));
        // The panel slot is a stopped dado: the minimum web short of the fingers' ends.
        assert_eq!(p.shapes(Layer::Slot(0))[0].bbox(), ([13.0, 15.0], [243.0, 18.2]));
        assert!(p.layers.iter().all(|(l, _)| !matches!(l, Layer::Joint(_))));
    }

    #[test]
    fn the_panel_slots_are_stopped_dados_on_every_joint() {
        // Every joint: each board's slots stop at least the minimum web short of the board's
        // ends, the tongues and fingers included, so no slot runs through to a workpiece's end.
        for (_, key, ..) in JOINTS {
            let s = spec(json!({"joint_type": key, "panel_min_web": "5", "corner_relief": false}));
            let p = plan(&s);
            for (k, board) in p.boards.iter().enumerate().take(4) {
                let (olo, ohi) = p.shapes(Layer::Outlines)[k].bbox();
                let (lo, hi) = p.shapes(Layer::Slot(0))[k].bbox();
                assert!(lo[0] >= olo[0] + 5.0 - 1e-9 && hi[0] <= ohi[0] - 5.0 + 1e-9, "{key}: {}'s slot reaches its ends", board.name);
            }
        }
        // A board too short to stop the slot at both ends: a form error on the minimum web.
        assert_eq!(field(Spec::from_form(&json!({"inner_width": "40", "inner_height": "40", "panel_min_web": "30"}))), "panel_min_web");
        assert!(Spec::from_form(&json!({"inner_width": "40", "inner_height": "40", "panel_min_web": "25"})).is_ok());
    }

    #[test]
    fn a_through_slot_runs_out_past_the_ends() {
        // The default frame, slot 1 turned through: the groove runs from past the leftmost end
        // geometry to beyond the rightmost — the tongues' tips included — by the relief's overrun
        // (the bit's radius plus a quarter), so it cuts through whatever lies in its band.
        let s = spec(json!({"slot1_through": true}));
        assert!(s.slots[0].through);
        let p = plan(&s);
        // The sides receive: plain ends, the groove 1.75 past each.
        assert_eq!(p.shapes(Layer::Slot(0))[0], rect(19.0 - 1.75, 15.0, 236.0 + 3.5, 3.2));
        // The top and bottom carry tongues 9 out at each end: the groove past their tips too.
        assert_eq!(p.shapes(Layer::Slot(0))[2], rect(19.0 - 10.75, 135.0, 300.0 + 21.5, 3.2));
        // Relief off: past the ends all the same, or the round bit would leave wood there.
        let s = spec(json!({"slot1_through": true, "corner_relief": false}));
        let p = plan(&s);
        assert_eq!(p.shapes(Layer::Slot(0))[0], rect(19.0 - 1.75, 15.0, 236.0 + 3.5, 3.2));
        assert_eq!(p.shapes(Layer::Slot(0))[2], rect(19.0 - 10.75, 135.0, 300.0 + 21.5, 3.2), "past the tongue tips");
        // The box joint's fingers, 18 out at each end: the groove through them.
        let s = spec(json!({"joint_type": "box", "finger_count": "2", "corner_relief": false, "slot1_through": true}));
        let p = plan(&s);
        assert_eq!(p.shapes(Layer::Slot(0))[2], rect(28.0 - 19.75, 135.0, 300.0 + 39.5, 3.2));
        // A stopped slot beside a through one is untouched by it.
        let s = spec(json!({"slot1_through": true, "slot2_enable": true, "corner_relief": false}));
        let p = plan(&s);
        assert_eq!(p.shapes(Layer::Slot(1))[0], rect(19.0 + 3.0, 40.0, 230.0, 6.0), "slot 2 still stopped");
    }

    #[test]
    fn the_through_slots_checks() {
        let err = |p: Value| field(Spec::from_form(&p));
        // A through slot at the material's thickness would cut the board in two: refused; just
        // under it, cut.
        assert_eq!(err(json!({"slot1_through": true, "mat_thickness": "10", "slot1_depth": "10"})), "slot1_depth");
        assert!(Spec::from_form(&json!({"slot1_through": true, "mat_thickness": "10", "slot1_depth": "9.5"})).is_ok());
        // A stopped slot of the same depth is not refused here: its end webs hold the board.
        assert!(Spec::from_form(&json!({"mat_thickness": "10", "slot1_depth": "10"})).is_ok());
        // A through slot needs no web at the board's ends: the stopped-length check passes.
        assert!(Spec::from_form(&json!({"inner_width": "40", "inner_height": "40", "panel_min_web": "30", "slot1_through": true})).is_ok());
        // The pairwise overlap check runs across all six slots.
        assert_eq!(err(json!({"slot4_enable": true, "slot5_enable": true, "slot4_setback": "45", "slot5_setback": "46"})), "slot5_setback");
        // Their default setbacks are spread clear of each other in a deep enough frame.
        assert!(Spec::from_form(&json!({"frame_depth": "80", "slot4_enable": true, "slot5_enable": true, "slot6_enable": true})).is_ok());
    }

    #[test]
    fn every_joint_lays_out() {
        for (j, key, ..) in JOINTS {
            let s = spec(json!({"joint_type": key}));
            assert_eq!(s.joint, j);
            let p = plan(&s);
            assert_eq!(p.shapes(Layer::Outlines).len(), 4, "{key}");
            let (lo, _) = bbox(p.shapes(Layer::Outlines));
            assert!(lo[0] >= 10.0 - 1e-9, "{key}: nothing left of the origin");
        }
    }

    #[test]
    fn the_gadgets_checks_are_form_errors() {
        assert_eq!(field(Spec::from_form(&json!({"inner_width": "0"}))), "inner_width");
        assert_eq!(field(Spec::from_form(&json!({"joint_depth": "18"}))), "joint_depth");
        assert_eq!(field(Spec::from_form(&json!({"blind_stop": "50"}))), "blind_stop");
        assert_eq!(field(Spec::from_form(&json!({"joint_type": "td_blind", "blind_stop": "25"}))), "blind_stop");
        assert_eq!(field(Spec::from_form(&json!({"slot1_setback": "48"}))), "slot1_setback");
        assert_eq!(field(Spec::from_form(&json!({"slot2_enable": true, "slot2_setback": "6"}))), "slot2_setback", "overlapping slots");
        assert_eq!(field(Spec::from_form(&json!({"slot2_enable": true, "slot2_setback": "9"}))), "slot2_setback", "a web thinner than 3");
        assert!(Spec::from_form(&json!({"slot2_enable": true, "slot2_setback": "11.5"})).is_ok());
        assert_eq!(field(Spec::from_form(&json!({"corner_enable": true, "joint_type": "box"}))), "corner_enable");
        assert_eq!(field(Spec::from_form(&json!({"cable_enable": true, "cable_along": "2"}))), "cable_along");
        assert_eq!(field(Spec::from_form(&json!({"mount_enable": true, "mount_type": "keyhole", "mount_slot": "9"}))), "mount_slot");
        assert_eq!(field(Spec::from_form(&json!({"back_enable": true, "back_inset": "1"}))), "back_inset");
        assert_eq!(field(Spec::from_form(&json!({"marquee_enable": true, "marquee_inset": "200"}))), "marquee_inset");
        assert_eq!(field(Spec::from_form(&json!({"labels_enable": true, "label_depth": "20"}))), "label_depth");
    }

    #[test]
    fn the_bits_checks() {
        let s = spec(json!({}));
        assert!(s.check_bits(5.0, None).is_ok());
        let f = |r: Result<(), PluginError>| match r {
            Err(PluginError::InvalidInput(f)) => f.field,
            other => panic!("{other:?}"),
        };
        assert_eq!(f(s.check_bits(10.0, None)), "joint_depth");
        assert_eq!(f(s.check_bits(6.35, None)), "tongue_thickness");
        let s = spec(json!({"rough_enable": true}));
        assert_eq!(f(s.check_bits(3.0, Some(2.0))), "rough_bit_diameter", "a roughing bit smaller than the finishing one");
        // A 3.2 mm groove with 0.3 on each wall leaves 2.6 for the roughing bit.
        assert_eq!(f(s.check_bits(2.0, Some(3.0))), "rough_bit_diameter");
        let s = spec(json!({"rough_enable": true, "finish_allowance": "1.6"}));
        assert_eq!(f(s.check_bits(2.0, Some(2.0))), "finish_allowance");
    }

    /// The run's sizes with nothing approved, then with the suggestion approved.
    fn settled(p: Value, bit: f64, rough: Option<f64>) -> ((Spec, Fixes), (Spec, Fixes)) {
        let entered = spec(p);
        let mut as_is = entered.clone();
        let f = settle_sizes(&mut as_is, bit, rough).unwrap();
        let mut approved = entered.clone();
        approved.cutting.approved = suggest(&entered, bit, rough).map(|s| s.key);
        let g = settle_sizes(&mut approved, bit, rough).unwrap();
        ((as_is, f), (approved, g))
    }

    #[test]
    fn no_entered_size_changes_unless_it_is_approved() {
        // Too narrow for the bit, too deep, too shallow for its panel, a gap too narrow to rough.
        for (p, bit, rough) in [
            (json!({}), 6.35, None),
            (json!({"slot1_depth": "17"}), 2.0, None),
            (json!({"slot1_depth": "2"}), 2.0, None),
            (json!({"rough_enable": true, "rough_profile": true, "piece_gap": "6"}), 3.0, Some(8.0)),
        ] {
            let entered = spec(p.clone());
            let ((as_is, f), (approved, g)) = settled(p.clone(), bit, rough);
            assert_eq!((&as_is.slots, as_is.gap), (&entered.slots, entered.gap), "cut as entered: {p}");
            assert!(f.applied.is_empty() && f.suggested.len() == 1, "{f:?}");
            assert!((&approved.slots, approved.gap) != (&entered.slots, entered.gap), "{p}");
            assert_eq!((&g.applied, g.suggested.len()), (&f.suggested, 0), "what was approved is what was suggested");
        }
    }

    #[test]
    fn an_approval_is_for_those_sizes_only() {
        let key = suggest(&spec(json!({"slot1_depth": "2"})), 2.0, None).unwrap().key;
        assert_eq!(key, "slot1_depth=3.2000");
        // Other sizes since, or nothing left to suggest: refused, never applied to them.
        for p in [json!({"slot1_depth": "2", "slot1_width": "5"}), json!({})] {
            let mut s = spec(p);
            s.cutting.approved = Some(key.clone());
            assert_eq!(field(settle_sizes(&mut s, 2.0, None).map(|_| s.clone())), "suggested_sizes");
        }
    }

    #[test]
    fn the_suggested_sizes() {
        let ((_, f), (s, g)) = settled(json!({}), 6.35, None);
        assert!(f.skip_slot[0] && f.skipped.len() == 1, "a groove the bit can't cut: {f:?}");
        assert!((s.slots[0].w - 6.36).abs() < 1e-9 && !g.skip_slot[0], "widened past the bit");
        let ((_, f), (s, _)) = settled(json!({"slot1_depth": "17"}), 2.0, None);
        assert_eq!((s.slots[0].d, f.kept.len()), (15.0, 1), "{f:?}");
        let ((_, f), (s, _)) = settled(json!({"slot1_depth": "2"}), 2.0, None);
        assert_eq!((s.slots[0].d, f.kept.len()), (3.2, 1), "to the panel's thickness: {f:?}");
        // A groove as wide as the bit is widened past it: a pocket needs room.
        let (_, (s, _)) = settled(json!({"slot1_width": "3"}), 3.0, None);
        assert!((s.slots[0].w - 3.01).abs() < 1e-9);
        // Inches: the grid is a thousandth.
        let (_, (s, _)) = settled(
            json!({"units": "in", "inner_width": "12", "inner_height": "16", "frame_depth": "2", "mat_thickness": "3/4", "slot1_width": "0.1", "slot1_depth": "5/16", "slot1_setback": "3/16", "joint_depth": "3/8", "tongue_thickness": "1/4", "blind_stop": "3/8", "panel_min_web": "1/8"}),
            3.175,
            None,
        );
        assert!((s.slots[0].w - 0.126 * INCH).abs() < 1e-9);
        // The gap, for the profile's roughing bit.
        let ((s, f), (t, _)) = settled(json!({"rough_enable": true, "rough_profile": true, "piece_gap": "6"}), 3.0, Some(8.0));
        assert!(f.drop_profile_rough && s.gap == 6.0 && (t.gap - 8.8).abs() < 1e-9);
        // The gap, for the finishing bit: said when it is cut as entered, and wide enough once
        // approved. As wide as the bit is wide enough.
        let ((s, f), (t, g)) = settled(json!({"piece_gap": "2.5"}), 3.0, None);
        assert!(s.gap == 2.5 && f.kept.len() == 1 && f.kept[0].contains("cuts into the next one"), "{f:?}");
        assert!((t.gap - 3.0).abs() < 1e-9 && g.kept.is_empty(), "{g:?}");
        assert_eq!(suggest(&spec(json!({"piece_gap": "3"})), 3.0, None), None);
        // The defaults need no change for the bits a run starts with.
        for bit in [3.0, 3.175] {
            assert_eq!(suggest(&spec(json!({})), bit, None), None);
        }
    }

    #[test]
    fn no_suggestion_goes_through_the_board() {
        // A panel as thick as the board, with no web asked for: deeper would cut a through slot's
        // boards in two.
        for through in [true, false] {
            let s = spec(json!({"slot1_through": through, "panel_min_web": "0", "mat_thickness": "10", "slot1_width": "12", "slot1_depth": "9"}));
            assert_eq!(suggest(&s, 3.0, None), None);
        }
    }

    #[test]
    fn a_channel_is_cut_as_entered_and_holds_no_panel() {
        // An LED strip's channel, 1/2 in wide and 3/16 in deep: shallower than it is wide.
        let p = json!({"slot2_enable": true, "slot2_material": "none", "slot2_width": "1/2 in", "slot2_depth": "3/16 in", "slot2_setback": "20 mm"});
        let s = spec(p);
        assert_eq!(suggest(&s, 3.0, None), None, "nothing to seat");
        let mut cut = s.clone();
        let f = settle_sizes(&mut cut, 3.0, None).unwrap();
        assert_eq!((cut.slots[1].w, cut.slots[1].d), (0.5 * INCH, 3.0 / 16.0 * INCH));
        assert_eq!(f, Fixes::default());
        let list = report(&s, &plan(&s), &[])["cut_list"].to_string();
        assert!(list.contains("Panel 1 (Acrylic)") && !list.contains("Panel 2"), "{list}");
    }

    #[test]
    fn every_slot_fits_the_default_frame_at_once() {
        let mut p = json!({});
        for n in 1..=6 {
            p[format!("slot{n}_enable")] = json!(true);
        }
        assert!(Spec::from_form(&p).is_ok());
    }

    #[test]
    fn the_dialog_offers_every_starter() {
        let m: Value = serde_json::from_str(include_str!("../plugin.json")).unwrap();
        let offered = &m["runtime"]["entries"][0]["input_schema"]["properties"]["starter"]["oneOf"];
        let offered: Vec<(&str, &str)> =
            offered.as_array().unwrap().iter().skip(1).map(|c| (c["const"].as_str().unwrap(), c["title"].as_str().unwrap())).collect();
        let ours: Vec<(&str, &str)> = STARTERS.iter().map(|s| (s.key, s.title)).collect();
        assert_eq!(offered, ours, "tools/manifest.py's STARTERS match src/frame.rs's");
    }

    #[test]
    fn starters_set_the_frame() {
        let s = spec(json!({"starter": "8x10-landscape", "inner_width": "12", "slot1_depth": "5 mm", "inner_height": ""}));
        assert!(s.inches);
        assert_eq!(s.slots[0].d, 5.0, "a depth that was entered is never replaced");
        assert!((s.iw - 12.0 * INCH).abs() < 1e-9 && (s.ih - 8.0 * INCH).abs() < 1e-9);
        assert!((s.t - 0.75 * INCH).abs() < 1e-9 && s.slots[1].on);
        let s = spec(json!({"starter": "square-200"}));
        assert_eq!((s.iw, s.d, s.t, s.e, s.tt, s.slots[1].on), (200.0, 40.0, 15.0, 7.0, 5.0, false));
        // Every starter makes a frame that passes the checks, as the gadget's did.
        for st in STARTERS {
            let mut p = json!({"starter": st.key});
            assert!(Spec::from_form(&p).is_ok(), "{}", st.key);
            // All six slots at once, in the frames deep enough for them.
            for n in 1..=6 {
                p[format!("slot{n}_enable")] = json!(true);
            }
            assert_eq!(Spec::from_form(&p).is_ok(), st.depth >= if st.inches { 2.5 } else { 50.0 }, "{}", st.key);
        }
    }

    #[test]
    fn add_ons_draw_where_the_gadget_does() {
        let s = spec(json!({
            "cable_enable": true, "cable_board": "inserting", "cable_which": "second",
            "mount_enable": true, "mount_type": "keyhole", "back_enable": true, "back_fastener": "screws", "back_per_side": "3",
            "divider_enable": true, "divider_count": "2", "corner_enable": true, "marquee_enable": true, "labels_enable": true,
            "sheet_enable": true,
        }));
        let p = plan(&s);
        // The cable hole: the fourth board (Bottom), 30 along, 25 up.
        assert_eq!(p.shapes(Layer::Cable), [Shape::Circle { c: [19.0 + 30.0, 10.0 + 180.0 + 25.0], r: 4.0 }]);
        assert_eq!(p.shapes(Layer::Mount).len(), 2);
        // 3 a side: 6 along the top and bottom, 2 up the sides.
        assert_eq!(p.shapes(Layer::BackHoles).len(), 8);
        // A shelf seats in the sides (receiving here): two dadoes on each.
        assert_eq!(p.shapes(Layer::DividerDado).len(), 4);
        assert_eq!(p.shapes(Layer::Marquee).len(), 16);
        assert!(matches!(p.shapes(Layer::Outlines)[0], Shape::Path { .. }), "rounded corners on the receiving boards");
        assert_eq!(p.boards.len(), 4 + 1 + 2 + 1, "the marquee face is a board");
        assert_eq!(p.boards.last().unwrap().name, "Marquee Face");
        // The bulb holes lie on the face board.
        let (flo, fhi) = p.shapes(Layer::Outlines).last().unwrap().bbox();
        let (hlo, hhi) = bbox(p.shapes(Layer::Marquee));
        assert!(hlo[0] > flo[0] && hlo[1] > flo[1] && hhi[0] < fhi[0] && hhi[1] < fhi[1]);
        assert!(!p.shapes(Layer::Labels).is_empty());
        let r = report(&s, &p, &[]);
        assert_eq!(r["cut_list"].as_array().unwrap().len(), 2 + 1 + 1 + 1 + 1);
        assert_eq!(r["sheet"]["fits"], true);
    }
}
