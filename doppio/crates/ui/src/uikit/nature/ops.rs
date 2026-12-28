//! The node library of the Nature Generator: every op is one row of [`NODES`].
//!
//! Categories: **Shapes** (icosphere, ellipsoid), **Modifiers** (noise, cut planes, flat base,
//! transform, shading, UVs, subdivide, merge), **Trees** (grow, roots, tubes, leaves), **Plants**
//! (blades, fronds, bushes, stems, petals), **Scatter** (points on a surface, instances) and
//! **Output** (Part, Output).

use super::foliage::{self, Outline, Phyllotaxis};
use super::graph::*;
use super::mesh::*;
use super::plant;
use super::rock;
use super::tree::{self, CrownShape, GrowParams, TreeStyle};
use crate::uikit::procedural::{choice, float, int};

// ---------------------------------------------------------------- materials

/// Where a part's material comes from. The index in [`MATERIAL_LABELS`] is what graphs store.
#[derive(Debug, Clone, Copy)]
enum Source {
    Library(&'static str),
    Cards(&'static str),
    Solid([f32; 3]),
    Custom,
    ProjectMaterial,
    ProjectTexture,
    /// Keep the material a Material node upstream gave the mesh.
    FromNode,
}

/// `(label, source, stylised colour)`.
const MATERIALS: &[(&str, Source, [f32; 3])] = &[
    (
        "Rock · Cliff Granite",
        Source::Library("Cliff Granite"),
        [0.50, 0.50, 0.52],
    ),
    (
        "Rock · Basalt",
        Source::Library("Basalt Columns"),
        [0.20, 0.20, 0.22],
    ),
    (
        "Rock · Limestone",
        Source::Library("Limestone Strata"),
        [0.72, 0.70, 0.62],
    ),
    (
        "Rock · Sandstone",
        Source::Library("Sandstone Canyon"),
        [0.68, 0.45, 0.30],
    ),
    (
        "Rock · Mossy Boulder",
        Source::Library("Mossy Boulder"),
        [0.40, 0.45, 0.35],
    ),
    (
        "Rock · Lichen Granite",
        Source::Library("Lichen Granite"),
        [0.55, 0.55, 0.50],
    ),
    (
        "Bark · Oak",
        Source::Library("Oak Bark"),
        [0.36, 0.25, 0.16],
    ),
    (
        "Bark · Pine",
        Source::Library("Pine Bark"),
        [0.33, 0.22, 0.15],
    ),
    (
        "Bark · Birch",
        Source::Library("Birch Bark"),
        [0.82, 0.80, 0.75],
    ),
    (
        "Ground · Lawn Grass",
        Source::Library("Lawn Grass"),
        [0.30, 0.48, 0.20],
    ),
    (
        "Ground · Pine Needles",
        Source::Library("Pine Needles"),
        [0.35, 0.25, 0.15],
    ),
    (
        "Leaves · Green",
        Source::Cards("Green Leaf"),
        [0.26, 0.50, 0.16],
    ),
    (
        "Leaves · Autumn",
        Source::Cards("Autumn Leaf"),
        [0.80, 0.42, 0.10],
    ),
    (
        "Leaves · Willow (narrow)",
        Source::Cards("Willow Leaf"),
        [0.36, 0.55, 0.22],
    ),
    (
        "Petals · Pink",
        Source::Cards("Petal Pink"),
        [0.92, 0.45, 0.62],
    ),
    (
        "Petals · White",
        Source::Cards("Petal White"),
        [0.94, 0.94, 0.92],
    ),
    (
        "Petals · Yellow",
        Source::Cards("Petal Yellow"),
        [0.97, 0.75, 0.15],
    ),
    (
        "Solid · Green",
        Source::Solid([0.24, 0.45, 0.16]),
        [0.24, 0.45, 0.16],
    ),
    (
        "Solid · Brown",
        Source::Solid([0.36, 0.25, 0.16]),
        [0.36, 0.25, 0.16],
    ),
    (
        "Solid · Grey",
        Source::Solid([0.5, 0.5, 0.52]),
        [0.5, 0.5, 0.52],
    ),
    (
        "Solid · Yellow",
        Source::Solid([0.95, 0.75, 0.1]),
        [0.95, 0.75, 0.1],
    ),
    ("Solid · Custom colour", Source::Custom, [0.5, 0.5, 0.5]),
    (
        "Your material (.mat)",
        Source::ProjectMaterial,
        [0.5, 0.4, 0.3],
    ),
    (
        "Your texture (cut-out PNG)",
        Source::ProjectTexture,
        [0.5, 0.5, 0.5],
    ),
    (
        "Leaves · Broadleaf Mix (atlas)",
        Source::Cards("Atlas · Broadleaf"),
        [0.26, 0.50, 0.16],
    ),
    (
        "Leaves · Autumn Mix (atlas)",
        Source::Cards("Atlas · Autumn"),
        [0.80, 0.42, 0.10],
    ),
    (
        "From nodes (Material / Texture)",
        Source::FromNode,
        [0.5, 0.5, 0.5],
    ),
];

const MATERIAL_LABELS: &[&str] = &[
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
    "From nodes (Material / Texture)",
];

/// Card materials only the **Leaf / Petal Texture** node offers. The Part node's own pick list is
/// stored by index in saved graphs, so it keeps its order and these are looked up here instead.
const EXTRA_CARDS: &[(&str, Source, [f32; 3])] = &[
    (
        "Leaves · Broadleaf Sprigs (atlas)",
        Source::Cards(super::sprigs::BROADLEAF_SPRIGS),
        [0.26, 0.48, 0.16],
    ),
    (
        "Leaves · Autumn Sprigs (atlas)",
        Source::Cards(super::sprigs::AUTUMN_SPRIGS),
        [0.78, 0.4, 0.1],
    ),
    (
        "Leaves · Conifer Sprays (atlas)",
        Source::Cards(super::sprigs::CONIFER_SPRAYS),
        [0.16, 0.32, 0.12],
    ),
    (
        "Leaves · Pine Needles (atlas)",
        Source::Cards(super::sprigs::PINE_NEEDLES),
        [0.18, 0.34, 0.13],
    ),
    (
        "Leaves · Fern Frond",
        Source::Cards("Fern Frond"),
        [0.24, 0.42, 0.14],
    ),
    (
        "Leaves · Grass Blade",
        Source::Cards("Grass Blade"),
        [0.30, 0.45, 0.16],
    ),
    (
        "Leaves · Fallen Oak",
        Source::Cards("Fallen Oak Leaf"),
        [0.42, 0.31, 0.21],
    ),
    (
        "Leaves · Fallen Beech",
        Source::Cards("Fallen Beech Leaf"),
        [0.46, 0.34, 0.21],
    ),
];

/// True when the label table the editor shows matches the material table graphs index into.
pub fn material_tables_match() -> bool {
    MATERIALS.len() == MATERIAL_LABELS.len()
        && MATERIALS
            .iter()
            .zip(MATERIAL_LABELS)
            .all(|(m, l)| m.0 == *l)
}

/// Index of a part name (used by presets).
pub fn part_name_index(name: &str) -> f32 {
    PART_NAMES.iter().position(|n| *n == name).unwrap_or(0) as f32
}

/// Index of a material label (used by presets).
pub fn material_index(label: &str) -> f32 {
    MATERIALS.iter().position(|m| m.0 == label).unwrap_or(0) as f32
}

/// True when a Part's material choice is "From nodes" (keep what upstream produced).
pub fn is_from_nodes_choice(index: usize) -> bool {
    matches!(MATERIALS.get(index), Some((_, Source::FromNode, _)))
}

const PART_NAMES: &[&str] = &[
    "trunk", "branches", "roots", "leaves", "rock", "moss", "stem", "petals", "center", "blades",
    "fronds", "ground", "body",
];

/// The material for a table label at a quality level (low poly falls back to a solid colour).
pub fn spec_for_label(label: &str, quality: super::Quality) -> MaterialSpec {
    let (_, source, stylised) = MATERIALS
        .iter()
        .chain(EXTRA_CARDS)
        .find(|m| m.0 == label)
        .copied()
        .unwrap_or(MATERIALS[0]);
    match source {
        Source::Library(_) | Source::Cards(_) if quality == super::Quality::Stylized => {
            MaterialSpec::Solid {
                rgb: stylised,
                roughness: 0.85,
            }
        }
        Source::Library(name) => MaterialSpec::Preset(name),
        Source::Cards(name) => MaterialSpec::Cards(name),
        Source::Solid(rgb) => MaterialSpec::Solid {
            rgb,
            roughness: 0.8,
        },
        Source::Custom | Source::ProjectMaterial | Source::ProjectTexture | Source::FromNode => {
            MaterialSpec::Solid {
                rgb: stylised,
                roughness: 0.85,
            }
        }
    }
}

/// The colour of a `Solid · ...` label.
pub fn solid_rgb(label: &str) -> [f32; 3] {
    debug_assert!(
        MATERIALS.iter().any(|m| m.0 == label),
        "no material is called {label}"
    );
    MATERIALS
        .iter()
        .find_map(|m| match m.1 {
            Source::Solid(rgb) if m.0 == label => Some(rgb),
            _ => None,
        })
        .unwrap_or([0.4, 0.4, 0.4])
}

/// Labels the material nodes offer, by kind.
pub const LIBRARY_LABELS: &[&str] = &[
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
];
pub const CARD_LABELS: &[&str] = &[
    "Leaves · Green",
    "Leaves · Autumn",
    "Leaves · Willow (narrow)",
    "Leaves · Broadleaf Mix (atlas)",
    "Leaves · Autumn Mix (atlas)",
    "Petals · Pink",
    "Petals · White",
    "Petals · Yellow",
    "Leaves · Broadleaf Sprigs (atlas)",
    "Leaves · Autumn Sprigs (atlas)",
    "Leaves · Conifer Sprays (atlas)",
    "Leaves · Pine Needles (atlas)",
    "Leaves · Fern Frond",
    "Leaves · Grass Blade",
    "Leaves · Fallen Oak",
    "Leaves · Fallen Beech",
];

/// Atlas columns and rows of a card material (1 x 1 = one picture).
pub fn atlas_of(spec: &MaterialSpec) -> (u32, u32) {
    match spec {
        MaterialSpec::Cards(name) if name.starts_with("Atlas") => (4, 2),
        MaterialSpec::Project(_, atlas) | MaterialSpec::ProjectTexture(_, atlas) => *atlas,
        MaterialSpec::Edited(inner, _) => atlas_of(inner),
        _ => (1, 1),
    }
}

/// True when a card material's picture holds whole twigs (sprigs of leaves, sprays of needles) rather
/// than one leaf: the Leaves node then lays them out as twig cards. A library twig atlas keeps the
/// word in the file it is baked into, so it is still known once a preset is applied in a project.
pub fn is_twig_material(spec: &MaterialSpec) -> bool {
    match spec {
        MaterialSpec::Cards(name) => super::sprigs::is_twig_atlas(name),
        MaterialSpec::Project(path, _) | MaterialSpec::ProjectTexture(path, _) => {
            super::sprigs::is_twig_atlas(path)
        }
        MaterialSpec::Edited(inner, _) => is_twig_material(inner),
        _ => false,
    }
}

/// The material a Part node gives its mesh when no material is wired into its port.
fn material_for(
    index: usize,
    rgb: [f32; 3],
    roughness: f32,
    path: &str,
    quality: super::Quality,
) -> MaterialSpec {
    let (_, source, stylised) = MATERIALS[index.min(MATERIALS.len() - 1)];
    let stylized = quality == super::Quality::Stylized;
    match source {
        Source::Library(_) | Source::Cards(_) if stylized => MaterialSpec::Solid {
            rgb: stylised,
            roughness: 0.85,
        },
        Source::Library(name) => MaterialSpec::Preset(name),
        Source::Cards(name) => MaterialSpec::Cards(name),
        Source::Solid(rgb) => MaterialSpec::Solid {
            rgb,
            roughness: 0.8,
        },
        Source::Custom => MaterialSpec::Solid { rgb, roughness },
        // Your own assets are always used as they are, whatever the quality.
        Source::ProjectMaterial if !path.is_empty() => {
            MaterialSpec::Project(path.to_owned(), (1, 1))
        }
        Source::ProjectTexture if !path.is_empty() => {
            MaterialSpec::ProjectTexture(path.to_owned(), (1, 1))
        }
        Source::ProjectMaterial | Source::ProjectTexture | Source::FromNode => {
            MaterialSpec::Solid {
                rgb: stylised,
                roughness: 0.85,
            }
        }
    }
}

fn preview_colour(spec: &MaterialSpec, fallback: [f32; 3]) -> [f32; 3] {
    match spec {
        MaterialSpec::Solid { rgb, .. } => *rgb,
        MaterialSpec::Preset(name) | MaterialSpec::Cards(name) => MATERIALS
            .iter()
            .chain(EXTRA_CARDS)
            .find(|m| matches!(m.1, Source::Library(n) | Source::Cards(n) if n == *name))
            .map(|m| m.2)
            .unwrap_or(fallback),
        MaterialSpec::Edited(inner, edit) => edit.grade(preview_colour(inner, fallback)),
        _ => fallback,
    }
}

// --------------------------------------------------------------------- helpers

fn mesh_out(part: Part) -> Vec<Value> {
    vec![Value::Mesh(part)]
}

fn rng_for(a: &Args, seed: f32) -> Rng {
    Rng::new((seed as u32).wrapping_add(a.salt))
}

fn centroid_radius(part: &Part) -> (V3, f32) {
    let (lo, hi) = part.bounds();
    let c = lerp(lo, hi, 0.5);
    let r = part
        .positions
        .iter()
        .map(|p| length(sub(*p, c)))
        .fold(0.0f32, f32::max);
    (c, r.max(1e-4))
}

// ------------------------------------------------------------------- shapes

const ICO_P: &[crate::uikit::procedural::ParamSpec] = &[
    int("detail", "Subdivisions", 1, 5, 4),
    float("radius", "Radius (m)", 0.05, 10.0, 1.0, 0.05),
];

fn eval_icosphere(a: &Args) -> Vec<Value> {
    let detail = if a.stylized() {
        a.u(0).min(2)
    } else if a.quality == super::Quality::Detailed {
        a.u(0) + 1
    } else {
        a.u(0)
    };
    let radius = a.f(1);
    let (directions, faces) = rock::icosphere(detail.clamp(1, 5));
    let mut part = Part::new(
        "mesh",
        MaterialSpec::Solid {
            rgb: [0.5; 3],
            roughness: 0.9,
        },
        [0.5, 0.5, 0.52],
    );
    for d in &directions {
        part.vertex(mul(*d, radius), *d, [0.0, 0.0]);
    }
    for f in &faces {
        part.triangle(f[0], f[1], f[2]);
    }
    mesh_out(part)
}

const ELLIPSOID_P: &[crate::uikit::procedural::ParamSpec] = &[
    float("rx", "Radius X (m)", 0.005, 5.0, 0.2, 0.005),
    float("ry", "Radius Y (m)", 0.005, 5.0, 0.2, 0.005),
    float("rz", "Radius Z (m)", 0.005, 5.0, 0.2, 0.005),
    float("x", "Offset X", -10.0, 10.0, 0.0, 0.01),
    float("y", "Offset Y", -10.0, 10.0, 0.0, 0.01),
    float("z", "Offset Z", -10.0, 10.0, 0.0, 0.01),
    int("detail", "Subdivisions", 1, 4, 2),
    float("wobble", "Wobble", 0.0, 0.6, 0.15, 0.01),
    int("seed", "Seed", 0, 9999, 1),
];

fn eval_ellipsoid(a: &Args) -> Vec<Value> {
    let detail = if a.stylized() { a.u(6).min(1) } else { a.u(6) };
    mesh_out(plant::ellipsoid(
        [a.f(0), a.f(1), a.f(2)],
        [a.f(3), a.f(4), a.f(5)],
        detail,
        a.f(7),
        a.u(8).wrapping_add(a.salt),
    ))
}

// ---------------------------------------------------------------- modifiers

const SURFACE_RES: &[&str] = &["256", "512", "1024", "2048"];

const SURFACE_P: &[crate::uikit::procedural::ParamSpec] = &[
    float("moss", "Moss", 0.0, 1.0, 0.5, 0.01),
    float("lichen", "Lichen", 0.0, 1.0, 0.4, 0.01),
    float("cracks", "Cracks", 0.0, 1.0, 0.5, 0.01),
    float("wear", "Edge wear", 0.0, 1.0, 0.5, 0.01),
    float("dust", "Dust", 0.0, 1.0, 0.3, 0.01),
    float("scale", "Pattern scale", 0.2, 4.0, 1.0, 0.05),
    float("warmth", "Warmth (grey to sandstone)", 0.0, 1.0, 0.4, 0.01),
    choice("resolution", "Texture size", SURFACE_RES, 2),
    int("seed", "Seed", 0, 9999, 1),
];

/// Attaches a generated rock texture set (baked from this mesh's own crevices and edges).
fn eval_surface(a: &Args) -> Vec<Value> {
    let Some(mesh) = a.mesh(0) else {
        return mesh_out(empty());
    };
    let mut part = super::bake::atlas_unwrap(mesh);
    let resolution = [256u32, 512, 1024, 2048][(a.u(7) as usize).min(3)];
    // The stylised range never needs big textures.
    let resolution = if a.stylized() {
        resolution.min(512)
    } else {
        resolution
    };
    part.surface = Some(super::surface::SurfaceSpec {
        moss: a.f(0),
        lichen: a.f(1),
        cracks: a.f(2),
        wear: a.f(3),
        dust: a.f(4),
        scale: a.f(5),
        warmth: a.f(6),
        resolution,
        seed: a.u(8),
    });
    mesh_out(part)
}

const DISPLACE_P: &[crate::uikit::procedural::ParamSpec] = &[
    float("amount", "Amount", 0.0, 2.0, 0.5, 0.01),
    float("frequency", "Frequency", 0.2, 12.0, 1.6, 0.05),
    int("octaves", "Octaves", 1, 6, 4),
    int("seed", "Seed", 0, 9999, 1),
];

fn eval_displace(a: &Args) -> Vec<Value> {
    let Some(mesh) = a.mesh(0) else {
        return mesh_out(empty());
    };
    let (center, radius) = centroid_radius(mesh);
    let offset = {
        let mut rng = rng_for(a, a.f(3));
        [
            rng.range(-50.0, 50.0),
            rng.range(-50.0, 50.0),
            rng.range(-50.0, 50.0),
        ]
    };
    let mut part = mesh.clone();
    for (i, p) in part.positions.iter_mut().enumerate() {
        // Along the normal, so the shape is whatever the previous node made.
        let normal = if length(mesh.normals[i]) > 0.5 {
            mesh.normals[i]
        } else {
            normalize(sub(*p, center))
        };
        let noise = fbm3(
            add(mul(sub(*p, center), a.f(1) / radius), offset),
            a.u(3),
            a.u(2).max(1),
        );
        *p = add(*p, mul(normal, a.f(0) * 0.9 * (noise - 0.5) * radius));
    }
    mesh_out(part)
}

const STRATA_P: &[crate::uikit::procedural::ParamSpec] = &[
    float("amount", "Ledge depth", 0.0, 1.0, 0.25, 0.01),
    int("layers", "Layers", 2, 40, 9),
    float("tilt", "Tilt (deg)", 0.0, 60.0, 8.0, 0.5),
    float("wobble", "Wobble", 0.0, 1.0, 0.35, 0.01),
    int("seed", "Seed", 0, 9999, 1),
];

/// Sedimentary layers: the surface steps in and out between bands, harder bands standing proud of softer ones,
/// the bands tilted and bent so no two rocks read alike.
fn eval_strata(a: &Args) -> Vec<Value> {
    let Some(mesh) = a.mesh(0) else {
        return mesh_out(empty());
    };
    let (center, radius) = centroid_radius(mesh);
    let layers = a.u(1).max(2) as f32;
    let tilt = a.f(2).to_radians();
    let axis = {
        let mut rng = rng_for(a, a.f(4));
        let yaw = rng.range(0.0, std::f32::consts::TAU);
        [tilt.sin() * yaw.cos(), tilt.cos(), tilt.sin() * yaw.sin()]
    };
    let mut part = mesh.clone();
    for (i, p) in part.positions.iter_mut().enumerate() {
        let normal = if length(mesh.normals[i]) > 0.5 {
            mesh.normals[i]
        } else {
            normalize(sub(*p, center))
        };
        let local = sub(*p, center);
        let bend = (fbm3(mul(local, 1.5 / radius), a.u(4), 2) - 0.5) * a.f(3) * 2.0;
        let t = (dot(local, axis) / radius * 0.5 + 0.5) * layers + bend;
        // Each band swells slowly and falls back over its last fifth: a smooth sawtooth, so the lip is a ledge and
        // not a one-vertex step that aliases at the mesh's resolution.
        let phase = t - t.floor();
        let smooth = |x: f32| x * x * (3.0 - 2.0 * x);
        let rise = smooth((phase / 0.8).clamp(0.0, 1.0));
        let fall = smooth(((phase - 0.8) / 0.2).clamp(0.0, 1.0));
        let hardness = 0.35 + 0.65 * hash3_band(t.floor() as i32, a.u(4));
        let ledge = (rise * (1.0 - fall) - 0.4) * hardness;
        *p = add(*p, mul(normal, ledge * a.f(0) * radius * 0.2));
    }
    mesh_out(part)
}

fn hash3_band(band: i32, seed: u32) -> f32 {
    super::mesh::hash3(band, 7, 13, seed)
}

const FRACTURE_P: &[crate::uikit::procedural::ParamSpec] = &[
    float("amount", "Crack depth", 0.0, 1.0, 0.3, 0.01),
    float("frequency", "Blocks per radius", 0.5, 10.0, 2.5, 0.05),
    float("width", "Crack width", 0.01, 0.5, 0.12, 0.005),
    int("seed", "Seed", 0, 9999, 1),
    float("steps", "Steps between blocks", 0.0, 1.0, 0.5, 0.01),
    float("closed", "Closed joints", 0.0, 0.95, 0.45, 0.01),
];

/// Fractures: stone splits along joints, three families of nearly parallel planes at unequal distances. Many stay shut, and
/// the slab between two of them stands a little higher or lower than its neighbour.
fn eval_fracture(a: &Args) -> Vec<Value> {
    let Some(mesh) = a.mesh(0) else {
        return mesh_out(empty());
    };
    let (center, radius) = centroid_radius(mesh);
    let (width, steps, closed, seed) = (a.f(2).max(0.005), a.f(4), a.f(5), a.u(3));
    let mut rng = Rng::new(seed.wrapping_add(907));
    // One family lies nearly flat, the others stand on it; none is square to another.
    let lean = |rng: &mut Rng, axis: V3| normalize(add(axis, mul(rng.direction(), 0.35)));
    let turn = rng.range(0.0, std::f32::consts::TAU);
    let families = [
        (lean(&mut rng, [0.0, 1.0, 0.0]), 0.75),
        (lean(&mut rng, [turn.cos(), 0.1, turn.sin()]), 1.0),
        (lean(&mut rng, [-turn.sin(), 0.1, turn.cos()]), 0.6),
    ];
    let chance = |family: usize, joint: i32, k: f32| {
        noise3(
            [
                joint as f32 * 7.31 + 0.5,
                family as f32 * 19.7 + 0.5,
                k * 11.3 + 0.5,
            ],
            seed,
        )
    };
    let mut part = mesh.clone();
    for (i, p) in part.positions.iter_mut().enumerate() {
        let normal = if length(mesh.normals[i]) > 0.5 {
            mesh.normals[i]
        } else {
            normalize(sub(*p, center))
        };
        let q = mul(sub(*p, center), a.f(1) / radius);
        // Joints are planes, but not perfect ones.
        let bent = (fbm3(mul(q, 0.9), seed + 5, 3) - 0.5) * 0.5;
        let (mut cut, mut level) = (0.0f32, 0.0f32);
        for (family, (axis, dense)) in families.iter().enumerate() {
            let along = dot(q, *axis) * dense + bent;
            // Unequal distances: every joint is off its place by up to a third.
            let place = |joint: i32| joint as f32 + (chance(family, joint, 1.0) - 0.5) * 0.7;
            let mut slab = along.floor() as i32;
            if along < place(slab) {
                slab -= 1;
            } else if along >= place(slab + 1) {
                slab += 1;
            }
            for joint in [slab, slab + 1] {
                if chance(family, joint, 2.0) < 0.2 + 0.6 * closed {
                    continue;
                }
                let away = ((along - place(joint)).abs() / width).min(1.0);
                cut = cut.max(1.0 - away * away * (3.0 - 2.0 * away));
            }
            level += chance(family, slab, 3.0) - 0.5;
        }
        let depth = cut + steps * 0.8 * (0.5 - level);
        *p = add(*p, mul(normal, -depth * a.f(0) * radius * 0.12));
    }
    mesh_out(part)
}

const CUT_P: &[crate::uikit::procedural::ParamSpec] = &[
    int("count", "Planes", 0, 40, 7),
    float("depth", "Depth", 0.3, 1.0, 0.72, 0.01),
    int("seed", "Seed", 0, 9999, 1),
];

fn eval_cut(a: &Args) -> Vec<Value> {
    let Some(mesh) = a.mesh(0) else {
        return mesh_out(empty());
    };
    let (lo, hi) = mesh.bounds();
    let center = lerp(lo, hi, 0.5);
    let half = mul(sub(hi, lo), 0.5);
    let mut rng = rng_for(a, a.f(2));
    let planes: Vec<(V3, f32)> = (0..a.u(0).min(40))
        .map(|_| (rng.direction(), rng.range(a.f(1), 1.0)))
        .collect();
    let mut part = mesh.clone();
    for p in &mut part.positions {
        let mut q = [
            (p[0] - center[0]) / half[0].max(1e-4),
            (p[1] - center[1]) / half[1].max(1e-4),
            (p[2] - center[2]) / half[2].max(1e-4),
        ];
        for (n, d) in &planes {
            let over = dot(q, *n) - d;
            if over > 0.0 {
                q = sub(q, mul(*n, over));
            }
        }
        *p = [
            center[0] + q[0] * half[0],
            center[1] + q[1] * half[1],
            center[2] + q[2] * half[2],
        ];
    }
    mesh_out(part)
}

const FLAT_P: &[crate::uikit::procedural::ParamSpec] =
    &[float("amount", "Flatten", 0.0, 1.0, 0.35, 0.01)];

fn eval_flat_base(a: &Args) -> Vec<Value> {
    let Some(mesh) = a.mesh(0) else {
        return mesh_out(empty());
    };
    let (lo, hi) = mesh.bounds();
    let center_y = (lo[1] + hi[1]) * 0.5;
    let floor = center_y + (lo[1] - center_y) * (1.0 - a.f(0) * 0.8);
    let mut part = mesh.clone();
    for p in &mut part.positions {
        p[1] = p[1].max(floor);
    }
    mesh_out(part)
}

const TRANSFORM_P: &[crate::uikit::procedural::ParamSpec] = &[
    float("sx", "Scale X", 0.01, 30.0, 1.0, 0.01),
    float("sy", "Scale Y", 0.01, 30.0, 1.0, 0.01),
    float("sz", "Scale Z", 0.01, 30.0, 1.0, 0.01),
    float("rotate", "Rotate Y (deg)", -180.0, 180.0, 0.0, 1.0),
    float("x", "Move X", -30.0, 30.0, 0.0, 0.01),
    float("y", "Move Y", -30.0, 30.0, 0.0, 0.01),
    float("z", "Move Z", -30.0, 30.0, 0.0, 0.01),
];

pub(super) fn rotate_y(v: V3, radians: f32) -> V3 {
    let (s, c) = radians.sin_cos();
    [v[0] * c + v[2] * s, v[1], -v[0] * s + v[2] * c]
}

fn eval_transform(a: &Args) -> Vec<Value> {
    let Some(mesh) = a.mesh(0) else {
        return mesh_out(empty());
    };
    let (scale, turn) = ([a.f(0), a.f(1), a.f(2)], a.f(3).to_radians());
    let mut part = mesh.clone();
    for (i, p) in part.positions.iter_mut().enumerate() {
        let q = rotate_y([p[0] * scale[0], p[1] * scale[1], p[2] * scale[2]], turn);
        *p = add(q, [a.f(4), a.f(5), a.f(6)]);
        let n = mesh.normals[i];
        part.normals[i] = normalize(rotate_y(
            [n[0] / scale[0], n[1] / scale[1], n[2] / scale[2]],
            turn,
        ));
    }
    mesh_out(part)
}

fn eval_ground(a: &Args) -> Vec<Value> {
    let Some(mesh) = a.mesh(0) else {
        return mesh_out(empty());
    };
    let (lo, _) = mesh.bounds();
    let mut part = mesh.clone();
    part.translate([0.0, -lo[1], 0.0]);
    mesh_out(part)
}

const SHADE_P: &[crate::uikit::procedural::ParamSpec] = &[
    choice(
        "mode",
        "Shading",
        &["Smooth", "Flat (low poly)", "Crease"],
        2,
    ),
    float("angle", "Crease angle", 5.0, 90.0, 38.0, 1.0),
];

fn eval_shade(a: &Args) -> Vec<Value> {
    let Some(mesh) = a.mesh(0) else {
        return mesh_out(empty());
    };
    // Stylised models are always faceted.
    let mode = if a.stylized() { 1 } else { a.u(0) };
    let part = match mode {
        0 => {
            let mut welded = mesh.weld(1e-5);
            welded.recompute_normals();
            welded
        }
        1 => {
            let mut p = mesh.clone();
            p.flat_shade();
            p
        }
        _ => mesh.crease_normals(a.f(1)),
    };
    mesh_out(part)
}

const UVBOX_P: &[crate::uikit::procedural::ParamSpec] =
    &[float("scale", "Texture repeats / m", 0.05, 8.0, 0.5, 0.05)];

fn eval_uv_box(a: &Args) -> Vec<Value> {
    let Some(mesh) = a.mesh(0) else {
        return mesh_out(empty());
    };
    mesh_out(rock::box_uv_unweld(mesh, a.f(0)))
}

const SUBDIV_P: &[crate::uikit::procedural::ParamSpec] = &[int("levels", "Levels", 1, 3, 1)];

fn eval_subdivide(a: &Args) -> Vec<Value> {
    let Some(mesh) = a.mesh(0) else {
        return mesh_out(empty());
    };
    let mut part = mesh.clone();
    for _ in 0..a.u(0).clamp(1, 3) {
        if part.triangle_count() > 60_000 {
            break;
        }
        part = part.subdivide();
    }
    mesh_out(part)
}

const MERGE_IN: &[PortDef] = &[
    port("A", Kind::Mesh),
    port("B", Kind::Mesh),
    port("C", Kind::Mesh),
    port("D", Kind::Mesh),
];

fn eval_merge(a: &Args) -> Vec<Value> {
    let mut out: Option<Part> = None;
    for i in 0..4 {
        if let Some(mesh) = a.mesh(i) {
            match out.as_mut() {
                Some(part) => part.append(mesh),
                None => out = Some(mesh.clone()),
            }
        }
    }
    mesh_out(out.unwrap_or_else(empty))
}

fn empty() -> Part {
    Part::new(
        "mesh",
        MaterialSpec::Solid {
            rgb: [0.5; 3],
            roughness: 0.9,
        },
        [0.5; 3],
    )
}

// ------------------------------------------------------------------- trees

const GROW_P: &[crate::uikit::procedural::ParamSpec] = &[
    choice("style", "Style", &TreeStyle::LABELS, 0),
    float("height", "Height (m)", 0.8, 40.0, 5.0, 0.1),
    float("trunk_radius", "Trunk radius (m)", 0.02, 2.0, 0.24, 0.01),
    int("levels", "Branch levels", 1, 4, 3),
    int("branches", "Branches per limb", 1, 8, 4),
    float("branch_angle", "Branch angle", 10.0, 85.0, 48.0, 1.0),
    float("length_ratio", "Child length", 0.25, 0.95, 0.62, 0.01),
    float("radius_ratio", "Child thickness", 0.2, 0.9, 0.55, 0.01),
    float("taper", "Taper", 0.0, 1.0, 0.85, 0.01),
    float("gnarl", "Gnarl", 0.0, 1.0, 0.35, 0.01),
    float("droop", "Droop", -0.5, 1.0, 0.15, 0.01),
    float("start", "Branches start at", 0.0, 0.9, 0.35, 0.01),
    int("max_segments", "Segment budget", 100, 6000, 1800),
    int("seed", "Seed", 0, 9999, 1),
    int("scaffold", "Extra main limbs", 0, 8, 0),
    float("lift", "Limbs sweep up", 0.0, 1.0, 0.0, 0.01),
    choice("shape", "Crown shape", &CrownShape::LABELS, 0),
    float("flare", "Trunk flare", 0.0, 2.0, 0.5, 0.01),
    float("reach", "Tips reach up", 0.0, 1.0, 0.3, 0.01),
    float("loose", "Loose whorls (conifer)", 0.0, 1.0, 0.0, 0.01),
];

fn eval_grow(a: &Args) -> Vec<Value> {
    let (levels, budget) = if a.stylized() {
        (a.u(3).min(2), a.u(12).min(260))
    } else {
        (a.u(3), a.u(12))
    };
    let params = GrowParams {
        style: TreeStyle::from_index(a.u(0) as usize),
        height: a.f(1),
        trunk_radius: a.f(2),
        levels: levels.clamp(1, 4),
        branches: a.u(4).clamp(1, 8),
        branch_angle: a.f(5),
        length_ratio: a.f(6),
        radius_ratio: a.f(7),
        taper: a.f(8),
        gnarl: a.f(9),
        droop: a.f(10),
        start: a.f(11),
        max_segments: if a.quality == super::Quality::Detailed {
            budget * 3 / 2
        } else {
            budget
        },
        seed: a.u(13).wrapping_add(a.salt),
        scaffold: a.u(14).min(8),
        lift: a.f(15),
        shape: CrownShape::from_index(a.u(16) as usize),
        flare: a.f(17),
        reach: a.f(18),
        loose: a.f(19),
        detail: match a.quality {
            super::Quality::Stylized => 0.5,
            super::Quality::Balanced => 1.0,
            super::Quality::Detailed => 1.4,
        },
    };
    vec![Value::Skeleton(tree::grow(&params))]
}

const COLONY_P: &[crate::uikit::procedural::ParamSpec] = &[
    float("height", "Mature height (m)", 0.8, 40.0, 9.0, 0.1),
    float(
        "trunk_radius",
        "Mature trunk radius (m)",
        0.02,
        2.0,
        0.3,
        0.01,
    ),
    float("age", "Age (years)", 1.0, 300.0, 80.0, 1.0),
    float("crown_base", "Crown starts at", 0.05, 0.9, 0.3, 0.01),
    float(
        "crown_width",
        "Crown width (of height)",
        0.2,
        1.8,
        0.9,
        0.01,
    ),
    choice("shape", "Crown shape", &CrownShape::LABELS, 1),
    int("points", "Attraction points", 100, 4000, 900),
    float("reach", "Sensing reach", 0.15, 1.2, 0.55, 0.01),
    float("gaps", "Gaps in the crown", 0.0, 0.9, 0.3, 0.01),
    float("gnarl", "Gnarl", 0.0, 1.0, 0.35, 0.01),
    float("tropism", "Pull to the light", -0.3, 0.8, 0.18, 0.01),
    float("droop", "Droop", -0.3, 0.8, 0.12, 0.01),
    float("exponent", "Leonardo exponent", 1.6, 3.0, 2.0, 0.01),
    float("flare", "Trunk flare", 0.0, 2.0, 0.8, 0.01),
    int("max_nodes", "Node budget", 300, 8000, 3500),
    int("seed", "Seed", 0, 9999, 1),
    int("masses", "Leaf masses (0 = one smooth crown)", 0, 16, 0),
    float("uneven", "Uneven outline", 0.0, 1.0, 0.0, 0.01),
    float("leader", "Trunk runs into the crown", 0.0, 0.9, 0.0, 0.01),
];

/// A tree grown by space colonization: attraction points fill the crown, branches compete for them, the pipe model
/// sets the thickness and a growth curve of the age sets the size.
fn eval_colony(a: &Args) -> Vec<Value> {
    let budget = match a.quality {
        super::Quality::Stylized => a.u(14).min(600),
        super::Quality::Balanced => a.u(14),
        super::Quality::Detailed => a.u(14) * 3 / 2,
    };
    let share = match a.quality {
        super::Quality::Stylized => 0.4,
        super::Quality::Balanced => 1.0,
        super::Quality::Detailed => 1.4,
    };
    let params = super::colonize::ColonyParams {
        height: a.f(0),
        trunk_radius: a.f(1),
        age: a.f(2),
        crown_base: a.f(3),
        crown_width: a.f(4),
        shape: CrownShape::from_index(a.u(5) as usize),
        points: (a.u(6) as f32 * share) as u32,
        reach: a.f(7),
        gaps: a.f(8),
        gnarl: a.f(9),
        tropism: a.f(10),
        droop: a.f(11),
        exponent: a.f(12),
        flare: a.f(13),
        step: 0.0,
        max_nodes: budget,
        seed: a.u(15).wrapping_add(a.salt),
        masses: a.u(16),
        uneven: a.f(17),
        leader: a.f(18),
    };
    vec![Value::Skeleton(super::colonize::grow(&params))]
}

const ROOTS_P: &[crate::uikit::procedural::ParamSpec] = &[
    int("count", "Roots", 0, 14, 6),
    float("length", "Length (m)", 0.1, 5.0, 0.9, 0.05),
    float("thickness", "Thickness", 0.1, 1.0, 0.45, 0.01),
    float("sink", "Dive below ground", 0.0, 1.0, 0.35, 0.01),
    int("seed", "Seed", 0, 9999, 1),
];

fn eval_roots(a: &Args) -> Vec<Value> {
    let Some(skeleton) = a.skeleton(0) else {
        return vec![Value::Skeleton(Default::default())];
    };
    let mut out = skeleton.clone();
    let Some(trunk) = skeleton.branches.first() else {
        return vec![Value::Skeleton(out)];
    };
    let base_radius = trunk.radii[0];
    let mut rng = rng_for(a, a.f(4));
    let count = a.q(a.f(0)).round().max(0.0) as u32;
    for k in 0..count {
        let angle = k as f32 / count.max(1) as f32 * std::f32::consts::TAU + rng.range(-0.3, 0.3);
        let out_dir = [angle.cos(), 0.0, angle.sin()];
        let length_m = a.f(1) * rng.range(0.7, 1.2);
        let steps = 5;
        let mut points = Vec::new();
        for i in 0..=steps {
            let t = i as f32 / steps as f32;
            // Flares outwards first, then dives into the ground.
            let horizontal = length_m * (t * (1.2 - 0.5 * t));
            let height = base_radius * 0.9 * (1.0 - t).powi(2) - length_m * a.f(3) * t * t;
            points.push(add(
                mul(out_dir, base_radius * 0.5 + horizontal),
                [0.0, height + 0.02, 0.0],
            ));
        }
        let radii: Vec<f32> = (0..=steps)
            .map(|i| (base_radius * a.f(2) * (1.0 - i as f32 / steps as f32 * 0.9)).max(0.006))
            .collect();
        out.branches.push(tree::Branch {
            points,
            radii,
            level: 1,
            terminal: false,
            uv_start: rng.range(0.0, 3.0),
            kind: 1,
        });
    }
    vec![Value::Skeleton(out)]
}

const TUBES_P: &[crate::uikit::procedural::ParamSpec] = &[
    int("sides", "Sides", 3, 12, 8),
    float(
        "bark_scale",
        "Bark repeats round (per m of girth)",
        0.1,
        3.0,
        0.6,
        0.05,
    ),
    int("min_level", "From level", 0, 4, 0),
    int("max_level", "To level", 0, 4, 4),
    float("young", "Dark young twigs", 0.0, 1.0, 0.0, 0.01),
    float(
        "young_radius",
        "Twigs are thinner than (m)",
        0.002,
        0.2,
        0.03,
        0.002,
    ),
];

fn eval_tubes(a: &Args) -> Vec<Value> {
    let Some(skeleton) = a.skeleton(0) else {
        return mesh_out(empty());
    };
    let sides = match a.quality {
        super::Quality::Stylized => a.u(0).min(5),
        super::Quality::Balanced => a.u(0),
        // Twigs of three or four sides stay so: there are thousands of them.
        super::Quality::Detailed if a.u(0) > 4 => a.u(0) + 4,
        super::Quality::Detailed => a.u(0),
    };
    // A low-poly conifer is a trunk inside tiered cones: its branches would only poke through them.
    let max_level = if a.stylized() && skeleton.conifer {
        0
    } else {
        a.u(3)
    };
    let mut part = tree::tubes(skeleton, sides, a.f(1), a.u(2), max_level, (a.f(4), a.f(5)));
    if a.stylized() {
        part.flat_shade();
    }
    mesh_out(part)
}

const LEAVES_IN: &[PortDef] = &[
    port("Skeleton", Kind::Skeleton),
    port("Texture", Kind::Material),
];
const LEAVES_P: &[crate::uikit::procedural::ParamSpec] = &[
    choice("style", "Style", &["Cards", "Blobs"], 0),
    float("density", "Leaves per metre", 0.0, 30.0, 12.0, 0.5),
    float("size", "Leaf size (% of tree height)", 0.5, 40.0, 7.0, 0.1),
    float("inner", "Inner limbs", 0.0, 1.0, 0.45, 0.01),
    int("budget", "Triangle budget", 200, 60000, 9000),
    int("seed", "Seed", 0, 9999, 1),
    float("fold", "Fold along the midrib", 0.0, 1.0, 0.35, 0.01),
    float("droop", "Droop", 0.0, 1.0, 0.3, 0.01),
    int("cluster", "Leaves per cluster", 1, 8, 3),
    float("hang", "Sprays hang (conifer)", 0.0, 1.0, 0.0, 0.01),
];

fn eval_leaves(a: &Args) -> Vec<Value> {
    let Some(skeleton) = a.skeleton(0) else {
        return mesh_out(empty());
    };
    let seed = a.u(5).wrapping_add(a.salt);
    // The leaf size is a share of the tree's height, so it scales with the tree.
    let leaf = a.f(2) / 100.0 * skeleton.height.max(0.1);
    if a.u(0) == 1 || a.stylized() {
        let mut part = tree::leaf_blobs(
            skeleton,
            leaf.max(if a.stylized() { 0.9 } else { 0.0 }),
            1,
            seed,
        );
        part.flat_shade();
        return mesh_out(part);
    }
    let rows = match a.quality {
        super::Quality::Stylized => 1,
        super::Quality::Balanced => 2,
        super::Quality::Detailed => 3,
    };
    // The texture wired into the node tells it how many leaf shapes its atlas holds.
    let atlas = a.material(1).map_or((1, 1), atlas_of);
    let (shade_cell, young_cell, rare_cell) = tree::LeafCards::library_cells(atlas);
    let twigs = a.material(1).is_some_and(is_twig_material);
    mesh_out(tree::leaf_cards(
        skeleton,
        tree::LeafCards {
            // Atlas leaves are drawn smaller and sparser per card: more of them fill the crown.
            density: a.q(a.f(1)) * if atlas != (1, 1) { 1.5 } else { 1.0 },
            size: leaf,
            inner_share: a.f(3),
            max_triangles: a.u(4) as usize,
            atlas,
            fold: a.f(6),
            droop: a.f(7),
            rows,
            shade_cell,
            young_cell,
            rare_cell,
            cluster: if twigs { 1 } else { a.u(8) },
            twigs,
            hang: a.f(9),
        },
        seed,
    ))
}

// ------------------------------------------------------------------ foliage, stage by stage

/// How much of a foliage budget a quality spends: a low-poly crown is a few hundred large leaves.
fn foliage_share(a: &Args) -> f32 {
    match a.quality {
        super::Quality::Stylized => 0.12,
        super::Quality::Balanced => 1.0,
        super::Quality::Detailed => 1.6,
    }
}

const SHOOT_P: &[crate::uikit::procedural::ParamSpec] = &[
    float("length", "Length (m)", 0.05, 3.0, 0.5, 0.01),
    float("thickness", "Thickness (m)", 0.001, 0.05, 0.005, 0.001),
    float("bend", "Bend", 0.0, 1.0, 0.3, 0.01),
    int("shoots", "Side shoots", 0, 24, 4),
    float(
        "shoot_length",
        "Side length (of main)",
        0.05,
        1.0,
        0.5,
        0.01,
    ),
    float("shoot_angle", "Side angle", 5.0, 90.0, 46.0, 1.0),
    float("depth", "Depth", 0.0, 1.0, 0.35, 0.01),
    float("start", "Bare base", 0.0, 0.9, 0.2, 0.01),
    int("seed", "Seed", 0, 9999, 1),
    float("uneven", "Uneven side shoots", 0.0, 1.0, 0.0, 0.01),
];

fn eval_shoot(a: &Args) -> Vec<Value> {
    vec![Value::Skeleton(foliage::shoot(&foliage::ShootParams {
        length: a.f(0),
        thickness: a.f(1),
        bend: a.f(2),
        shoots: a.u(3),
        shoot_length: a.f(4),
        shoot_angle: a.f(5),
        depth: a.f(6),
        start: a.f(7),
        seed: a.u(8).wrapping_add(a.salt),
        uneven: a.f(9),
    }))]
}

const TWIGS_P: &[crate::uikit::procedural::ParamSpec] = &[
    float("density", "Shoots per metre", 0.5, 20.0, 5.0, 0.1),
    float("length", "Length (m)", 0.05, 2.0, 0.5, 0.01),
    float("angle", "Angle", 5.0, 90.0, 48.0, 1.0),
    float(
        "max_parent",
        "Grow on wood up to (of trunk)",
        0.02,
        1.0,
        0.25,
        0.01,
    ),
    float("thickness", "Thickness (m)", 0.001, 0.05, 0.008, 0.001),
    float("lift", "Turn to the light", -1.0, 1.0, 0.25, 0.01),
    int("budget", "Shoots at most", 10, 6000, 1600),
    int("seed", "Seed", 0, 9999, 1),
];

fn eval_twigs(a: &Args) -> Vec<Value> {
    let Some(wood) = a.skeleton(0) else {
        return vec![Value::Skeleton(Default::default())];
    };
    vec![Value::Skeleton(foliage::twigs(
        wood,
        &foliage::TwigParams {
            density: a.f(0),
            length: a.f(1),
            angle: a.f(2),
            max_parent: a.f(3),
            thickness: a.f(4),
            lift: a.f(5),
            budget: (a.f(6) * foliage_share(a)) as u32,
            seed: a.u(7).wrapping_add(a.salt),
        },
    ))]
}

const SITES_P: &[crate::uikit::procedural::ParamSpec] = &[
    choice("arrangement", "Arrangement", &Phyllotaxis::LABELS, 1),
    float("density", "Nodes per metre", 1.0, 800.0, 16.0, 0.5),
    float("angle", "Angle from the shoot", 5.0, 120.0, 58.0, 1.0),
    float("light", "Face the light", 0.0, 1.0, 0.7, 0.01),
    float("start", "Bare base", 0.0, 0.9, 0.15, 0.01),
    float("variation", "Size variation", 0.0, 0.8, 0.25, 0.01),
    int("budget", "Leaves at most", 10, 40000, 9000),
    int("seed", "Seed", 0, 9999, 1),
    choice(
        "face",
        "Seen from",
        &["All round (trees)", "The front (cards)"],
        0,
    ),
];

fn eval_leaf_sites(a: &Args) -> Vec<Value> {
    let Some(shoots) = a.skeleton(0) else {
        return vec![Value::Points(Vec::new())];
    };
    vec![Value::Points(foliage::leaf_sites(
        shoots,
        &foliage::SiteParams {
            arrangement: Phyllotaxis::from_index(a.u(0) as usize),
            density: a.f(1),
            angle: a.f(2),
            light: a.f(3),
            start: a.f(4),
            variation: a.f(5),
            budget: (a.f(6) * foliage_share(a)) as u32,
            seed: a.u(7).wrapping_add(a.salt),
            to_viewer: a.u(8) == 1,
        },
    ))]
}

const LEAF_P: &[crate::uikit::procedural::ParamSpec] = &[
    choice("outline", "Outline", &Outline::LABELS, 1),
    float("length", "Length (m)", 0.01, 2.0, 0.14, 0.005),
    float("width", "Width (of length)", 0.01, 1.5, 0.62, 0.01),
    float("fold", "Fold along the midrib", 0.0, 1.0, 0.3, 0.01),
    float("droop", "Droop", 0.0, 1.0, 0.35, 0.01),
    float("stalk", "Stalk (of length)", 0.0, 1.0, 0.12, 0.01),
    int("rows", "Segments", 2, 8, 2),
];

fn eval_leaf(a: &Args) -> Vec<Value> {
    let extra = u32::from(a.quality == super::Quality::Detailed);
    mesh_out(foliage::leaf(&foliage::LeafParams {
        outline: Outline::from_index(a.u(0) as usize),
        length: a.f(1),
        width: a.f(2),
        fold: a.f(3),
        droop: a.f(4),
        stalk: a.f(5),
        rows: a.u(6) + extra,
    }))
}

const PLACE_IN: &[PortDef] = &[
    port("Leaf", Kind::Mesh),
    port("Sites", Kind::Points),
    port("Texture", Kind::Material),
];
const PLACE_P: &[crate::uikit::procedural::ParamSpec] = &[
    float("variation", "Colour variation", 0.0, 1.0, 0.4, 0.01),
    float("shade", "Shade inside the crown", 0.0, 1.0, 0.3, 0.01),
    int("budget", "Triangle budget", 200, 100000, 40000),
    int("seed", "Seed", 0, 9999, 1),
    float("round", "Lit as a crown", 0.0, 1.0, 1.0, 0.01),
];

fn eval_place(a: &Args) -> Vec<Value> {
    let (Some(template), Some(sites)) = (a.mesh(0), a.points(1)) else {
        return mesh_out(empty());
    };
    mesh_out(foliage::place(
        template,
        sites,
        &foliage::PlaceParams {
            variation: a.f(0),
            shade: a.f(1),
            budget: (a.f(2) * foliage_share(a)) as u32,
            // Only a texture that holds several leaves needs wiring here: it says how many cells there are.
            atlas: a.material(2).map_or((1, 1), atlas_of),
            seed: a.u(3).wrapping_add(a.salt),
            round: a.f(4),
        },
    ))
}

// ------------------------------------------------------------------ plants

const BLADES_P: &[crate::uikit::procedural::ParamSpec] = &[
    int("count", "Blades", 1, 400, 36),
    float("height", "Height (m)", 0.05, 3.0, 0.45, 0.01),
    float("width", "Width (m)", 0.005, 0.5, 0.05, 0.005),
    float("spread", "Spread (m)", 0.03, 3.0, 0.28, 0.01),
    float("bend", "Bend", 0.0, 1.0, 0.55, 0.01),
    int("segments", "Segments", 2, 8, 4),
    int("seed", "Seed", 0, 9999, 1),
    float("dry", "Dry blades", 0.0, 1.0, 0.1, 0.01),
];

fn segments(a: &Args, i: usize) -> u32 {
    match a.quality {
        super::Quality::Stylized => 2,
        super::Quality::Balanced => a.u(i),
        super::Quality::Detailed => a.u(i) + 2,
    }
}

fn eval_blades(a: &Args) -> Vec<Value> {
    mesh_out(plant::blade_clump(
        a.q(a.f(0)).round().max(1.0) as u32,
        a.f(1),
        a.f(2),
        a.f(3),
        a.f(4),
        segments(a, 5),
        a.u(6).wrapping_add(a.salt),
        a.f(7),
    ))
}

const GROUND_POINTS_P: &[crate::uikit::procedural::ParamSpec] = &[
    int("count", "Points", 1, 3000, 60),
    float("radius", "Radius (m)", 0.05, 5.0, 0.6, 0.01),
    float("lift", "Loose above the ground (m)", 0.0, 0.3, 0.02, 0.005),
    float("tilt", "Tilt", 0.0, 1.0, 0.35, 0.01),
    float("scale_min", "Scale min", 0.05, 3.0, 0.6, 0.01),
    float("scale_max", "Scale max", 0.05, 3.0, 1.2, 0.01),
    int("seed", "Seed", 0, 9999, 1),
];

fn eval_ground_points(a: &Args) -> Vec<Value> {
    vec![Value::Points(foliage::ground_sites(
        &foliage::GroundParams {
            count: a.q(a.f(0)).round().max(1.0) as u32,
            radius: a.f(1),
            lift: a.f(2),
            tilt: a.f(3),
            scale: [a.f(4).min(a.f(5)), a.f(4).max(a.f(5))],
            seed: a.u(6).wrapping_add(a.salt),
        },
    ))]
}

const FRONDS_P: &[crate::uikit::procedural::ParamSpec] = &[
    int("count", "Fronds", 1, 60, 11),
    float("height", "Length (m)", 0.05, 3.0, 0.7, 0.01),
    float("width", "Width (m)", 0.01, 1.0, 0.2, 0.005),
    float("spread", "Spread (m)", 0.03, 3.0, 0.5, 0.01),
    float("bend", "Arch", 0.0, 1.0, 0.8, 0.01),
    int("segments", "Segments", 2, 8, 6),
    int("seed", "Seed", 0, 9999, 1),
];

fn eval_fronds(a: &Args) -> Vec<Value> {
    mesh_out(plant::fronds(
        a.q(a.f(0)).round().max(1.0) as u32,
        a.f(1),
        a.f(2),
        a.f(3),
        a.f(4),
        segments(a, 5),
        a.u(6).wrapping_add(a.salt),
    ))
}

const BUSH_P: &[crate::uikit::procedural::ParamSpec] = &[
    int("count", "Leaves", 5, 500, 120),
    float("height", "Height (m)", 0.1, 4.0, 0.9, 0.01),
    float("width", "Leaf size (m)", 0.03, 1.0, 0.26, 0.005),
    float("spread", "Spread (m)", 0.1, 3.0, 0.7, 0.01),
    int("seed", "Seed", 0, 9999, 1),
];

fn eval_bush(a: &Args) -> Vec<Value> {
    mesh_out(plant::leaf_bush(
        a.q(a.f(0)).round().max(5.0) as u32,
        a.f(1),
        a.f(2),
        a.f(3),
        a.u(4).wrapping_add(a.salt),
    ))
}

const STEM_P: &[crate::uikit::procedural::ParamSpec] = &[
    float("height", "Height (m)", 0.05, 4.0, 0.5, 0.01),
    float("radius", "Radius (m)", 0.002, 0.2, 0.015, 0.001),
    float("lean", "Lean", 0.0, 1.0, 0.3, 0.01),
    int("sides", "Sides", 3, 12, 5),
    int("seed", "Seed", 0, 9999, 1),
];

fn eval_stem(a: &Args) -> Vec<Value> {
    mesh_out(plant::stem_tube(
        a.f(0),
        a.f(1),
        a.f(2),
        if a.stylized() { 3 } else { a.u(3) },
        a.u(4).wrapping_add(a.salt),
    ))
}

const PETALS_P: &[crate::uikit::procedural::ParamSpec] = &[
    int("count", "Petals", 3, 40, 9),
    float("size", "Size (m)", 0.02, 1.0, 0.22, 0.005),
    float("cup", "Cup", 0.0, 1.0, 0.45, 0.01),
    float("height", "Height (m)", 0.05, 4.0, 0.5, 0.01),
    float("lean", "Lean", 0.0, 1.0, 0.3, 0.01),
    int("seed", "Seed", 0, 9999, 1),
];

fn eval_petals(a: &Args) -> Vec<Value> {
    mesh_out(plant::petals(
        a.u(0),
        a.f(1),
        a.f(2),
        a.f(3),
        a.f(4),
        a.u(5).wrapping_add(a.salt),
    ))
}

// ----------------------------------------------------------------- scatter

const SCATTER_IN: &[PortDef] = &[port("Surface", Kind::Mesh)];
const POINTS_OUT: &[PortDef] = &[port("Points", Kind::Points)];
const SCATTER_P: &[crate::uikit::procedural::ParamSpec] = &[
    int("count", "Points", 1, 3000, 150),
    float("up_min", "Min. up-facing", -1.0, 1.0, 0.3, 0.01),
    float("scale_min", "Scale min", 0.05, 3.0, 0.5, 0.01),
    float("scale_max", "Scale max", 0.05, 3.0, 1.0, 0.01),
    int("seed", "Seed", 0, 9999, 1),
];

fn eval_scatter(a: &Args) -> Vec<Value> {
    let Some(mesh) = a.mesh(0) else {
        return vec![Value::Points(Vec::new())];
    };
    let triangles: Vec<(V3, V3, V3)> = mesh
        .indices
        .chunks_exact(3)
        .map(|t| {
            (
                mesh.positions[t[0] as usize],
                mesh.positions[t[1] as usize],
                mesh.positions[t[2] as usize],
            )
        })
        .collect();
    let areas: Vec<f32> = triangles
        .iter()
        .map(|(p, q, r)| 0.5 * length(cross(sub(*q, *p), sub(*r, *p))))
        .collect();
    let total: f32 = areas.iter().sum();
    let mut points = Vec::new();
    if total <= 0.0 {
        return vec![Value::Points(points)];
    }
    let wanted = a.q(a.f(0)).round().max(1.0) as usize;
    let mut rng = rng_for(a, a.f(4));
    let (lo, hi) = (a.f(2).min(a.f(3)), a.f(2).max(a.f(3)));
    for _ in 0..wanted * 12 {
        if points.len() >= wanted {
            break;
        }
        let mut pick = rng.next() * total;
        let mut index = 0;
        for (i, area) in areas.iter().enumerate() {
            index = i;
            pick -= area;
            if pick <= 0.0 {
                break;
            }
        }
        let (p, q, r) = triangles[index];
        let normal = normalize(cross(sub(q, p), sub(r, p)));
        if normal[1] < a.f(1) {
            continue;
        }
        let (mut u, mut v) = (rng.next(), rng.next());
        if u + v > 1.0 {
            u = 1.0 - u;
            v = 1.0 - v;
        }
        let position = add(p, add(mul(sub(q, p), u), mul(sub(r, p), v)));
        points.push(PointInst {
            position,
            normal,
            scale: rng.range(lo, hi),
            yaw: rng.range(0.0, std::f32::consts::TAU),
        });
    }
    vec![Value::Points(points)]
}

const INSTANCE_IN: &[PortDef] = &[port("Template", Kind::Mesh), port("Points", Kind::Points)];
const INSTANCE_P: &[crate::uikit::procedural::ParamSpec] = &[
    float("align", "Align to surface", 0.0, 1.0, 0.7, 0.01),
    float("tilt", "Random tilt", 0.0, 1.0, 0.15, 0.01),
    float("sink", "Sink into surface", 0.0, 1.0, 0.15, 0.01),
    int("budget", "Triangle budget", 500, 200000, 40000),
    int("seed", "Seed", 0, 9999, 1),
];

/// Rotates `v` so that +Y becomes `target`.
pub(super) fn rotate_up_to(v: V3, target: V3) -> V3 {
    let up = [0.0, 1.0, 0.0];
    let axis = cross(up, target);
    let s = length(axis);
    let c = dot(up, target);
    if s < 1e-5 {
        return if c > 0.0 { v } else { [v[0], -v[1], v[2]] };
    }
    let k = mul(axis, 1.0 / s);
    // Rodrigues' rotation formula.
    add(
        add(mul(v, c), mul(cross(k, v), s)),
        mul(k, dot(k, v) * (1.0 - c)),
    )
}

fn eval_instance(a: &Args) -> Vec<Value> {
    let (Some(template), Some(points)) = (a.mesh(0), a.points(1)) else {
        return mesh_out(empty());
    };
    if template.is_empty() {
        return mesh_out(empty());
    }
    let budget = a.u(3) as usize * 3;
    let (lo, hi) = template.bounds();
    let height = (hi[1] - lo[1]).max(1e-4);
    let mut rng = rng_for(a, a.f(4));
    let mut out = Part::new(&template.name, template.material.clone(), template.preview);
    let mut transforms = Vec::new();
    for point in points {
        if out.indices.len() + template.indices.len() > budget {
            break;
        }
        let jitter = add(point.normal, mul(rng.direction(), a.f(1)));
        let dir = normalize(lerp([0.0, 1.0, 0.0], normalize(jitter), a.f(0)));
        let base = out.positions.len() as u32;
        let offset = mul(point.normal, -a.f(2) * height * point.scale);
        let turn = |v: V3| rotate_up_to(rotate_y(v, point.yaw), dir);
        transforms.push(super::mesh::InstanceTransform {
            position: add(point.position, offset),
            euler_degrees: super::mesh::euler_from_columns(
                turn([1.0, 0.0, 0.0]),
                turn([0.0, 1.0, 0.0]),
                turn([0.0, 0.0, 1.0]),
            ),
            scale: point.scale,
        });
        for i in 0..template.positions.len() {
            let local = rotate_y(mul(template.positions[i], point.scale), point.yaw);
            let placed = add(
                rotate_up_to(local, dir),
                add(
                    point.position,
                    mul(point.normal, -a.f(2) * height * point.scale),
                ),
            );
            let normal = rotate_up_to(rotate_y(template.normals[i], point.yaw), dir);
            out.vertex(placed, normal, template.uvs[i]);
        }
        out.indices
            .extend(template.indices.iter().map(|i| i + base));
    }
    // The merged geometry above stays for the preview and export; the copies let the scene
    // placement instance the template instead.
    let mut single = template.clone();
    single.instances = None;
    out.instances = Some(super::mesh::Instances {
        template: Box::new(single),
        transforms,
    });
    mesh_out(out)
}

// ------------------------------------------------------------------ output

const PART_IN: &[PortDef] = &[port("Mesh", Kind::Mesh)];
const MESH_OUT: &[PortDef] = &[port("Mesh", Kind::Mesh)];
const PART_STRINGS: &[StringSpec] = &[StringSpec {
    key: "path",
    label: "Your asset (.mat or .png)",
}];
const MAT_OUT: &[PortDef] = &[port("Material", Kind::Material)];
/// A part is a mesh and its material: the material can be wired into its port or picked on the
/// node (the Texture / Material nodes upstream still keep their layers when "From nodes" is used).
const PART_NODE_IN: &[PortDef] = &[port("Mesh", Kind::Mesh), port("Material", Kind::Material)];
const PART_P: &[crate::uikit::procedural::ParamSpec] = &[
    choice("name", "Part name", PART_NAMES, 0),
    choice("material", "Material", MATERIAL_LABELS, 26),
    float("r", "Colour R", 0.0, 1.0, 0.5, 0.01),
    float("g", "Colour G", 0.0, 1.0, 0.5, 0.01),
    float("b", "Colour B", 0.0, 1.0, 0.5, 0.01),
    float("roughness", "Roughness", 0.0, 1.0, 0.8, 0.01),
];

fn eval_part(a: &Args) -> Vec<Value> {
    let Some(mesh) = a.mesh(0) else {
        return mesh_out(empty());
    };
    let mut part = mesh.clone();
    part.name = PART_NAMES[a.u(0).min(PART_NAMES.len() as u32 - 1) as usize].to_owned();
    // The material preferably arrives on its port; otherwise the node's own pick is used
    // ("From nodes" keeps whatever the Texture / Material nodes upstream gave the mesh).
    if let Some(material) = a.material(1) {
        part.material = material.clone();
    } else if !is_from_nodes_choice(a.u(1) as usize) {
        let rgb = [a.f(2), a.f(3), a.f(4)];
        let path = a.strings.first().map(String::as_str).unwrap_or("");
        part.material = material_for(a.u(1) as usize, rgb, a.f(5), path, a.quality);
    }
    part.preview = preview_colour(&part.material, part.preview);
    mesh_out(part)
}

// ------------------------------------------------------------ material nodes

const LIBRARY_P: &[crate::uikit::procedural::ParamSpec] =
    &[choice("preset", "Material", LIBRARY_LABELS, 6)];
fn eval_mat_library(a: &Args) -> Vec<Value> {
    let label = LIBRARY_LABELS[(a.u(0) as usize).min(LIBRARY_LABELS.len() - 1)];
    vec![Value::Material(spec_for_label(label, a.quality))]
}

const CARDS_P: &[crate::uikit::procedural::ParamSpec] =
    &[choice("card", "Texture", CARD_LABELS, 0)];
fn eval_mat_cards(a: &Args) -> Vec<Value> {
    let label = CARD_LABELS[(a.u(0) as usize).min(CARD_LABELS.len() - 1)];
    vec![Value::Material(spec_for_label(label, a.quality))]
}

const SOLID_P: &[crate::uikit::procedural::ParamSpec] = &[
    float("r", "Red", 0.0, 1.0, 0.3, 0.01),
    float("g", "Green", 0.0, 1.0, 0.45, 0.01),
    float("b", "Blue", 0.0, 1.0, 0.2, 0.01),
    float("roughness", "Roughness", 0.0, 1.0, 0.8, 0.01),
];
fn eval_mat_solid(a: &Args) -> Vec<Value> {
    vec![Value::Material(MaterialSpec::Solid {
        rgb: [a.f(0), a.f(1), a.f(2)],
        roughness: a.f(3),
    })]
}

/// Leaf shapes across and down the picture of your material (1 x 1 = one picture).
const ATLAS_P: &[crate::uikit::procedural::ParamSpec] = &[
    float("columns", "Shapes across", 1.0, 8.0, 1.0, 1.0),
    float("rows", "Shapes down", 1.0, 8.0, 1.0, 1.0),
];
fn atlas_args(a: &Args, path: &str) -> (u32, u32) {
    let typed = (
        a.f(0).round().max(1.0) as u32,
        a.f(1).round().max(1.0) as u32,
    );
    // A baked card says in its name how many twigs it holds.
    match super::sprigs::layout_in_name(path) {
        Some(layout) if typed == (1, 1) => layout,
        _ => typed,
    }
}

const PROJECT_MAT_STRINGS: &[StringSpec] = &[StringSpec {
    key: "path",
    label: "Your material (.mat)",
}];
const PROJECT_TEX_STRINGS: &[StringSpec] = &[StringSpec {
    key: "path",
    label: "Your image (cut-out PNG)",
}];
/// The stylised colour of the library material a project file was baked from
/// (`Materials/Nature/<slug>.mat`, what applying a preset writes), or `None` for any other file.
pub fn library_colour_of(path: &str) -> Option<[f32; 3]> {
    if !is_library_baked(path) {
        return None;
    }
    let stem = std::path::Path::new(path)
        .file_stem()?
        .to_str()?
        .to_lowercase();
    MATERIALS
        .iter()
        .chain(EXTRA_CARDS)
        .filter_map(|m| match m.1 {
            Source::Library(name) | Source::Cards(name) => {
                Some((MaterialSpec::Preset(name).slug(), m.2))
            }
            _ => None,
        })
        .filter(|(slug, _)| stem.starts_with(slug.as_str()))
        .max_by_key(|(slug, _)| slug.len())
        .map(|(_, rgb)| rgb)
}

/// Your own `.mat`, used exactly as it is. With no path it gives no material (the Part reports it).
/// Low poly is the one exception: a library material a preset baked into the project becomes the
/// same solid colour the library node gives (a leaf atlas on a blob crown would be see-through).
fn eval_mat_project(a: &Args) -> Vec<Value> {
    match a
        .strings
        .first()
        .map(String::as_str)
        .filter(|p| !p.is_empty())
    {
        Some(path) if a.stylized() && library_colour_of(path).is_some() => {
            vec![Value::Material(MaterialSpec::Solid {
                rgb: library_colour_of(path).unwrap_or([0.5; 3]),
                roughness: 0.85,
            })]
        }
        Some(path) => vec![Value::Material(MaterialSpec::Project(
            path.to_owned(),
            atlas_args(a, path),
        ))],
        None => Vec::new(),
    }
}
fn eval_mat_texture(a: &Args) -> Vec<Value> {
    match a
        .strings
        .first()
        .map(String::as_str)
        .filter(|p| !p.is_empty())
    {
        Some(path) => vec![Value::Material(MaterialSpec::ProjectTexture(
            path.to_owned(),
            atlas_args(a, path),
        ))],
        None => Vec::new(),
    }
}

/// True for a project material the Nature tool baked from the library (`Materials/Nature/…`): applying a
/// preset turns its library nodes into **Your Material** nodes pointing at these files, and they stay
/// library assets for the Edit Library Material node.
pub fn is_library_baked(path: &str) -> bool {
    path.replace('\\', "/")
        .to_lowercase()
        .contains("materials/nature/")
}

const MAT_IN: &[PortDef] = &[port("Material", Kind::Material)];
const EDIT_P: &[crate::uikit::procedural::ParamSpec] = &[
    float("hue", "Hue shift (°)", -180.0, 180.0, 0.0, 1.0),
    float("saturation", "Saturation", 0.0, 2.0, 1.0, 0.01),
    float("brightness", "Brightness", 0.2, 3.0, 1.0, 0.01),
    float("contrast", "Contrast", 0.5, 1.6, 1.0, 0.01),
    float("r", "Tint R", 0.0, 1.0, 1.0, 0.01),
    float("g", "Tint G", 0.0, 1.0, 1.0, 0.01),
    float("b", "Tint B", 0.0, 1.0, 1.0, 0.01),
    float("roughness", "Roughness ×", 0.0, 2.0, 1.0, 0.01),
    float("normal", "Normal strength ×", 0.0, 3.0, 1.0, 0.01),
    float("depth", "Extra depth (parallax)", 0.0, 0.08, 0.0, 0.001),
    float("tiling", "Texture repeats ×", 0.25, 4.0, 1.0, 0.05),
    float("cutoff", "Cut-out threshold shift", -0.3, 0.3, 0.0, 0.01),
    float("translucency", "Translucency +", 0.0, 1.0, 0.0, 0.01),
    float("sway", "Wind sway +", 0.0, 0.1, 0.0, 0.001),
    float("flutter", "Leaf flutter +", 0.0, 1.0, 0.0, 0.01),
];

/// An **Edit Library Material** node: takes the material of a library node (or of another edit
/// node) and passes it on with changes on top: a colour grade, surface settings, texture repeats.
/// It only accepts a library material (`NatureGraph::connect` refuses anything else), so what it
/// edits is always a real library asset.
fn eval_mat_edit(a: &Args) -> Vec<Value> {
    let Some(base) = a.material(0) else {
        return Vec::new();
    };
    let library = match base {
        MaterialSpec::Preset(_)
        | MaterialSpec::Cards(_)
        | MaterialSpec::Solid { .. }
        | MaterialSpec::Edited(..) => true,
        MaterialSpec::Project(path, _) => is_library_baked(path),
        _ => false,
    };
    if !library {
        return Vec::new();
    }
    vec![Value::Material(MaterialSpec::Edited(
        Box::new(base.clone()),
        MaterialEdit {
            hue: a.f(0),
            saturation: a.f(1),
            brightness: a.f(2),
            contrast: a.f(3),
            tint: [a.f(4), a.f(5), a.f(6)],
            roughness: a.f(7),
            normal: a.f(8),
            depth: a.f(9),
            tiling: a.f(10),
            cutoff: a.f(11),
            translucency: a.f(12),
            sway: a.f(13),
            flutter: a.f(14),
        },
    ))]
}

const MATERIAL_STRINGS: &[StringSpec] = &[StringSpec {
    key: "base",
    label: "Base material (.mat)",
}];
const MATERIAL_P: &[crate::uikit::procedural::ParamSpec] = &[
    float("r", "Colour R", 0.0, 1.0, 0.5, 0.01),
    float("g", "Colour G", 0.0, 1.0, 0.5, 0.01),
    float("b", "Colour B", 0.0, 1.0, 0.5, 0.01),
    float("roughness", "Roughness", 0.0, 1.0, 0.8, 0.01),
    float("metallic", "Metallic", 0.0, 1.0, 0.0, 0.01),
    choice("alpha", "Transparency", &["Opaque", "Cut-out"], 0),
    float("cutoff", "Cut-out threshold", 0.05, 0.95, 0.45, 0.01),
    float("normal_strength", "Normal strength", 0.0, 3.0, 1.0, 0.01),
    float("translucency", "Translucency", 0.0, 1.0, 0.0, 0.01),
    float("sway", "Wind sway (per m)", 0.0, 0.5, 0.0, 0.001),
    float("flutter", "Leaf flutter", 0.0, 1.0, 0.0, 0.01),
];

/// The custom material a mesh already carries, or a plain one made from its current material.
fn custom_of(part: &Part) -> CustomMaterial {
    match &part.material {
        MaterialSpec::Custom(c) => c.clone(),
        MaterialSpec::Solid { rgb, roughness } => CustomMaterial::plain(*rgb, *roughness),
        _ => CustomMaterial::plain(part.preview, 0.8),
    }
}

/// A **Material node**: the surface settings of the mesh wired in (colour, roughness, metallic,
/// cut-out, translucency, wind). Textures come from **Texture nodes**, before or after it: the
/// layers they added stay. Wire it into a Part that keeps "From nodes".
fn eval_material(a: &Args) -> Vec<Value> {
    let Some(mesh) = a.mesh(0) else {
        return mesh_out(empty());
    };
    let mut part = mesh.clone();
    let mut c = custom_of(&part);
    c.base = a.strings.first().cloned().unwrap_or_default();
    c.rgb = [a.f(0), a.f(1), a.f(2)];
    c.roughness = a.f(3);
    c.metallic = a.f(4);
    c.cutout = a.u(5) == 1;
    c.cutoff = a.f(6);
    c.normal_strength = a.f(7);
    c.translucency = a.f(8);
    c.sway = a.f(9);
    c.flutter = a.f(10);
    part.preview = c.rgb;
    part.material = MaterialSpec::Custom(c);
    mesh_out(part)
}

const TEXTURE_STRINGS: &[StringSpec] = &[StringSpec {
    key: "image",
    label: "Image",
}];
const TEXTURE_P: &[crate::uikit::procedural::ParamSpec] = &[
    choice(
        "slot",
        "Map",
        &["Albedo (colour)", "Normal", "Occlusion / Roughness / Metal"],
        0,
    ),
    choice(
        "blend",
        "Blend with the layers below",
        &["Replace", "Add", "Multiply", "Overlay"],
        0,
    ),
    float("strength", "Strength", 0.0, 2.0, 1.0, 0.01),
    float("tile_u", "Repeats U", 0.1, 32.0, 1.0, 0.1),
    float("tile_v", "Repeats V", 0.1, 32.0, 1.0, 0.1),
    float("r", "Tint R", 0.0, 1.0, 1.0, 0.01),
    float("g", "Tint G", 0.0, 1.0, 1.0, 0.01),
    float("b", "Tint B", 0.0, 1.0, 1.0, 0.01),
    choice(
        "mapping",
        "Fit to the object",
        &["Keep mesh UVs", "Fit to object", "Per metre"],
        0,
    ),
    float(
        "uv_scale",
        "Repeats (object / metre)",
        0.05,
        16.0,
        1.0,
        0.05,
    ),
];

/// A **Texture node**: puts an image on the mesh wired in. Several Texture nodes in a row are
/// **summed** (per map, in order, with their blend modes) into one material. *Fit to the object*
/// re-projects the UVs from the part's own size, so the texture adapts to the object: once across
/// it, or a number of repeats per metre.
fn eval_texture(a: &Args) -> Vec<Value> {
    let Some(mesh) = a.mesh(0) else {
        return mesh_out(empty());
    };
    let mut part = match a.u(8) {
        1 => {
            let (lo, hi) = mesh.bounds();
            let size = (hi[0] - lo[0])
                .max(hi[1] - lo[1])
                .max(hi[2] - lo[2])
                .max(1e-3);
            rock::box_uv_unweld(mesh, a.f(9) / size)
        }
        2 => rock::box_uv_unweld(mesh, a.f(9)),
        _ => mesh.clone(),
    };
    let mut c = custom_of(&part);
    let path = a.strings.first().cloned().unwrap_or_default();
    if !path.is_empty() {
        c.layers.push(TextureLayer {
            slot: TextureSlot::ALL[a.u(0).min(2) as usize],
            path,
            blend: LayerBlend::ALL[a.u(1).min(3) as usize],
            strength: a.f(2),
            tiling: [a.f(3), a.f(4)],
            tint: [a.f(5), a.f(6), a.f(7)],
        });
    }
    part.material = MaterialSpec::Custom(c);
    mesh_out(part)
}

const OUTPUT_IN: &[PortDef] = &[
    port("Part 1", Kind::Mesh),
    port("Part 2", Kind::Mesh),
    port("Part 3", Kind::Mesh),
    port("Part 4", Kind::Mesh),
    port("Part 5", Kind::Mesh),
    port("Part 6", Kind::Mesh),
];

fn eval_output(_: &Args) -> Vec<Value> {
    Vec::new()
}

// ------------------------------------------------------------------ registry

const NONE: &[PortDef] = &[];
const SKEL_IN: &[PortDef] = &[port("Skeleton", Kind::Skeleton)];
const SKEL_OUT: &[PortDef] = &[port("Skeleton", Kind::Skeleton)];
const NO_STRINGS: &[StringSpec] = &[];

macro_rules! node {
    ($id:expr, $title:expr, $cat:expr, $in:expr, $out:expr, $params:expr, $eval:expr) => {
        NodeDef {
            id: $id,
            title: $title,
            category: $cat,
            inputs: $in,
            outputs: $out,
            params: $params,
            strings: NO_STRINGS,
            eval: $eval,
        }
    };
}

pub const CATEGORIES: [&str; 9] = [
    "Materials",
    "Surface",
    "Shapes",
    "Modifiers",
    "Trees",
    "Plants",
    "Scatter",
    "Output",
    "Combine",
];

pub static NODES: &[NodeDef] = &[
    node!(
        "icosphere",
        "Icosphere",
        "Shapes",
        NONE,
        MESH_OUT,
        ICO_P,
        eval_icosphere
    ),
    node!(
        "ellipsoid",
        "Ellipsoid",
        "Shapes",
        NONE,
        MESH_OUT,
        ELLIPSOID_P,
        eval_ellipsoid
    ),
    node!(
        "noise_displace",
        "Noise Displace",
        "Modifiers",
        PART_IN,
        MESH_OUT,
        DISPLACE_P,
        eval_displace
    ),
    node!(
        "surface",
        "Rock Surface",
        "Surface",
        PART_IN,
        MESH_OUT,
        SURFACE_P,
        eval_surface
    ),
    node!(
        "strata",
        "Strata",
        "Modifiers",
        PART_IN,
        MESH_OUT,
        STRATA_P,
        eval_strata
    ),
    node!(
        "fracture",
        "Fracture",
        "Modifiers",
        PART_IN,
        MESH_OUT,
        FRACTURE_P,
        eval_fracture
    ),
    node!(
        "cut_planes",
        "Cut Planes",
        "Modifiers",
        PART_IN,
        MESH_OUT,
        CUT_P,
        eval_cut
    ),
    node!(
        "flat_base",
        "Flat Base",
        "Modifiers",
        PART_IN,
        MESH_OUT,
        FLAT_P,
        eval_flat_base
    ),
    node!(
        "transform",
        "Transform",
        "Modifiers",
        PART_IN,
        MESH_OUT,
        TRANSFORM_P,
        eval_transform
    ),
    node!(
        "ground",
        "Place on Ground",
        "Modifiers",
        PART_IN,
        MESH_OUT,
        &[],
        eval_ground
    ),
    node!(
        "subdivide",
        "Subdivide",
        "Modifiers",
        PART_IN,
        MESH_OUT,
        SUBDIV_P,
        eval_subdivide
    ),
    node!(
        "shade",
        "Shade",
        "Modifiers",
        PART_IN,
        MESH_OUT,
        SHADE_P,
        eval_shade
    ),
    node!(
        "uv_box",
        "UV Box Projection",
        "Modifiers",
        PART_IN,
        MESH_OUT,
        UVBOX_P,
        eval_uv_box
    ),
    node!(
        "merge",
        "Merge",
        "Combine",
        MERGE_IN,
        MESH_OUT,
        &[],
        eval_merge
    ),
    node!(
        "grow",
        "Grow Branches",
        "Trees",
        NONE,
        SKEL_OUT,
        GROW_P,
        eval_grow
    ),
    node!(
        "colony",
        "Grow (Space Colonization)",
        "Trees",
        NONE,
        SKEL_OUT,
        COLONY_P,
        eval_colony
    ),
    node!("roots", "Roots", "Trees", SKEL_IN, SKEL_OUT, ROOTS_P, eval_roots),
    node!(
        "tubes",
        "Branch Tubes",
        "Trees",
        SKEL_IN,
        MESH_OUT,
        TUBES_P,
        eval_tubes
    ),
    node!(
        "leaves",
        "Leaves",
        "Trees",
        LEAVES_IN,
        MESH_OUT,
        LEAVES_P,
        eval_leaves
    ),
    node!("twigs", "Twigs", "Trees", SKEL_IN, SKEL_OUT, TWIGS_P, eval_twigs),
    node!("shoot", "Shoot", "Trees", NONE, SKEL_OUT, SHOOT_P, eval_shoot),
    node!(
        "leaf_sites",
        "Leaf Sites",
        "Trees",
        SKEL_IN,
        POINTS_OUT,
        SITES_P,
        eval_leaf_sites
    ),
    node!("leaf", "Leaf", "Trees", NONE, MESH_OUT, LEAF_P, eval_leaf),
    node!(
        "place_leaves",
        "Place Leaves",
        "Trees",
        PLACE_IN,
        MESH_OUT,
        PLACE_P,
        eval_place
    ),
    node!(
        "ground_points",
        "Ground Points",
        "Scatter",
        NONE,
        POINTS_OUT,
        GROUND_POINTS_P,
        eval_ground_points
    ),
    node!(
        "blades",
        "Grass Blades",
        "Plants",
        NONE,
        MESH_OUT,
        BLADES_P,
        eval_blades
    ),
    node!(
        "fronds",
        "Fern Fronds",
        "Plants",
        NONE,
        MESH_OUT,
        FRONDS_P,
        eval_fronds
    ),
    node!(
        "bush",
        "Leafy Bush",
        "Plants",
        NONE,
        MESH_OUT,
        BUSH_P,
        eval_bush
    ),
    node!("stem", "Stem", "Plants", NONE, MESH_OUT, STEM_P, eval_stem),
    node!(
        "petals",
        "Petals",
        "Plants",
        NONE,
        MESH_OUT,
        PETALS_P,
        eval_petals
    ),
    node!(
        "scatter",
        "Scatter Points",
        "Scatter",
        SCATTER_IN,
        POINTS_OUT,
        SCATTER_P,
        eval_scatter
    ),
    node!(
        "instance",
        "Instance on Points",
        "Scatter",
        INSTANCE_IN,
        MESH_OUT,
        INSTANCE_P,
        eval_instance
    ),
    NodeDef {
        id: "material",
        title: "Material",
        category: "Output",
        inputs: PART_IN,
        outputs: MESH_OUT,
        params: MATERIAL_P,
        strings: MATERIAL_STRINGS,
        eval: eval_material,
    },
    NodeDef {
        id: "texture",
        title: "Texture",
        category: "Output",
        inputs: PART_IN,
        outputs: MESH_OUT,
        params: TEXTURE_P,
        strings: TEXTURE_STRINGS,
        eval: eval_texture,
    },
    NodeDef {
        id: "part",
        title: "Part",
        category: "Output",
        inputs: PART_NODE_IN,
        outputs: MESH_OUT,
        params: PART_P,
        strings: PART_STRINGS,
        eval: eval_part,
    },
    node!(
        "mat_library",
        "Library Material",
        "Materials",
        NONE,
        MAT_OUT,
        LIBRARY_P,
        eval_mat_library
    ),
    node!(
        "mat_cards",
        "Leaf / Petal Texture",
        "Materials",
        NONE,
        MAT_OUT,
        CARDS_P,
        eval_mat_cards
    ),
    node!(
        "mat_solid",
        "Solid Colour",
        "Materials",
        NONE,
        MAT_OUT,
        SOLID_P,
        eval_mat_solid
    ),
    node!(
        "mat_edit",
        "Edit Library Material",
        "Materials",
        MAT_IN,
        MAT_OUT,
        EDIT_P,
        eval_mat_edit
    ),
    NodeDef {
        id: "mat_project",
        title: "Your Material (.mat)",
        category: "Materials",
        inputs: NONE,
        outputs: MAT_OUT,
        params: ATLAS_P,
        strings: PROJECT_MAT_STRINGS,
        eval: eval_mat_project,
    },
    NodeDef {
        id: "mat_texture",
        title: "Your Texture (PNG)",
        category: "Materials",
        inputs: NONE,
        outputs: MAT_OUT,
        params: ATLAS_P,
        strings: PROJECT_TEX_STRINGS,
        eval: eval_mat_texture,
    },
    node!(
        "output",
        "Output",
        "Output",
        OUTPUT_IN,
        NONE,
        &[],
        eval_output
    ),
];

pub fn find(id: &str) -> Option<&'static NodeDef> {
    NODES.iter().find(|n| n.id == id)
}
