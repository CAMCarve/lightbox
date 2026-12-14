//! The shapes the frame is drawn with, in mm on the material's top: closed polygons, circles,
//! closed paths of lines and arcs (rounded or chamfered corners, keyholes) and open polylines (the
//! labels' strokes). Nothing here calls SolidCraft, so it is unit-tested natively.

pub type P = [f64; 2];

/// A piece of a closed path, from where the last one ended.
#[derive(Debug, Clone, PartialEq)]
pub enum Seg {
    Line(P),
    /// An arc round `c` through `mid` to `end`.
    Arc {
        c: P,
        mid: P,
        end: P,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum Shape {
    /// A closed polygon, its corners in order (not repeating the first).
    Poly(Vec<P>),
    Circle {
        c: P,
        r: f64,
    },
    /// A closed path: from `start`, its pieces in order, the last ending at `start`.
    Path {
        start: P,
        segs: Vec<Seg>,
    },
    /// An open polyline.
    Open(Vec<P>),
}

/// One drawing command's worth of a shape: a run of lines, or one arc.
#[derive(Debug, Clone, PartialEq)]
pub enum Run {
    Lines { points: Vec<P>, closed: bool },
    Arc { start: P, mid: P, end: P },
    Circle { c: P, r: f64 },
}

const EPS: f64 = 1e-9;

fn same(a: P, b: P) -> bool {
    (a[0] - b[0]).abs() < EPS && (a[1] - b[1]).abs() < EPS
}

/// A rectangle from its bottom-left corner, width (X) and height (Y).
pub fn rect(x: f64, y: f64, w: f64, h: f64) -> Shape {
    Shape::Poly(vec![[x, y], [x + w, y], [x + w, y + h], [x, y + h]])
}

/// A closed polygon with repeated corners and straight-through corners left out.
pub fn polygon(points: &[P]) -> Shape {
    let mut pts: Vec<P> = Vec::new();
    for &p in points {
        if pts.last().is_none_or(|&q| !same(p, q)) {
            pts.push(p);
        }
    }
    while pts.len() > 1 && same(pts[0], pts[pts.len() - 1]) {
        pts.pop();
    }
    // Drop corners on a straight line between their neighbours, until none are left.
    loop {
        let n = pts.len();
        if n < 4 {
            break;
        }
        let straight = (0..n).find(|&i| {
            let (a, b, c) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
            ((b[0] - a[0]) * (c[1] - a[1]) - (b[1] - a[1]) * (c[0] - a[0])).abs() < EPS
        });
        match straight {
            Some(i) => {
                pts.remove(i);
            }
            None => break,
        }
    }
    Shape::Poly(pts)
}

/// The point at `angle` (radians) on the circle round `c` of radius `r`.
fn on(c: P, r: f64, angle: f64) -> P {
    [c[0] + r * angle.cos(), c[1] + r * angle.sin()]
}

/// An arc round `c` from `from` to `to`, anticlockwise (`ccw`) or clockwise.
pub fn arc(c: P, from: P, to: P, ccw: bool) -> Seg {
    let r = ((from[0] - c[0]).powi(2) + (from[1] - c[1]).powi(2)).sqrt();
    let a0 = (from[1] - c[1]).atan2(from[0] - c[0]);
    let a1 = (to[1] - c[1]).atan2(to[0] - c[0]);
    let tau = std::f64::consts::TAU;
    let sweep = if ccw { (a1 - a0).rem_euclid(tau) } else { -(a0 - a1).rem_euclid(tau) };
    Seg::Arc { c, mid: on(c, r, a0 + sweep / 2.0), end: to }
}

/// A rectangle with its four corners rounded (radius `r`) or cut off at 45° (`chamfer`), `r` no
/// more than half its shorter side. The frame's outer corners.
pub fn rounded_rect(x: f64, y: f64, w: f64, h: f64, r: f64, chamfer: bool) -> Shape {
    let r = r.min(w.min(h) * 0.5);
    if r <= 0.0 {
        return rect(x, y, w, h);
    }
    let (x0, y0, x1, y1) = (x, y, x + w, y + h);
    if chamfer {
        return polygon(&[[x0 + r, y0], [x1 - r, y0], [x1, y0 + r], [x1, y1 - r], [x1 - r, y1], [x0 + r, y1], [x0, y1 - r], [x0, y0 + r]]);
    }
    let segs = vec![
        Seg::Line([x1 - r, y0]),
        arc([x1 - r, y0 + r], [x1 - r, y0], [x1, y0 + r], true),
        Seg::Line([x1, y1 - r]),
        arc([x1 - r, y1 - r], [x1, y1 - r], [x1 - r, y1], true),
        Seg::Line([x0 + r, y1]),
        arc([x0 + r, y1 - r], [x0 + r, y1], [x0, y1 - r], true),
        Seg::Line([x0, y0 + r]),
        arc([x0 + r, y0 + r], [x0, y0 + r], [x0 + r, y0], true),
    ];
    Shape::Path { start: [x0 + r, y0], segs }
}

/// A keyhole for a wall-mount screw: the head's circle (radius `head_r`) round `c`, and a slot
/// `slot_w` wide running from it towards +Y, its end's centre `travel` from `c`, capped round. One
/// closed outline, so one pocket clears it. Needs the slot narrower than the head, and its end past
/// the head's edge.
pub fn keyhole(c: P, head_r: f64, slot_w: f64, travel: f64) -> Shape {
    let sr = slot_w * 0.5;
    let rise = (head_r * head_r - sr * sr).max(0.0).sqrt();
    let top = c[1] + travel;
    let left = [c[0] - sr, c[1] + rise];
    let right = [c[0] + sr, c[1] + rise];
    let segs = vec![
        Seg::Line([c[0] - sr, top]),
        arc([c[0], top], [c[0] - sr, top], [c[0] + sr, top], false),
        Seg::Line(right),
        // Round the head, the long way: down past its bottom and back up to the slot.
        arc(c, right, left, false),
    ];
    Shape::Path { start: left, segs }
}

impl Shape {
    /// The drawing commands it takes, each a run of lines, an arc or a circle. Each run starts
    /// where the last ended, so SolidCraft joins them into one loop.
    pub fn runs(&self) -> Vec<Run> {
        match self {
            Shape::Poly(pts) => vec![Run::Lines { points: pts.clone(), closed: true }],
            Shape::Open(pts) => vec![Run::Lines { points: pts.clone(), closed: false }],
            Shape::Circle { c, r } => vec![Run::Circle { c: *c, r: *r }],
            Shape::Path { start, segs } => {
                let mut out = Vec::new();
                let mut at = *start;
                let mut lines: Vec<P> = vec![at];
                for s in segs {
                    match s {
                        Seg::Line(p) => {
                            lines.push(*p);
                            at = *p;
                        }
                        Seg::Arc { mid, end, .. } => {
                            if lines.len() > 1 {
                                out.push(Run::Lines { points: std::mem::take(&mut lines), closed: false });
                            }
                            out.push(Run::Arc { start: at, mid: *mid, end: *end });
                            at = *end;
                            lines = vec![at];
                        }
                    }
                }
                if lines.len() > 1 {
                    out.push(Run::Lines { points: lines, closed: false });
                }
                out
            }
        }
    }

    /// Its bounding box: (min, max).
    pub fn bbox(&self) -> (P, P) {
        let pts: Vec<P> = match self {
            Shape::Poly(p) | Shape::Open(p) => p.clone(),
            Shape::Circle { c, r } => vec![[c[0] - r, c[1] - r], [c[0] + r, c[1] + r]],
            Shape::Path { start, segs } => {
                let mut v = vec![*start];
                for s in segs {
                    let from = v.last().copied().unwrap_or(*start);
                    match s {
                        Seg::Line(p) => v.push(*p),
                        Seg::Arc { c, mid, end } => {
                            // Sampled from its start through its middle to its end.
                            let r = ((from[0] - c[0]).powi(2) + (from[1] - c[1]).powi(2)).sqrt();
                            let a0 = (from[1] - c[1]).atan2(from[0] - c[0]);
                            let am = (mid[1] - c[1]).atan2(mid[0] - c[0]);
                            let half = (am - a0 + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
                            for k in 1..=64 {
                                v.push(on(*c, r, a0 + 2.0 * half * k as f64 / 64.0));
                            }
                            v.push(*end);
                        }
                    }
                }
                v
            }
        };
        let mut lo = [f64::INFINITY; 2];
        let mut hi = [f64::NEG_INFINITY; 2];
        for p in pts {
            for k in 0..2 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
        (lo, hi)
    }

    /// The widest bit a pocket of it takes: a circle's diameter, else its narrower side (a
    /// rectangle's, or a keyhole's head).
    pub fn pocket_width(&self) -> f64 {
        match self {
            Shape::Circle { r, .. } => 2.0 * r,
            _ => {
                let (lo, hi) = self.bbox();
                (hi[0] - lo[0]).min(hi[1] - lo[1])
            }
        }
    }
}

/// Segments a dogbone's half circle is drawn with: within 0.5 % of its radius.
const RELIEF_SEGS: usize = 8;

fn unit(a: P) -> P {
    let l = a[0].hypot(a[1]);
    [a[0] / l, a[1] / l]
}

/// How far along each wall a dogbone reaches from a square corner: its circle of radius `r`
/// centred `s` from the corner on the bisector.
pub fn relief_reach(r: f64, s: f64) -> f64 {
    s / std::f64::consts::SQRT_2 + (r * r - s * s / 2.0).sqrt()
}

/// Dogbones: at each marked corner of a closed polygon, a circle of radius `r` centred `s` in
/// from the corner on its bisector (`s` ≤ `r`, so it reaches `r - s` past the corner), so a round
/// bit a little smaller than `r` cuts the corner out for a square part to seat in. The circle
/// reaches past both walls; the polygon takes its arc beyond them. Works the same on a pocket's
/// corner (the pocket grows) and on a board's inside corner (the board loses it). A corner whose
/// walls are too short for it, its neighbours' included, is left as it is. Returns the points and
/// how many corners were left.
pub fn relieve(pts: &[P], marks: &[bool], r: f64, s: f64) -> (Vec<P>, usize) {
    let n = pts.len();
    let dirs = |i: usize| {
        let (a, v, b) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
        (unit([a[0] - v[0], a[1] - v[1]]), unit([b[0] - v[0], b[1] - v[1]]))
    };
    // How far along each wall a corner's circle reaches: where it crosses the wall.
    let chord = |i: usize| {
        let (d1, d2) = dirs(i);
        let half = (d1[0] * d2[0] + d1[1] * d2[1]).clamp(-1.0, 1.0).acos() / 2.0;
        s * half.cos() + (r * r - (s * half.sin()).powi(2)).max(0.0).sqrt()
    };
    let len = |i: usize, j: usize| (pts[i][0] - pts[j][0]).hypot(pts[i][1] - pts[j][1]);
    let reach = |i: usize| if marks[i] { chord(i) } else { 0.0 };
    let mut ok = vec![false; n];
    let mut left = 0;
    for i in (0..n).filter(|&i| marks[i]) {
        let (prev, next) = ((i + n - 1) % n, (i + 1) % n);
        let (d1, d2) = dirs(i);
        let straight = (d1[0] + d2[0]).hypot(d1[1] + d2[1]) < 1e-9;
        if straight || chord(i) + reach(prev) > len(prev, i) + 1e-9 || chord(i) + reach(next) > len(i, next) + 1e-9 {
            left += 1;
        } else {
            ok[i] = true;
        }
    }
    let mut out = Vec::new();
    for i in 0..n {
        let v = pts[i];
        if !ok[i] {
            out.push(v);
            continue;
        }
        let (d1, d2) = dirs(i);
        let bis = unit([d1[0] + d2[0], d1[1] + d2[1]]);
        let c = [v[0] + s * bis[0], v[1] + s * bis[1]];
        let ch = chord(i);
        let p1 = [v[0] + ch * d1[0], v[1] + ch * d1[1]];
        let angle = |p: P| (p[1] - c[1]).atan2(p[0] - c[0]);
        let turn = |from: f64, to: f64| (to - from + std::f64::consts::PI).rem_euclid(std::f64::consts::TAU) - std::f64::consts::PI;
        // Round through the circle's far point beyond the corner.
        let (a1, av) = (angle(p1), angle([v[0] - bis[0], v[1] - bis[1]]));
        let a2 = angle([v[0] + ch * d2[0], v[1] + ch * d2[1]]);
        let (t1, t2) = (turn(a1, av), turn(av, a2));
        for k in 0..=RELIEF_SEGS {
            out.push(on(c, r, a1 + t1 * k as f64 / RELIEF_SEGS as f64));
        }
        for k in 1..=RELIEF_SEGS {
            out.push(on(c, r, av + t2 * k as f64 / RELIEF_SEGS as f64));
        }
    }
    (out, left)
}

/// Twice a closed polygon's signed area: positive when its corners run anticlockwise.
pub fn area2(pts: &[P]) -> f64 {
    (0..pts.len())
        .map(|i| {
            let (a, b) = (pts[i], pts[(i + 1) % pts.len()]);
            a[0] * b[1] - b[0] * a[1]
        })
        .sum()
}

/// The corners of a closed polygon that turn against its direction: its inside corners.
pub fn inside_corners(pts: &[P]) -> Vec<bool> {
    let n = pts.len();
    let sense = area2(pts).signum();
    (0..n)
        .map(|i| {
            let (a, v, b) = (pts[(i + n - 1) % n], pts[i], pts[(i + 1) % n]);
            ((v[0] - a[0]) * (b[1] - v[1]) - (v[1] - a[1]) * (b[0] - v[0])) * sense < -1e-9
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn close(a: P, b: P) -> bool {
        (a[0] - b[0]).abs() < 1e-9 && (a[1] - b[1]).abs() < 1e-9
    }

    #[test]
    fn polygons_drop_repeated_and_straight_corners() {
        let Shape::Poly(p) = polygon(&[[0.0, 0.0], [0.0, 5.0], [0.0, 5.0], [0.0, 10.0], [4.0, 10.0], [4.0, 0.0], [0.0, 0.0]]) else { panic!() };
        assert_eq!(p, vec![[0.0, 0.0], [0.0, 10.0], [4.0, 10.0], [4.0, 0.0]]);
    }

    #[test]
    fn a_rounded_corner_turns_through_its_middle() {
        let Shape::Path { start, segs } = rounded_rect(0.0, 0.0, 100.0, 50.0, 10.0, false) else { panic!() };
        assert!(close(start, [10.0, 0.0]));
        let Seg::Arc { mid, end, .. } = segs[1] else { panic!() };
        let h = 10.0 * std::f64::consts::FRAC_1_SQRT_2;
        assert!(close(mid, [90.0 + h, 10.0 - h]), "{mid:?}");
        assert!(close(end, [100.0, 10.0]));
        // Four runs of one line and four arcs: eight drawing commands.
        assert_eq!(rounded_rect(0.0, 0.0, 100.0, 50.0, 10.0, false).runs().len(), 8);
        // A chamfer is a polygon: one command.
        assert_eq!(rounded_rect(0.0, 0.0, 100.0, 50.0, 10.0, true).runs().len(), 1);
        // Too big a radius is held to half the short side.
        let (lo, hi) = rounded_rect(0.0, 0.0, 100.0, 50.0, 40.0, false).bbox();
        assert!(close(lo, [0.0, 0.0]) && close(hi, [100.0, 50.0]));
    }

    #[test]
    fn a_keyhole_goes_round_the_bottom_of_its_head() {
        let k = keyhole([0.0, 0.0], 4.0, 4.0, 10.0);
        let (lo, hi) = k.bbox();
        assert!((lo[0] + 4.0).abs() < 1e-3 && (lo[1] + 4.0).abs() < 1e-9, "the head's side and bottom: {lo:?}");
        assert!((hi[0] - 4.0).abs() < 1e-3 && (hi[1] - 12.0).abs() < 1e-9, "the slot's cap: {hi:?}");
        assert!((k.pocket_width() - 8.0).abs() < 3e-3);
        let runs = k.runs();
        assert_eq!(runs.len(), 4);
        let Run::Arc { mid, .. } = &runs[1] else { panic!() };
        assert!(close(*mid, [0.0, 12.0]), "the cap is over the slot's end");
    }

    #[test]
    fn a_path_ends_where_it_starts() {
        for s in [rounded_rect(5.0, 5.0, 40.0, 30.0, 6.0, false), keyhole([10.0, 10.0], 5.0, 3.0, 12.0)] {
            let runs = s.runs();
            let first = match &runs[0] {
                Run::Lines { points, .. } => points[0],
                Run::Arc { start, .. } => *start,
                Run::Circle { .. } => panic!(),
            };
            let last = match runs.last().unwrap() {
                Run::Lines { points, .. } => *points.last().unwrap(),
                Run::Arc { end, .. } => *end,
                Run::Circle { .. } => panic!(),
            };
            assert!(close(first, last));
        }
    }

    #[test]
    fn a_dogbone_takes_the_half_circle_through_the_corner() {
        // A pocket's corner at the origin, its walls along +X and +Y.
        let sq = [[0.0, 0.0], [10.0, 0.0], [10.0, 10.0], [0.0, 10.0]];
        let (p, left) = relieve(&sq, &[true, false, false, false], 1.6, 1.6);
        assert_eq!(left, 0);
        assert_eq!(p.len(), 3 + 2 * RELIEF_SEGS + 1);
        let c = [1.6 / 2f64.sqrt(), 1.6 / 2f64.sqrt()];
        for q in &p[..2 * RELIEF_SEGS + 1] {
            assert!(((q[0] - c[0]).hypot(q[1] - c[1]) - 1.6).abs() < 1e-9, "on the circle");
        }
        assert!(p.iter().any(|q| close(*q, [0.0, 0.0])), "through the corner");
        // It reaches past both walls, 0.29 of its radius.
        let lo = p.iter().fold([f64::INFINITY; 2], |m, q| [m[0].min(q[0]), m[1].min(q[1])]);
        assert!((lo[0] - (c[0] - 1.6)).abs() < 1e-3 && (lo[1] - (c[1] - 1.6)).abs() < 1e-3, "{lo:?}");
        // The ends sit on the walls, the chord (r √2) from the corner.
        assert!(close(p[0], [0.0, 1.6 * 2f64.sqrt()]) && close(p[2 * RELIEF_SEGS], [1.6 * 2f64.sqrt(), 0.0]), "{:?} {:?}", p[0], p[2 * RELIEF_SEGS]);
        // Too short a wall: left as it is.
        let (p, left) = relieve(&[[0.0, 0.0], [2.0, 0.0], [2.0, 2.0], [0.0, 2.0]], &[true, true, false, false], 1.6, 1.6);
        assert_eq!((p.len(), left), (4, 2));
        // Centred nearer the corner, it overcuts past it by r - s.
        let (p, _) = relieve(&sq, &[true, false, false, false], 1.6, 1.4);
        // Along the bisector, back past the corner.
        let far = p.iter().map(|q| -(q[0] + q[1]) / 2f64.sqrt()).fold(f64::MIN, f64::max);
        assert!((far - 0.2).abs() < 1e-9, "0.2 past the corner: {far}");
        let ends = (p[0], p[2 * RELIEF_SEGS]);
        assert!(close(ends.0, [0.0, relief_reach(1.6, 1.4)]) && close(ends.1, [relief_reach(1.6, 1.4), 0.0]), "{ends:?}");
    }

    #[test]
    fn inside_corners_turn_against_the_outline() {
        // An L: its one inside corner at (5, 5), either way round.
        let l = [[0.0, 0.0], [10.0, 0.0], [10.0, 5.0], [5.0, 5.0], [5.0, 10.0], [0.0, 10.0]];
        assert_eq!(inside_corners(&l), [false, false, false, true, false, false]);
        let mut r = l.to_vec();
        r.reverse();
        assert_eq!(inside_corners(&r), [false, false, true, false, false, false]);
    }
}
