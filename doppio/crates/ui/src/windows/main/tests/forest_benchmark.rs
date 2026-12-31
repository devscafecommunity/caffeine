//! The forest benchmark: one fixed scene that says how good our vegetation looks and what it costs.
//!
//! Everything is generated from code and fixed seeds (terrain, trail, species from Nature recipes, light, cameras), so two
//! runs differ only by what changed in the generators or in the renderer. `scripts/forest-benchmark.sh` runs it; it
//! writes a picture per camera, `report.json`, and a project whose `Scenes/forest.caf` opens in Doppio.

use super::*;
use crate::uikit::nature::{self, mesh::fbm3};
use crate::uikit::panels::terrain_vegetation::Edit;
use crate::uikit::recipe::{self, Kind, Recipe};
use doppio_engine::{Camera, FieldValue, VegRule, VegSpecies};

/// Raise it when the scene itself changes: numbers of different versions do not compare.
const VERSION: u32 = 2;
const SIZE: f32 = 256.0;
const GRID: usize = 257;
const RELIEF: f32 = 26.0;
const FRAMES: usize = 24;

/// Where the trail runs: its x at a z, metres from the middle.
fn trail_x(z: f32) -> f32 {
    12.0 * (z / 31.0).sin() + 5.0 * (z / 13.0).cos()
}

/// Relative height, 0..1: soft hills, flattened under the trail.
fn relief(x: f32, z: f32) -> f32 {
    let hills = |x: f32, z: f32| fbm3([x / 62.0 + 9.0, 3.5, z / 62.0 + 4.0], 2027, 4);
    let near = 1.0 - ((x - trail_x(z)).abs() / 14.0).clamp(0.0, 1.0);
    let k = near * near * (3.0 - 2.0 * near);
    hills(x, z) * (1.0 - k) + (hills(trail_x(z), z) - 0.015) * k
}

fn ground(x: f32, z: f32) -> f32 {
    relief(x, z) * RELIEF
}

/// How open the forest is, 0..1: the trail and one clearing beside it.
fn open(x: f32, z: f32) -> f32 {
    let ragged = (fbm3([x / 5.0, 1.0, z / 5.0], 77, 3) - 0.5) * 3.0;
    let trail = 1.0 - (((x - trail_x(z)).abs() + ragged - 1.6) / 2.2).clamp(0.0, 1.0);
    let glade = ((x - 26.0).powi(2) + (z - 22.0).powi(2)).sqrt() + ragged * 2.0;
    // The clearing stops short of 1, so grass still grows there and not on the trail.
    trail.max(0.7 * (1.0 - ((glade - 13.0) / 5.0).clamp(0.0, 1.0)))
}

/// One kind of plant or rock: its Nature preset and how it fills the forest.
struct Kindred {
    preset: &'static str,
    variants: u32,
    per_ha: f32,
    room: f32,
    scale: [f32; 2],
    distance: f32,
    /// How open the ground may be where it stands, 0..1.
    open_up_to: f32,
}

const fn kindred(
    preset: &'static str,
    variants: u32,
    per_ha: f32,
    room: f32,
    scale: [f32; 2],
    distance: f32,
    open_up_to: f32,
) -> Kindred {
    Kindred {
        preset,
        variants,
        per_ha,
        room,
        scale,
        distance,
        open_up_to,
    }
}

/// The biggest first: where two want the same spot, the earlier one in this list gets it.
const FOREST: [Kindred; 11] = [
    kindred("Natural Oak", 4, 150.0, 1.7, [0.8, 1.35], 400.0, 0.1),
    kindred("Spruce", 3, 70.0, 1.4, [0.8, 1.4], 400.0, 0.1),
    kindred("Birch", 3, 50.0, 1.2, [0.8, 1.2], 400.0, 0.25),
    kindred("Orchard Tree", 3, 25.0, 1.5, [0.8, 1.2], 400.0, 0.3),
    kindred("Young Tree", 3, 160.0, 0.7, [0.7, 1.5], 200.0, 0.3),
    kindred("Boulder", 3, 35.0, 0.8, [0.4, 1.3], 250.0, 0.4),
    kindred("Fractured Granite", 2, 12.0, 1.6, [0.6, 1.4], 250.0, 0.4),
    kindred("Shrub", 3, 260.0, 0.5, [0.6, 1.2], 130.0, 0.4),
    kindred("Fern", 3, 2200.0, 0.3, [0.7, 1.4], 80.0, 0.35),
    kindred("Tall Grass", 2, 3500.0, 0.15, [0.6, 1.1], 70.0, 0.75),
    kindred("Grass Clump", 3, 30000.0, 0.1, [0.7, 1.5], 60.0, 0.85),
];

/// A camera that stands at `eye` metres above the ground at (x, z), looking along `yaw` (0 is +Z) and down by `pitch`.
fn standing(x: f32, z: f32, eye: f32, yaw: f32, pitch: f32) -> Camera {
    let distance = 2.0;
    let at = [x, ground(x, z) + eye, z];
    let ahead = [
        yaw.sin() * pitch.cos(),
        -pitch.sin(),
        yaw.cos() * pitch.cos(),
    ];
    Camera {
        yaw,
        pitch,
        distance,
        focus: [0, 1, 2].map(|k| at[k] + ahead[k] * distance),
    }
}

/// Fixed views, each about one question.
fn cameras() -> Vec<(&'static str, Camera)> {
    vec![
        // The forest as a player sees it.
        ("trail", standing(trail_x(-62.0), -62.0, 1.8, 0.25, 0.0)),
        // Trees at mid distance, whole crowns against the sky.
        ("glade", standing(17.0, 12.0, 1.9, 0.75, -0.12)),
        // Leaves, bark and undergrowth near the lens.
        (
            "undergrowth",
            standing(trail_x(-20.0) + 4.0, -20.0, 0.9, 1.1, 0.08),
        ),
        // The most instances: culling, levels of detail, far cover.
        ("canopy", standing(-70.0, -100.0, 34.0, 0.55, 0.28)),
    ]
}

fn write_recipes(root: &Path) {
    for kind in &FOREST {
        let preset = nature::presets()
            .into_iter()
            .find(|p| p.name == kind.preset)
            .unwrap_or_else(|| panic!("preset {}", kind.preset));
        let text = nature::to_text(kind.preset, &preset.graph(), preset.quality);
        recipe::write(
            &root.join(recipe_path(kind.preset)),
            &Recipe::new(Kind::Nature, kind.preset, "", text),
        )
        .unwrap();
    }
}

fn recipe_path(name: &str) -> String {
    format!(
        "Nature/{}",
        recipe::file_name(&nature::slug(name), Kind::Nature)
    )
}

/// A tiling ground picture from the material library.
fn ground_picture(root: &Path, slug: &str, preset: &str) -> String {
    let relative = format!("Ground/{slug}.png");
    let file = root.join(&relative);
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    let mut graph = crate::uikit::material_library::presets()
        .iter()
        .find(|p| p.name == preset)
        .unwrap_or_else(|| panic!("material {preset}"))
        .build(&crate::uikit::material_library::PresetParams::default());
    graph.resolution = 1024;
    let baked = graph.bake().unwrap();
    image::save_buffer(&file, &baked.base, 1024, 1024, image::ColorType::Rgba8).unwrap();
    file.to_string_lossy().into_owned()
}

pub(super) fn set(
    engine: &mut doppio_engine::Engine,
    entity: u32,
    component: &str,
    field: &str,
    value: FieldValue,
) {
    let kind = component_type_id(engine, component).unwrap_or_else(|| panic!("{component}"));
    set_component_field(engine, entity, kind, field, value)
        .unwrap_or_else(|error| panic!("{component}/{field}: {error:?}"));
}

fn build(harness: &mut Harness, root: &Path, scene: &Path) -> u32 {
    super::photon_gi::clear_scene(harness.app.engine.as_mut().unwrap());
    let engine = harness.app.engine.as_mut().unwrap();
    engine.save_scene(&scene.to_string_lossy()).unwrap();
    engine.load_scene(&scene.to_string_lossy()).unwrap();
    engine.set_asset_root(&root.to_string_lossy()).unwrap();
    let terrain = engine.create_entity("Forest floor").unwrap();
    let at = |i: usize| {
        let step = SIZE / (GRID - 1) as f32;
        (
            (i % GRID) as f32 * step - SIZE * 0.5,
            (i / GRID) as f32 * step - SIZE * 0.5,
        )
    };
    let heights: Vec<f32> = (0..GRID * GRID)
        .map(at)
        .map(|(x, z)| relief(x, z))
        .collect();
    // Litter under the trees, grass where the light comes in, bare earth on the trail.
    let splat: Vec<u8> = (0..GRID * GRID)
        .flat_map(|i| {
            let (x, z) = at(i);
            let light = open(x, z);
            let trail = 1.0 - (((x - trail_x(z)).abs() - 0.7) / 1.0).clamp(0.0, 1.0);
            let patches = fbm3([x / 9.0, 7.0, z / 9.0], 5, 3) * 0.6;
            let grass = (light.max(patches) * (1.0 - trail)).clamp(0.0, 1.0);
            let litter = (1.0 - grass - trail).max(0.0);
            [litter, grass, trail, 0.0].map(|w| (w * 255.0) as u8)
        })
        .collect();
    engine
        .set_terrain(
            terrain,
            &doppio_engine::Terrain {
                resolution: [GRID as u32; 2],
                size: [SIZE; 2],
                max_height: RELIEF,
                ..doppio_engine::Terrain::default()
            },
            &heights,
            Some(&splat),
        )
        .unwrap();
    let mask: Vec<u8> = (0..GRID * GRID)
        .map(|i| (open(at(i).0, at(i).1) * 255.0) as u8)
        .collect();
    engine
        .set_terrain_mask(terrain, "open", [GRID as u32; 2], &mask)
        .unwrap();
    set(
        engine,
        terrain,
        "Terrain",
        "Splat Tile Size",
        FieldValue::F32(3.0),
    );
    for (slot, (slug, preset)) in [
        ("litter", "Forest Floor"),
        ("grass", "Lawn Grass"),
        ("trail", "Dirt"),
        ("rock", "Cliff Granite"),
    ]
    .into_iter()
    .enumerate()
    {
        let picture = FieldValue::String(ground_picture(root, slug, preset));
        let field = format!("Splat Layer Paths {}", slot + 1);
        set(engine, terrain, "Terrain", &field, picture);
    }

    harness.app.entities = projectloader::read_entities(harness.app.engine.as_ref().unwrap());
    harness.app.selected = harness
        .app
        .entities
        .iter()
        .position(|e| e.id == terrain)
        .unwrap();
    harness.dispatch(Message::ShowTerrainVegetation);
    harness.dispatch(Message::TerrainVegetation(Edit::Enable(true)));
    write_recipes(root);
    for kind in &FOREST {
        harness.dispatch(Message::TerrainVegetation(Edit::AddSpeciesWith {
            name: kind.preset.to_owned(),
            meshes: vec!["pending.obj".to_owned()],
            tint: [1.0; 3],
            density_per_ha: 0.0,
            radius_m: kind.room,
        }));
        harness.dispatch(Message::TerrainVegetation(Edit::RecipeVariants(
            kind.variants,
        )));
        harness.dispatch(Message::TerrainVegetation(Edit::Recipe(recipe_path(
            kind.preset,
        ))));
    }
    let baked = harness.app().terrain_vegetation.species.clone();
    assert_eq!(baked.len(), FOREST.len());
    let species: Vec<VegSpecies> = baked
        .into_iter()
        .zip(&FOREST)
        .zip((1..=FOREST.len() as i32).rev())
        .map(|((species, kind), priority)| {
            assert_eq!(
                species.meshes.len(),
                kind.variants as usize,
                "{}",
                kind.preset
            );
            VegSpecies {
                // The benchmark measures the engine on a terrain that is covered: nothing is painted here.
                painted: false,
                density_per_ha: kind.per_ha,
                radius_m: kind.room,
                priority: priority * 10,
                min_scale: kind.scale[0],
                max_scale: kind.scale[1],
                max_distance_m: kind.distance,
                tilt: 0.05,
                sink_m: 0.03,
                rules: vec![VegRule {
                    mask: "open".to_owned(),
                    rise0: 0.0,
                    rise1: 0.0,
                    fall1: kind.open_up_to,
                    fall0: (kind.open_up_to + 0.15).min(1.0),
                }],
                ..species
            }
        })
        .collect();
    let engine = harness.app.engine.as_mut().unwrap();
    engine.veg_species_apply(terrain, &species, 0).unwrap();

    let sun = create_prefab_labelled(harness, "Directional Light");
    let engine = harness.app.engine.as_mut().unwrap();
    engine.set_rotation(sun, [-42.0, -60.0, 0.0]).unwrap();
    set(engine, sun, "Light", "Intensity", FieldValue::F32(4.5));
    set(
        engine,
        sun,
        "Light",
        "Color",
        FieldValue::Color([1.0, 0.94, 0.84, 1.0]),
    );
    // A photographed sky lights the shade: without one, shadows are black.
    let sky_picture = root.join("Sky/day.jpg");
    std::fs::create_dir_all(sky_picture.parent().unwrap()).unwrap();
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join(
            "../../../assets/hdr-assets-texture/DaySkyHDRI069B_1K/DaySkyHDRI069B_1K_TONEMAPPED.jpg",
        ),
        &sky_picture,
    )
    .unwrap();
    let sky = engine.create_entity("Sky").unwrap();
    add_component(engine, sky, "Skybox").unwrap();
    let sky_picture = FieldValue::String(sky_picture.to_string_lossy().into_owned());
    set(engine, sky, "Skybox", "Custom Texture Path", sky_picture);
    set(engine, sky, "Skybox", "Exposure", FieldValue::F32(2.0));
    // Diffuse light from the sky is off by default in the engine; a forest is mostly shade, so it needs it.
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
    terrain
}

#[test]
fn forest_benchmark() {
    let Ok(out) = std::env::var("DOPPIO_FOREST_BENCHMARK") else {
        return;
    };
    let out = std::path::PathBuf::from(out);
    let number = |name: &str, default: u32| {
        std::env::var(name)
            .ok()
            .and_then(|v| v.parse().ok())
            .unwrap_or(default)
    };
    let (width, height) = (
        number("DOPPIO_FOREST_WIDTH", 1920),
        number("DOPPIO_FOREST_HEIGHT", 1080),
    );
    // The layout Doppio gives a project, so the scene opens there.
    let project = out.join("project");
    let root = project.join("Assets/Raw");
    let scene = project.join("Scenes/forest.caf");
    std::fs::create_dir_all(&root).unwrap();
    std::fs::create_dir_all(project.join("Scenes")).unwrap();
    std::fs::write(project.join("project.caffeine"), "{}\n").unwrap();
    let mut harness = engine_harness().expect("the benchmark needs libcaffeine-capi and a GPU");
    harness.app.asset_root_override = Some(root.clone());
    let started = std::time::Instant::now();
    let terrain = build(&mut harness, &root, &scene);
    let build_s = started.elapsed().as_secs_f32();
    let engine = harness.app.engine.as_mut().unwrap();
    engine
        .set_viewport_settings(doppio_engine::ViewportSettings {
            show_grid: false,
            anti_aliasing: doppio_engine::AntiAliasing::Fxaa,
            render_scale: 1.0,
            shadows: true,
        })
        .unwrap();
    engine.save_scene(&scene.to_string_lossy()).unwrap();
    // The first frame loads every mesh and picture and cuts the levels of detail.
    let started = std::time::Instant::now();
    engine.set_camera(cameras()[0].1).unwrap();
    engine.render_begin(width, height).unwrap();
    let mut first = vec![0u8; (width * height * 4) as usize];
    while !matches!(
        engine.render_poll(&mut first).unwrap(),
        doppio_engine::RenderState::Ready
    ) {
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    let first_frame_s = started.elapsed().as_secs_f32();
    println!("build {build_s:.1} s, first frame {first_frame_s:.1} s");
    let mut views = Vec::new();
    for (name, camera) in cameras() {
        engine.set_camera(camera).unwrap();
        // Streaming, levels of detail and shadow cascades settle first.
        let mut pixels = Vec::new();
        for _ in 0..12 {
            pixels = render_entity_view_sized(engine, width, height);
        }
        let mut times: Vec<f32> = (0..FRAMES)
            .map(|_| {
                let start = std::time::Instant::now();
                pixels = render_entity_view_sized(engine, width, height);
                start.elapsed().as_secs_f32() * 1000.0
            })
            .collect();
        times.sort_by(f32::total_cmp);
        image::save_buffer(
            out.join(format!("{name}.png")),
            &pixels,
            width,
            height,
            image::ColorType::Rgba8,
        )
        .unwrap();
        let stats = engine.render_stats().unwrap();
        let plants = engine.veg_gpu_stats(terrain).unwrap_or_default();
        println!(
            "{name:<12} {:>7.1} ms  {:>9} plants drawn of {:>9}  {:>10} triangles",
            times[FRAMES / 2],
            plants.instances_drawn,
            plants.instances_before_culling,
            plants.triangles_drawn
        );
        for scope in engine.profiler_scopes().unwrap_or_default() {
            if scope.recent_avg_ms > 3.0 {
                println!(
                    "   {:indent$}{} {:.1}",
                    "",
                    scope.name,
                    scope.recent_avg_ms,
                    indent = scope.depth as usize * 2
                );
            }
        }
        views.push(serde_json::json!({
            "camera": name,
            "frame_ms_median": times[FRAMES / 2],
            "frame_ms_worst": times[FRAMES - 1],
            "plants_before_culling": plants.instances_before_culling,
            "plants_drawn": plants.instances_drawn,
            "plant_triangles": plants.triangles_drawn,
            "plants_by_level": plants.instances_by_level,
            "draw_calls": stats.draw_calls,
            "cpu_ms": stats.total_ms,
        }));
    }
    let report = serde_json::json!({
        "benchmark": "forest",
        "version": VERSION,
        "capi_version": engine.capi_version(),
        "resolution": [width, height],
        "build_s": build_s,
        "first_frame_s": first_frame_s,
        "views": views,
    });
    std::fs::write(
        out.join("report.json"),
        serde_json::to_string_pretty(&report).unwrap(),
    )
    .unwrap();

    // The saved scene is the benchmark too: it must come back whole.
    engine.load_scene(&scene.to_string_lossy()).unwrap();
    let floor = projectloader::read_entities(engine)
        .into_iter()
        .find(|entity| entity.name == "Forest floor")
        .expect("the saved scene has the terrain");
    let species = engine.veg_species_list(floor.id);
    assert_eq!(species.len(), FOREST.len());
    for species in species {
        for path in species.meshes.iter().chain(&species.slot_materials) {
            let file = engine.resolve_path(path).unwrap();
            assert!(Path::new(&file).is_file(), "{}: {path}", species.name);
        }
    }
}
