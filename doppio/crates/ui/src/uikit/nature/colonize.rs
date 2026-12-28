//! Trees grown by **space colonization**, sized by a **growth curve** and thickened by the **pipe model**.
//!
//! * A cloud of attraction points fills the crown (an envelope with gaps cut by noise, so crowns are not solid).
//!   The tree starts as a trunk and each iteration every branch tip grows towards the mean direction of the points
//!   that are closest to it; a point is removed when a branch reaches it (Runions et al.). Branches therefore
//!   compete for space: they fork where the crown is wide, leave gaps and reach round each other.
//! * Size follows a Chapman-Richards curve `A (1 - e^(-k t))^p` of the age, so a young tree is slender and a
//!   mature one fills its crown.
//! * Thickness follows Leonardo's rule `R_parent^e = sum R_child^e` (e about 2.2 in real trees), computed from the
//!   tips down and then scaled so the trunk has the requested radius: limbs and twigs follow from it.

use super::mesh::*;
use super::tree::{Branch, CrownShape, Skeleton, TreeStyle};
use std::collections::HashMap;

#[derive(Debug, Clone)]
pub struct ColonyParams {
    pub height: f32,
    pub trunk_radius: f32,
    /// Where the crown starts on the trunk, 0..1 of the height.
    pub crown_base: f32,
    /// Crown width as a share of the height.
    pub crown_width: f32,
    pub shape: CrownShape,
    /// Attraction points at full size.
    pub points: u32,
    /// How far a tip senses points, as a share of the crown's radius.
    pub reach: f32,
    pub step: f32,
    pub gnarl: f32,
    /// Pull towards the light (up).
    pub tropism: f32,
    /// Gravity on thin, long branches.
    pub droop: f32,
    /// How much of the crown is cut away as gaps, 0..1.
    pub gaps: f32,
    /// Leonardo's exponent.
    pub exponent: f32,
    pub flare: f32,
    pub age: f32,
    pub seed: u32,
    pub max_nodes: u32,
    /// The crown is made of this many rounded masses of leaves with air between them; 0 is one smooth volume.
    pub masses: u32,
    /// How far the outline strays from the crown shape: sides of unequal width, a top that is not in the middle, 0..1.
    pub uneven: f32,
    /// How far the trunk runs on into the crown before it dissolves into limbs, 0..1 of the crown's height.
    pub leader: f32,
}

impl Default for ColonyParams {
    fn default() -> Self {
        ColonyParams {
            height: 9.0,
            trunk_radius: 0.3,
            crown_base: 0.3,
            crown_width: 0.9,
            shape: CrownShape::Round,
            points: 900,
            reach: 0.55,
            step: 0.0,
            gnarl: 0.35,
            tropism: 0.18,
            droop: 0.12,
            gaps: 0.3,
            exponent: 2.0,
            flare: 0.8,
            age: 80.0,
            seed: 1,
            max_nodes: 3500,
            masses: 0,
            uneven: 0.0,
            leader: 0.0,
        }
    }
}

/// Chapman-Richards growth, as the share of the mature size reached at `age` years (about 1 at 120).
pub fn maturity(age: f32) -> f32 {
    let f = |t: f32| (1.0 - (-0.04 * t.max(0.0)).exp()).powf(1.6);
    (f(age) / f(120.0)).clamp(0.02, 1.1)
}

/// The rounded masses a crown is made of: a big limb carries each. (centre, radius)
fn leaf_masses(p: &ColonyParams, top: f32, crown_h: f32, radius: f32) -> Vec<(V3, f32)> {
    let mut rng = Rng::new(p.seed.wrapping_add(3301));
    let phase = rng.range(0.0, std::f32::consts::TAU);
    (0..p.masses)
        .map(|k| {
            let r = ((k as f32 + rng.range(0.2, 0.8)) / p.masses as f32).clamp(0.08, 0.92);
            let envelope = p.shape.envelope(TreeStyle::Broadleaf, r);
            let a = phase + k as f32 * 2.399_963 + rng.range(-0.4, 0.4);
            let away = radius * envelope * rng.range(0.55, 1.05) * (1.0 - 0.45 * r * r);
            let size = radius * rng.range(0.24, 0.46);
            ([away * a.cos(), top + r * crown_h, away * a.sin()], size)
        })
        .collect()
}

struct Node {
    pos: V3,
    parent: Option<usize>,
    dir: V3,
}

fn cell(p: V3, size: f32) -> (i32, i32, i32) {
    (
        (p[0] / size).floor() as i32,
        (p[1] / size).floor() as i32,
        (p[2] / size).floor() as i32,
    )
}

pub fn grow(p: &ColonyParams) -> Skeleton {
    let mut rng = Rng::new(p.seed);
    let m = maturity(p.age);
    let height = (p.height * m).max(0.5);
    let trunk_r = (p.trunk_radius * m.powf(1.4)).max(0.01);
    let top = height * p.crown_base.clamp(0.05, 0.9);
    let crown_h = (height - top).max(0.2);
    let width = (height * p.crown_width * (0.3 + 0.7 * m * m)).max(0.3);
    let radius = width * 0.5;
    let step = if p.step > 0.0 {
        p.step
    } else {
        (height / 34.0).clamp(0.08, 0.5)
    };

    // The trunk: a gently wandering column up to where the crown starts.
    let mut nodes = vec![Node {
        pos: [0.0, 0.0, 0.0],
        parent: None,
        dir: [0.0, 1.0, 0.0],
    }];
    let phase = rng.range(0.0, 100.0);
    // Without a leader the first mass of leaves to one side bends the whole trunk over.
    let trunk_top = top + crown_h * p.leader.clamp(0.0, 0.9);
    while nodes.last().unwrap().pos[1] < trunk_top {
        let last = nodes.len() - 1;
        let y = nodes[last].pos[1];
        let sway = |axis: f32| (noise3([y * 0.45, axis, phase], p.seed) - 0.5) * p.gnarl * 0.9;
        let d = normalize([sway(1.0), 1.0, sway(7.0)]);
        let pos = add(nodes[last].pos, mul(d, step));
        nodes.push(Node {
            pos,
            parent: Some(last),
            dir: d,
        });
    }

    // Attraction points in the crown, with gaps cut by noise.
    let count = ((p.points as f32) * (0.3 + 0.7 * m)) as usize;
    let mut attractors: Vec<V3> = Vec::with_capacity(count);
    let offset = [
        rng.range(-40.0, 40.0),
        rng.range(-40.0, 40.0),
        rng.range(-40.0, 40.0),
    ];
    let masses = leaf_masses(p, top, crown_h, radius);
    let stretch = |a: f32| {
        let around = [a.cos() * 0.8 + 9.0, phase, a.sin() * 0.8 + 9.0];
        1.0 + p.uneven * 1.8 * (noise3(around, p.seed.wrapping_add(17)) - 0.5)
    };
    let mut guard = 0;
    while attractors.len() < count && guard < count * 30 {
        guard += 1;
        let q = if masses.is_empty() {
            let r = rng.next();
            let envelope = p.shape.envelope(TreeStyle::Broadleaf, r);
            let a = rng.range(0.0, std::f32::consts::TAU);
            let rad = radius * envelope * rng.next().sqrt() * stretch(a);
            [rad * a.cos(), top + r * crown_h, rad * a.sin()]
        } else {
            // Points fill the masses themselves, so these make the outline; big ones get more.
            let (at, size) = masses[(rng.next() * masses.len() as f32) as usize % masses.len()];
            if rng.next() > (size / (radius * 0.46)).powi(2) {
                continue;
            }
            let out = mul(rng.direction(), size * rng.next().cbrt());
            let q = add(at, [out[0], out[1] * 0.75, out[2]]);
            let wide = stretch(q[2].atan2(q[0]));
            [q[0] * wide, q[1].max(top * 0.9), q[2] * wide]
        };
        let n = fbm3(add(mul(q, 0.9 / radius.max(0.5)), offset), p.seed, 3);
        if n < p.gaps * 0.8 {
            continue;
        }
        attractors.push(q);
    }

    let kill = step * 1.6;
    let mut influence = (radius * p.reach).max(step * 4.0);
    let mut stalled = 0;
    // Each node's children so far: the trunk is already a chain.
    let mut forks: Vec<Vec<usize>> = (1..nodes.len()).map(|next| vec![next]).collect();
    forks.push(Vec::new());
    for _ in 0..600 {
        if attractors.is_empty() || nodes.len() >= p.max_nodes as usize {
            break;
        }
        let mut grid: HashMap<(i32, i32, i32), Vec<usize>> = HashMap::new();
        for (i, n) in nodes.iter().enumerate() {
            grid.entry(cell(n.pos, influence)).or_default().push(i);
        }
        let mut pull: HashMap<usize, V3> = HashMap::new();
        for a in &attractors {
            let c = cell(*a, influence);
            let mut best: Option<(usize, f32)> = None;
            for dz in -1..=1 {
                for dy in -1..=1 {
                    for dx in -1..=1 {
                        if let Some(list) = grid.get(&(c.0 + dx, c.1 + dy, c.2 + dz)) {
                            for &i in list {
                                let d = length(sub(*a, nodes[i].pos));
                                if d < influence && best.is_none_or(|(_, bd)| d < bd) {
                                    best = Some((i, d));
                                }
                            }
                        }
                    }
                }
            }
            if let Some((i, d)) = best {
                let v = mul(sub(*a, nodes[i].pos), 1.0 / d.max(1e-4));
                let e = pull.entry(i).or_insert([0.0; 3]);
                *e = add(*e, v);
            }
        }
        let before = nodes.len();
        let mut keys: Vec<usize> = pull.keys().copied().collect();
        keys.sort_unstable();
        for i in keys {
            if nodes.len() >= p.max_nodes as usize {
                break;
            }
            let go = normalize(pull[&i]);
            let jitter = mul(rng.direction(), p.gnarl * 0.35);
            let thin = (nodes[i].pos[1] / height).clamp(0.0, 1.0);
            let mut d = add(go, jitter);
            d = add(d, [0.0, p.tropism - p.droop * thin, 0.0]);
            d = normalize(add(mul(normalize(d), 0.68), mul(nodes[i].dir, 0.32)));
            let pos = add(nodes[i].pos, mul(d, step));
            // A tip held between two points would put out the same shoot at every iteration, and the pipe model
            // would thicken the limb under the pile: a fork needs room, and a node forks twice at most.
            let crowded = forks[i]
                .iter()
                .any(|&c| length(sub(nodes[c].pos, pos)) < step * 0.6);
            if crowded || forks[i].len() >= 3 {
                continue;
            }
            forks[i].push(nodes.len());
            forks.push(Vec::new());
            nodes.push(Node {
                pos,
                parent: Some(i),
                dir: d,
            });
        }
        if nodes.len() == before {
            stalled += 1;
            influence *= 1.25;
            if stalled > 4 || influence > radius * 1.6 + step * 6.0 {
                break;
            }
            continue;
        }
        stalled = 0;
        let fresh: Vec<V3> = nodes[before..].iter().map(|n| n.pos).collect();
        attractors.retain(|a| fresh.iter().all(|f| length(sub(*a, *f)) > kill));
    }

    // Leonardo's rule, from the tips down.
    let n = nodes.len();
    let mut children: Vec<Vec<usize>> = vec![Vec::new(); n];
    for (i, node) in nodes.iter().enumerate() {
        if let Some(parent) = node.parent {
            children[parent].push(i);
        }
    }
    let mut r = vec![0.0f32; n];
    for i in (0..n).rev() {
        r[i] = if children[i].is_empty() {
            1.0
        } else {
            let sum: f32 = children[i].iter().map(|&c| r[c].powf(p.exponent)).sum();
            sum.powf(1.0 / p.exponent) * 1.012
        };
    }
    let scale = trunk_r / r[0].max(1e-4);
    let min_r = (trunk_r * 0.035).max(0.008);
    for v in &mut r {
        *v = (*v * scale).max(min_r);
    }
    // The flare of the trunk where it meets the ground.
    let flare_h = (trunk_r * 4.0).max(0.3);
    let radius_at = |i: usize| -> f32 {
        let y = nodes[i].pos[1];
        if i < 1 + (top / step) as usize && y < flare_h {
            r[i] * (1.0 + p.flare * (1.0 - y / flare_h).powi(2))
        } else {
            r[i]
        }
    };

    // Branches: the thickest child continues a branch, the others start new ones.
    let mut branches: Vec<Branch> = Vec::new();
    let mut stack: Vec<(usize, u32, Option<usize>)> = vec![(0, 0, None)];
    while let Some((start, level, from)) = stack.pop() {
        let mut points = Vec::new();
        let mut radii = Vec::new();
        if let Some(parent) = from {
            points.push(nodes[parent].pos);
            radii.push(radius_at(parent));
        }
        let mut cur = start;
        let mut has_side = false;
        loop {
            points.push(nodes[cur].pos);
            radii.push(radius_at(cur));
            let kids = &children[cur];
            if kids.is_empty() {
                break;
            }
            let heavy = *kids
                .iter()
                .max_by(|a, b| r[**a].partial_cmp(&r[**b]).unwrap())
                .unwrap();
            for &k in kids {
                if k != heavy {
                    has_side = true;
                    stack.push((k, level + 1, Some(cur)));
                }
            }
            cur = heavy;
        }
        if points.len() >= 2 {
            branches.push(Branch {
                points,
                radii,
                level,
                terminal: !has_side && level > 0,
                uv_start: rng.next() * 4.0,
                kind: 0,
            });
        }
    }
    let top_y = nodes.iter().map(|n| n.pos[1]).fold(0.0, f32::max);
    Skeleton {
        branches,
        height: top_y,
        conifer: false,
        crown_center: [0.0, top + crown_h * 0.5, 0.0],
    }
}
