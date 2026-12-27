//! The leaf grid: every kind of leaf on its own, close up, turned through fixed angles.
//!
//! The forest benchmark says how a forest looks; this one says why. Each cell is one leaf (or sprig, frond, blade) with
//! the mesh, the material and the lighting it has in the engine. `scripts/leaf-grid.sh` runs it and lays the cells out.

use super::forest_benchmark::set;
use super::*;
use crate::uikit::nature::foliage::{self, LeafParams, Outline};
use crate::uikit::nature::mesh::{MaterialSpec, Part};
use crate::uikit::nature::plant;
use doppio_engine::{Camera, FieldValue};

const CELL: u32 = 320;

/// How a leaf is turned and where the sun is.
struct View {
    name: &'static str,
    turn: [f32; 3],
    sun: [f32; 3],
}

const FRONT_SUN: [f32; 3] = [-40.0, 35.0, 0.0];
const BACK_SUN: [f32; 3] = [-40.0, 160.0, 0.0];

const fn view(name: &'static str, turn: [f32; 3], sun: [f32; 3]) -> View {
    View { name, turn, sun }
}

const VIEWS: [View; 6] = [
    view("1-front", [0.0, 0.0, 0.0], FRONT_SUN),
    view("2-turned-45", [0.0, 45.0, 0.0], FRONT_SUN),
    view("3-edge-85", [0.0, 85.0, 0.0], FRONT_SUN),
    view("4-back", [0.0, 180.0, 0.0], FRONT_SUN),
    view("5-lying", [-65.0, 0.0, 0.0], FRONT_SUN),
    view("6-sun-behind", [0.0, 0.0, 0.0], BACK_SUN),
];

fn single(outline: Outline, width: f32, fold: f32, droop: f32, stalk: f32) -> Part {
    foliage::leaf(&LeafParams {
        outline,
        length: 1.0,
        width,
        fold,
        droop,
        stalk,
        rows: 3,
    })
}

/// A sprig as the trees use it: a card that shows one cell of a 4 x 2 atlas.
fn sprig() -> Part {
    let mut part = single(Outline::Card, 0.8, 0.15, 0.35, 0.0);
    for uv in &mut part.uvs {
        *uv = [uv[0] / 4.0, uv[1] / 2.0];
    }
    part
}

/// Fronds and blades grow along +X: a quarter turn makes them face the camera like the leaves do.
fn facing_camera(mut part: Part) -> Part {
    for v in part.positions.iter_mut().chain(&mut part.normals) {
        *v = [v[2], v[1], -v[0]];
    }
    part
}

/// Name, mesh and library picture of every leaf we ship, with the settings its presets use.
fn leaves() -> Vec<(&'static str, Part, &'static str)> {
    let card = || single(Outline::Card, 0.8, 0.3, 0.35, 0.12);
    vec![
        ("1-green-leaf-card", card(), "Green Leaf"),
        (
            "2-green-leaf-ovate",
            single(Outline::Ovate, 0.62, 0.3, 0.35, 0.12),
            "Green Leaf",
        ),
        ("3-autumn-leaf", card(), "Autumn Leaf"),
        ("4-broadleaf-sprig", sprig(), "Atlas · Broadleaf Sprigs"),
        ("5-autumn-sprig", sprig(), "Atlas · Autumn Sprigs"),
        ("6-conifer-spray", sprig(), "Atlas · Conifer Sprays"),
        ("7-pine-needles", sprig(), "Atlas · Pine Needles"),
        (
            "8-fern-frond",
            facing_camera(plant::fronds(1, 1.0, 0.29, 0.0, 0.8, 6, 1)),
            "Fern Frond",
        ),
        (
            "9-grass-blade",
            facing_camera(plant::blade_clump(1, 1.0, 0.11, 0.0, 0.55, 4, 1, 0.0)),
            "Grass Blade",
        ),
    ]
}

/// Centres the part on the origin and gives it a height of one metre, so every cell is framed alike.
fn framed(mut part: Part) -> Part {
    let (lo, hi) = part.bounds();
    part.translate([0, 1, 2].map(|k| -(lo[k] + hi[k]) * 0.5));
    let size = [0, 1, 2].map(|k| hi[k] - lo[k]);
    let scale = size.into_iter().fold(0.0, f32::max).recip();
    for position in &mut part.positions {
        *position = position.map(|x| x * scale);
    }
    part
}

/// A plain overcast sky: bright above, pale at the horizon, dull below. Nothing in it competes with the leaf.
fn plain_sky(file: &Path) {
    let (width, height) = (64u32, 32u32);
    let sky = image::RgbaImage::from_fn(width, height, |_, y| {
        let t = y as f32 / (height - 1) as f32;
        let (from, to, k) = if t < 0.5 {
            ([150.0, 175.0, 205.0], [205.0, 208.0, 210.0], t * 2.0)
        } else {
            ([150.0, 148.0, 142.0], [95.0, 90.0, 80.0], t * 2.0 - 1.0)
        };
        let c = [0, 1, 2].map(|i: usize| (from[i] + (to[i] - from[i]) * k) as u8);
        image::Rgba([c[0], c[1], c[2], 255])
    });
    sky.save(file).unwrap();
}

#[test]
fn leaf_grid() {
    let Ok(out) = std::env::var("DOPPIO_LEAF_GRID") else {
        return;
    };
    let out = std::path::PathBuf::from(out);
    let root = out.join("project/Assets/Raw");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(out.join("cells")).unwrap();
    let mut harness = engine_harness().expect("the grid needs libcaffeine-capi and a GPU");
    harness.app.asset_root_override = Some(root.clone());
    super::photon_gi::clear_scene(harness.app.engine.as_mut().unwrap());
    let scene = out.join("project/leaf-grid.caf");
    std::fs::write(out.join("project/project.caffeine"), "{}\n").unwrap();
    let sky_file = root.join("sky.png");
    plain_sky(&sky_file);

    let engine = harness.app.engine.as_mut().unwrap();
    engine.save_scene(&scene.to_string_lossy()).unwrap();
    engine.load_scene(&scene.to_string_lossy()).unwrap();
    engine.set_asset_root(&root.to_string_lossy()).unwrap();
    let mut settings = engine.viewport_settings().unwrap();
    settings.show_grid = false;
    engine.set_viewport_settings(settings).unwrap();

    let sun = create_prefab_labelled(&mut harness, "Directional Light");
    let engine = harness.app.engine.as_mut().unwrap();
    set(engine, sun, "Light", "Intensity", FieldValue::F32(4.5));
    let sky = engine.create_entity("Sky").unwrap();
    add_component(engine, sky, "Skybox").unwrap();
    let picture = FieldValue::String(sky_file.to_string_lossy().into_owned());
    set(engine, sky, "Skybox", "Custom Texture Path", picture);
    let features = "Forward Render Features";
    let look = engine.create_entity("Look").unwrap();
    add_component(engine, look, features).unwrap();
    set(
        engine,
        look,
        features,
        "Ibl: Enabled",
        FieldValue::Bool(true),
    );
    set(engine, look, features, "Ibl: Diffuse", FieldValue::F32(1.0));
    engine
        .set_camera(Camera {
            yaw: std::f32::consts::PI,
            pitch: 0.0,
            distance: 0.95,
            focus: [0.0; 3],
        })
        .unwrap();

    for (name, part, picture) in leaves() {
        let spec = MaterialSpec::Cards(picture);
        let foliage = super::naturegen::Foliage::for_part(&part.name);
        let material = harness.app.ensure_nature_material(&spec, foliage).unwrap();
        let mesh = root.join(format!("{name}.obj"));
        std::fs::write(&mesh, framed(part).to_obj()).unwrap();
        let engine = harness.app.engine.as_mut().unwrap();
        let leaf = engine.create_entity(name).unwrap();
        add_component(engine, leaf, "Mesh Filter").unwrap();
        add_component(engine, leaf, "Mesh Renderer").unwrap();
        let custom = enum_field(engine, "Mesh Filter", "Primitive", "Custom").unwrap();
        set(engine, leaf, "Mesh Filter", "Primitive", custom);
        let path = FieldValue::String(mesh.to_string_lossy().into_owned());
        set(engine, leaf, "Mesh Filter", "Mesh", path);
        engine.apply_material(leaf, &material).unwrap();
        for view in &VIEWS {
            engine.set_rotation(leaf, view.turn).unwrap();
            engine.set_rotation(sun, view.sun).unwrap();
            let mut pixels = Vec::new();
            for _ in 0..6 {
                pixels = render_entity_view_sized(engine, CELL, CELL);
            }
            let file = out.join(format!("cells/{name}_{}.png", view.name));
            image::save_buffer(file, &pixels, CELL, CELL, image::ColorType::Rgba8).unwrap();
        }
        engine.destroy_entity(leaf).unwrap();
    }
}
