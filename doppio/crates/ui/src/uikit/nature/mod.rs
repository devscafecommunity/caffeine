//! **Nature Generator**: procedural rocks, trees and plants built with **nodes**.
//!
//! A [`NatureGraph`] (see `graph.rs`) wires geometry nodes (`ops.rs`) into an Output; evaluating it at
//! a [`Quality`] gives a [`NatureModel`], a few parts each with its own material. Models export as
//! `.obj` files (one per part) and the editor places them in the scene as a group of entities.
//!
//! Everything here is pure Rust and deterministic for the seeds in the graph, so it is unit-tested
//! without an engine or a window. Presets are graphs too: open one and every node is there to edit.

#![allow(clippy::chunks_exact_to_as_chunks)]

pub mod bake;
pub mod card;
pub mod colonize;
pub mod foliage;
pub mod graph;
pub mod mesh;
pub mod ops;
pub mod plant;
pub mod preview;
pub mod rock;
pub mod sprigs;
pub mod surface;
pub mod texlayers;
pub mod tree;

pub use graph::{Kind, NatureGraph, NatureNode, NodeId};
use mesh::NatureModel;

/// How much detail a model gets: stylised low-poly up to detailed close-ups.
///
/// The level is a property of the whole graph: nodes read it and trade polygons for fidelity
/// (counts, segments, subdivisions), so one graph serves a mobile game and a close-up.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Quality {
    /// Few polygons, flat shading, blob crowns and solid colours: mobile and stylised games.
    Stylized,
    Balanced,
    /// More segments, subdivisions and leaves for close-ups.
    Detailed,
}

impl Quality {
    pub const ALL: [Quality; 3] = [Quality::Stylized, Quality::Balanced, Quality::Detailed];

    pub fn label(self) -> &'static str {
        match self {
            Quality::Stylized => "Stylized (low poly)",
            Quality::Balanced => "Balanced",
            Quality::Detailed => "Detailed",
        }
    }

    pub fn from_index(index: usize) -> Self {
        Self::ALL.get(index).copied().unwrap_or(Quality::Balanced)
    }

    pub fn index(self) -> usize {
        Self::ALL.iter().position(|q| *q == self).unwrap_or(1)
    }
}

/// File-name friendly slug.
pub fn slug(name: &str) -> String {
    let s: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect();
    s.split('_')
        .filter(|p| !p.is_empty())
        .collect::<Vec<_>>()
        .join("_")
}

/// Writes one `.obj` per part into `dir` (`<slug>_<part>.obj`) and returns the file names in part order.
pub fn write_obj_files(
    model: &NatureModel,
    dir: &std::path::Path,
    name: &str,
) -> Result<Vec<String>, String> {
    std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    let mut files = Vec::new();
    for part in &model.parts {
        let file = format!("{}_{}.obj", slug(name), part.name);
        std::fs::write(dir.join(&file), part.to_obj()).map_err(|e| e.to_string())?;
        files.push(file);
    }
    Ok(files)
}

// ------------------------------------------------------------------ persistence

pub const FILE_HEADER: &str = "CAFNATURE2";
pub const EXTENSION: &str = "nature";

/// Text form of a saved model: header, name, quality and the graph.
pub fn to_text(name: &str, graph: &NatureGraph, quality: Quality) -> String {
    format!(
        "{FILE_HEADER}\nname {name}\nquality {}\n{}",
        quality.index(),
        graph.to_text()
    )
}

pub fn from_text(text: &str) -> Option<(String, NatureGraph, Quality)> {
    let mut lines = text.splitn(4, '\n');
    if lines.next()?.trim() != FILE_HEADER {
        return None;
    }
    let name = lines.next()?.strip_prefix("name ")?.to_owned();
    let quality = Quality::from_index(
        lines
            .next()?
            .strip_prefix("quality ")?
            .trim()
            .parse()
            .ok()?,
    );
    let graph = NatureGraph::from_text(lines.next()?)?;
    Some((name, graph, quality))
}

// --------------------------------------------------------------------- presets

pub struct NaturePreset {
    pub name: &'static str,
    pub category: &'static str,
    pub description: &'static str,
    pub quality: Quality,
    build: fn() -> NatureGraph,
}

impl NaturePreset {
    pub fn graph(&self) -> NatureGraph {
        (self.build)()
    }
}

use iced::Point;

fn at(col: f32, row: f32) -> Point {
    Point::new(col * 200.0 - 700.0, row * 140.0)
}

/// Connects output 0 of each node to input 0 of the next.
fn chain(g: &mut NatureGraph, ids: &[NodeId]) {
    for pair in ids.windows(2) {
        assert!(
            g.connect(pair[0], 0, pair[1], 0),
            "chain link {:?} failed",
            pair
        );
    }
}

/// Adds the node that gives a material from a table label (a library preset, a card texture or a solid
/// colour) and returns it. Presets use this so every part has an explicit material node.
fn material_node(g: &mut NatureGraph, label: &str, col: f32, row: f32) -> NodeId {
    material_node_at(g, label, at(col, row))
}

fn material_node_at(g: &mut NatureGraph, label: &str, position: Point) -> NodeId {
    if let Some(i) = ops::LIBRARY_LABELS.iter().position(|l| *l == label) {
        return g.add_with("mat_library", position, &[("preset", i as f32)]);
    }
    if let Some(i) = ops::CARD_LABELS.iter().position(|l| *l == label) {
        return g.add_with("mat_cards", position, &[("card", i as f32)]);
    }
    let rgb = ops::solid_rgb(label);
    g.add_with(
        "mat_solid",
        position,
        &[("r", rgb[0]), ("g", rgb[1]), ("b", rgb[2])],
    )
}

/// The material labels version 1 files indexed by (the Part node's old `material` choice).
const LEGACY_LABELS: [&str; 26] = [
    "Rock · Cliff Granite",
    "Rock · Basalt",
    "Rock · Limestone",
    "Rock · Sandstone",
    "Rock · Mossy Boulder",
    "Rock · Lichen Granite",
    "Bark · Oak",
    "Bark · Pine",
    "Bark · Birch",
    "Ground · Lawn Grass",
    "Ground · Pine Needles",
    "Leaves · Green",
    "Leaves · Autumn",
    "Leaves · Willow (narrow)",
    "Petals · Pink",
    "Petals · White",
    "Petals · Yellow",
    "Solid · Green",
    "Solid · Brown",
    "Solid · Grey",
    "Solid · Yellow",
    "Solid · Custom colour",
    "Your material (.mat)",
    "Your texture (cut-out PNG)",
    "Leaves · Broadleaf Mix (atlas)",
    "Leaves · Autumn Mix (atlas)",
];

/// Brings a version 1 graph (material chosen inside the Part node, leaf size in metres, leaf shapes
/// as a choice) to the node-based one: every part gets the material node its old choice meant,
/// every Leaves node reads the atlas from its leaf part's texture, and leaf sizes become a share
/// of the tree height.
pub(super) fn migrate_legacy(
    g: &mut NatureGraph,
    old: &[(NodeId, &'static str, Vec<f32>, Vec<String>)],
) {
    for (id, op, raw, strings) in old {
        if *op != "part" {
            continue;
        }
        let index = raw.get(1).copied().unwrap_or(6.0).max(0.0) as usize;
        let label = LEGACY_LABELS[index.min(LEGACY_LABELS.len() - 1)];
        let path = strings.first().cloned().unwrap_or_default();
        let (col, row) = g
            .node(*id)
            .map(|n| (n.position.x, n.position.y))
            .unwrap_or((0.0, 0.0));
        let position = Point::new(col, row - 120.0);
        let node = match label {
            "Your material (.mat)" if !path.is_empty() => {
                let n = g.add("mat_project", position);
                g.set_string(n, 0, path);
                n
            }
            "Your texture (cut-out PNG)" if !path.is_empty() => {
                let n = g.add("mat_texture", position);
                g.set_string(n, 0, path);
                n
            }
            "Solid · Custom colour" => g.add_with(
                "mat_solid",
                position,
                &[
                    ("r", raw.get(2).copied().unwrap_or(0.4)),
                    ("g", raw.get(3).copied().unwrap_or(0.4)),
                    ("b", raw.get(4).copied().unwrap_or(0.4)),
                    ("roughness", raw.get(5).copied().unwrap_or(0.8)),
                ],
            ),
            "Your material (.mat)" | "Your texture (cut-out PNG)" => g.add_with(
                "mat_solid",
                position,
                &[("r", 0.3), ("g", 0.45), ("b", 0.2)],
            ),
            _ => material_node_at(g, label, position),
        };
        if !g.connect(node, 0, *id, 1) {
            g.remove(node);
        }
    }
    // Leaves: the wired texture gives the atlas, and the size becomes a share of the height.
    for (id, op, raw, _) in old {
        if *op != "leaves" {
            continue;
        }
        let part = g.links.iter().find(|l| l.from == *id).map(|l| l.to);
        let texture = part.and_then(|part| {
            g.links
                .iter()
                .find(|l| l.to == part && l.input == 1)
                .map(|l| l.from)
        });
        if let Some(texture) = texture {
            let _ = g.connect(texture, 0, *id, 1);
        }
        let skeleton = g
            .links
            .iter()
            .find(|l| l.to == *id && l.input == 0)
            .map(|l| l.from);
        let height = skeleton
            .and_then(|from| g.evaluate(from, Quality::Balanced).ok())
            .and_then(|values| {
                values.into_iter().find_map(|v| match v {
                    graph::Value::Skeleton(s) => Some(s.height),
                    _ => None,
                })
            });
        let size = match (raw.get(2), height) {
            (Some(metres), Some(h)) if h > 0.1 => (metres / h * 100.0).clamp(0.5, 40.0),
            _ => 7.0,
        };
        g.set(*id, "size", size);
        g.set(*id, "fold", raw.get(7).copied().unwrap_or(0.35));
        g.set(*id, "droop", raw.get(8).copied().unwrap_or(0.3));
    }
}

/// A part with its own material node wired in.
fn part(g: &mut NatureGraph, col: f32, row: f32, name: &str, material: &str) -> NodeId {
    let p = g.add_with(
        "part",
        at(col, row),
        &[("name", ops::part_name_index(name))],
    );
    let m = material_node(g, material, col, row - 0.75);
    assert!(g.connect(m, 0, p, 1), "material cannot feed the part");
    p
}

/// Feeds the texture wired into a part to the Leaves node too, so it knows the atlas layout.
fn share_texture(g: &mut NatureGraph, leaves: NodeId, leaf_part: NodeId) {
    let Some(link) = g
        .links
        .iter()
        .find(|l| l.to == leaf_part && l.input == 1)
        .copied()
    else {
        return;
    };
    assert!(g.connect(link.from, 0, leaves, 1));
}

fn finish(g: &mut NatureGraph, col: f32, parts: &[NodeId]) {
    let out = g.add("output", at(col, 1.0));
    for (i, p) in parts.iter().enumerate() {
        assert!(g.connect(*p, 0, out, i));
    }
}

/// The rock chain: lump, cut, grain, flatten, size, shade, UVs, ground. Returns the last node.
#[allow(clippy::too_many_arguments)]
fn rock_chain(
    g: &mut NatureGraph,
    row: f32,
    size: [f32; 3],
    detail: f32,
    roughness: f32,
    frequency: f32,
    planes: f32,
    depth: f32,
    flat: f32,
    faceted: bool,
    uv: f32,
    seed: f32,
) -> NodeId {
    let ico = g.add_with("icosphere", at(0.0, row), &[("detail", detail)]);
    let lump = g.add_with(
        "noise_displace",
        at(1.0, row),
        &[
            ("amount", roughness),
            ("frequency", frequency),
            ("seed", seed),
        ],
    );
    let cut = g.add_with(
        "cut_planes",
        at(2.0, row),
        &[("count", planes), ("depth", depth), ("seed", seed + 3.0)],
    );
    let grain = g.add_with(
        "noise_displace",
        at(3.0, row),
        &[
            ("amount", roughness * 0.08),
            ("frequency", frequency * 5.0),
            ("octaves", 2.0),
            ("seed", seed + 9.0),
        ],
    );
    let base = g.add_with("flat_base", at(4.0, row), &[("amount", flat)]);
    let scale = g.add_with(
        "transform",
        at(5.0, row),
        &[
            ("sx", size[0] * 0.5),
            ("sy", size[1] * 0.5),
            ("sz", size[2] * 0.5),
        ],
    );
    let shade = g.add_with(
        "shade",
        at(6.0, row),
        &[("mode", if faceted { 1.0 } else { 2.0 })],
    );
    let uvs = g.add_with("uv_box", at(7.0, row), &[("scale", uv)]);
    let ground = g.add("ground", at(8.0, row));
    chain(g, &[ico, lump, cut, grain, base, scale, shade, uvs, ground]);
    ground
}

#[allow(clippy::too_many_arguments)]
fn rock(
    size: [f32; 3],
    detail: f32,
    roughness: f32,
    planes: f32,
    depth: f32,
    flat: f32,
    faceted: bool,
    uv: f32,
    stone: &str,
    seed: f32,
) -> NatureGraph {
    let mut g = NatureGraph::new();
    let last = rock_chain(
        &mut g, 0.0, size, detail, roughness, 1.6, planes, depth, flat, faceted, uv, seed,
    );
    let p = part(&mut g, 9.0, 0.0, "rock", stone);
    assert!(g.connect(last, 0, p, 0));
    finish(&mut g, 10.0, &[p]);
    g
}

/// A rock with geology: a lumpy base, then bedding planes (`strata`) and/or blocks split by cracks (`fracture`).
fn geological_rock(
    size: [f32; 3],
    strata: Option<(f32, f32)>,
    fracture: Option<(f32, f32)>,
    stone: &str,
    seed: f32,
) -> NatureGraph {
    let mut g = NatureGraph::new();
    let row = 0.0;
    let ico = g.add_with("icosphere", at(0.0, row), &[("detail", 5.0)]);
    let lump = g.add_with(
        "noise_displace",
        at(1.0, row),
        &[("amount", 0.42), ("frequency", 1.4), ("seed", seed)],
    );
    let cut = g.add_with(
        "cut_planes",
        at(2.0, row),
        &[("count", 9.0), ("depth", 0.7), ("seed", seed + 3.0)],
    );
    let mut nodes = vec![ico, lump, cut];
    let mut col = 3.0;
    if let Some((layers, depth)) = strata {
        nodes.push(g.add_with(
            "strata",
            at(col, row),
            &[("layers", layers), ("amount", depth), ("seed", seed + 5.0)],
        ));
        col += 1.0;
    }
    if let Some((blocks, depth)) = fracture {
        nodes.push(g.add_with(
            "fracture",
            at(col, row),
            &[
                ("frequency", blocks),
                ("amount", depth),
                ("seed", seed + 7.0),
            ],
        ));
        col += 1.0;
    }
    let grain = g.add_with(
        "noise_displace",
        at(col, row),
        &[
            ("amount", 0.04),
            ("frequency", 8.0),
            ("octaves", 2.0),
            ("seed", seed + 9.0),
        ],
    );
    let base = g.add_with("flat_base", at(col + 1.0, row), &[("amount", 0.4)]);
    let scale = g.add_with(
        "transform",
        at(col + 2.0, row),
        &[
            ("sx", size[0] * 0.5),
            ("sy", size[1] * 0.5),
            ("sz", size[2] * 0.5),
        ],
    );
    let shade = g.add_with("shade", at(col + 3.0, row), &[("mode", 2.0)]);
    let uvs = g.add_with("uv_box", at(col + 4.0, row), &[("scale", 0.5)]);
    let ground = g.add("ground", at(col + 5.0, row));
    nodes.extend([grain, base, scale, shade, uvs, ground]);
    chain(&mut g, &nodes);
    let p = part(&mut g, col + 6.0, 0.0, "rock", stone);
    assert!(g.connect(ground, 0, p, 0));
    finish(&mut g, col + 7.0, &[p]);
    g
}

/// Moss: points scattered on the up-facing surface, a small blob instanced on each.
fn moss(
    g: &mut NatureGraph,
    surface: NodeId,
    col: f32,
    row: f32,
    count: f32,
    size: f32,
    seed: f32,
) -> NodeId {
    let scatter = g.add_with(
        "scatter",
        at(col, row),
        &[
            ("count", count),
            ("up_min", 0.35),
            ("scale_min", 0.55),
            ("scale_max", 1.2),
            ("seed", seed),
        ],
    );
    let blob = g.add_with(
        "ellipsoid",
        at(col, row + 1.0),
        &[
            ("rx", size),
            ("ry", size * 0.55),
            ("rz", size),
            ("detail", 2.0),
            ("wobble", 0.28),
            ("seed", seed + 5.0),
        ],
    );
    let inst = g.add_with(
        "instance",
        at(col + 1.0, row),
        &[("align", 0.8), ("sink", 0.25), ("seed", seed)],
    );
    assert!(g.connect(surface, 0, scatter, 0));
    assert!(g.connect(blob, 0, inst, 0));
    assert!(g.connect(scatter, 0, inst, 1));
    let p = part(g, col + 2.0, row, "moss", "Ground · Lawn Grass");
    assert!(g.connect(inst, 0, p, 0));
    p
}

/// A rock whose surface is a generated texture set instead of a library preset.
fn photoreal_rock() -> NatureGraph {
    let mut g = NatureGraph::new();
    let last = rock_chain(
        &mut g,
        0.0,
        [2.4, 1.5, 2.0],
        5.0,
        0.55,
        1.6,
        7.0,
        0.7,
        0.4,
        false,
        0.4,
        5.0,
    );
    let surface = g.add_with("surface", at(9.0, 0.0), &[("seed", 3.0)]);
    assert!(g.connect(last, 0, surface, 0));
    let rock_part = part(&mut g, 10.0, 0.0, "rock", "Rock · Cliff Granite");
    assert!(g.connect(surface, 0, rock_part, 0));
    finish(&mut g, 11.0, &[rock_part]);
    g
}

fn mossy_rock() -> NatureGraph {
    let mut g = NatureGraph::new();
    let last = rock_chain(
        &mut g,
        0.0,
        [2.4, 1.5, 2.0],
        5.0,
        0.6,
        1.6,
        6.0,
        0.8,
        0.4,
        false,
        0.4,
        9.0,
    );
    let rock_part = part(&mut g, 9.0, 0.0, "rock", "Rock · Cliff Granite");
    assert!(g.connect(last, 0, rock_part, 0));
    let moss_part = moss(&mut g, last, 9.0, 1.5, 420.0, 0.16, 4.0);
    finish(&mut g, 12.0, &[rock_part, moss_part]);
    g
}

/// A tree recipe by name, for the presets: the Grow Branches parameters, the leaves and the materials.
#[derive(Clone, Copy)]
struct TreeSpec {
    style: f32,
    height: f32,
    trunk: f32,
    levels: f32,
    branches: f32,
    angle: f32,
    length_ratio: f32,
    radius_ratio: f32,
    taper: f32,
    gnarl: f32,
    droop: f32,
    start: f32,
    scaffold: f32,
    lift: f32,
    /// Index into `tree::CrownShape::LABELS` (0 = Auto).
    shape: f32,
    flare: f32,
    reach: f32,
    segments: f32,
    /// Sides of the trunk tube (thinner branches get fewer).
    sides: f32,
    /// Leaves per metre of twig (0 = bare).
    leaf_density: f32,
    /// Leaf length in metres (the node stores it as a share of the height).
    leaf_size: f32,
    leaf_budget: f32,
    inner: f32,
    fold: f32,
    leaf_droop: f32,
    /// Leaves per node of a twig.
    cluster: f32,
    /// Conifers: branches off their whorl, and sprays that hang.
    loose: f32,
    hang: f32,
    /// How dark the thin twigs are next to the bark of the trunk.
    young: f32,
    bark: &'static str,
    foliage: &'static str,
    seed: f32,
}

impl Default for TreeSpec {
    fn default() -> Self {
        TreeSpec {
            style: 0.0,
            height: 7.0,
            trunk: 0.3,
            levels: 4.0,
            branches: 4.0,
            angle: 50.0,
            length_ratio: 0.6,
            radius_ratio: 0.52,
            taper: 0.82,
            gnarl: 0.35,
            droop: 0.15,
            start: 0.3,
            scaffold: 0.0,
            lift: 0.0,
            shape: 0.0,
            flare: 0.5,
            reach: 0.3,
            segments: 2400.0,
            sides: 8.0,
            leaf_density: 18.0,
            leaf_size: 0.55,
            leaf_budget: 36000.0,
            inner: 0.6,
            fold: 0.5,
            leaf_droop: 0.35,
            cluster: 3.0,
            loose: 0.0,
            hang: 0.0,
            young: 0.0,
            bark: "Bark · Oak",
            foliage: "Leaves · Broadleaf Sprigs (atlas)",
            seed: 1.0,
        }
    }
}

fn grow_node(g: &mut NatureGraph, row: f32, t: &TreeSpec) -> NodeId {
    g.add_with(
        "grow",
        at(0.0, row),
        &[
            ("style", t.style),
            ("height", t.height),
            ("trunk_radius", t.trunk),
            ("levels", t.levels),
            ("branches", t.branches),
            ("branch_angle", t.angle),
            ("length_ratio", t.length_ratio),
            ("radius_ratio", t.radius_ratio),
            ("taper", t.taper),
            ("gnarl", t.gnarl),
            ("droop", t.droop),
            ("start", t.start),
            ("max_segments", t.segments),
            ("seed", t.seed),
            ("scaffold", t.scaffold),
            ("lift", t.lift),
            ("shape", t.shape),
            ("flare", t.flare),
            ("reach", t.reach),
            ("loose", t.loose),
        ],
    )
}

fn leaves_node(g: &mut NatureGraph, position: Point, t: &TreeSpec) -> NodeId {
    g.add_with(
        "leaves",
        position,
        &[
            ("density", t.leaf_density),
            // Given in metres by the recipes; the node takes a share of the tree's height.
            ("size", t.leaf_size / t.height * 100.0),
            ("budget", t.leaf_budget),
            ("inner", t.inner),
            // Leaves that cup and arch rather than lie flat.
            ("fold", t.fold),
            ("droop", t.leaf_droop),
            ("cluster", t.cluster),
            ("hang", t.hang),
            ("seed", t.seed),
        ],
    )
}

fn tree(t: TreeSpec) -> NatureGraph {
    let mut g = NatureGraph::new();
    let grow = grow_node(&mut g, 1.0, &t);
    let tubes = g.add_with(
        "tubes",
        at(1.0, 0.0),
        &[("sides", t.sides), ("young", t.young)],
    );
    let trunk_part = part(&mut g, 2.0, 0.0, "trunk", t.bark);
    chain(&mut g, &[grow, tubes, trunk_part]);
    let mut parts = vec![trunk_part];
    if t.leaf_density > 0.0 {
        let leaves = leaves_node(&mut g, at(1.0, 2.0), &t);
        let leaf_part = part(&mut g, 2.0, 2.0, "leaves", t.foliage);
        share_texture(&mut g, leaves, leaf_part);
        chain(&mut g, &[grow, leaves, leaf_part]);
        parts.push(leaf_part);
    }
    finish(&mut g, 3.0, &parts);
    g
}

/// What a separately built tree is made of. Each stage has its own node settings; wood, shoots and leaves are three
/// parts with a material each.
struct StagedTree<'a> {
    grow: &'a [(&'a str, f32)],
    twigs: &'a [(&'a str, f32)],
    sites: &'a [(&'a str, f32)],
    leaf: &'a [(&'a str, f32)],
    bark: &'a str,
    foliage: &'a str,
}

/// Wood by space colonization, then shoots on the wood, leaf sites on the shoots and a leaf copied to the sites.
fn staged_tree(t: StagedTree) -> NatureGraph {
    let mut g = NatureGraph::new();
    let wood = g.add_with("colony", at(0.0, 0.0), t.grow);
    let trunk_tubes = g.add_with("tubes", at(1.0, 0.0), &[("sides", 9.0)]);
    let trunk_part = part(&mut g, 4.0, 0.0, "trunk", t.bark);
    chain(&mut g, &[wood, trunk_tubes, trunk_part]);

    let twigs = g.add_with("twigs", at(1.0, 1.5), t.twigs);
    let twig_tubes = g.add_with("tubes", at(2.0, 1.5), &[("sides", 3.0)]);
    let twig_part = part(&mut g, 4.0, 1.5, "branches", t.bark);
    chain(&mut g, &[wood, twigs, twig_tubes, twig_part]);

    let sites = g.add_with("leaf_sites", at(2.0, 3.0), t.sites);
    let leaf = g.add_with("leaf", at(2.0, 4.5), t.leaf);
    let place = g.add_with(
        "place_leaves",
        at(3.0, 3.5),
        &[("budget", 42000.0), ("shade", 0.45), ("round", 0.5)],
    );
    let leaf_part = part(&mut g, 4.0, 3.5, "leaves", t.foliage);
    assert!(g.connect(twigs, 0, sites, 0));
    assert!(g.connect(leaf, 0, place, 0));
    assert!(g.connect(sites, 0, place, 1));
    assert!(g.connect(place, 0, leaf_part, 0));
    // A picture with several leaves is wired to Place Leaves too, which picks a cell for each.
    if t.foliage.contains("atlas") {
        let picture = g
            .links
            .iter()
            .find(|l| l.to == leaf_part && l.input == 1)
            .map(|l| l.from)
            .expect("the part has a material");
        assert!(g.connect(picture, 0, place, 2));
    }
    finish(&mut g, 5.0, &[trunk_part, twig_part, leaf_part]);
    g
}

/// What a twig for a card is made of.
struct Twig<'a> {
    shoot: &'a [(&'a str, f32)],
    sites: &'a [(&'a str, f32)],
    leaf: &'a [(&'a str, f32)],
    variation: f32,
    bark: &'a str,
    /// How dark the wood is next to its bark material.
    young: f32,
}

/// A shoot with leaves turned to the viewer, ready for Bake Card. `foliage` adds the material node of the leaves.
fn twig(t: Twig, foliage: impl Fn(&mut NatureGraph) -> NodeId) -> NatureGraph {
    let mut g = NatureGraph::new();
    let shoot = g.add_with("shoot", at(0.0, 0.0), t.shoot);
    let tubes = g.add_with("tubes", at(1.0, 0.0), &[("sides", 5.0), ("young", t.young)]);
    let wood = part(&mut g, 3.0, 0.0, "branches", t.bark);
    chain(&mut g, &[shoot, tubes, wood]);
    let sites = g.add_with("leaf_sites", at(1.0, 1.5), t.sites);
    let leaf = g.add_with("leaf", at(1.0, 3.0), t.leaf);
    let place = g.add_with(
        "place_leaves",
        at(2.0, 2.0),
        &[
            ("variation", t.variation),
            ("shade", 0.15),
            ("budget", 60000.0),
        ],
    );
    let leaves = g.add_with(
        "part",
        at(3.0, 2.0),
        &[("name", ops::part_name_index("leaves"))],
    );
    let picture = foliage(&mut g);
    assert!(g.connect(shoot, 0, sites, 0));
    assert!(g.connect(leaf, 0, place, 0));
    assert!(g.connect(sites, 0, place, 1));
    assert!(g.connect(place, 0, leaves, 0));
    assert!(g.connect(picture, 0, leaves, 1));
    finish(&mut g, 4.0, &[wood, leaves]);
    g
}

fn fallen_leaves() -> NatureGraph {
    let mut g = NatureGraph::new();
    let mut parts = Vec::new();
    for (k, (name, material, count, fold)) in [
        ("ground", "Leaves · Fallen Oak", 46.0, 0.45),
        ("body", "Leaves · Fallen Beech", 38.0, 0.75),
    ]
    .into_iter()
    .enumerate()
    {
        let row = k as f32 * 2.5;
        let leaf = g.add_with(
            "leaf",
            at(0.0, row),
            &[
                ("outline", 0.0),
                ("length", 0.095),
                ("width", 0.8),
                ("fold", fold),
                ("droop", 0.5),
                ("stalk", 0.0),
                ("rows", 4.0),
            ],
        );
        let points = g.add_with(
            "ground_points",
            at(0.0, row + 1.2),
            &[
                ("count", count),
                ("radius", 0.75),
                ("seed", 3.0 + k as f32 * 11.0),
            ],
        );
        let place = g.add_with(
            "place_leaves",
            at(1.0, row),
            &[("variation", 1.0), ("shade", 0.0), ("round", 0.0)],
        );
        let p = part(&mut g, 2.0, row, name, material);
        assert!(g.connect(leaf, 0, place, 0));
        assert!(g.connect(points, 0, place, 1));
        assert!(g.connect(place, 0, p, 0));
        parts.push(p);
    }
    finish(&mut g, 3.0, &parts);
    g
}

fn leafy_twig(picture: &'static str, seed: f32) -> NatureGraph {
    twig(
        Twig {
            shoot: &[
                ("shoots", 7.0),
                ("shoot_length", 0.68),
                ("shoot_angle", 50.0),
                ("start", 0.12),
                ("seed", seed),
            ],
            sites: &[
                ("arrangement", 0.0),
                ("density", 26.0),
                ("angle", 52.0),
                ("light", 0.85),
                ("start", 0.08),
                ("face", 1.0),
                ("seed", seed),
            ],
            leaf: &[
                ("outline", 0.0),
                ("length", 0.125),
                ("width", 0.8),
                ("fold", 0.28),
                ("droop", 0.35),
                ("rows", 4.0),
            ],
            variation: 0.7,
            bark: "Bark · Oak",
            young: 0.0,
        },
        |g| material_node_at(g, picture, at(2.0, 3.5)),
    )
}

fn needle_twig(
    shoot: &[(&str, f32)],
    sites: &[(&str, f32)],
    leaf: &[(&str, f32)],
    rgb: [f32; 3],
) -> NatureGraph {
    twig(
        Twig {
            shoot,
            sites,
            leaf,
            variation: 0.8,
            bark: "Bark · Pine",
            young: 0.7,
        },
        |g| {
            g.add_with(
                "mat_solid",
                at(2.0, 3.5),
                &[
                    ("r", rgb[0]),
                    ("g", rgb[1]),
                    ("b", rgb[2]),
                    ("roughness", 0.55),
                ],
            )
        },
    )
}

fn oak() -> TreeSpec {
    TreeSpec {
        height: 8.0,
        trunk: 0.34,
        branches: 4.0,
        angle: 54.0,
        length_ratio: 0.6,
        radius_ratio: 0.52,
        taper: 0.8,
        gnarl: 0.42,
        droop: 0.18,
        start: 0.28,
        scaffold: 3.0,
        lift: 0.35,
        shape: 1.0,
        flare: 0.7,
        reach: 0.35,
        segments: 3200.0,
        sides: 10.0,
        cluster: 4.0,
        ..TreeSpec::default()
    }
}

fn ancient_oak() -> NatureGraph {
    let t = TreeSpec {
        height: 12.0,
        trunk: 0.62,
        branches: 5.0,
        angle: 60.0,
        length_ratio: 0.66,
        radius_ratio: 0.58,
        taper: 0.78,
        gnarl: 0.55,
        droop: 0.28,
        start: 0.4,
        scaffold: 4.0,
        lift: 0.25,
        shape: 3.0,
        flare: 1.1,
        reach: 0.3,
        segments: 6000.0,
        sides: 10.0,
        leaf_density: 14.0,
        leaf_size: 0.62,
        leaf_budget: 60000.0,
        seed: 12.0,
        ..TreeSpec::default()
    };
    let mut g = NatureGraph::new();
    let grow = grow_node(&mut g, 1.0, &t);
    let roots = g.add_with(
        "roots",
        at(1.0, 1.0),
        &[("count", 8.0), ("length", 1.8), ("seed", 3.0)],
    );
    let tubes = g.add_with("tubes", at(2.0, 0.0), &[("sides", t.sides)]);
    let trunk_part = part(&mut g, 3.0, 0.0, "trunk", "Bark · Oak");
    assert!(g.connect(grow, 0, roots, 0));
    assert!(g.connect(roots, 0, tubes, 0));
    assert!(g.connect(tubes, 0, trunk_part, 0));
    let leaves = leaves_node(&mut g, at(2.0, 2.0), &t);
    let leaf_part = part(&mut g, 3.0, 2.0, "leaves", t.foliage);
    share_texture(&mut g, leaves, leaf_part);
    assert!(g.connect(grow, 0, leaves, 0));
    assert!(g.connect(leaves, 0, leaf_part, 0));
    // Moss on the trunk and the roots (only the up-facing, lower parts get it).
    let scatter = g.add_with(
        "scatter",
        at(3.0, 3.0),
        &[
            ("count", 260.0),
            ("up_min", 0.2),
            ("scale_min", 0.5),
            ("scale_max", 1.1),
            ("seed", 6.0),
        ],
    );
    let blob = g.add_with(
        "ellipsoid",
        at(3.0, 4.0),
        &[
            ("rx", 0.08),
            ("ry", 0.04),
            ("rz", 0.08),
            ("detail", 2.0),
            ("wobble", 0.3),
            ("seed", 2.0),
        ],
    );
    let inst = g.add_with("instance", at(4.0, 3.0), &[("align", 0.7), ("sink", 0.3)]);
    let moss_part = part(&mut g, 5.0, 3.0, "moss", "Ground · Lawn Grass");
    assert!(g.connect(tubes, 0, scatter, 0));
    assert!(g.connect(blob, 0, inst, 0));
    assert!(g.connect(scatter, 0, inst, 1));
    assert!(g.connect(inst, 0, moss_part, 0));
    finish(&mut g, 6.0, &[trunk_part, leaf_part, moss_part]);
    g
}

/// A bush grown like a tree with no trunk: several stems from the ground, twigs and small leaves.
fn shrub(foliage: &'static str, seed: f32) -> NatureGraph {
    tree(TreeSpec {
        style: 3.0,
        height: 1.5,
        trunk: 0.035,
        levels: 3.0,
        branches: 5.0,
        scaffold: 2.0,
        angle: 55.0,
        length_ratio: 0.55,
        radius_ratio: 0.6,
        taper: 0.8,
        gnarl: 0.4,
        droop: 0.2,
        start: 0.3,
        shape: 1.0,
        reach: 0.45,
        segments: 1600.0,
        sides: 5.0,
        leaf_density: 22.0,
        leaf_size: 0.24,
        leaf_budget: 16000.0,
        inner: 0.8,
        fold: 0.45,
        leaf_droop: 0.3,
        foliage,
        seed,
        ..TreeSpec::default()
    })
}

fn single_plant(op: &'static str, set: &[(&str, f32)], name: &str, material: &str) -> NatureGraph {
    let mut g = NatureGraph::new();
    let node = g.add_with(op, at(0.0, 0.0), set);
    let p = part(&mut g, 1.0, 0.0, name, material);
    assert!(g.connect(node, 0, p, 0));
    finish(&mut g, 2.0, &[p]);
    g
}

fn flower(petal_material: &str, petals: f32, seed: f32) -> NatureGraph {
    let mut g = NatureGraph::new();
    let stem = g.add_with(
        "stem",
        at(0.0, 0.0),
        &[
            ("height", 0.5),
            ("radius", 0.014),
            ("lean", 0.3),
            ("seed", seed),
        ],
    );
    let leaves = g.add_with(
        "fronds",
        at(0.0, 1.0),
        &[
            ("count", 2.0),
            ("height", 0.18),
            ("width", 0.07),
            ("spread", 0.1),
            ("bend", 0.9),
            ("segments", 3.0),
            ("seed", seed),
        ],
    );
    let heads = g.add_with(
        "petals",
        at(0.0, 2.0),
        &[
            ("count", petals),
            ("size", 0.22),
            ("height", 0.5),
            ("lean", 0.3),
            ("seed", seed),
        ],
    );
    let center = g.add_with(
        "ellipsoid",
        at(0.0, 3.0),
        &[
            ("rx", 0.035),
            ("ry", 0.022),
            ("rz", 0.035),
            ("y", 0.5),
            ("detail", 1.0),
            ("wobble", 0.0),
        ],
    );
    let a = part(&mut g, 1.0, 0.0, "stem", "Solid · Green");
    let b = part(&mut g, 1.0, 1.0, "leaves", "Leaves · Green");
    let c = part(&mut g, 1.0, 2.0, "petals", petal_material);
    let d = part(&mut g, 1.0, 3.0, "center", "Solid · Yellow");
    for (src, dst) in [(stem, a), (leaves, b), (heads, c), (center, d)] {
        assert!(g.connect(src, 0, dst, 0));
    }
    finish(&mut g, 2.0, &[a, b, c, d]);
    g
}

pub fn presets() -> Vec<NaturePreset> {
    let p = |name, category, description, quality, build| NaturePreset {
        name,
        category,
        description,
        quality,
        build,
    };
    vec![
        p(
            "Boulder",
            "Rocks",
            "A rounded, weathered boulder.",
            Quality::Balanced,
            || {
                rock(
                    [1.6, 1.0, 1.3],
                    4.0,
                    0.5,
                    5.0,
                    0.85,
                    0.35,
                    false,
                    0.5,
                    "Rock · Cliff Granite",
                    1.0,
                )
            },
        ),
        p(
            "Layered Cliff",
            "Rocks",
            "Sedimentary rock: tilted bands, harder layers standing proud.",
            Quality::Balanced,
            || geological_rock([2.2, 1.7, 1.5], Some((9.0, 0.45)), None, "Rock · Cliff Granite", 4.0),
        ),
        p(
            "Fractured Granite",
            "Rocks",
            "Blocky granite split by cracks.",
            Quality::Balanced,
            || geological_rock([1.9, 1.3, 1.6], None, Some((2.6, 0.55)), "Rock · Cliff Granite", 11.0),
        ),
        p(
            "Broadleaf Twig",
            "Twigs",
            "A shoot with oval leaves. Bake Card turns it into the picture a crown is filled with.",
            Quality::Balanced,
            || leafy_twig("Leaves · Green", 4.0),
        ),
        p(
            "Autumn Twig",
            "Twigs",
            "The same shoot in autumn. Bake Card turns it into a picture for crowns.",
            Quality::Balanced,
            || leafy_twig("Leaves · Autumn", 9.0),
        ),
        p(
            "Fir Spray",
            "Twigs",
            "A flat spray of short needles, for firs and spruces. Meant for Bake Card.",
            Quality::Balanced,
            || {
                needle_twig(
                    &[("shoots", 15.0), ("shoot_length", 0.66), ("shoot_angle", 52.0), ("bend", 0.15), ("depth", 0.3), ("start", 0.1), ("uneven", 0.7), ("seed", 2.0)],
                    &[("arrangement", 3.0), ("density", 420.0), ("angle", 50.0), ("light", 0.6), ("start", 0.02), ("budget", 16000.0), ("face", 1.0), ("seed", 2.0)],
                    &[("outline", 1.0), ("length", 0.021), ("width", 0.085), ("fold", 0.0), ("droop", 0.1), ("stalk", 0.0)],
                    [0.19, 0.29, 0.15],
                )
            },
        ),
        p(
            "Pine Tuft",
            "Twigs",
            "Long needles in tufts at the ends of a shoot, for pines. Meant for Bake Card.",
            Quality::Balanced,
            || {
                needle_twig(
                    &[("shoots", 8.0), ("shoot_length", 0.6), ("shoot_angle", 38.0), ("bend", 0.25), ("depth", 0.4), ("start", 0.35), ("seed", 6.0)],
                    &[("arrangement", 3.0), ("density", 260.0), ("angle", 38.0), ("light", 0.5), ("start", 0.35), ("budget", 9000.0), ("face", 1.0), ("seed", 6.0)],
                    &[("outline", 1.0), ("length", 0.12), ("width", 0.03), ("fold", 0.0), ("droop", 0.25), ("stalk", 0.0), ("rows", 3.0)],
                    [0.22, 0.32, 0.15],
                )
            },
        ),
        p(
            "Natural Oak",
            "Trees",
            "Wood by space colonization, then shoots, then leaves: three parts, each with its own material.",
            Quality::Balanced,
            || {
                staged_tree(StagedTree {
                    grow: &[("height", 11.0), ("trunk_radius", 0.3), ("crown_base", 0.3), ("crown_width", 0.95), ("points", 700.0), ("masses", 8.0), ("uneven", 0.7), ("leader", 0.5), ("seed", 5.0)],
                    twigs: &[("density", 6.0), ("budget", 1500.0), ("seed", 5.0)],
                    sites: &[("density", 9.0), ("budget", 6000.0), ("seed", 5.0)],
                    leaf: &[("outline", 0.0), ("length", 0.62), ("width", 0.8), ("fold", 0.15), ("stalk", 0.0)],
                    bark: "Bark · Oak",
                    foliage: "Leaves · Broadleaf Sprigs (atlas)",
                })
            },
        ),
        p(
            "Orchard Tree",
            "Trees",
            "A low, wide, twisted crown on a short thick trunk, with gaps for the light.",
            Quality::Balanced,
            || {
                staged_tree(StagedTree {
                    grow: &[("height", 6.5), ("trunk_radius", 0.3), ("crown_base", 0.25), ("crown_width", 1.4), ("points", 700.0), ("shape", 3.0), ("gnarl", 0.7), ("gaps", 0.45), ("droop", 0.3), ("masses", 7.0), ("uneven", 0.7), ("leader", 0.25), ("seed", 9.0)],
                    twigs: &[("density", 7.0), ("length", 0.38), ("budget", 1500.0), ("seed", 9.0)],
                    sites: &[("density", 20.0), ("budget", 15000.0), ("seed", 9.0)],
                    leaf: &[("outline", 0.0), ("length", 0.18), ("width", 0.8)],
                    bark: "Bark · Oak",
                    foliage: "Leaves · Green",
                })
            },
        ),
        p(
            "Young Tree",
            "Trees",
            "The Natural Oak at 15 years: the age sets the size and thickness by a growth curve, the leaves stay the same size.",
            Quality::Balanced,
            || {
                staged_tree(StagedTree {
                    grow: &[("height", 11.0), ("trunk_radius", 0.3), ("age", 15.0), ("crown_base", 0.3), ("crown_width", 0.95), ("points", 700.0), ("masses", 6.0), ("uneven", 0.6), ("leader", 0.6), ("seed", 5.0)],
                    twigs: &[("length", 0.3), ("seed", 5.0)],
                    sites: &[("density", 18.0), ("budget", 15000.0), ("seed", 5.0)],
                    leaf: &[("length", 0.14)],
                    bark: "Bark · Oak",
                    foliage: "Leaves · Green",
                })
            },
        ),
        p(
            "Cut Stone",
            "Rocks",
            "An angular rock with flat cleaved faces.",
            Quality::Balanced,
            || {
                rock(
                    [1.6, 1.0, 1.3],
                    4.0,
                    0.3,
                    16.0,
                    0.62,
                    0.35,
                    false,
                    0.5,
                    "Rock · Limestone",
                    4.0,
                )
            },
        ),
        p(
            "Low-poly Rock",
            "Rocks",
            "A faceted rock for stylised scenes.",
            Quality::Stylized,
            || {
                rock(
                    [1.6, 1.0, 1.3],
                    2.0,
                    0.4,
                    8.0,
                    0.72,
                    0.35,
                    true,
                    0.5,
                    "Rock · Sandstone",
                    7.0,
                )
            },
        ),
        p(
            "Flat Slab",
            "Rocks",
            "A wide, flat stepping stone.",
            Quality::Balanced,
            || {
                rock(
                    [2.4, 0.45, 1.8],
                    4.0,
                    0.35,
                    6.0,
                    0.72,
                    0.9,
                    false,
                    0.5,
                    "Rock · Lichen Granite",
                    3.0,
                )
            },
        ),
        p(
            "Pebble",
            "Rocks",
            "A small smooth stone.",
            Quality::Balanced,
            || {
                rock(
                    [0.35, 0.22, 0.28],
                    3.0,
                    0.2,
                    2.0,
                    0.72,
                    0.5,
                    false,
                    2.0,
                    "Rock · Cliff Granite",
                    11.0,
                )
            },
        ),
        p(
            "Crystal Spire",
            "Rocks",
            "A tall, sharply cut spire.",
            Quality::Balanced,
            || {
                rock(
                    [0.9, 2.6, 0.9],
                    4.0,
                    0.1,
                    20.0,
                    0.6,
                    0.5,
                    true,
                    0.5,
                    "Rock · Basalt",
                    5.0,
                )
            },
        ),
        p(
            "Mossy Rock",
            "Rocks",
            "High fidelity: a boulder wearing a layer of moss clumps scattered on its upper faces.",
            Quality::Detailed,
            mossy_rock,
        ),
        p(
            "Photoreal Rock",
            "Rocks",
            "High fidelity: a boulder with a generated texture set (albedo, normal, occlusion/roughness) baked from its own crevices and edges: strata, cracks, edge wear, lichen, moss, dust.",
            Quality::Detailed,
            photoreal_rock,
        ),
        p(
            "Oak",
            "Trees",
            "A broad oak: a short flared trunk that splits into spreading limbs under a round crown.",
            Quality::Balanced,
            || tree(oak()),
        ),
        p(
            "Pine",
            "Trees",
            "A conifer: a straight trunk with whorls of level branches in a cone, needles in flat sprays.",
            Quality::Balanced,
            || {
                tree(TreeSpec {
                    style: 1.0,
                    height: 10.0,
                    trunk: 0.26,
                    levels: 3.0,
                    branches: 5.0,
                    angle: 70.0,
                    length_ratio: 0.36,
                    radius_ratio: 0.5,
                    taper: 0.92,
                    gnarl: 0.1,
                    droop: 0.35,
                    start: 0.18,
                    flare: 0.4,
                    reach: 0.35,
                    segments: 2600.0,
                    leaf_density: 14.0,
                    leaf_size: 0.75,
                    leaf_budget: 30000.0,
                    fold: 0.35,
                    leaf_droop: 0.3,
                    bark: "Bark · Pine",
                    foliage: "Leaves · Pine Needles (atlas)",
                    seed: 3.0,
                    ..TreeSpec::default()
                })
            },
        ),
        p(
            "Spruce",
            "Trees",
            "A narrow, dark conifer: drooping branches that turn up at the tips, in flat sprays of short needles.",
            Quality::Balanced,
            || {
                tree(TreeSpec {
                    style: 1.0,
                    height: 12.0,
                    trunk: 0.28,
                    levels: 3.0,
                    branches: 7.0,
                    angle: 70.0,
                    length_ratio: 0.28,
                    radius_ratio: 0.28,
                    taper: 0.95,
                    gnarl: 0.08,
                    droop: 0.7,
                    start: 0.08,
                    flare: 0.5,
                    reach: 0.55,
                    segments: 3000.0,
                    leaf_density: 24.0,
                    leaf_size: 0.46,
                    leaf_budget: 52000.0,
                    fold: 0.3,
                    leaf_droop: 0.35,
                    bark: "Bark · Pine",
                    foliage: "Leaves · Conifer Sprays (atlas)",
                    seed: 9.0,
                    loose: 0.9,
                    hang: 0.7,
                    ..TreeSpec::default()
                })
            },
        ),
        p(
            "Birch",
            "Trees",
            "A slender, pale tree: a narrow flame-shaped crown of hanging twigs with small leaves.",
            Quality::Balanced,
            || {
                tree(TreeSpec {
                    height: 9.0,
                    trunk: 0.15,
                    branches: 4.0,
                    scaffold: 3.0,
                    angle: 38.0,
                    length_ratio: 0.52,
                    radius_ratio: 0.55,
                    taper: 0.88,
                    gnarl: 0.25,
                    droop: 0.6,
                    start: 0.32,
                    shape: 6.0,
                    flare: 0.3,
                    reach: 0.12,
                    segments: 2600.0,
                    leaf_density: 26.0,
                    leaf_size: 0.4,
                    leaf_budget: 32000.0,
                    bark: "Bark · Birch",
                    young: 1.0,
                    seed: 5.0,
                    ..TreeSpec::default()
                })
            },
        ),
        p(
            "Autumn Maple",
            "Trees",
            "A rounded tree in autumn colours.",
            Quality::Balanced,
            || {
                tree(TreeSpec {
                    height: 7.0,
                    trunk: 0.28,
                    scaffold: 3.0,
                    angle: 48.0,
                    length_ratio: 0.62,
                    gnarl: 0.3,
                    droop: 0.12,
                    lift: 0.3,
                    shape: 1.0,
                    reach: 0.4,
                    foliage: "Leaves · Autumn Sprigs (atlas)",
                    seed: 8.0,
                    ..TreeSpec::default()
                })
            },
        ),
        p(
            "Dead Tree",
            "Trees",
            "A bare, twisted tree with broken limbs.",
            Quality::Balanced,
            || {
                tree(TreeSpec {
                    style: 2.0,
                    height: 6.0,
                    trunk: 0.26,
                    branches: 4.0,
                    scaffold: 1.0,
                    angle: 55.0,
                    length_ratio: 0.6,
                    taper: 0.85,
                    gnarl: 0.8,
                    droop: 0.25,
                    start: 0.3,
                    flare: 0.8,
                    leaf_density: 0.0,
                    seed: 6.0,
                    ..TreeSpec::default()
                })
            },
        ),
        p(
            "Low-poly Tree",
            "Trees",
            "A stylised tree: a round crown of faceted clumps.",
            Quality::Stylized,
            || {
                tree(TreeSpec {
                    height: 5.0,
                    trunk: 0.22,
                    levels: 3.0,
                    branches: 4.0,
                    scaffold: 2.0,
                    angle: 50.0,
                    length_ratio: 0.6,
                    gnarl: 0.25,
                    start: 0.35,
                    shape: 1.0,
                    leaf_density: 12.0,
                    leaf_size: 1.0,
                    seed: 2.0,
                    ..TreeSpec::default()
                })
            },
        ),
        p(
            "Low-poly Pine",
            "Trees",
            "A stylised conifer: tiered cones round the trunk.",
            Quality::Stylized,
            || {
                tree(TreeSpec {
                    style: 1.0,
                    height: 7.0,
                    trunk: 0.2,
                    levels: 2.0,
                    branches: 5.0,
                    length_ratio: 0.36,
                    taper: 0.9,
                    gnarl: 0.05,
                    droop: 0.4,
                    start: 0.2,
                    leaf_density: 12.0,
                    leaf_size: 1.0,
                    bark: "Bark · Pine",
                    seed: 4.0,
                    ..TreeSpec::default()
                })
            },
        ),
        p(
            "Ancient Oak",
            "Trees",
            "High fidelity: a huge flared trunk on roots, wide gnarled limbs under a dome, moss on the bark.",
            Quality::Detailed,
            ancient_oak,
        ),
        p(
            "Grass Clump",
            "Plants",
            "A tuft of grass blades.",
            Quality::Balanced,
            || {
                single_plant(
                    "blades",
                    &[("count", 70.0), ("width", 0.011), ("height", 0.4), ("bend", 0.7)],
                    "blades",
                    "Leaves · Grass Blade",
                )
            },
        ),
        p(
            "Meadow Patch",
            "Plants",
            "A square metre of real grass: hundreds of thin blades, some of them dry.",
            Quality::Balanced,
            || {
                single_plant(
                    "blades",
                    &[
                        ("count", 260.0),
                        ("height", 0.3),
                        ("width", 0.009),
                        ("spread", 0.6),
                        ("bend", 0.8),
                        ("segments", 3.0),
                        ("seed", 8.0),
                        ("dry", 0.15),
                    ],
                    "blades",
                    "Leaves · Grass Blade",
                )
            },
        ),
        p(
            "Fallen Leaves",
            "Plants",
            "Dry leaves lying on the ground, curled and tilted. Two kinds, each with its own texture.",
            Quality::Balanced,
            fallen_leaves,
        ),
        p(
            "Tall Grass",
            "Plants",
            "Long, arching blades.",
            Quality::Balanced,
            || {
                single_plant(
                    "blades",
                    &[
                        ("count", 70.0),
                        ("height", 0.85),
                        ("width", 0.013),
                        ("dry", 0.2),
                        ("spread", 0.35),
                        ("bend", 0.8),
                        ("seed", 4.0),
                    ],
                    "blades",
                    "Leaves · Grass Blade",
                )
            },
        ),
        p(
            "Fern",
            "Plants",
            "A rosette of arching fronds.",
            Quality::Balanced,
            || single_plant("fronds", &[], "fronds", "Leaves · Fern Frond"),
        ),
        p(
            "Fern Patch",
            "Plants",
            "High fidelity: many large fronds in a loose patch, like a forest floor.",
            Quality::Detailed,
            || {
                single_plant(
                    "fronds",
                    &[
                        ("count", 34.0),
                        ("height", 0.85),
                        ("width", 0.24),
                        ("spread", 1.1),
                        ("bend", 0.85),
                        ("segments", 6.0),
                        ("seed", 3.0),
                    ],
                    "fronds",
                    "Leaves · Fern Frond",
                )
            },
        ),
        p(
            "Shrub",
            "Plants",
            "A leafy bush: several stems from the ground, twigs and small leaves.",
            Quality::Balanced,
            || shrub("Leaves · Broadleaf Sprigs (atlas)", 1.0),
        ),
        p(
            "Autumn Shrub",
            "Plants",
            "A bush in autumn colours.",
            Quality::Balanced,
            || shrub("Leaves · Autumn Sprigs (atlas)", 3.0),
        ),
        p(
            "Pink Flower",
            "Plants",
            "A single flower on a stem.",
            Quality::Balanced,
            || flower("Petals · Pink", 9.0, 1.0),
        ),
        p(
            "White Flower",
            "Plants",
            "A daisy-like flower.",
            Quality::Balanced,
            || flower("Petals · White", 14.0, 6.0),
        ),
    ]
}

#[cfg(test)]
mod tests;
