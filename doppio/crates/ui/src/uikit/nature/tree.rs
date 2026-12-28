//! Tree growth as reusable pieces for the node graph: a **skeleton** (branches as polylines with
//! radii), tubes around it, leaf cards and blob crowns.
//!
//! `grow` makes the skeleton; `tubes`, `leaf_cards` and `leaf_blobs` turn it into meshes. They are
//! separate so a graph can mix them: a high-fidelity tree adds roots and moss, a low-poly one uses
//! blobs, and nothing about the branching has to change.
//!
//! The skeleton is grown one level at a time, the way a real crown is shaped:
//! * the main limbs are spread evenly up the trunk and round it (golden-angle phyllotaxis), and their
//!   length follows a **crown envelope** (round, cone, dome, column, vase, flame), so the silhouette
//!   is a crown instead of a few random arms;
//! * every branch is a smooth curve: a steady bend, a slow wobble (*gnarl*), **gravity** on long thin
//!   limbs (*droop*) and tips that **reach for the light**;
//! * children near the tip of their parent are shorter and more upright, and a branch's radius follows
//!   its length (a pipe model), so twigs are thin and limbs taper into them;
//! * the trunk **flares** into the ground;
//! * the segment budget is spread over the whole crown, not spent by the first limbs.
//!
//! Leaves are grown on the twigs: alternate, spiralling round them, turned towards the light, smaller
//! at the tips, with a colour that varies by twig and an occlusion that follows the crown's shape.

use super::mesh::*;
use super::rock::icosphere;
use std::f32::consts::{PI, TAU};

/// The golden angle (137.5°): successive branches and leaves round a stem never line up.
const GOLDEN: f32 = 2.399_963;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TreeStyle {
    /// A trunk and a rounded crown of branching limbs.
    Broadleaf,
    /// A straight trunk with whorls of drooping branches in flat sprays (pine, spruce, fir).
    Conifer,
    /// Bare, twisted branches, some broken off.
    Dead,
    /// No trunk: several stems from the ground (a bush).
    Shrub,
}

impl TreeStyle {
    pub const LABELS: [&'static str; 4] = ["Broadleaf", "Conifer", "Dead", "Shrub"];

    pub fn from_index(index: usize) -> Self {
        match index {
            1 => TreeStyle::Conifer,
            2 => TreeStyle::Dead,
            3 => TreeStyle::Shrub,
            _ => TreeStyle::Broadleaf,
        }
    }
}

/// The outline of the crown: how long the main limbs are, from the lowest one to the top.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CrownShape {
    /// Round for broadleaf trees, a cone for conifers.
    Auto,
    Round,
    Cone,
    Dome,
    Column,
    Vase,
    Flame,
}

impl CrownShape {
    pub const LABELS: [&'static str; 7] =
        ["Auto", "Round", "Cone", "Dome", "Column", "Vase", "Flame"];

    pub fn from_index(index: usize) -> Self {
        match index {
            1 => CrownShape::Round,
            2 => CrownShape::Cone,
            3 => CrownShape::Dome,
            4 => CrownShape::Column,
            5 => CrownShape::Vase,
            6 => CrownShape::Flame,
            _ => CrownShape::Auto,
        }
    }

    /// Relative length (0..1] of a main limb at `r`: 0 is the lowest limb, 1 the top of the trunk.
    pub fn envelope(self, style: TreeStyle, r: f32) -> f32 {
        let shape = match self {
            CrownShape::Auto if style == TreeStyle::Conifer => CrownShape::Cone,
            CrownShape::Auto => CrownShape::Round,
            other => other,
        };
        let r = r.clamp(0.0, 1.0);
        match shape {
            CrownShape::Cone => 0.1 + 0.9 * (1.0 - r).powf(0.9),
            CrownShape::Dome => 0.2 + 0.8 * (1.0 - r * r).max(0.0).sqrt(),
            CrownShape::Column => 0.55 + 0.45 * (1.0 - r.powi(4)),
            CrownShape::Vase => 0.3 + 0.7 * r.powf(0.8),
            CrownShape::Flame => {
                let peak = if r < 0.7 { r / 0.7 } else { (1.0 - r) / 0.3 };
                0.15 + 0.85 * peak
            }
            _ => 0.25 + 0.75 * (PI * (0.1 + 0.9 * r)).sin().max(0.0),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct GrowParams {
    pub style: TreeStyle,
    pub height: f32,
    pub trunk_radius: f32,
    pub levels: u32,
    pub branches: u32,
    pub branch_angle: f32,
    pub length_ratio: f32,
    pub radius_ratio: f32,
    pub taper: f32,
    pub gnarl: f32,
    pub droop: f32,
    pub start: f32,
    pub max_segments: u32,
    pub seed: u32,
    /// Extra main limbs on the trunk (a broadleaf's scaffold), spread evenly round it. 0 = none.
    pub scaffold: u32,
    /// How much the first limbs sweep upward as they leave the trunk (a round crown). 0 = none.
    pub lift: f32,
    /// The outline of the crown.
    pub shape: CrownShape,
    /// How much the trunk widens where it meets the ground (0 = a straight pole).
    pub flare: f32,
    /// How much branch tips turn up towards the light (0 = none).
    pub reach: f32,
    /// How far a conifer's branches stray from their whorl, in height, angle and length, 0..1.
    pub loose: f32,
    /// Points per branch relative to the balanced quality (0.5 low poly, 1.4 detailed).
    pub detail: f32,
}

impl Default for GrowParams {
    fn default() -> Self {
        GrowParams {
            style: TreeStyle::Broadleaf,
            height: 5.0,
            trunk_radius: 0.24,
            levels: 3,
            branches: 4,
            branch_angle: 48.0,
            length_ratio: 0.62,
            radius_ratio: 0.55,
            taper: 0.85,
            gnarl: 0.35,
            droop: 0.15,
            start: 0.35,
            max_segments: 1800,
            seed: 1,
            scaffold: 0,
            lift: 0.0,
            shape: CrownShape::Auto,
            flare: 0.5,
            reach: 0.3,
            loose: 0.0,
            detail: 1.0,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Branch {
    pub points: Vec<V3>,
    pub radii: Vec<f32>,
    /// 0 is the trunk.
    pub level: u32,
    /// The last generation: it carries leaves.
    pub terminal: bool,
    /// Where the bark texture starts along this branch (so neighbours do not match).
    pub uv_start: f32,
    /// 0 = wood, 1 = root (roots never carry leaves).
    pub kind: u8,
}

impl Branch {
    pub fn length(&self) -> f32 {
        self.points
            .windows(2)
            .map(|w| length(sub(w[1], w[0])))
            .sum()
    }

    /// Position and direction at `t` (0 = base, 1 = tip), by index along the polyline.
    pub fn at(&self, t: f32) -> (V3, V3) {
        let last = self.points.len() - 1;
        if last == 0 {
            return (self.points[0], [0.0, 1.0, 0.0]);
        }
        let f = t.clamp(0.0, 1.0) * last as f32;
        let i = (f as usize).min(last - 1);
        let k = f - i as f32;
        (
            lerp(self.points[i], self.points[i + 1], k),
            normalize(sub(self.points[i + 1], self.points[i])),
        )
    }
}

#[derive(Debug, Clone, Default)]
pub struct Skeleton {
    pub branches: Vec<Branch>,
    pub height: f32,
    pub conifer: bool,
    pub crown_center: V3,
}

/// The crown as an ellipsoid round the tips of the leaf-bearing branches: its centre and radii.
pub fn crown_of(skeleton: &Skeleton) -> (V3, V3) {
    let mut lo = [f32::MAX; 3];
    let mut hi = [f32::MIN; 3];
    for branch in skeleton
        .branches
        .iter()
        .filter(|b| b.kind == 0 && b.level > 0)
    {
        for p in [
            branch.points[branch.points.len() / 2],
            *branch.points.last().unwrap(),
        ] {
            for k in 0..3 {
                lo[k] = lo[k].min(p[k]);
                hi[k] = hi[k].max(p[k]);
            }
        }
    }
    if lo[0] > hi[0] {
        let h = skeleton.height.max(0.1);
        return ([0.0, h * 0.7, 0.0], [h * 0.3, h * 0.3, h * 0.3]);
    }
    let center = lerp(lo, hi, 0.5);
    let radii = [
        ((hi[0] - lo[0]) * 0.5).max(0.1),
        ((hi[1] - lo[1]) * 0.5).max(0.1),
        ((hi[2] - lo[2]) * 0.5).max(0.1),
    ];
    (center, radii)
}

/// Rotates `v` round the unit `axis` by `angle` (Rodrigues).
fn rotate(v: V3, axis: V3, angle: f32) -> V3 {
    let (s, c) = angle.sin_cos();
    add(
        add(mul(v, c), mul(cross(axis, v), s)),
        mul(axis, dot(axis, v) * (1.0 - c)),
    )
}

/// A direction `angle` away from `axis`, at azimuth `azimuth` round it.
fn spread(axis: V3, azimuth: f32, angle: f32) -> V3 {
    let (u, v) = frame_around(axis);
    let around = add(mul(u, azimuth.cos()), mul(v, azimuth.sin()));
    normalize(add(mul(axis, angle.cos()), mul(around, angle.sin())))
}

fn smoothstep(lo: f32, hi: f32, x: f32) -> f32 {
    let t = ((x - lo) / (hi - lo)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// A branch waiting to be grown.
struct Pending {
    start: V3,
    dir: V3,
    length: f32,
    /// The longest a branch of this level could be here: shorter ones get fewer children.
    expected: f32,
    radius: f32,
    level: u32,
    uv_start: f32,
    /// Snapped off (dead trees): a short, blunt stub with nothing growing from it.
    broken: bool,
    /// Index of the parent in the output (for marking parents whose children were all dropped).
    parent: Option<usize>,
}

struct Grower<'a> {
    p: &'a GrowParams,
    rng: Rng,
    out: Vec<Branch>,
    segments: u32,
}

impl Grower<'_> {
    /// Points along a branch: more on the trunk and limbs (smooth curves), few on twigs.
    fn steps(&self, level: u32, length: f32) -> usize {
        let (lo, hi) = match level {
            0 => (8.0, 22.0),
            1 => (5.0, 12.0),
            2 => (3.0, 7.0),
            _ => (2.0, 4.0),
        };
        let d = self.p.detail.clamp(0.3, 2.0);
        let (lo, hi) = ((lo * d).round().max(2.0), (hi * d).round().max(2.0));
        let seg = (self.p.height * 0.045).max(0.04);
        (length / seg).ceil().clamp(lo, hi) as usize
    }

    /// Lays out one branch: a smooth curve (a steady bend, a slow wobble, gravity and a reach for
    /// the light) with a tapered radius. Returns the points, their directions and radii.
    fn build(&mut self, pd: &Pending) -> (Vec<V3>, Vec<V3>, Vec<f32>) {
        let p = self.p;
        let dead = p.style == TreeStyle::Dead;
        let steps = self.steps(pd.level, pd.length);
        let step_length = pd.length / steps as f32;
        let bend_axis = {
            let (u, v) = frame_around(pd.dir);
            let a = self.rng.range(0.0, TAU);
            add(mul(u, a.cos()), mul(v, a.sin()))
        };
        // A steady bend over the whole branch, and a slow wobble on top of it.
        let curve = p.gnarl
            * self.rng.range(-1.0, 1.0)
            * if pd.level == 0 { 0.3 } else { 1.0 }
            * if dead { 1.6 } else { 1.0 };
        let wobble = p.gnarl * if pd.level == 0 { 0.9 } else { 1.6 } * if dead { 1.5 } else { 1.0 };
        let cycles = 1.5 + 1.5 * (pd.length / p.height.max(0.5)).min(1.0);
        let offset = [
            self.rng.range(0.0, 64.0),
            self.rng.range(0.0, 64.0),
            self.rng.range(0.0, 64.0),
        ];
        // Long, thin limbs bend under their weight; tips turn up to the light; first limbs sweep up.
        let sag = if pd.level == 0 {
            0.0
        } else {
            p.droop
                * (0.45 + 0.2 * pd.level as f32)
                * (pd.length / (0.4 * p.height.max(0.1))).clamp(0.4, 1.8)
        };
        let reach = if pd.level == 0 || dead { 0.0 } else { p.reach };
        let lift = if pd.level == 1 { p.lift } else { 0.0 };
        let mut dir = pd.dir;
        let mut points = vec![pd.start];
        let mut dirs = vec![dir];
        let dt = 1.0 / steps as f32;
        for i in 0..steps {
            let t = (i as f32 + 0.5) * dt;
            dir = rotate(dir, bend_axis, curve * dt);
            let q = add(offset, [t * cycles, t * cycles * 0.37, 0.0]);
            let n = [
                noise3(q, p.seed) - 0.5,
                noise3(add(q, [0.0, 31.0, 0.0]), p.seed.wrapping_add(7)) - 0.5,
                noise3(add(q, [0.0, 0.0, 57.0]), p.seed.wrapping_add(13)) - 0.5,
            ];
            let mut delta = mul(n, wobble * dt * 3.0);
            delta[1] += (reach * 0.9 * t + lift * 0.9 * (1.0 - t) - sag * (0.5 + t)) * dt;
            if pd.level == 0 && !dead {
                // A trunk straightens towards the light.
                delta = add(delta, mul(sub([0.0, 1.0, 0.0], dir), 0.25 * dt));
            }
            // However gnarled, a branch bends: it does not snap (at most ~20° per step).
            let turn = length(delta);
            if turn > 0.35 {
                delta = mul(delta, 0.35 / turn);
            }
            dir = normalize(add(dir, delta));
            let at = *points.last().unwrap();
            points.push(add(at, mul(dir, step_length)));
            dirs.push(dir);
        }
        let flare_zone = (p.trunk_radius * 3.5 / pd.length.max(0.1)).clamp(0.02, 0.3);
        let mut radii: Vec<f32> = (0..=steps)
            .map(|i| {
                let t = i as f32 * dt;
                let mut r = pd.radius * (1.0 - p.taper * t).max(0.03).powf(0.75);
                if pd.level == 0 && p.style != TreeStyle::Shrub {
                    let f = (1.0 - t / flare_zone).max(0.0);
                    r *= 1.0 + p.flare * f * f;
                }
                r
            })
            .collect();
        if pd.broken {
            // A blunt, splintered end instead of a tapered tip.
            let last = *radii.last().unwrap();
            let end = *points.last().unwrap();
            let r = last.max(pd.radius * 0.5);
            *radii.last_mut().unwrap() = r;
            points.push(add(end, mul(dir, r * 0.7)));
            dirs.push(dir);
            radii.push(r * 0.2);
        }
        (points, dirs, radii)
    }

    /// A child branch, or none when it would be too thin or short to see.
    #[allow(clippy::too_many_arguments)]
    fn child(
        &mut self,
        origin: V3,
        dir: V3,
        parent_radius: f32,
        length: f32,
        expected: f32,
        level: u32,
        parent: usize,
    ) -> Option<Pending> {
        let p = self.p;
        // Pipe model: a branch is as thick as the share of the crown it carries.
        let radius = (parent_radius
            * p.radius_ratio
            * (length / expected.max(0.01)).sqrt().clamp(0.55, 1.1))
        .min(parent_radius * 0.8)
        // Twigs keep a few millimetres: the levels end the branching, not the thickness.
        .max(0.003);
        let broken = p.style == TreeStyle::Dead && level >= 1 && self.rng.next() < 0.3;
        let length = if broken {
            length * self.rng.range(0.25, 0.6)
        } else {
            length
        };
        if length < 0.04 {
            return None;
        }
        Some(Pending {
            start: origin,
            dir,
            length,
            expected,
            radius,
            level,
            uv_start: self.rng.range(0.0, 3.0),
            broken,
            parent: Some(parent),
        })
    }

    /// The branches that grow from `pd` (already built into `points`, `dirs`, `radii`).
    fn children(
        &mut self,
        pd: &Pending,
        index: usize,
        points: &[V3],
        dirs: &[V3],
        radii: &[f32],
    ) -> Vec<Pending> {
        let p = self.p;
        if pd.level + 1 >= p.levels || pd.broken {
            return Vec::new();
        }
        let steps = points.len() - 1;
        let at = |t: f32| -> (V3, V3, f32) {
            let f = t.clamp(0.0, 1.0) * steps as f32;
            let i = (f as usize).min(steps - 1);
            let k = f - i as f32;
            (
                lerp(points[i], points[i + 1], k),
                normalize(lerp(dirs[i], dirs[i + 1], k)),
                radii[i] + (radii[i + 1] - radii[i]) * k,
            )
        };
        let level = pd.level + 1;
        let conifer = p.style == TreeStyle::Conifer;
        let dead = p.style == TreeStyle::Dead;
        let phase = self.rng.range(0.0, TAU);
        let mut kids = Vec::new();
        if pd.level == 0 && conifer {
            // Whorls of 3-5 branches, nearly level at the bottom and rising towards the top.
            let whorls = (p.branches as f32 * 2.4).round().clamp(4.0, 18.0) as usize;
            let max_length = p.height * p.length_ratio;
            for w in 0..whorls {
                let t = p.start
                    + (0.97 - p.start) * (w as f32 + self.rng.range(0.3, 0.7)) / whorls as f32;
                let r = (t - p.start) / (0.97 - p.start).max(0.01);
                let (origin, parent_dir, parent_r) = at(t);
                let n = 3 + (self.rng.next() * 3.0) as usize;
                let twist = self.rng.range(0.0, TAU);
                for j in 0..n {
                    let azimuth = twist + j as f32 / n as f32 * TAU + self.rng.range(-0.25, 0.25);
                    // Branches of one whorl rarely leave the trunk at one height: that reads as shelves.
                    let (mut origin, mut parent_dir, mut parent_r) = (origin, parent_dir, parent_r);
                    let (mut tip, mut longer) = (0.0, 1.0);
                    if p.loose > 0.0 {
                        let gap = (0.97 - p.start) / whorls as f32;
                        let own = t + p.loose * gap * self.rng.range(-0.8, 0.8);
                        (origin, parent_dir, parent_r) = at(own.clamp(p.start, 0.985));
                        tip = p.loose * self.rng.range(-16.0, 12.0);
                        longer = 1.0 - p.loose * 0.45 * self.rng.next().powi(2);
                    }
                    let angle =
                        (88.0 - p.droop * 18.0 - 30.0 * r + self.rng.range(-6.0, 6.0) + tip)
                            .clamp(20.0, 115.0)
                            .to_radians();
                    let len = max_length
                        * p.shape.envelope(p.style, r)
                        * self.rng.range(0.85, 1.1)
                        * longer;
                    let dir = spread(parent_dir, azimuth, angle);
                    kids.extend(self.child(origin, dir, parent_r, len, max_length, level, index));
                }
            }
        } else if pd.level == 0 {
            // Main limbs, spread evenly up the crown and round the trunk; their length draws the crown.
            // A trunk carries more limbs than a limb carries branches (it is longer).
            let count = ((p.branches as f32 * 1.75).round() as u32 + p.scaffold).max(1) as usize;
            let top = 0.96;
            let max_length = p.height * p.length_ratio;
            for k in 0..count {
                let t = p.start
                    + (top - p.start) * (k as f32 + self.rng.range(0.2, 0.8)) / count as f32;
                let r = (t - p.start) / (top - p.start).max(0.01);
                let (origin, parent_dir, parent_r) = at(t);
                let azimuth = phase + k as f32 * GOLDEN + self.rng.range(-0.3, 0.3);
                let angle = (p.branch_angle * (1.15 - 0.5 * r) + self.rng.range(-6.0, 6.0))
                    .clamp(5.0, 95.0)
                    .to_radians();
                let mut dir = spread(parent_dir, azimuth, angle);
                if p.lift > 0.0 {
                    dir = normalize(add(dir, [0.0, p.lift * 0.5, 0.0]));
                }
                let len = max_length * p.shape.envelope(p.style, r) * self.rng.range(0.85, 1.1);
                kids.extend(self.child(origin, dir, parent_r, len, max_length, level, index));
            }
            if p.style == TreeStyle::Broadleaf {
                // No bare pole on top: a leader carries on from the top of the trunk and leafs out.
                let (origin, parent_dir, parent_r) = at(1.0);
                let dir = spread(parent_dir, phase, 0.15);
                let len = max_length * 0.5;
                kids.extend(self.child(origin, dir, parent_r * 1.2, len, max_length, level, index));
            }
        } else {
            // Side branches: more of them on long branches, shorter and more upright towards the tip.
            let base = p.branches as f32 * (1.0 + 0.3 * (pd.level as f32 - 1.0));
            let count = (base * (pd.length / pd.expected.max(0.01)).powf(0.5))
                .round()
                .clamp(2.0, 16.0) as usize;
            let first = if pd.parent.is_none() { 0.3 } else { 0.2 };
            let max_length = pd.length * p.length_ratio;
            for k in 0..count {
                let tl =
                    first + (0.95 - first) * (k as f32 + self.rng.range(0.2, 0.8)) / count as f32;
                let (origin, parent_dir, parent_r) = at(tl);
                let len = max_length
                    * (1.0 - if conifer { 0.6 } else { 0.5 } * tl)
                    * self.rng.range(0.8, 1.1);
                let dir = if conifer {
                    // Flat sprays: alternately left and right, in the plane of the branch.
                    let side = cross(parent_dir, [0.0, 1.0, 0.0]);
                    let side = if length(side) < 0.2 {
                        frame_around(parent_dir).0
                    } else {
                        normalize(side)
                    };
                    let sign = if k % 2 == 0 { 1.0 } else { -1.0 };
                    let a = self.rng.range(0.8, 1.05);
                    normalize(add(
                        add(mul(parent_dir, a.cos()), mul(side, a.sin() * sign)),
                        [0.0, -0.05, 0.0],
                    ))
                } else {
                    let azimuth = phase + k as f32 * GOLDEN + self.rng.range(-0.35, 0.35);
                    let angle = (p.branch_angle * (1.1 - 0.45 * tl) + self.rng.range(-8.0, 8.0))
                        .clamp(5.0, 95.0)
                        .to_radians();
                    let dir = spread(parent_dir, azimuth, angle);
                    // Twigs grow out and up, not down into the crown.
                    if dir[1] < -0.3 && !dead {
                        spread(parent_dir, azimuth + PI, angle)
                    } else {
                        dir
                    }
                };
                kids.extend(self.child(origin, dir, parent_r, len, max_length, level, index));
            }
        }
        kids
    }
}

/// Grows the branch skeleton: a trunk (or a bush's stems) and recursive limbs.
pub fn grow(p: &GrowParams) -> Skeleton {
    let mut grower = Grower {
        p,
        rng: Rng::new(p.seed),
        out: Vec::new(),
        segments: 0,
    };
    let lean = grower.rng.direction();
    let mut current: Vec<Pending> = Vec::new();
    if p.style == TreeStyle::Shrub {
        // Several stems from the ground, leaning out: the outer ones lower.
        let count = (p.branches + p.scaffold).clamp(3, 12);
        let phase = grower.rng.range(0.0, TAU);
        for k in 0..count {
            let azimuth = phase + k as f32 * GOLDEN;
            let tilt = (p.branch_angle * 0.55 * grower.rng.range(0.35, 1.2)).to_radians();
            let dir = [
                tilt.sin() * azimuth.cos(),
                tilt.cos(),
                tilt.sin() * azimuth.sin(),
            ];
            let offset = p.trunk_radius * grower.rng.range(0.5, 2.5);
            current.push(Pending {
                start: [azimuth.cos() * offset, 0.0, azimuth.sin() * offset],
                dir,
                length: p.height * grower.rng.range(0.75, 1.05) * (1.0 - 0.3 * tilt.min(1.0)),
                expected: p.height,
                radius: p.trunk_radius * grower.rng.range(0.7, 1.0),
                level: 1,
                uv_start: grower.rng.range(0.0, 3.0),
                broken: false,
                parent: None,
            });
        }
    } else {
        let direction = normalize([lean[0] * 0.06, 1.0, lean[2] * 0.06]);
        // A broadleaf trunk dissolves into its limbs below the top; a conifer's leader is the top.
        let trunk = if p.style == TreeStyle::Broadleaf {
            p.height * 0.82
        } else {
            p.height
        };
        current.push(Pending {
            start: [0.0; 3],
            dir: direction,
            length: trunk,
            expected: p.height,
            radius: p.trunk_radius,
            level: 0,
            uv_start: 0.0,
            broken: false,
            parent: None,
        });
    }
    while !current.is_empty() {
        let mut next = Vec::new();
        let mut parents_of_next = Vec::new();
        for pd in &current {
            let (points, dirs, radii) = grower.build(pd);
            grower.segments += (points.len() - 1) as u32;
            let index = grower.out.len();
            let kids = grower.children(pd, index, &points, &dirs, &radii);
            let terminal = pd.level + 1 >= p.levels || pd.broken;
            grower.out.push(Branch {
                points,
                radii,
                level: pd.level,
                terminal,
                uv_start: pd.uv_start,
                kind: 0,
            });
            if !kids.is_empty() {
                parents_of_next.push(index);
            }
            next.extend(kids);
        }
        // Spread what is left of the segment budget evenly: every parent loses the same share.
        let cost: u32 = next
            .iter()
            .map(|c| grower.steps(c.level, c.length) as u32)
            .sum();
        let left = p.max_segments.saturating_sub(grower.segments);
        if cost > left {
            let keep = left as f32 / cost.max(1) as f32;
            let mut rng = Rng::new(p.seed.wrapping_add(grower.out.len() as u32));
            next.retain(|_| rng.next() < keep);
        }
        // A parent whose children were all dropped carries the leaves itself.
        for parent in parents_of_next {
            if !next.iter().any(|c| c.parent == Some(parent)) {
                grower.out[parent].terminal = true;
            }
        }
        current = next;
    }
    let mut skeleton = Skeleton {
        branches: grower.out,
        height: p.height,
        conifer: p.style == TreeStyle::Conifer,
        crown_center: [0.0, p.height * 0.75, 0.0],
    };
    skeleton.crown_center = crown_of(&skeleton).0;
    skeleton
}

/// Tapered tubes around every branch (parallel-transport rings). Thin branches get fewer sides than
/// the trunk, so the triangles go where they show.
pub fn tubes(
    skeleton: &Skeleton,
    radial: u32,
    bark_scale: f32,
    min_level: u32,
    max_level: u32,
    (young, young_radius): (f32, f32),
) -> Part {
    let max_sides = radial.clamp(3, 16) as usize;
    let mut part = Part::new(
        "tubes",
        MaterialSpec::Solid {
            rgb: [0.4, 0.3, 0.2],
            roughness: 0.9,
        },
        [0.38, 0.27, 0.18],
    );
    // Young wood has not grown the bark of the trunk yet: a birch is white, its twigs are dark brown.
    let twig_tone = |radius: f32| {
        let k = young * (1.0 - smoothstep(young_radius * 0.6, young_radius * 1.6, radius));
        let [r, g, b] = lerp([1.0; 3], [0.13, 0.09, 0.075], k);
        [r, g, b, 1.0]
    };
    let thickest = skeleton
        .branches
        .iter()
        .map(|b| b.radii[0])
        .fold(0.0f32, f32::max)
        .max(1e-4);
    for branch in skeleton
        .branches
        .iter()
        .filter(|b| b.level >= min_level && b.level <= max_level && b.points.len() > 1)
    {
        let points = &branch.points;
        let min_sides = if max_sides >= 6 { 4 } else { 3 };
        let sides = ((max_sides as f32 * (branch.radii[0] / thickest).powf(0.4)).round() as usize)
            .clamp(min_sides.min(max_sides), max_sides);
        let base = part.positions.len() as u32;
        let mut frame_u = frame_around(normalize(sub(points[1], points[0]))).0;
        // The bark picture goes round the limb a whole number of times and its length follows the
        // limb's own girth, so the texels stay square: a twig is not a stretched trunk. (U repeats are
        // fixed per limb from its base, V accumulates with the girth along the way.)
        let base_girth = TAU * branch.radii[0].max(0.005);
        let u_repeats = (base_girth * bark_scale).round().max(1.0);
        let mut v = branch.uv_start;
        for (i, point) in points.iter().enumerate() {
            let tangent = if i + 1 < points.len() {
                normalize(sub(points[i + 1], *point))
            } else {
                normalize(sub(*point, points[i - 1]))
            };
            frame_u = normalize(sub(frame_u, mul(tangent, dot(frame_u, tangent))));
            let frame_v = cross(tangent, frame_u);
            if i > 0 {
                let girth = TAU * branch.radii[i].max(0.005);
                let tile = (girth / u_repeats).max(0.02);
                v += length(sub(*point, points[i - 1])) / tile;
            }
            for k in 0..=sides {
                let a = k as f32 / sides as f32 * TAU;
                let normal = add(mul(frame_u, a.cos()), mul(frame_v, a.sin()));
                let at = part.vertex(
                    add(*point, mul(normal, branch.radii[i])),
                    normal,
                    [k as f32 / sides as f32 * u_repeats, v],
                );
                if young > 0.0 {
                    part.set_color(at, twig_tone(branch.radii[i]));
                }
            }
        }
        let ring = (sides + 1) as u32;
        for i in 0..(points.len() as u32 - 1) {
            for k in 0..sides as u32 {
                let a = base + i * ring + k;
                part.quad(a, a + 1, a + 1 + ring, a + ring);
            }
        }
        // A rounded tip, so a branch does not end in an open, blunt ring.
        let last = points.len() - 1;
        let tangent = normalize(sub(points[last], points[last - 1]));
        let tip = part.vertex(
            add(points[last], mul(tangent, branch.radii[last] * 0.9)),
            tangent,
            [0.5 * u_repeats, v + 0.1],
        );
        if young > 0.0 {
            part.set_color(tip, twig_tone(branch.radii[last]));
        }
        let last_ring = base + last as u32 * ring;
        for k in 0..sides as u32 {
            part.triangle(last_ring + k, last_ring + k + 1, tip);
        }
    }
    part
}

/// How leaf cards are built.
#[derive(Debug, Clone, Copy)]
pub struct LeafCards {
    pub density: f32,
    pub size: f32,
    pub inner_share: f32,
    pub max_triangles: usize,
    /// Columns and rows of the leaf atlas (1 x 1 = one leaf shape); each card picks a cell.
    pub atlas: (u32, u32),
    /// Fold of the blade along its midrib, 0..1.
    pub fold: f32,
    /// How much the tip droops under its own weight, 0..1.
    pub droop: f32,
    /// Segments along the length (more = smoother curl).
    pub rows: u32,
    /// Atlas cell with the darkest leaf. Cards deep inside the crown pick it more often, which
    /// fakes the shade between leaves.
    pub shade_cell: Option<u32>,
    /// Atlas cell with the youngest, lightest leaf: the tips of the twigs pick it more often.
    pub young_cell: Option<u32>,
    /// Atlas cell of a dry or damaged leaf: a few in a hundred, never one leaf in eight.
    pub rare_cell: Option<u32>,
    /// Leaves per node of a twig (1 = single alternate leaves; 3-6 = the clusters at the end of
    /// short shoots that fill an oak's crown). Conifers ignore it.
    pub cluster: u32,
    /// The picture holds whole twigs (a sprig of leaves, a spray of needles): wide, flatter cards.
    pub twigs: bool,
    /// How much a conifer's sprays hang from the branch and turn their edge up, instead of lying flat, 0..1.
    pub hang: f32,
}

impl LeafCards {
    /// The cell roles of the library's 4 x 2 leaf atlases (dark mature, young, dry-edged); none for
    /// a single picture.
    pub fn library_cells(atlas: (u32, u32)) -> (Option<u32>, Option<u32>, Option<u32>) {
        if atlas == (4, 2) {
            (Some(4), Some(5), Some(6))
        } else if atlas.0 * atlas.1 > 1 {
            (Some(4.min(atlas.0 * atlas.1 - 1)), None, None)
        } else {
            (None, None, None)
        }
    }
}

/// How far one spray hangs, 0..1.2: neighbours differ, without drawing from the crown's own random numbers.
fn rng_hang(k: usize, seed: u32) -> f32 {
    1.2 * noise3([k as f32 * 3.7 + 0.5, 0.5, 0.5], seed.wrapping_add(41))
}

/// Leaf cards on the twigs. Each card is a **folded, drooping blade** (three vertices across,
/// `rows + 1` along) that shows one cell of the leaf atlas. Leaves grow alternately round the twig
/// (golden angle), turned out of the crown and up to the light, smaller towards the tip; conifers get
/// flat sprays of needles along their branches instead.
pub fn leaf_cards(skeleton: &Skeleton, p: LeafCards, seed: u32) -> Part {
    let mut part = Part::new(
        "leaves",
        MaterialSpec::Solid {
            rgb: [0.3, 0.5, 0.2],
            roughness: 0.8,
        },
        [0.28, 0.5, 0.2],
    );
    let (cols, atlas_rows) = (p.atlas.0.max(1), p.atlas.1.max(1));
    let cells = cols * atlas_rows;
    let rows = p.rows.max(1) as usize;
    let mut rng = Rng::new(seed.wrapping_add(777));
    let (center, radii) = crown_of(skeleton);
    let deepest = skeleton
        .branches
        .iter()
        .filter(|b| b.kind == 0)
        .map(|b| b.level)
        .max()
        .unwrap_or(0);
    // How many cards a branch gets before the budget is applied: the twigs carry the crown, the limbs
    // just below them a share, the trunk and the big limbs none.
    let share_of = |branch: &Branch| {
        if branch.kind != 0 {
            0.0
        } else if branch.terminal && (branch.level > 0 || deepest == 0) {
            1.0
        } else if skeleton.conifer {
            match branch.level {
                // The leader is green too, not a bare pole.
                0 if p.hang > 0.0 => 0.12,
                0 => 0.0,
                _ => 1.0,
            }
        } else if branch.level > 0 && branch.level + 1 >= deepest {
            p.inner_share
        } else {
            0.0
        }
    };
    let wanted = |branch: &Branch, share: f32| -> f32 {
        branch.length() * p.density * share * if skeleton.conifer { 1.6 } else { 1.0 }
    };
    // When the crown wants more cards than the triangle budget holds, every branch gives up the same
    // share (instead of the first branches taking all of it and leaving the rest bare).
    let total_wanted: f32 = skeleton
        .branches
        .iter()
        .map(|b| wanted(b, share_of(b)).clamp(0.0, 400.0))
        .sum();
    let card_budget = p.max_triangles as f32 / (rows as f32 * 4.0);
    let fit = if total_wanted > card_budget {
        card_budget / total_wanted
    } else {
        1.0
    };
    let (shade, young, rare) = (
        p.shade_cell.filter(|c| *c < cells),
        p.young_cell.filter(|c| *c < cells),
        p.rare_cell.filter(|c| *c < cells),
    );
    for branch in &skeleton.branches {
        let share = share_of(branch);
        if share <= 0.0 {
            continue;
        }
        let count = ((wanted(branch, share) * fit).ceil() as usize).clamp(1, 400);
        // Every twig has its own shade of green (sun and shade leaves, a yellower or bluer shoot).
        let tint = [
            rng.range(0.9, 1.05),
            rng.range(0.95, 1.04),
            rng.range(0.8, 1.0),
        ];
        let first = match (branch.level, branch.terminal) {
            (0, _) if skeleton.conifer => 0.84,
            (_, true) => 0.25,
            // Hanging sprays cover a limb nearly from the trunk on.
            _ if skeleton.conifer => 0.45 - 0.33 * p.hang,
            _ => 0.45,
        };
        let phase = rng.range(0.0, TAU);
        let cluster = if skeleton.conifer {
            1
        } else {
            p.cluster.clamp(1, 8) as usize
        };
        let sites = count.div_ceil(cluster).max(1);
        let mut site_t = 0.0;
        for k in 0..count {
            if part.triangle_count() >= p.max_triangles {
                part.pad_colors();
                return part;
            }
            let (site, j) = (k / cluster, k % cluster);
            // The last node of a twig is its tip: a rosette of leaves round the end.
            let tip_leaf = branch.terminal && !skeleton.conifer && site + 1 == sites && sites > 1;
            if j == 0 {
                site_t = if tip_leaf {
                    1.0
                } else {
                    first + (1.0 - first) * ((site as f32 + rng.range(0.15, 0.85)) / sites as f32)
                };
            }
            let t = site_t;
            let (mut at, tangent) = branch.at(t);
            // Where sprays hang, every third one lies on top of its limb: seen from above or the side the wood is covered.
            let covers = skeleton.conifer && p.hang > 0.0 && branch.level > 0 && k % 3 == 2;
            if covers {
                let last = branch.radii.len() - 1;
                at[1] += branch.radii[((t * last as f32) as usize).min(last)] * 0.8;
            }
            let rel = [
                (at[0] - center[0]) / radii[0],
                (at[1] - center[1]) / radii[1],
                (at[2] - center[2]) / radii[2],
            ];
            // Depth in the crown: 0 at the centre, 1 at the outer shell.
            let depth = length(rel).min(1.2);
            let outward = {
                let g = [rel[0] / radii[0], rel[1] / radii[1], rel[2] / radii[2]];
                if length(g) < 1e-4 {
                    [0.0, 1.0, 0.0]
                } else {
                    normalize(g)
                }
            };
            let (blade, light) = if skeleton.conifer {
                // Needle sprays: alternately left and right, forward along the branch, lying flat.
                let side = cross(tangent, [0.0, 1.0, 0.0]);
                let side = if length(side) < 0.2 {
                    frame_around(tangent).0
                } else {
                    normalize(side)
                };
                let sign = if k % 2 == 0 { 1.0 } else { -1.0 };
                let a = rng.range(0.55, 0.85);
                let blade = normalize(add(
                    add(mul(tangent, a.cos()), mul(side, a.sin() * sign)),
                    [0.0, -0.12 - p.hang * rng_hang(k, seed), 0.0],
                ));
                if covers {
                    let aside = mul(side, 0.22 * sign);
                    let along = normalize(add(add(tangent, aside), [0.0, 0.1, 0.0]));
                    (along, [0.0, 1.0, 0.0])
                } else if branch.level == 0 {
                    (spread(tangent, k as f32 * GOLDEN, 0.75), [0.0, 1.0, 0.0])
                } else {
                    (blade, [0.0, 1.0, 0.0])
                }
            } else {
                let azimuth = phase
                    + site as f32 * GOLDEN
                    + j as f32 * TAU / cluster as f32
                    + rng.range(-0.3, 0.3);
                let angle = if tip_leaf {
                    rng.range(0.3, 0.8)
                } else {
                    rng.range(0.7, 1.15)
                };
                let blade = spread(tangent, azimuth, angle);
                // Leaves turn to the light: out of the crown and up.
                let blade = normalize(add(blade, add(mul(outward, 0.35), [0.0, 0.25, 0.0])));
                (blade, normalize(add(mul(outward, 0.5), [0.0, 0.75, 0.0])))
            };
            // The blade's face looks towards the light, with a random roll.
            let mut face = sub(light, mul(blade, dot(light, blade)));
            if length(face) < 0.15 {
                face = frame_around(blade).0;
            }
            let face = normalize(face);
            let roll = rng.range(-0.6, 0.6)
                * if skeleton.conifer {
                    1.0 + 1.2 * p.hang
                } else {
                    1.0
                };
            let side0 = normalize(cross(blade, face));
            let face = normalize(add(mul(face, roll.cos()), mul(side0, roll.sin())));
            let side = normalize(cross(blade, face));
            let up = blade;
            let normal = normalize(add(mul(outward, 0.65), mul(face, 0.35)));
            // Smaller towards the tip (young leaves), a little larger on the inner, shaded shoots.
            let along = if skeleton.conifer {
                1.0 - 0.45 * t
            } else {
                1.0 - 0.35 * t * t
            };
            let leaf_size = p.size
                * along
                * rng.range(0.8, 1.2)
                * if branch.terminal { 1.0 } else { 1.12 }
                * if tip_leaf { 0.85 } else { 1.0 };
            let (w, l) = (leaf_size * 0.5, leaf_size);
            // The stalk: the blade starts a little off the twig.
            let at = add(at, mul(up, leaf_size * 0.08));
            let mut cell = (rng.next() * cells as f32) as u32 % cells;
            if let Some(rare) = rare {
                if cell == rare && rng.next() > 0.25 {
                    // Mostly another leaf: a dry one stays an exception.
                    cell =
                        (rare + 1 + (rng.next() * (cells - 1) as f32) as u32 % (cells - 1)) % cells;
                }
            }
            if let Some(young) = young {
                if branch.terminal && t > 0.8 && rng.next() < 0.6 {
                    cell = young;
                }
            }
            if let Some(dark) = shade {
                if rng.next() < ((0.95 - depth) / 0.5).clamp(0.0, 1.0) * 0.75 {
                    cell = dark;
                }
            }
            // Baked occlusion: leaves inside the crown and low in it are lit less.
            let vertical = ((at[1] - (center[1] - radii[1])) / (2.0 * radii[1])).clamp(0.0, 1.0);
            let occlusion = (0.58 + 0.42 * smoothstep(0.1, 1.0, depth)) * (0.84 + 0.16 * vertical);
            let tone = occlusion * rng.range(0.94, 1.05);
            let (cx, cy) = (cell % cols, cell / cols);
            let uv = |u: f32, v: f32| {
                [
                    (cx as f32 + u) / cols as f32,
                    // The picture's top row is the tip of the leaf.
                    (cy as f32 + 0.98 - v * 0.96) / atlas_rows as f32,
                ]
            };
            let curl = p.droop * rng.range(0.5, 1.2);
            // A twig card is a whole sprig: it bends less across than a single leaf.
            let fold = p.fold * rng.range(0.6, 1.2) * if p.twigs { 0.4 } else { 1.0 };
            let twist = rng.range(-0.25, 0.25);
            // Vertices: left edge, midrib, right edge for each row along the blade.
            let mut grid: Vec<[u32; 3]> = Vec::with_capacity(rows + 1);
            for r in 0..=rows {
                let t = r as f32 / rows as f32;
                // The blade is narrow at the stalk, widest around 40% and tapers to the tip.
                // A twig card stays a rectangle (its picture is a whole sprig, undistorted).
                let width = if p.twigs {
                    w
                } else {
                    w * (0.18 + 0.82 * (PI * t.powf(0.8)).sin().max(0.12))
                        * if r == 0 { 0.25 } else { 1.0 }
                };
                // Along the blade, the tip droops down (gravity) and twists a little.
                let droop_offset = mul([0.0, -1.0, 0.0], curl * l * t * t * 0.55);
                let centre = add(add(at, mul(up, l * t)), droop_offset);
                let side_t = normalize(add(side, mul(face, twist * t)));
                // Folded edges sit lower than the midrib: a shallow V section.
                let lift = mul(face, -fold * width * 0.55);
                let left = add(add(centre, mul(side_t, -width)), lift);
                let right = add(add(centre, mul(side_t, width)), lift);
                let a = part.vertex(left, normal, uv(0.0, t));
                let m = part.vertex(centre, normal, uv(0.5, t));
                let b = part.vertex(right, normal, uv(1.0, t));
                // Painted: the stalk is rigid (it follows its branch), the tip flutters most.
                let shade = tone * (0.92 + 0.08 * t);
                let paint = [
                    (shade * tint[0]).min(1.0),
                    (shade * tint[1]).min(1.0),
                    (shade * tint[2]).min(1.0),
                ];
                let flutter = t.powf(0.8);
                for v in [a, m, b] {
                    part.set_color(v, [paint[0], paint[1], paint[2], flutter]);
                }
                grid.push([a, m, b]);
            }
            for r in 0..rows {
                let (lo, hi) = (grid[r], grid[r + 1]);
                part.quad(lo[0], lo[1], hi[1], hi[0]);
                part.quad(lo[1], lo[2], hi[2], hi[1]);
            }
        }
    }
    part.pad_colors();
    part
}

/// A low-poly crown: overlapping blobs along the outer limbs that read as one crown, or tiered cones
/// round the trunk of a conifer.
pub fn leaf_blobs(skeleton: &Skeleton, size: f32, detail: u32, seed: u32) -> Part {
    let mut part = Part::new(
        "leaves",
        MaterialSpec::Solid {
            rgb: [0.3, 0.5, 0.2],
            roughness: 0.8,
        },
        [0.28, 0.5, 0.2],
    );
    let mut rng = Rng::new(seed.wrapping_add(31));
    if skeleton.conifer {
        cone_tiers(&mut part, skeleton, size, &mut rng);
        return part;
    }
    let (directions, faces) = icosphere(detail.clamp(1, 3));
    let blob = |part: &mut Part, center: V3, radius: f32, rng: &mut Rng| {
        let base = part.positions.len() as u32;
        let squash = rng.range(0.75, 0.95);
        for d in &directions {
            let wobble = 0.82 + 0.36 * noise3(add(mul(*d, 1.7), center), seed);
            let offset = [
                d[0] * radius * wobble,
                d[1] * radius * wobble * squash,
                d[2] * radius * wobble,
            ];
            part.vertex(add(center, offset), *d, [0.5, 0.5]);
        }
        for f in &faces {
            part.triangle(base + f[0], base + f[1], base + f[2]);
        }
    };
    for branch in skeleton
        .branches
        .iter()
        .filter(|b| b.terminal && b.kind == 0 && b.level > 0)
    {
        let reach = branch.length();
        let stops: &[f32] = if reach > size * 1.2 {
            &[0.5, 0.8, 1.0]
        } else {
            &[1.0]
        };
        for &t in stops {
            let (at, _) = branch.at(t);
            let radius = (size * 0.55 + reach * 0.22) * rng.range(0.85, 1.2) * (0.8 + 0.2 * t);
            blob(&mut part, at, radius, &mut rng);
        }
    }
    if part.is_empty() {
        // A trunk with no limbs: one blob on top.
        if let Some(top) = skeleton.branches.first().and_then(|b| b.points.last()) {
            blob(&mut part, *top, size * 1.2, &mut rng);
        }
    } else {
        // One blob in the heart of the crown, so the clumps close into a crown.
        let (center, radii) = crown_of(skeleton);
        let r = radii[0].min(radii[1]).min(radii[2]) * 0.85;
        blob(&mut part, center, r.max(size * 0.6), &mut rng);
    }
    part
}

/// Tiered cones round a conifer's trunk: wide and low at the bottom, narrow at the top.
fn cone_tiers(part: &mut Part, skeleton: &Skeleton, size: f32, rng: &mut Rng) {
    let Some(trunk) = skeleton
        .branches
        .iter()
        .find(|b| b.level == 0 && b.kind == 0)
    else {
        return;
    };
    let limbs: Vec<&Branch> = skeleton
        .branches
        .iter()
        .filter(|b| b.level == 1 && b.kind == 0)
        .collect();
    let axis_at = |y: f32| -> V3 {
        let pts = &trunk.points;
        for w in pts.windows(2) {
            if (w[0][1] <= y && y <= w[1][1]) || (w[1][1] <= y && y <= w[0][1]) {
                let k = (y - w[0][1]) / (w[1][1] - w[0][1]).abs().max(1e-5);
                return lerp(w[0], w[1], k.clamp(0.0, 1.0));
            }
        }
        [pts.last().unwrap()[0], y, pts.last().unwrap()[2]]
    };
    let top = trunk.points.last().unwrap()[1];
    let bottom = limbs
        .iter()
        .map(|b| b.points[0][1])
        .fold(top * 0.35, f32::min);
    // The reach of the lowest limbs (horizontal distance from the trunk to their tips).
    let reach = limbs
        .iter()
        .map(|b| {
            let tip = *b.points.last().unwrap();
            let axis = axis_at(b.points[0][1]);
            ((tip[0] - axis[0]).powi(2) + (tip[2] - axis[2]).powi(2)).sqrt()
        })
        .fold(size * 0.8, f32::max);
    let tiers = ((top - bottom) / (size * 1.1).max(0.2))
        .round()
        .clamp(3.0, 6.0) as usize;
    let span = (top - bottom) / tiers as f32;
    let sides = 7usize;
    for i in 0..tiers {
        let f = i as f32 / tiers as f32;
        let base_y = bottom + span * i as f32 * 0.95;
        let radius = (reach * (1.0 - f).powf(0.85) + size * 0.25) * rng.range(0.92, 1.05);
        let height = span * 1.9 + radius * 0.25;
        let centre = axis_at(base_y);
        let axis = axis_at((base_y + height).min(top));
        let apex = [axis[0], base_y + height, axis[2]];
        let ring_y = base_y - radius * 0.12;
        let twist = rng.range(0.0, TAU);
        let a = part.vertex(apex, [0.0, 1.0, 0.0], [0.5, 1.0]);
        let mut ring = Vec::with_capacity(sides);
        for k in 0..sides {
            let ang = twist + k as f32 / sides as f32 * TAU;
            let r = radius * rng.range(0.88, 1.08);
            let pos = [
                centre[0] + ang.cos() * r,
                ring_y + rng.range(-0.06, 0.04) * radius,
                centre[2] + ang.sin() * r,
            ];
            let normal = normalize([ang.cos(), 0.6, ang.sin()]);
            ring.push(part.vertex(pos, normal, [k as f32 / sides as f32, 0.0]));
        }
        let bottom_centre = part.vertex(
            [centre[0], ring_y + radius * 0.18, centre[2]],
            [0.0, -1.0, 0.0],
            [0.5, 0.5],
        );
        for k in 0..sides {
            let (r0, r1) = (ring[k], ring[(k + 1) % sides]);
            part.triangle(a, r1, r0);
            part.triangle(bottom_centre, r0, r1);
        }
    }
}
