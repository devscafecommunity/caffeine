//! Foliage as separate stages, each one independent of the others and of the wood:
//!
//! 1. [`twigs`] grows fine shoots on the thin wood of a skeleton. The result is a skeleton of its own, so it gets
//!    its own tubes, part and material.
//! 2. [`leaf_sites`] decides **where** leaves grow on a skeleton (phyllotaxis) and which way they face. No mesh.
//! 3. [`leaf`] models **one** leaf: outline, fold, droop and stalk.
//! 4. [`place`] copies any leaf mesh to the sites, with a tint per leaf and the shade of the crown.
//!
//! The placed leaves are a mesh of their own: the part they feed has its own material and texture.

use super::graph::PointInst;
use super::mesh::*;
use super::tree::{Branch, LeafCards, Skeleton};
use std::f32::consts::{PI, TAU};

/// The golden angle: successive shoots round a stem never line up.
const GOLDEN: f32 = 2.399_963;

/// Two axes across `axis`.
fn across(axis: V3) -> (V3, V3) {
    let helper = if axis[1].abs() < 0.95 {
        [0.0, 1.0, 0.0]
    } else {
        [1.0, 0.0, 0.0]
    };
    let u = normalize(cross(axis, helper));
    (u, cross(axis, u))
}

/// `axis` tilted by `angle` towards the `azimuth` round it.
fn tilted(axis: V3, azimuth: f32, angle: f32) -> V3 {
    let (u, v) = across(axis);
    let around = add(mul(u, azimuth.cos()), mul(v, azimuth.sin()));
    normalize(add(mul(axis, angle.cos()), mul(around, angle.sin())))
}

/// The radius of a branch at `t`, by index along the polyline like [`Branch::at`].
fn radius_at(branch: &Branch, t: f32) -> f32 {
    let last = branch.radii.len() - 1;
    let f = t.clamp(0.0, 1.0) * last as f32;
    let i = (f as usize).min(last.saturating_sub(1));
    let next = (i + 1).min(last);
    branch.radii[i] + (branch.radii[next] - branch.radii[i]) * (f - i as f32)
}

#[derive(Debug, Clone, Copy)]
pub struct ShootParams {
    pub length: f32,
    pub thickness: f32,
    pub bend: f32,
    /// Side shoots, alternately left and right.
    pub shoots: u32,
    /// Length of the lowest side shoot as a share of the main one.
    pub shoot_length: f32,
    /// Degrees from the main shoot.
    pub shoot_angle: f32,
    /// How far side shoots leave the plane of the main one, 0..1.
    pub depth: f32,
    pub start: f32,
    pub seed: u32,
    /// How much side shoots differ in length and angle, and how many are missing, 0..1.
    pub uneven: f32,
}

/// One shoot standing on the origin with side shoots left and right: the wood of a twig to look at from the front.
pub fn shoot(p: &ShootParams) -> Skeleton {
    let mut rng = Rng::new(p.seed.wrapping_add(613));
    let mut grow = |from: V3, dir: V3, length: f32, radius: f32, bend: V3, level: u32| {
        const STEPS: usize = 6;
        let (mut points, mut radii) = (vec![from], vec![radius]);
        let (mut at, mut heading) = (from, dir);
        for s in 1..=STEPS {
            let wander = mul(rng.direction(), 0.06);
            heading = normalize(add(heading, add(mul(bend, 1.0 / STEPS as f32), wander)));
            at = add(at, mul(heading, length / STEPS as f32));
            points.push(at);
            radii.push(radius * (1.0 - 0.75 * s as f32 / STEPS as f32));
        }
        Branch {
            points,
            radii,
            level,
            terminal: true,
            uv_start: rng.next() * 4.0,
            kind: 0,
        }
    };
    let hand = if p.seed.is_multiple_of(2) { 1.0 } else { -1.0 };
    let main = grow(
        [0.0; 3],
        [0.0, 1.0, 0.0],
        p.length,
        p.thickness,
        [hand * p.bend, 0.0, 0.0],
        0,
    );
    let mut turns = Rng::new(p.seed.wrapping_add(71));
    let mut branches = vec![main];
    for k in 0..p.shoots {
        let t = p.start + (0.92 - p.start) * (k as f32 + turns.range(0.3, 0.7)) / p.shoots as f32;
        let (from, along) = branches[0].at(t);
        let radius = radius_at(&branches[0], t) * 0.6;
        let side = if k % 2 == 0 { hand } else { -hand };
        let angle = p.shoot_angle.to_radians() * turns.range(0.85, 1.15);
        let out = normalize([side, 0.0, p.depth * turns.range(-1.0, 1.0)]);
        let dir = normalize(add(mul(along, angle.cos()), mul(out, angle.sin())));
        let length = p.length * p.shoot_length * (1.0 - 0.65 * t) * turns.range(0.8, 1.15);
        // Its own dice, so an even shoot stays what it was.
        let mut odds = Rng::new(p.seed.wrapping_add(409 + k * 37));
        if odds.next() < p.uneven * 0.25 {
            continue;
        }
        let length = length * (1.0 - p.uneven * 0.65 * odds.next());
        let stray = mul(odds.direction(), p.uneven * 0.3);
        let dir = normalize(add(dir, stray));
        branches.push(grow(from, dir, length, radius, mul(along, 0.35), 1));
    }
    Skeleton {
        branches,
        height: p.length,
        conifer: false,
        crown_center: [0.0, p.length * 0.5, 0.0],
    }
}

#[derive(Debug, Clone, Copy)]
pub struct TwigParams {
    /// Shoots per metre of thin wood.
    pub density: f32,
    /// Length of a shoot in metres.
    pub length: f32,
    /// Angle from the parent, in degrees.
    pub angle: f32,
    /// Wood thicker than this share of the trunk's radius carries no shoots.
    pub max_parent: f32,
    pub thickness: f32,
    /// Turn towards the light, negative to hang.
    pub lift: f32,
    pub budget: u32,
    pub seed: u32,
}

/// Fine shoots on the thin wood of `wood`. Only the shoots are returned.
pub fn twigs(wood: &Skeleton, p: &TwigParams) -> Skeleton {
    let trunk = wood
        .branches
        .iter()
        .filter(|b| b.kind == 0)
        .flat_map(|b| b.radii.iter().copied())
        .fold(0.0f32, f32::max);
    let limit = trunk * p.max_parent;
    let mut rng = Rng::new(p.seed.wrapping_add(4099));
    let mut starts: Vec<(V3, V3, f32, u32)> = Vec::new();
    for branch in wood.branches.iter().filter(|b| b.kind == 0 && b.level > 0) {
        let sites = (branch.length() * p.density).ceil().max(1.0) as usize;
        let phase = rng.range(0.0, TAU);
        for k in 0..sites {
            let t = (k as f32 + rng.range(0.2, 0.8)) / sites as f32;
            let radius = radius_at(branch, t);
            if radius > limit {
                continue;
            }
            let (at, along) = branch.at(t);
            let angle = p.angle.to_radians() * rng.range(0.75, 1.25);
            let dir = tilted(along, phase + k as f32 * GOLDEN, angle);
            starts.push((at, dir, radius, branch.level + 1));
        }
        // The shoot that carries the branch on past its end.
        if branch.radii.last().is_some_and(|r| *r <= limit) {
            let (at, along) = branch.at(1.0);
            starts.push((at, along, *branch.radii.last().unwrap(), branch.level + 1));
        }
    }
    let keep = (p.budget as f32 / starts.len().max(1) as f32).min(1.0);
    let mut out = Skeleton {
        branches: Vec::new(),
        height: wood.height,
        conifer: false,
        crown_center: wood.crown_center,
    };
    let mut owed = 0.0;
    for (at, dir, radius, level) in starts {
        // Thinned evenly, so a small budget gives a sparser crown and not a bare side.
        owed += keep;
        if owed < 1.0 {
            continue;
        }
        owed -= 1.0;
        let length = p.length * rng.range(0.6, 1.25);
        let base = (radius * 0.7).min(p.thickness);
        let bend = mul(rng.direction(), 0.22);
        let (mut points, mut radii) = (vec![at], vec![base]);
        let (mut pos, mut heading) = (at, dir);
        for s in 1..=2 {
            heading = normalize(add(heading, add(bend, [0.0, p.lift * 0.35, 0.0])));
            pos = add(pos, mul(heading, length / 2.0));
            points.push(pos);
            radii.push(base * (1.0 - 0.4 * s as f32));
        }
        out.branches.push(Branch {
            points,
            radii,
            level,
            terminal: true,
            uv_start: rng.next() * 4.0,
            kind: 0,
        });
    }
    out
}

/// How leaves sit round a shoot.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Phyllotaxis {
    /// One leaf per node, left then right (elm, beech).
    Alternate,
    /// One leaf per node on a golden-angle spiral (oak, cherry).
    Spiral,
    /// Pairs, each at right angles to the last (maple, ash).
    Opposite,
    /// Three or more round each node.
    Whorled,
}

impl Phyllotaxis {
    pub const LABELS: [&'static str; 4] = ["Alternate", "Spiral", "Opposite", "Whorled"];

    pub fn from_index(index: usize) -> Self {
        [
            Phyllotaxis::Alternate,
            Phyllotaxis::Spiral,
            Phyllotaxis::Opposite,
            Phyllotaxis::Whorled,
        ][index.min(3)]
    }

    fn per_node(self) -> usize {
        match self {
            Phyllotaxis::Alternate | Phyllotaxis::Spiral => 1,
            Phyllotaxis::Opposite => 2,
            Phyllotaxis::Whorled => 4,
        }
    }

    fn azimuth(self, node: usize, leaf: usize) -> f32 {
        match self {
            Phyllotaxis::Alternate => node as f32 * PI,
            Phyllotaxis::Spiral => node as f32 * GOLDEN,
            Phyllotaxis::Opposite => node as f32 * PI * 0.5 + leaf as f32 * PI,
            Phyllotaxis::Whorled => node as f32 * PI * 0.25 + leaf as f32 * PI * 0.5,
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct SiteParams {
    pub arrangement: Phyllotaxis,
    /// Nodes per metre of shoot.
    pub density: f32,
    pub angle: f32,
    /// How much a leaf turns its face to the light, 0..1.
    pub light: f32,
    /// Where on the shoot the leaves start, 0..1.
    pub start: f32,
    pub variation: f32,
    pub budget: u32,
    pub seed: u32,
    /// For a card seen from the front: leaves spread to the sides and face the viewer (+Z), not the sky.
    pub to_viewer: bool,
}

/// The turn round the leaf's own axis that points its face (+Z) as near to `light` as it goes.
fn facing(dir: V3, light: V3) -> f32 {
    let x = super::ops::rotate_up_to([1.0, 0.0, 0.0], dir);
    let z = super::ops::rotate_up_to([0.0, 0.0, 1.0], dir);
    dot(light, x).atan2(dot(light, z))
}

#[derive(Debug, Clone, Copy)]
pub struct GroundParams {
    pub count: u32,
    pub radius: f32,
    /// How far above the ground the highest lies, in metres.
    pub lift: f32,
    /// 0 lies flat, 1 stands up here and there.
    pub tilt: f32,
    pub scale: [f32; 2],
    pub seed: u32,
}

/// Leaves that lie on the ground in a round patch, denser in the middle, each its own way: `normal` along the blade, the
/// face up (a few lie on it).
pub fn ground_sites(p: &GroundParams) -> Vec<PointInst> {
    let mut rng = Rng::new(p.seed.wrapping_add(4021));
    (0..p.count)
        .map(|_| {
            let angle = rng.range(0.0, TAU);
            let away = p.radius * rng.next().powf(0.7);
            let height = 0.004 + p.lift * rng.next().powi(2);
            let heading = rng.range(0.0, TAU);
            let rise = p.tilt * rng.range(-0.25, 0.9);
            let along = normalize([heading.cos(), rise, heading.sin()]);
            let side = if rng.next() < 0.3 { -1.0 } else { 1.0 };
            let lean = mul(rng.direction(), p.tilt * 0.6);
            PointInst {
                position: [away * angle.cos(), height, away * angle.sin()],
                normal: along,
                scale: rng.range(p.scale[0], p.scale[1]),
                yaw: facing(along, normalize(add([0.0, side, 0.0], lean))),
            }
        })
        .collect()
}

/// Where leaves grow: on the leaf-bearing (terminal) shoots, `normal` along the blade and `yaw` turning its face.
pub fn leaf_sites(shoots: &Skeleton, p: &SiteParams) -> Vec<PointInst> {
    let mut rng = Rng::new(p.seed.wrapping_add(777));
    let center = shoots.crown_center;
    let mut sites = Vec::new();
    for branch in shoots.branches.iter().filter(|b| b.kind == 0 && b.terminal) {
        let nodes = ((branch.length() * (1.0 - p.start) * p.density).round() as usize).max(1);
        let mut phase = rng.range(0.0, TAU);
        if p.to_viewer {
            phase = PI * 0.5 + (phase / TAU - 0.5) * 0.6;
        }
        for node in 0..nodes {
            // The last node is the tip of the shoot.
            let t = p.start + (1.0 - p.start) * (node + 1) as f32 / nodes as f32;
            let (at, along) = branch.at(t);
            for leaf in 0..p.arrangement.per_node() {
                let azimuth = phase + p.arrangement.azimuth(node, leaf) + rng.range(-0.25, 0.25);
                let spread = if node + 1 == nodes { 0.55 } else { 1.0 };
                let angle = p.angle.to_radians() * spread * rng.range(0.8, 1.2);
                let blade = tilted(along, azimuth, angle);
                let out = normalize(add(sub(at, center), [0.0, 1e-3, 0.0]));
                let light = normalize(add(mul(out, 0.45), [0.0, 0.9, 0.0]));
                let (light, normal) = match p.to_viewer {
                    true => ([0.0, 0.0, 1.0], blade),
                    false => (light, normalize(add(blade, mul(out, 0.25 * p.light)))),
                };
                let free = rng.range(-PI, PI);
                let yaw = facing(normal, light) + free * (1.0 - p.light) + rng.range(-0.35, 0.35);
                sites.push(PointInst {
                    position: at,
                    normal,
                    scale: (1.0 - 0.25 * t) * rng.range(1.0 - p.variation, 1.0 + p.variation),
                    yaw,
                });
            }
        }
    }
    let keep = (p.budget as f32 / sites.len().max(1) as f32).min(1.0);
    let mut owed = 0.0;
    sites.retain(|_| {
        owed += keep;
        let kept = owed >= 1.0;
        if kept {
            owed -= 1.0;
        }
        kept
    });
    sites
}

/// The outline of a leaf.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outline {
    /// The full picture: a cut-out texture draws the outline.
    Card,
    Ovate,
    Lanceolate,
    /// Widest near the tip.
    Obovate,
    Heart,
}

impl Outline {
    pub const LABELS: [&'static str; 5] = [
        "Card (texture cuts it)",
        "Ovate",
        "Lanceolate",
        "Obovate",
        "Heart",
    ];

    pub fn from_index(index: usize) -> Self {
        [
            Outline::Card,
            Outline::Ovate,
            Outline::Lanceolate,
            Outline::Obovate,
            Outline::Heart,
        ][index.min(4)]
    }

    /// Half width, 0..1, at `t` along the blade.
    fn half_width(self, t: f32) -> f32 {
        let bump = |peak: f32| (PI * t.powf(0.5f32.ln() / peak.ln())).sin().max(0.0);
        match self {
            Outline::Card => 1.0,
            Outline::Ovate => bump(0.4),
            Outline::Lanceolate => bump(0.35).powf(1.3),
            Outline::Obovate => bump(0.65),
            Outline::Heart => bump(0.25).powf(0.8),
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct LeafParams {
    pub outline: Outline,
    pub length: f32,
    /// Width as a share of the length.
    pub width: f32,
    pub fold: f32,
    pub droop: f32,
    /// Bare stalk as a share of the length.
    pub stalk: f32,
    pub rows: u32,
}

/// One leaf: its stalk at the origin, the blade along +Y, its upper face towards +Z. Pictures are read from the top
/// down and drawn with the stalk at the bottom, so `v` is 1 at the stalk and 0 at the tip.
pub fn leaf(p: &LeafParams) -> Part {
    let mut part = Part::new(
        "leaves",
        MaterialSpec::Solid {
            rgb: [0.28, 0.48, 0.18],
            roughness: 0.75,
        },
        [0.28, 0.48, 0.18],
    );
    let rows = p.rows.max(2);
    let half = p.length * p.width * 0.5;
    let mut previous: Option<[u32; 3]> = None;
    for r in 0..=rows {
        let t = r as f32 / rows as f32;
        let share = p.outline.half_width(t);
        let w = half * share;
        let y = p.length * (p.stalk + t);
        let z = -p.droop * p.length * 0.45 * t * t;
        let edge = z + p.fold * w * 0.8;
        // Each half faces a little away from the fold.
        let n = |side: f32| normalize([side * p.fold * 0.6, p.droop * 0.7 * t, 1.0]);
        let ids = if share < 1e-3 {
            let v = part.vertex([0.0, y, z], n(0.0), [0.5, 1.0 - t]);
            [v, v, v]
        } else {
            [
                part.vertex([-w, y, edge], n(1.0), [0.5 - 0.5 * share, 1.0 - t]),
                part.vertex([0.0, y, z], n(0.0), [0.5, 1.0 - t]),
                part.vertex([w, y, edge], n(-1.0), [0.5 + 0.5 * share, 1.0 - t]),
            ]
        };
        for v in ids {
            // The stalk is rigid, the tip flutters.
            part.set_color(v, [1.0, 1.0, 1.0, t.powf(0.8)]);
        }
        if let Some(low) = previous {
            for (a, b, c, d) in [
                (low[0], low[1], ids[1], ids[0]),
                (low[1], low[2], ids[2], ids[1]),
            ] {
                if a != b {
                    part.triangle(a, b, c);
                }
                if c != d {
                    part.triangle(a, c, d);
                }
            }
        }
        previous = Some(ids);
    }
    part
}

#[derive(Debug, Clone, Copy)]
pub struct PlaceParams {
    /// Colour difference from leaf to leaf, 0..1.
    pub variation: f32,
    /// How dark the inside of the crown gets, 0..1.
    pub shade: f32,
    /// Triangles at most: the leaves are thinned evenly and the rest grow to keep the cover.
    pub budget: u32,
    /// Columns and rows of the texture: every leaf shows one cell.
    pub atlas: (u32, u32),
    pub seed: u32,
    /// How much the normals lean to the outside, so a crown is lit as one volume; 0 for leaves that lie about.
    pub round: f32,
}

/// Copies `template` to every site as one mesh (a crown is one draw, not thousands of entities).
pub fn place(template: &Part, sites: &[PointInst], p: &PlaceParams) -> Part {
    let mut out = Part::new(&template.name, template.material.clone(), template.preview);
    out.surface = template.surface.clone();
    if template.is_empty() || sites.is_empty() {
        return out;
    }
    let (mut lo, mut hi) = ([f32::MAX; 3], [f32::MIN; 3]);
    for site in sites {
        for k in 0..3 {
            lo[k] = lo[k].min(site.position[k]);
            hi[k] = hi[k].max(site.position[k]);
        }
    }
    let center = lerp(lo, hi, 0.5);
    let radii = [0, 1, 2].map(|k| ((hi[k] - lo[k]) * 0.5).max(0.05));
    let room = p.budget as f32 / template.triangle_count() as f32;
    let keep = (room / sites.len() as f32).min(1.0);
    let grow = keep.max(0.05).sqrt().recip();
    let (cols, rows) = (p.atlas.0.max(1), p.atlas.1.max(1));
    let cells = cols * rows;
    let (_, _, dry) = LeafCards::library_cells((cols, rows));
    let mut rng = Rng::new(p.seed.wrapping_add(1213));
    let mut owed = 0.0;
    for site in sites {
        owed += keep;
        if owed < 1.0 {
            continue;
        }
        owed -= 1.0;
        let rel = [0, 1, 2].map(|k| (site.position[k] - center[k]) / radii[k]);
        let depth = length(rel).min(1.0);
        let light = (0.55 * depth + 0.45 * (rel[1] * 0.5 + 0.5)).clamp(0.0, 1.0);
        let tone = (1.0 - p.shade * (1.0 - light)) * (1.0 - p.variation * 0.3 * rng.next());
        // Sun leaves are yellower, shade leaves bluer.
        let warm = p.variation * rng.range(-0.5, 0.5);
        let tint = [
            tone * (1.0 - 0.1 * p.variation + warm * 0.5),
            tone,
            tone * (1.0 - 0.2 * p.variation - warm * 0.5),
        ];
        let mut cell = (rng.next() * cells as f32) as u32 % cells;
        // The dry leaf of a library atlas stays an exception.
        if dry == Some(cell) && rng.next() > 0.15 {
            cell = (cell + 1) % cells;
        }
        let (cx, cy) = (cell % cols, cell / cols);
        let outward = normalize(add(rel, [0.0, 1e-3, 0.0]));
        let turn = |v: V3| super::ops::rotate_up_to(super::ops::rotate_y(v, site.yaw), site.normal);
        let base = out.positions.len() as u32;
        for i in 0..template.positions.len() {
            let local = mul(template.positions[i], site.scale * grow);
            // Normals lean to the crown's surface, so it is lit as a volume and not as confetti.
            let normal = normalize(add(
                mul(turn(template.normals[i]), 0.55),
                mul(outward, 0.6 * p.round),
            ));
            let uv = template.uvs[i];
            let v = out.vertex(
                add(site.position, turn(local)),
                normal,
                [
                    (cx as f32 + uv[0]) / cols as f32,
                    (cy as f32 + uv[1]) / rows as f32,
                ],
            );
            let paint = template.colors.get(i).copied().unwrap_or([1.0; 4]);
            out.set_color(
                v,
                [
                    (paint[0] * tint[0]).clamp(0.0, 1.0),
                    (paint[1] * tint[1]).clamp(0.0, 1.0),
                    (paint[2] * tint[2]).clamp(0.0, 1.0),
                    paint[3],
                ],
            );
        }
        out.indices
            .extend(template.indices.iter().map(|i| i + base));
    }
    out
}
