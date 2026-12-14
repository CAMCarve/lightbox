//! The 3D model. The boards as cut: the outlines extruded down the material's thickness from its
//! top (Z 0), each pocket cut to its depth, the labels grooved as wide as the bit. Then the
//! assembled frame beside the layout: a copy of each of the four boards turned into its place, and
//! the panels seated in their slots, so a run shows whether the corners close
//! (`inspect.interference` on it says where they don't). Nothing here calls SolidCraft: `steps`
//! lists the commands.
//!
//! Assembled, the opening lies in XY with the back face on Z 0 and the front (lit) face up.

use crate::frame::{Layer, Plan, Spec};
use serde_json::{Value, json};

/// Every model feature's name starts with this, so a re-run removes it with the sketches.
pub const FEATURE: &str = "LF_Model";

/// The boards' bodies: "LF Left"…, "LF Back Panel", "LF Shelf 1"…
pub fn body_names(plan: &Plan) -> Vec<String> {
    plan.boards.iter().map(|b| format!("LF {}", b.name)).collect()
}

/// The assembled copies of the frame boards, and the panels.
pub fn assembled_names(s: &Spec, plan: &Plan) -> Vec<String> {
    let mut v: Vec<String> = plan.boards.iter().filter(|b| b.frame.is_some()).map(|b| format!("LF Assembled {}", b.name)).collect();
    v.extend(s.slots.iter().enumerate().filter(|(_, sl)| sl.on).map(|(i, sl)| format!("LF Panel {} ({})", i + 1, sl.material())));
    v
}

/// How deep each pocket sketch is cut; None: not cut into the boards.
fn depth(s: &Spec, layer: Layer) -> Option<f64> {
    Some(match layer {
        Layer::Outlines | Layer::Labels => return None,
        Layer::Marquee => s.t,
        Layer::Slot(i) => s.slots[i].d,
        Layer::Joint(c) => c.depth(s),
        Layer::Led => s.led.as_ref()?.d,
        Layer::Cable => s.t,
        Layer::Mount => s.mount.as_ref().map(|m| if m.keyhole { m.depth } else { s.t })?,
        Layer::BackHoles => s.back.as_ref().map(|b| if b.magnets { b.magnet_depth } else { s.t })?,
        Layer::DividerDado => s.divider.as_ref()?.dado_depth,
    })
}

/// Panels sit this far off each groove's floor and walls.
const CLEAR: f64 = 0.5;
const SIDE_CLEAR: f64 = 0.1;

type M = [[f64; 4]; 3];

/// Board `i`'s place in the assembled frame: the rotation that takes it from the sheet (along X,
/// its depth up Y, its inside face on top) into the frame, and where its base corner goes. On the
/// sheet a point is (u along, v up its depth, w down its thickness, 0 to -t).
fn placement(s: &Spec, i: usize, l: f64) -> ([[f64; 3]; 3], [f64; 3]) {
    let (t, iw, ih) = (s.t, s.iw, s.ih);
    // Where a board's body starts along its side: centred in the side's outside span, so a board
    // the full span starts at the corner and one that fits between starts the thickness in.
    let (sx, sy) = (iw + 2.0 * t, ih + 2.0 * t);
    let (fx, fy) = ((sx - l) / 2.0, (sy - l) / 2.0);
    // Each board's inside face faces the opening; its depth runs up Z.
    let top = [[1.0, 0.0, 0.0], [0.0, 0.0, -1.0], [0.0, 1.0, 0.0]]; // X = u, Y = c - w
    let bottom = [[-1.0, 0.0, 0.0], [0.0, 0.0, 1.0], [0.0, 1.0, 0.0]]; // X = c - u, Y = c + w
    let left = [[0.0, 0.0, 1.0], [1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]; // X = c + w, Y = u
    let right = [[0.0, 0.0, -1.0], [-1.0, 0.0, 0.0], [0.0, 1.0, 0.0]]; // X = c - w, Y = c - u
    match (s.recv_top_bottom, i) {
        (true, 0) => (top, [fx, t + ih, 0.0]),
        (true, 1) => (bottom, [fx + l, t, 0.0]),
        (true, 2) => (left, [t, fy, 0.0]),
        (true, _) => (right, [iw + t, fy + l, 0.0]),
        (false, 0) => (left, [t, fy, 0.0]),
        (false, 1) => (right, [iw + t, fy + l, 0.0]),
        (false, 2) => (top, [fx, t + ih, 0.0]),
        (false, _) => (bottom, [fx + l, t, 0.0]),
    }
}

/// The rigid move (3 × 4, row-major) that takes board `i`, at `base` on the sheet, to its place
/// in the frame assembled at `at`.
pub fn assembly_matrix(s: &Spec, i: usize, l: f64, base: [f64; 2], at: [f64; 3]) -> M {
    let (r, c) = placement(s, i, l);
    let mut m = [[0.0; 4]; 3];
    for row in 0..3 {
        m[row][..3].copy_from_slice(&r[row]);
        m[row][3] = c[row] + at[row] - (r[row][0] * base[0] + r[row][1] * base[1]);
    }
    m
}

/// Where the assembled frame goes: right of the layout, at the origin's Y.
pub fn assembly_origin(s: &Spec, plan: &Plan) -> [f64; 3] {
    [plan.max[0] + (2.0 * s.gap).max(50.0), s.oy, 0.0]
}

/// The model's commands, in order. `bit`: the finishing bit's diameter, the labels' groove width.
pub fn steps(s: &Spec, plan: &Plan, bit: f64) -> Vec<(String, Value)> {
    let bodies = body_names(plan);
    let name = |what: &str| format!("{FEATURE} {what}");
    let mut v: Vec<(String, Value)> = vec![(
        "solid.extrude".into(),
        json!({ "name": name("Boards"), "sketch": Layer::Outlines.sketch(), "distance": s.t, "direction": "negative", "operation": "new_body", "body_names": bodies }),
    )];
    for (layer, _) in &plan.layers {
        let Some(d) = depth(s, *layer) else { continue };
        let what = layer.sketch().trim_start_matches("LF_").to_string();
        v.push((
            "solid.extrude".into(),
            json!({ "name": name(&what), "sketch": layer.sketch(), "distance": d, "direction": "negative", "operation": "cut", "participants": bodies }),
        ));
    }
    if let Some((_, d)) = s.labels
        && bit > 0.0
    {
        v.push((
            "solid.extrude".into(),
            json!({ "name": name("PartLabels"), "sketch": Layer::Labels.sketch(), "thin": true, "side": "center", "thickness": bit, "distance": d, "direction": "negative", "operation": "cut", "participants": bodies }),
        ));
    }
    if s.assembled {
        let at = assembly_origin(s, plan);
        for b in plan.boards.iter() {
            let Some(i) = b.frame else { continue };
            v.push((
                "solid.move".into(),
                json!({ "name": name(&format!("Assembled {}", b.name)), "bodies": [format!("LF {}", b.name)], "copy": true, "matrix": assembly_matrix(s, i, b.l, b.base, at), "body_name": format!("LF Assembled {}", b.name) }),
            ));
        }
        // Each panel in its groove all round: the opening plus the groove's depth each side.
        for (k, sl) in s.slots.iter().enumerate().filter(|(_, sl)| sl.on && sl.w > 2.0 * SIDE_CLEAR) {
            let reach = sl.d - CLEAR;
            v.push((
                "solid.box".into(),
                json!({
                    "name": name(&format!("Panel {}", k + 1)),
                    "corner": [at[0] + s.t - reach, at[1] + s.t - reach, at[2] + sl.sb + SIDE_CLEAR],
                    "length": s.iw + 2.0 * reach, "width": s.ih + 2.0 * reach, "height": sl.w - 2.0 * SIDE_CLEAR,
                    "operation": "new_body", "body_name": format!("LF Panel {} ({})", k + 1, sl.material()),
                }),
            ));
        }
    }
    v
}

/// The most host calls the model can make: the boards, every pocket sketch, the labels, four
/// boards assembled and three panels.
pub const MAX_CALLS: usize = 1 + 11 + 1 + 4 + 3;

#[cfg(test)]
mod tests {
    use super::*;
    use crate::frame::plan;

    fn spec(p: Value) -> Spec {
        Spec::from_form(&p).unwrap()
    }

    fn apply(m: &M, p: [f64; 3]) -> [f64; 3] {
        let mut out = [0.0; 3];
        for r in 0..3 {
            out[r] = m[r][0] * p[0] + m[r][1] * p[1] + m[r][2] * p[2] + m[r][3];
        }
        out
    }

    fn det(m: &M) -> f64 {
        m[0][0] * (m[1][1] * m[2][2] - m[1][2] * m[2][1]) - m[0][1] * (m[1][0] * m[2][2] - m[1][2] * m[2][0])
            + m[0][2] * (m[1][0] * m[2][1] - m[1][1] * m[2][0])
    }

    #[test]
    fn the_defaults_model_the_boards_and_the_frame() {
        let s = spec(json!({}));
        let p = plan(&s);
        let st = steps(&s, &p, 3.0);
        let names: Vec<&str> = st.iter().map(|(_, v)| v["name"].as_str().unwrap().trim_start_matches("LF_Model ")).collect();
        assert_eq!(
            names,
            ["Boards", "Slot1", "JointDado", "JointRabbet", "Assembled Left", "Assembled Right", "Assembled Top", "Assembled Bottom", "Panel 1"]
        );
        assert!(st.len() <= MAX_CALLS);
        assert_eq!(st[0].1["body_names"], json!(["LF Left", "LF Right", "LF Top", "LF Bottom"]));
    }

    #[test]
    fn boards_turn_into_place_without_mirroring() {
        for recv_tb in [false, true] {
            let s = spec(json!({"dado_side": if recv_tb { "top_bottom" } else { "sides" }, "joint_type": "butt"}));
            let p = plan(&s);
            let at = [0.0; 3];
            let (t, iw, ih) = (s.t, s.iw, s.ih);
            for b in &p.boards {
                let i = b.frame.unwrap();
                let m = assembly_matrix(&s, i, b.l, b.base, at);
                assert!((det(&m) - 1.0).abs() < 1e-12, "a turn, not a mirror");
                // The board's far corners on the sheet: its base corner on the outside face, and its
                // other end's front corner on the inside face.
                let a = apply(&m, [b.base[0], b.base[1], -t]);
                let z = apply(&m, [b.base[0] + b.l, b.base[1] + s.d, 0.0]);
                let lo = [a[0].min(z[0]), a[1].min(z[1]), a[2].min(z[2])];
                let hi = [a[0].max(z[0]), a[1].max(z[1]), a[2].max(z[2])];
                // Each board's box in the frame, (2t + iw) × (2t + ih) outside, d deep.
                let want = match (b.name.as_str(), recv_tb) {
                    ("Top", true) => ([0.0, t + ih, 0.0], [iw + 2.0 * t, ih + 2.0 * t, s.d]),
                    ("Bottom", true) => ([0.0, 0.0, 0.0], [iw + 2.0 * t, t, s.d]),
                    ("Left", true) => ([0.0, t, 0.0], [t, t + ih, s.d]),
                    ("Right", true) => ([iw + t, t, 0.0], [iw + 2.0 * t, t + ih, s.d]),
                    ("Left", false) => ([0.0, 0.0, 0.0], [t, ih + 2.0 * t, s.d]),
                    ("Right", false) => ([iw + t, 0.0, 0.0], [iw + 2.0 * t, ih + 2.0 * t, s.d]),
                    ("Top", false) => ([t, t + ih, 0.0], [t + iw, ih + 2.0 * t, s.d]),
                    (_, false) => ([t, 0.0, 0.0], [t + iw, t, s.d]),
                    _ => unreachable!(),
                };
                for k in 0..3 {
                    assert!((lo[k] - want.0[k]).abs() < 1e-9 && (hi[k] - want.1[k]).abs() < 1e-9, "{} ({recv_tb}): {lo:?} {hi:?}", b.name);
                }
                // Its inside face (the sheet's top) faces the opening's middle.
                let face = apply(&m, [b.base[0] + b.l / 2.0, b.base[1], 0.0]);
                let back = apply(&m, [b.base[0] + b.l / 2.0, b.base[1], -t]);
                let mid = [t + iw / 2.0, t + ih / 2.0];
                let dist = |q: [f64; 3]| (q[0] - mid[0]).hypot(q[1] - mid[1]);
                assert!(dist(face) < dist(back), "{}", b.name);
            }
        }
    }

    #[test]
    fn add_on_pockets_are_cut_to_their_depths() {
        let s = spec(
            json!({"cable_enable": true, "back_enable": true, "back_fastener": "magnets", "labels_enable": true, "marquee_enable": true, "model_assembled": false}),
        );
        let p = plan(&s);
        let st = steps(&s, &p, 3.0);
        let by = |n: &str| st.iter().find(|(_, v)| v["name"] == format!("LF_Model {n}")).map(|(_, v)| v.clone());
        assert_eq!(by("CableHole").unwrap()["distance"], 18.0);
        assert_eq!(by("BackFasteners").unwrap()["distance"], 5.0);
        assert_eq!(by("PartLabels").unwrap()["thickness"], 3.0);
        assert_eq!(by("MarqueeBulbs").unwrap()["distance"], 18.0, "through the marquee face");
        assert_eq!(st[0].1["body_names"], json!(["LF Left", "LF Right", "LF Top", "LF Bottom", "LF Back Panel", "LF Marquee Face"]));
    }
}
