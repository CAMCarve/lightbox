//! The 3D model. The boards as cut: the outlines extruded down the material's thickness from its
//! top (Z 0), each pocket cut to its depth, the labels grooved as wide as the bit. Then the
//! assembled frame beside the layout: a copy of each of the four boards turned into its place, and
//! the panels seated in their slots, so a run shows whether the corners close
//! (`inspect.interference` on it says where they don't). Nothing here calls SolidCraft: `steps`
//! lists the commands.
//!
//! Assembled, the opening lies in XY with the back face on Z 0 and the front (lit) face up.

use crate::frame::{self, Layer, Notch, Plan, Spec};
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
    v.extend(s.slots.iter().enumerate().filter(|(_, sl)| sl.holds_panel()).map(|(i, sl)| format!("LF Panel {} ({})", i + 1, sl.material())));
    v
}

/// How deep each pocket sketch is cut; None: not cut into the boards.
fn depth(s: &Spec, layer: Layer) -> Option<f64> {
    Some(match layer {
        Layer::Outlines | Layer::Labels => return None,
        Layer::Marquee => s.t,
        Layer::Slot(i) => s.slots[i].d,
        Layer::Joint(c) => c.depth(s),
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
    [plan.max[0] + (2.0 * s.gap).max(50.0), s.job_corner.1 + s.oy, 0.0]
}

/// The panels' corner bites, per slot (review #2's finding 2): where a stopped slot's ends
/// leave wood that a full-size panel's corners reach into, each bite a rectangle in the panel's
/// own coordinates from its lower-left corner, mm. Empty where the panel's corners clear: a
/// stopped slot's wood only reaches a panel where the board's own end or a joint's tongue stops
/// the slot short of it — and a tongue thinned to the outer face, as the td and mortise-tenon
/// joints leave it, stays far short of a panel seated at its setback. The model draws the panel
/// with its bites, and the cut list says where they are.
pub fn panel_notches(s: &Spec) -> Vec<Vec<Notch>> {
    const EPS: f64 = 1e-6;
    let (t, d) = (s.t, s.d);
    let (l_recv, l_ins) = s.lengths();
    let mut out: Vec<Vec<Notch>> = s.slots.iter().map(|_| Vec::new()).collect();
    for i in 0..4 {
        let receiving = i < 2;
        let l = if receiving { l_recv } else { l_ins };
        let (r, place) = placement(s, i, l);
        let (lb, lp) = frame::end(s, l, receiving, true);
        let (rb, rp) = frame::end(s, l, receiving, false);
        // The panel edge the board lies against: a bite opens on it, the board's own end being
        // what bites the panel where the board meets it, a corner bite included.
        let face = match (s.recv_top_bottom, i) {
            (false, 0) | (true, 2) => 3,
            (false, 1) | (true, 3) => 1,
            (false, 2) | (true, 0) => 2,
            _ => 0,
        };
        // The slot's stopped ends, left as the plan leaves them.
        let from = lb.iter().map(|b| b.x).fold(0.0, f64::min) + s.min_web;
        let to = rb.iter().map(|b| b.x).fold(l, f64::max) - s.min_web;
        // The wood past the slot's ends: the boards' end slabs and the protruding tongues' and
        // fingers' bands, the joint's pockets cut out of them. What's left is exactly the wood a
        // panel's corners can reach: everywhere else the panel sits inside the slot's width and
        // depth, in the slot's air.
        let mut boxes = Vec::new();
        if from > EPS {
            boxes.push([0.0, from, 0.0, d, -t, 0.0]);
        }
        if to < l - EPS {
            boxes.push([to, l, 0.0, d, -t, 0.0]);
        }
        for (bands, left) in [(&lb, true), (&rb, false)] {
            for b in bands.iter().filter(|b| if left { b.x < -EPS } else { b.x > l + EPS }) {
                let (u0, u1) = if left { (b.x, from.min(0.0)) } else { (to.max(l), b.x) };
                if u1 - u0 > EPS {
                    boxes.push([u0, u1, b.y0, b.y1, -t, 0.0]);
                }
            }
        }
        let pockets: Vec<(f64, f64, f64, f64, f64)> = lp.iter().chain(rp.iter()).map(|p| (p.x, p.x + p.w, p.y, p.y + p.h, p.cut.depth(s))).collect();
        let boxes = clear_pockets(&boxes, &pockets);
        // A through slot's groove runs out past the board's ends: open ends, no wood left at them
        // for a panel's corners to bite — its panel needs none.
        for (k, sl) in s.slots.iter().enumerate().filter(|(_, sl)| sl.holds_panel() && !sl.through) {
            let reach = sl.d - CLEAR;
            // The panel in the frame's own coordinates: the opening plus the reach each side.
            let (px, py) = (t - reach, t - reach);
            let (pw, ph) = (s.iw + 2.0 * reach, s.ih + 2.0 * reach);
            let mut bites: Vec<(u8, f64, f64, f64)> = Vec::new();
            for wb in boxes.iter().map(|b| to_world(&r, &place, b)) {
                let (x0, x1) = (wb[0].max(px), wb[1].min(px + pw));
                let (y0, y1) = (wb[2].max(py), wb[3].min(py + ph));
                let (z0, z1) = (wb[4].max(sl.sb + SIDE_CLEAR), wb[5].min(sl.sb + sl.w - SIDE_CLEAR));
                if x1 - x0 <= EPS || y1 - y0 <= EPS || z1 - z0 <= EPS {
                    continue;
                }
                // The bite in the panel's own coordinates, opening on the board's own edge: it
                // always reaches that edge, where the board's end is; a corner bite reaches the
                // neighbouring edges too, and is still the board's own edge's.
                let (lx0, ly0, lx1, ly1) = (x0 - px, y0 - py, x1 - px, y1 - py);
                let (a0, a1, depth) = match face {
                    0 => (lx0, lx1, ly1),
                    1 => (ly0, ly1, pw - lx0),
                    2 => (lx0, lx1, ph - ly0),
                    _ => (ly0, ly1, lx1),
                };
                bites.push((face, a0, a1, depth));
            }
            // The bites on one edge, merged where they overlap — the outline walks each edge
            // once, around bites that do not overlap.
            bites.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
            let mut merged: Vec<(u8, f64, f64, f64)> = Vec::new();
            for bite in bites {
                match merged.last_mut() {
                    Some(last) if last.0 == bite.0 && bite.1 <= last.2 + EPS => {
                        last.2 = last.2.max(bite.2);
                        last.3 = last.3.max(bite.3);
                    }
                    _ => merged.push(bite),
                }
            }
            out[k].extend(merged.iter().map(|&(edge, a0, a1, depth)| match edge {
                0 => Notch { x0: a0, y0: 0.0, x1: a1, y1: depth, edge },
                1 => Notch { x0: pw - depth, y0: a0, x1: pw, y1: a1, edge },
                2 => Notch { x0: a0, y0: ph - depth, x1: a1, y1: ph, edge },
                _ => Notch { x0: 0.0, y0: a0, x1: depth, y1: a1, edge },
            }));
        }
    }
    out
}

/// A board-local box — its u, v and c extents, in order — in the frame's coordinates, through a
/// board's placement: the placement turns the axes, so each world axis takes one of the box's
/// extents, forwards or backwards.
fn to_world(r: &[[f64; 3]; 3], place: &[f64; 3], b: &[f64; 6]) -> [f64; 6] {
    let loc = [(b[0], b[1]), (b[2], b[3]), (b[4], b[5])];
    let mut out = [0.0; 6];
    for a in 0..3 {
        let mut lo = place[a];
        let mut hi = place[a];
        for j in 0..3 {
            let k = r[a][j];
            if k > 0.0 {
                lo += loc[j].0 * k;
                hi += loc[j].1 * k;
            } else if k < 0.0 {
                lo += loc[j].1 * k;
                hi += loc[j].0 * k;
            }
        }
        out[2 * a] = lo;
        out[2 * a + 1] = hi;
    }
    out
}

/// The wood's boxes with the joint's pockets cut out of them. A pocket is a rectangle over the
/// board's u-v, cut from the inside face (c 0) down to its depth: it takes the top slab off the
/// wood under its rectangle — a tongue thinned by its rabbet, a dado's or rabbet's floor — and
/// leaves the wood beside its rectangle whole.
fn clear_pockets(boxes: &[[f64; 6]], pockets: &[(f64, f64, f64, f64, f64)]) -> Vec<[f64; 6]> {
    const EPS: f64 = 1e-9;
    let mut out = Vec::new();
    for b in boxes {
        let mut cur = vec![*b];
        for &(pu0, pu1, pv0, pv1, depth) in pockets {
            let mut next = Vec::new();
            for c in cur {
                let (u0, u1, v0, v1, c0, c1) = (c[0], c[1], c[2], c[3], c[4], c[5]);
                if u1 <= pu0 + EPS || u0 >= pu1 - EPS || v1 <= pv0 + EPS || v0 >= pv1 - EPS || c1 <= -depth + EPS {
                    next.push(c);
                    continue;
                }
                // Under the pocket's floor: the whole u-v, up to the floor.
                if c0 < -depth - EPS {
                    next.push([u0, u1, v0, v1, c0, -depth]);
                }
                // Over the floor: the u-v minus the pocket's rectangle, from the floor up.
                let floor = c0.max(-depth);
                if u0 < pu0 - EPS {
                    next.push([u0, pu0.min(u1), v0, v1, floor, c1]);
                }
                if pu1 + EPS < u1 {
                    next.push([pu1.max(u0), u1, v0, v1, floor, c1]);
                }
                let (mu0, mu1) = (u0.max(pu0), u1.min(pu1));
                if mu1 - mu0 > EPS {
                    if v0 < pv0 - EPS {
                        next.push([mu0, mu1, v0, pv0.min(v1), floor, c1]);
                    }
                    if pv1 + EPS < v1 {
                        next.push([mu0, mu1, pv1.max(v0), v1, floor, c1]);
                    }
                }
            }
            cur = next;
        }
        out.extend(cur);
    }
    out
}

/// The panel's outline with its corner bites: the panel's rectangle, walked counter-clockwise
/// from its lower-left corner at (`px`, `py`), each bite a detour around it. A bite may reach a
/// corner of the panel — a stopped slot's end right at a board's end bites the panel's very
/// corner: the walk then starts or ends past the bite, on its inner side.
fn panel_outline(px: f64, py: f64, pw: f64, ph: f64, notches: &[Notch]) -> Vec<[f64; 2]> {
    const EPS: f64 = 1e-6;
    // The bites on each edge as (start along the edge, end, depth into the panel), sorted and
    // merged where they overlap — panel coordinates, from the panel's lower-left corner.
    let mut edges: [Vec<(f64, f64, f64)>; 4] = Default::default();
    for n in notches {
        let bite = match n.edge {
            0 => (n.x0, n.x1, n.y1 - n.y0),
            1 => (n.y0, n.y1, pw - n.x0),
            2 => (n.x0, n.x1, ph - n.y0),
            _ => (n.y0, n.y1, n.x1 - n.x0),
        };
        edges[n.edge as usize].push(bite);
    }
    for e in edges.iter_mut() {
        e.sort_by(|a, b| a.0.total_cmp(&b.0));
        let mut merged: Vec<(f64, f64, f64)> = Vec::new();
        for (a0, a1, depth) in e.drain(..) {
            match merged.last_mut() {
                Some(last) if a0 <= last.1 + EPS => {
                    last.1 = last.1.max(a1);
                    last.2 = last.2.max(depth);
                }
                _ => merged.push((a0, a1, depth)),
            }
        }
        *e = merged;
    }
    let (bottom, right, top, left) = (&edges[0], &edges[1], &edges[2], &edges[3]);
    // A corner is bitten away when a bite on either of its edges reaches it, and the walk then
    // turns through the bite instead of the corner. A bite reaches an edge's start when its
    // first one starts at it, and its end when its last one ends past it.
    let starts = |e: &[(f64, f64, f64)]| e.first().is_some_and(|b| b.0 <= EPS);
    let ends = |e: &[(f64, f64, f64)], span: f64| e.last().is_some_and(|b| b.1 >= span - EPS);
    let br = ends(bottom, pw) || starts(right);
    let tr = ends(right, ph) || ends(top, pw);
    let tl = ends(left, ph) || starts(top);
    // Where the walk sets off: on a bite's inner side at a bitten lower-left corner, else at it.
    let mut pts: Vec<[f64; 2]> = vec![if let Some(b) = bottom.first().filter(|b| b.0 <= EPS) {
        [px, py + b.2]
    } else if let Some(b) = left.first().filter(|b| b.0 <= EPS) {
        [px + b.2, py]
    } else {
        [px, py]
    }];
    // The bottom edge, left to right: each bite a detour up over it.
    for &(x0, x1, dy) in bottom {
        if x0 <= EPS {
            pts.push([px + x1, py + dy]);
            pts.push([px + x1, py]);
        } else if x1 >= pw - EPS {
            pts.push([px + x0, py]);
            pts.push([px + x0, py + dy]);
            pts.push([px + pw, py + dy]);
        } else {
            pts.push([px + x0, py]);
            pts.push([px + x0, py + dy]);
            pts.push([px + x1, py + dy]);
            pts.push([px + x1, py]);
        }
    }
    if !br {
        pts.push([px + pw, py]);
    }
    // The right edge, bottom to top.
    for &(y0, y1, dx) in right {
        if y0 <= EPS {
            pts.push([px + pw - dx, py]);
            pts.push([px + pw - dx, py + y1]);
            pts.push([px + pw, py + y1]);
        } else if y1 >= ph - EPS {
            pts.push([px + pw, py + y0]);
            pts.push([px + pw - dx, py + y0]);
            pts.push([px + pw - dx, py + ph]);
        } else {
            pts.push([px + pw, py + y0]);
            pts.push([px + pw - dx, py + y0]);
            pts.push([px + pw - dx, py + y1]);
            pts.push([px + pw, py + y1]);
        }
    }
    if !tr {
        pts.push([px + pw, py + ph]);
    }
    // The top edge, right to left: the walk meets the bites in reverse order.
    for &(x0, x1, dy) in top.iter().rev() {
        if x1 >= pw - EPS {
            pts.push([px + pw, py + ph - dy]);
            pts.push([px + x0, py + ph - dy]);
            pts.push([px + x0, py + ph]);
        } else if x0 <= EPS {
            pts.push([px + x1, py + ph]);
            pts.push([px + x1, py + ph - dy]);
            pts.push([px, py + ph - dy]);
        } else {
            pts.push([px + x1, py + ph]);
            pts.push([px + x1, py + ph - dy]);
            pts.push([px + x0, py + ph - dy]);
            pts.push([px + x0, py + ph]);
        }
    }
    if !tl {
        pts.push([px, py + ph]);
    }
    // The left edge, top to bottom, back to where the walk started.
    for &(y0, y1, dx) in left.iter().rev() {
        if y1 >= ph - EPS {
            pts.push([px + dx, py + ph]);
            pts.push([px + dx, py + y0]);
            pts.push([px, py + y0]);
        } else if y0 <= EPS {
            pts.push([px, py + y1]);
            pts.push([px + dx, py + y1]);
            pts.push([px + dx, py]);
        } else {
            pts.push([px, py + y1]);
            pts.push([px + dx, py + y1]);
            pts.push([px + dx, py + y0]);
            pts.push([px, py + y0]);
        }
    }
    pts
}

/// The model's commands, in order. `bit`: the finishing bit's diameter, the labels' groove width;
/// `notches`: the panels' corner bites, per slot, as [`panel_notches`] computes them.
pub fn steps(s: &Spec, plan: &Plan, bit: f64, notches: &[Vec<Notch>]) -> Vec<(String, Value)> {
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
        // Each panel in its groove all round: the opening plus the groove's depth each side. A
        // panel whose corners are bitten clear of the slots' stopped ends is the sketched outline
        // extruded; one without bites stays the plain box (review #2's finding 2).
        for (k, sl) in s.slots.iter().enumerate().filter(|(_, sl)| sl.holds_panel() && sl.w > 2.0 * SIDE_CLEAR) {
            let reach = sl.d - CLEAR;
            let (px, py, pz) = (at[0] + s.t - reach, at[1] + s.t - reach, at[2] + sl.sb + SIDE_CLEAR);
            let (pw, ph, h) = (s.iw + 2.0 * reach, s.ih + 2.0 * reach, sl.w - 2.0 * SIDE_CLEAR);
            let body = format!("LF Panel {} ({})", k + 1, sl.material());
            let bites: &[Notch] = notches.get(k).map_or(&[][..], |v| v.as_slice());
            if bites.is_empty() {
                v.push((
                    "solid.box".into(),
                    json!({
                        "name": name(&format!("Panel {}", k + 1)),
                        "corner": [px, py, pz],
                        "length": pw, "width": ph, "height": h,
                        "operation": "new_body", "body_name": body,
                    }),
                ));
            } else {
                let sk = format!("{FEATURE} Panel {} Sketch", k + 1);
                v.push(("sketch.create".into(), json!({ "plane": "XY", "offset": pz, "name": sk })));
                v.push(("sketch.line".into(), json!({ "points": panel_outline(px, py, pw, ph, bites), "closed": true })));
                v.push(("sketch.finish".into(), json!({})));
                v.push((
                    "solid.extrude".into(),
                    json!({
                        "name": name(&format!("Panel {}", k + 1)),
                        "sketch": sk, "distance": h, "direction": "positive",
                        "operation": "new_body", "body_name": body,
                    }),
                ));
            }
        }
    }
    v
}

/// The most host calls the model can make: the boards, every pocket sketch, the labels, four
/// boards assembled and six panels — a bitten panel a sketch and an extrude, four calls.
pub const MAX_CALLS: usize = 1 + 13 + 1 + 4 + 6 * 4;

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
        let st = steps(&s, &p, 3.0, &panel_notches(&s));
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
        let st = steps(&s, &p, 3.0, &panel_notches(&s));
        let by = |n: &str| st.iter().find(|(_, v)| v["name"] == format!("LF_Model {n}")).map(|(_, v)| v.clone());
        assert_eq!(by("CableHole").unwrap()["distance"], 18.0);
        assert_eq!(by("BackFasteners").unwrap()["distance"], 5.0);
        assert_eq!(by("PartLabels").unwrap()["thickness"], 3.0);
        assert_eq!(by("MarqueeBulbs").unwrap()["distance"], 18.0, "through the marquee face");
        assert_eq!(st[0].1["body_names"], json!(["LF Left", "LF Right", "LF Top", "LF Bottom", "LF Back Panel", "LF Marquee Face"]));
    }

    /// The polygon's signed area, by the shoelace: positive for a counter-clockwise walk.
    fn area(pts: &[[f64; 2]]) -> f64 {
        let mut a = 0.0;
        for i in 0..pts.len() {
            let (x0, y0) = (pts[i][0], pts[i][1]);
            let q = pts[(i + 1) % pts.len()];
            let (x1, y1) = (q[0], q[1]);
            a += x0 * y1 - x1 * y0;
        }
        a / 2.0
    }

    #[test]
    fn the_default_panels_carry_no_bites() {
        // The default frame's stopped slots leave their web outside the panels' corners: the
        // tongues, thinned to the outer face, stay short of a panel seated at its setback.
        for (k, ns) in panel_notches(&spec(json!({}))).iter().enumerate() {
            assert!(ns.is_empty(), "slot {k}: {ns:?}");
        }
    }

    #[test]
    fn a_butt_joints_bites_are_the_boards_ends_beyond_the_stopped_slots() {
        // The top and bottom boards stop 3 mm (the minimum web) short of the slots' ends; their
        // end webs bite the panel's top and bottom edges, the reach (7.5) deep.
        let ns = panel_notches(&spec(json!({"joint_type": "butt"})));
        let mut got: Vec<(u8, f64, f64, f64, f64)> = ns[0].iter().map(|n| (n.edge, n.x0, n.y0, n.x1, n.y1)).collect();
        got.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        assert_eq!(got, [(0, 7.5, 0.0, 10.5, 7.5), (0, 304.5, 0.0, 307.5, 7.5), (2, 7.5, 207.5, 10.5, 215.0), (2, 304.5, 207.5, 307.5, 215.0),]);
        assert_eq!(ns[0].len(), 4, "the panel bitten at all four ends");
        assert!(ns[1..].iter().all(|v| v.is_empty()), "a slot that is off has no panel: {ns:?}");
    }

    #[test]
    fn a_through_slots_panel_needs_no_bites() {
        // The through slot's groove runs out past the board's ends: no wood is left at them for
        // the panel's corners to bite, where the same joint's stopped slot is bitten at all four.
        let ns = panel_notches(&spec(json!({"joint_type": "butt", "slot1_through": true})));
        assert!(ns.iter().all(|v| v.is_empty()), "{ns:?}");
        // The stopped slot beside it is bitten as before.
        let ns = panel_notches(&spec(json!({"joint_type": "butt", "slot1_through": true, "slot2_enable": true})));
        assert!(ns[0].is_empty(), "the through slot");
        assert!(!ns[1].is_empty(), "slot 2's panel is bitten at its ends: {ns:?}");
    }

    #[test]
    fn a_dado_joints_bites_reach_the_panels_corners() {
        // The dado's tongue is full thickness and stops the web's worth short of the slot: its
        // wood reaches the panel's very corners, 1.5 mm of the 3 mm web.
        let ns = panel_notches(&spec(json!({"joint_type": "dado_blind"})));
        let mut got: Vec<(u8, f64, f64, f64, f64)> = ns[0].iter().map(|n| (n.edge, n.x0, n.y0, n.x1, n.y1)).collect();
        got.sort_by(|a, b| a.0.cmp(&b.0).then(a.1.total_cmp(&b.1)));
        assert_eq!(got, [(0, 0.0, 0.0, 1.5, 7.5), (0, 313.5, 0.0, 315.0, 7.5), (2, 0.0, 207.5, 1.5, 215.0), (2, 313.5, 207.5, 315.0, 215.0),]);
    }

    #[test]
    fn the_panel_outline_walks_around_its_bites() {
        let (pw, ph) = (315.0, 215.0);
        // Bites mid-edge on the top and bottom, as a butt joint leaves them.
        let mid = vec![
            Notch { x0: 7.5, y0: 0.0, x1: 10.5, y1: 7.5, edge: 0 },
            Notch { x0: 304.5, y0: 0.0, x1: 307.5, y1: 7.5, edge: 0 },
            Notch { x0: 7.5, y0: 207.5, x1: 10.5, y1: 215.0, edge: 2 },
            Notch { x0: 304.5, y0: 207.5, x1: 307.5, y1: 215.0, edge: 2 },
        ];
        let pts = panel_outline(10.5, 10.5, pw, ph, &mid);
        assert!(area(&pts) > 0.0, "counter-clockwise");
        assert!((area(&pts) - (pw * ph - 4.0 * 3.0 * 7.5)).abs() < 1e-6, "{}", area(&pts));
        assert_eq!(pts.len(), 20);
        // Bites at the panel's corners, as a dado joint leaves them: the walk starts and ends
        // past them, on their inner sides.
        let corner = vec![
            Notch { x0: 0.0, y0: 0.0, x1: 1.5, y1: 7.5, edge: 0 },
            Notch { x0: 313.5, y0: 0.0, x1: 315.0, y1: 7.5, edge: 0 },
            Notch { x0: 0.0, y0: 207.5, x1: 1.5, y1: 215.0, edge: 2 },
            Notch { x0: 313.5, y0: 207.5, x1: 315.0, y1: 215.0, edge: 2 },
        ];
        let pts = panel_outline(10.5, 10.5, pw, ph, &corner);
        assert!(area(&pts) > 0.0, "counter-clockwise");
        assert!((area(&pts) - (pw * ph - 4.0 * 1.5 * 7.5)).abs() < 1e-6, "{}", area(&pts));
        assert_eq!(
            pts,
            [
                [10.5, 18.0],
                [12.0, 18.0],
                [12.0, 10.5],
                [324.0, 10.5],
                [324.0, 18.0],
                [325.5, 18.0],
                [325.5, 218.0],
                [324.0, 218.0],
                [324.0, 225.5],
                [12.0, 225.5],
                [12.0, 218.0],
                [10.5, 218.0],
            ]
        );
    }

    #[test]
    fn a_bitten_panel_is_the_sketch_extruded() {
        let s = spec(json!({"joint_type": "butt"}));
        let p = plan(&s);
        let st = steps(&s, &p, 3.0, &panel_notches(&s));
        let at = st.iter().position(|(_, v)| v["name"] == "LF_Model Panel 1 Sketch").unwrap();
        assert_eq!(st[at].0, "sketch.create");
        assert!((st[at].1["offset"].as_f64().unwrap() - (s.slots[0].sb + SIDE_CLEAR)).abs() < 1e-9);
        assert_eq!(st[at + 1].0, "sketch.line");
        assert_eq!(st[at + 1].1["closed"], json!(true));
        assert_eq!(st[at + 1].1["points"].as_array().unwrap().len(), 20);
        assert_eq!(st[at + 2].0, "sketch.finish");
        assert_eq!(st[at + 3].0, "solid.extrude");
        assert_eq!(st[at + 3].1["sketch"], json!("LF_Model Panel 1 Sketch"));
        assert_eq!(st[at + 3].1["direction"], json!("positive"));
        assert!((st[at + 3].1["distance"].as_f64().unwrap() - (s.slots[0].w - 2.0 * SIDE_CLEAR)).abs() < 1e-9);
        assert_eq!(st[at + 3].1["body_name"], json!("LF Panel 1 (Acrylic)"));
        assert!(st.len() <= MAX_CALLS);
    }
}
