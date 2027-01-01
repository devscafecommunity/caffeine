//! The example projects: built by clicking, reopened from disk, looked at through their own cameras.

use super::*;
use crate::uikit::example_projects::{self, EXAMPLES};

fn open_tab(harness: &mut Harness, root: &Path) {
    std::fs::create_dir_all(root).unwrap();
    harness.app.project_recent_file = root.join("recent.txt");
    harness.app.project.location = root.display().to_string();
    harness.dispatch(Message::Project(project_manager::Edit::Open));
    harness.click(id::PROJECT_TAB_EXAMPLES);
}

#[test]
fn the_examples_tab_offers_to_build_and_then_to_open() {
    let root = test_temp_root("examples-tab");
    let mut harness = Harness::empty();
    open_tab(&mut harness, &root);
    assert_eq!(harness.app.project.tab, project_manager::Tab::Examples);
    let button = |id: id::UiId| iced::widget::Id::from(id);
    assert!(harness.has(button(id::project_example_build(0))));
    assert!(!harness.has(button(id::project_example_open(0))));
    // Without the engine it says so and leaves no half-made project behind.
    harness.click(id::project_example_build(0));
    assert!(harness.app.project.error.is_some());
    assert!(!root.join("Forest").exists());

    let built = project::create_project(&root, "Forest", "3D").unwrap();
    example_projects::mark_built(&built.root, &EXAMPLES[0]).unwrap();
    harness.dispatch(Message::Project(project_manager::Edit::Tab(
        project_manager::Tab::Examples,
    )));
    harness.click(id::project_example_open(0));
    let active = harness.app.project.active.as_ref().expect("opened");
    assert_eq!(active.name, "Forest");
    std::fs::remove_dir_all(root).ok();
}

#[test]
fn a_camera_aligned_with_the_view_gives_the_same_view_back() {
    // Both halves of the circle: past a quarter turn the engine reports the angles in another form.
    for yaw in [0.7, 2.6, -2.0, 4.0] {
        align_and_return(yaw);
    }
}

fn align_and_return(yaw: f32) {
    let Some(mut harness) = engine_harness() else {
        return;
    };
    let view = doppio_engine::Camera {
        yaw,
        pitch: 0.3,
        distance: 5.0,
        focus: [3.0, 2.0, -4.0],
    };
    let camera = create_prefab_labelled(&mut harness, "Camera");
    harness.dispatch(Message::SetCamera(view));
    harness.dispatch(Message::AlignWithView);
    let ahead = view_direction(view.yaw, view.pitch);
    let eye = [0, 1, 2].map(|k| view.focus[k] - ahead[k] * view.distance);
    let entity = harness
        .app
        .entities
        .iter()
        .find(|e| e.id == camera)
        .unwrap();
    for (at, wanted) in entity.position.iter().zip(eye) {
        assert!((at - wanted).abs() < 1e-3);
    }
    // As a reopened scene has them.
    harness.app.entities = projectloader::read_entities(harness.app.engine.as_ref().unwrap());
    harness.dispatch(Message::ResetCamera);
    harness.dispatch(Message::ViewFromSelection);
    let back = harness.app.camera;
    let looks = view_direction(back.yaw, back.pitch);
    for k in 0..3 {
        assert!((looks[k] - ahead[k]).abs() < 1e-3, "looks the same way");
        let from = back.focus[k] - looks[k] * back.distance;
        assert!((from - eye[k]).abs() < 1e-3, "from the same place");
    }
}

/// Builds every example for real: `scripts/build-examples.sh`. Minutes long, so it is not part of the normal run.
#[test]
fn examples_build_with_the_editor_tools() {
    let Ok(out) = std::env::var("DOPPIO_EXAMPLES_OUT") else {
        return;
    };
    let out = std::path::PathBuf::from(out);
    let mut harness = engine_harness().expect("building needs libcaffeine-capi and a GPU");
    open_tab(&mut harness, &out);
    // One example by its key, or all of them.
    let only = std::env::var("DOPPIO_EXAMPLES_ONLY").unwrap_or_default();
    let wanted = |key: &str| only.is_empty() || only == key;
    for (index, example) in EXAMPLES.iter().enumerate().filter(|(_, e)| wanted(e.key)) {
        harness.dispatch(Message::Project(project_manager::Edit::Open));
        harness.dispatch(Message::Project(project_manager::Edit::Tab(
            project_manager::Tab::Examples,
        )));
        harness.dispatch(Message::Project(project_manager::Edit::ExampleBuild(index)));
        assert_eq!(harness.app.project.error, None);
        let mut last = String::new();
        while let Some(run) = &harness.app.example_run {
            assert_eq!(run.error, None, "{}", example.name);
            let label = run.label();
            if label != last {
                println!("{label}");
                last = label;
            }
            harness.app.pump_generator_bake();
            harness.app.pump_example();
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        for entry in &harness.app.log {
            if entry.level == LogLevel::Error {
                println!("LOGGED {}", entry.text);
            }
        }
        let root = harness.app.project.active.as_ref().unwrap().root.clone();
        let before = harness.app.entities.len();

        // Reopened from disk it is the same scene, and its cameras show it.
        harness.dispatch(Message::Project(project_manager::Edit::OpenPath(
            root.display().to_string(),
        )));
        assert_eq!(harness.app.entities.len(), before);
        harness.dispatch(Message::ShowTerrainVegetation);
        let species = harness.app.terrain_vegetation.species.clone();
        let ground = harness.app.terrain_vegetation.entity;
        assert_eq!(species.is_empty(), ground.is_none(), "the plants came back");
        let cameras: Vec<(usize, String)> = harness
            .app
            .entities
            .iter()
            .enumerate()
            .filter(|(_, e)| e.name.starts_with("Camera"))
            .map(|(i, e)| (i, e.name.clone()))
            .collect();
        assert!(!cameras.is_empty());
        let wet = {
            let engine = harness.app.engine.as_ref().unwrap();
            harness
                .app
                .entities
                .iter()
                .any(|e| engine.water(e.id).is_ok())
        };
        for (index, name) in cameras {
            harness.dispatch(Message::SelectEntity(index));
            harness.dispatch(Message::ViewFromSelection);
            let at = harness.app.entities[index].position;
            if let Some(terrain) = ground {
                let engine = harness.app.engine.as_ref().unwrap();
                let half = engine.terrain(terrain).unwrap().size.map(|size| size * 0.5);
                let height = engine
                    .terrain_height(terrain, at[0] + half[0], at[2] + half[1])
                    .unwrap();
                assert!(at[1] > height + 0.5, "{name} is under the ground");
            }
            let engine = harness.app.engine.as_mut().unwrap();
            for species in &species {
                for path in species.meshes.iter().chain(&species.slot_materials) {
                    let file = engine.resolve_path(path).unwrap();
                    assert!(Path::new(&file).is_file(), "{}: {path}", species.name);
                }
            }
            let mut settings = engine.viewport_settings().unwrap();
            settings.show_grid = false;
            settings.render_scale = 1.0;
            // Off by default in the viewport, and a scene judged without them is not the scene.
            settings.shadows = true;
            engine.set_viewport_settings(settings).unwrap();
            // The editor steps the engine while there is water in the scene: its surface is made by the step.
            let mut pixels = Vec::new();
            for _ in 0..12 {
                if wet {
                    engine.tick(1.0 / 60.0);
                }
                pixels = render_entity_view_sized(engine, 1920, 1080);
            }
            let mut times: Vec<f32> = (0..15)
                .map(|_| {
                    let start = std::time::Instant::now();
                    if wet {
                        engine.tick(1.0 / 60.0);
                    }
                    pixels = render_entity_view_sized(engine, 1920, 1080);
                    start.elapsed().as_secs_f32() * 1000.0
                })
                .collect();
            times.sort_by(f32::total_cmp);
            println!("FRAME {name}: {:.1} ms", times[times.len() / 2]);
            let slug = crate::uikit::nature::slug(&name);
            let file = out.join(format!("{}_{slug}.png", example.key));
            image::save_buffer(file, &pixels, 1920, 1080, image::ColorType::Rgba8).unwrap();
        }
        // And the ground from straight above, to judge where things are.
        if let Some(terrain) = ground {
            let engine = harness.app.engine.as_ref().unwrap();
            let size = engine.terrain(terrain).unwrap().size;
            harness.dispatch(Message::SetCamera(doppio_engine::Camera {
                yaw: 0.0,
                pitch: 1.5,
                distance: size[0].max(size[1]) * 1.1,
                focus: [0.0; 3],
            }));
            let engine = harness.app.engine.as_mut().unwrap();
            let pixels = (0..6).fold(Vec::new(), |_, _| {
                if wet {
                    engine.tick(1.0 / 60.0);
                }
                render_entity_view_sized(engine, 1080, 1080)
            });
            let file = out.join(format!("{}_from_above.png", example.key));
            image::save_buffer(file, &pixels, 1080, 1080, image::ColorType::Rgba8).unwrap();
        }
    }
}

/// The mean colour of a 12 x 12 patch of a 640 x 360 picture, by its corner.
fn patch(image: &[u8], x: usize, y: usize) -> [f32; 3] {
    let mut sum = [0.0f32; 3];
    for row in y..y + 12 {
        for column in x..x + 12 {
            for (k, total) in sum.iter_mut().enumerate() {
                *total += f32::from(image[(row * 640 + column) * 4 + k]) / 144.0;
            }
        }
    }
    sum
}

/// The coloured room through its camera, once Photon has settled.
fn look_at_the_coloured_room(harness: &mut Harness, photon: bool) -> Vec<u8> {
    use crate::uikit::panels::photon::{Edit, Flag};
    select_named(harness, "Camera · Colour");
    harness.dispatch(Message::ViewFromSelection);
    harness.dispatch(Message::Photon(Edit::Flag(Flag::Enabled, photon)));
    let engine = harness.app.engine.as_mut().unwrap();
    (0..40).fold(Vec::new(), |_, _| {
        render_entity_view_sized(engine, 640, 360)
    })
}

fn select_named(harness: &mut Harness, name: &str) {
    let index = harness
        .app
        .entities
        .iter()
        .position(|e| e.name == name)
        .unwrap_or_else(|| panic!("no {name}"));
    harness.dispatch(Message::SelectEntity(index));
}

/// The Light Room has no sun and no sky: the area lights light what they see, Photon the rest.
#[test]
fn an_area_light_and_a_glowing_material_light_the_light_room() {
    let Some(mut harness) = engine_harness() else {
        return;
    };
    let root = test_temp_root("light-room");
    open_tab(&mut harness, &root);
    // Its card is further down the list than the test window shows.
    harness.dispatch(Message::Project(project_manager::Edit::ExampleBuild(
        position_of_example("light_room"),
    )));
    while let Some(run) = &harness.app.example_run {
        assert_eq!(run.error, None);
        harness.app.pump_example();
    }
    // As a user finds it another day: read back from the scene file.
    let project = harness.app.project.active.as_ref().unwrap().root.clone();
    harness.dispatch(Message::Project(project_manager::Edit::OpenPath(
        project.display().to_string(),
    )));

    let direct = look_at_the_coloured_room(&mut harness, false);
    let full = look_at_the_coloured_room(&mut harness, true);
    let floor = |image: &[u8]| patch(image, 250, 330)[1];
    assert!(floor(&direct) > 40.0, "{}", floor(&direct));
    // The tall box keeps the light off the foot of the wall behind it.
    let (open, shaded) = (patch(&direct, 216, 150)[0], patch(&direct, 216, 228)[0]);
    assert!(open > shaded * 1.5 + 5.0, "{open} {shaded}");
    // The ceiling cannot see the light in it: only what bounces reaches it, in the colour of the nearest wall.
    let ceiling = |image: &[u8]| patch(image, 235, 30);
    assert!(ceiling(&full)[0] > ceiling(&direct)[0] + 8.0);
    let (red, green) = (patch(&full, 235, 30), patch(&full, 395, 30));
    assert!(
        red[0] / red[1] > green[0] / green[1] * 1.1,
        "{red:?} {green:?}"
    );
    // The other room's light stays behind its wall: the outside of the red wall is as dark with that light as without.
    let outside = |harness: &mut Harness| {
        select_named(harness, "Camera · White");
        harness.dispatch(Message::ViewFromSelection);
        harness.dispatch(Message::Photon(crate::uikit::panels::photon::Edit::Flag(
            crate::uikit::panels::photon::Flag::Enabled,
            false,
        )));
        let engine = harness.app.engine.as_mut().unwrap();
        let image = (0..4).fold(Vec::new(), |_, _| {
            render_entity_view_sized(engine, 640, 360)
        });
        [patch(&image, 555, 195)[0], patch(&image, 600, 130)[0]]
    };
    let with_light = outside(&mut harness);
    select_named(&mut harness, "White · Panel Light");
    harness.dispatch(Message::Inspector(
        crate::uikit::panels::inspector::Edit::Delete,
    ));
    let without = outside(&mut harness);
    for (a, b) in with_light.iter().zip(without) {
        assert!((a - b).abs() < 2.0, "{with_light:?} {without:?}");
    }

    // The back wall is a smooth ramp, without blotches or grain.
    for y in (140..165).step_by(5) {
        for x in 322..372 {
            let at = |x: usize| i32::from(full[(y * 640 + x) * 4 + 1]);
            assert!((at(x) - at(x + 1)).abs() <= 3, "a step at {x} {y}");
        }
    }

    // Without the light its lamp is a glowing material again, and Photon carries that light.
    select_named(&mut harness, "Colour · Panel Light");
    harness.dispatch(Message::Inspector(
        crate::uikit::panels::inspector::Edit::Delete,
    ));
    let dark = look_at_the_coloured_room(&mut harness, false);
    let glow = look_at_the_coloured_room(&mut harness, true);
    assert!(
        floor(&glow) > floor(&dark) + 25.0,
        "{} {}",
        floor(&dark),
        floor(&glow)
    );
    std::fs::remove_dir_all(root).ok();
}

fn position_of_example(key: &str) -> usize {
    EXAMPLES.iter().position(|e| e.key == key).unwrap()
}

#[test]
fn a_placed_terrain_finds_its_layer_pictures_in_the_project() {
    let Some(mut harness) = engine_harness() else {
        return;
    };
    let root = test_temp_root("terrain-layer-pictures");
    std::fs::create_dir_all(&root).unwrap();
    harness.app.project_recent_file = root.join("recent.txt");
    harness.dispatch(Message::Project(project_manager::Edit::CreateAt {
        name: "Ground".to_owned(),
        location: root.display().to_string(),
        template: "3D".to_owned(),
    }));
    harness.dispatch(Message::TerrainGen(
        crate::uikit::panels::terrain_generator::Edit::Place,
    ));
    harness.dispatch(Message::ShowTerrainPaint);
    harness.dispatch(Message::TerrainPaint(
        crate::uikit::panels::terrain_paint::Edit::EnableLayers(true),
    ));
    let palette = &harness.app.terrain_paint.palette;
    assert_eq!(palette.len(), 4);
    let engine = harness.app.engine.as_ref().unwrap();
    for layer in palette {
        let file = engine.resolve_path(&layer.albedo).unwrap();
        assert!(
            Path::new(&file).is_file(),
            "{}: {}",
            layer.name,
            layer.albedo
        );
    }
    std::fs::remove_dir_all(root).ok();
}

#[test]
fn a_build_shows_its_progress_and_can_be_stopped() {
    let Some(mut harness) = engine_harness() else {
        return;
    };
    let root = test_temp_root("example-stop");
    open_tab(&mut harness, &root);
    harness.click(id::project_example_build(0));
    let progress = || iced::widget::Id::from(id::EXAMPLE_BUILD_PROGRESS);
    assert!(harness.has(progress()));
    harness.click(id::EXAMPLE_BUILD_STOP);
    assert!(harness.app.example_run.is_none());
    assert!(!harness.has(progress()));
    // What was built so far stays open, but it is not offered as a finished example.
    assert!(harness.app.project.active.is_some());
    assert!(example_projects::find_built(&root, &EXAMPLES[0]).is_none());
    std::fs::remove_dir_all(root).ok();
}

/// What a developer does without writing code: change a library bark, and make a leaf and put it on a plant.
#[test]
fn library_materials_and_own_leaves_are_edited_with_the_generators() {
    use crate::uikit::panels::{material_generator, nature_generator, texture_generator};
    let Some(mut harness) = engine_harness() else {
        return;
    };
    let root = test_temp_root("own-foliage");
    std::fs::create_dir_all(&root).unwrap();
    harness.app.project_recent_file = root.join("recent.txt");
    harness.dispatch(Message::Project(project_manager::Edit::CreateAt {
        name: "Grove".to_owned(),
        location: root.display().to_string(),
        template: "3D".to_owned(),
    }));
    let assets = harness.app.asset_root_dir().unwrap();
    let preset = |harness: &Harness, name: &str| {
        let presets = &harness.app.nature.presets;
        presets.iter().position(|p| p.name == name).unwrap()
    };
    let load = |harness: &Harness, path: &Path| {
        let engine = harness.app.engine.as_ref().unwrap();
        engine.load_material(&path.to_string_lossy()).unwrap()
    };

    // The oak's bark opens as a graph of nodes; what it bakes reaches the copy with wind the trunk wears.
    let oak = preset(&harness, "Natural Oak");
    harness.dispatch(Message::NatureGen(nature_generator::Edit::ApplyPreset(oak)));
    harness.dispatch(Message::NatureGen(nature_generator::Edit::Place));
    let bark = assets.join("Materials/Nature/oak_bark.mat");
    let worn = assets.join("Materials/Nature/oak_bark_w12f0t0.mat");
    let before = load(&harness, &worn);
    harness
        .app
        .open_material_path("Materials/Nature/oak_bark.mat");
    let document = harness.app.material.as_ref().unwrap();
    let plates = document.generator.nodes.iter().find(
        |n| matches!(&n.kind, generators::NodeKind::Proc { op, .. } if op.0.id == "bark_flakes"),
    );
    assert!(
        plates.is_some(),
        "the bark is nodes, not a finished picture"
    );
    harness.dispatch(Message::Generator(material_generator::Edit::SetResolution(
        64,
    )));
    harness.dispatch(Message::Generator(material_generator::Edit::Bake));
    while harness.app.generator_bake.is_some() {
        harness.app.pump_generator_bake();
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    harness.dispatch(Message::Material(material::Edit::Save));
    let after = load(&harness, &worn);
    assert_ne!(
        after.albedo_map, before.albedo_map,
        "the trunk wears the new bark"
    );
    assert_eq!(after.albedo_map, load(&harness, &bark).albedo_map);
    assert_eq!(after.wind_strength, before.wind_strength);

    // A leaf of one's own brings its relief, roughness and thickness to the plant.
    let leaf = crate::uikit::texture_graph::presets();
    let leaf = leaf.iter().position(|p| p.name == "Green Leaf").unwrap();
    harness.dispatch(Message::TextureGen(texture_generator::Edit::ApplyPreset(
        leaf,
    )));
    harness.dispatch(Message::TextureGen(texture_generator::Edit::SetName(
        "My Leaf".to_owned(),
    )));
    harness.dispatch(Message::TextureGen(texture_generator::Edit::Export));
    harness.app.pump_texgen_export(true);
    let picture = harness.app.texgen_dir().join("my_leaf.png");
    assert!(picture.is_file(), "{:?}", harness.app.texgen.status);
    let picture = picture
        .strip_prefix(&assets)
        .unwrap()
        .to_string_lossy()
        .into_owned();
    let spec = crate::uikit::nature::mesh::MaterialSpec::ProjectTexture(picture, (1, 1));
    let foliage = naturegen::Foliage::for_part("leaves");
    let made = harness.app.ensure_nature_material(&spec, foliage).unwrap();
    let made = load(&harness, &assets.join(made));
    let engine = harness.app.engine.as_ref().unwrap();
    for map in [&made.albedo_map, &made.normal_map, &made.orm_map] {
        let file = engine.resolve_path(map).unwrap();
        assert!(Path::new(&file).is_file(), "{map}");
    }
    std::fs::remove_dir_all(root).ok();
}

/// A terrain layer takes a whole material from Assets, and its relief shows in the picture.
#[test]
fn a_terrain_layer_wears_a_material_with_its_relief() {
    use crate::uikit::panels::{terrain_generator, terrain_paint::Edit as Paint};
    let Some(mut harness) = engine_harness() else {
        return;
    };
    let root = test_temp_root("layer-look");
    std::fs::create_dir_all(&root).unwrap();
    harness.app.project_recent_file = root.join("recent.txt");
    harness.dispatch(Message::Project(project_manager::Edit::CreateAt {
        name: "Ground".to_owned(),
        location: root.display().to_string(),
        template: "3D".to_owned(),
    }));
    harness.dispatch(Message::TerrainGen(terrain_generator::Edit::Place));
    harness.dispatch(Message::ShowTerrainPaint);
    harness.dispatch(Message::TerrainPaint(Paint::EnableLayers(true)));

    // Steep ridges, one colour: only the relief can change the picture.
    let assets = harness.app.asset_root_dir().unwrap();
    let engine = harness.app.engine.as_ref().unwrap();
    let ridge = |x: u32| if x % 16 < 8 { 40u8 } else { 215 };
    image::RgbaImage::from_fn(64, 64, |x, _| image::Rgba([ridge(x), 128, 180, 128]))
        .save(assets.join("ridges_n.png"))
        .unwrap();
    image::RgbaImage::from_pixel(64, 64, image::Rgba([120, 120, 120, 255]))
        .save(assets.join("ridges.png"))
        .unwrap();
    image::RgbaImage::from_pixel(64, 64, image::Rgba([255, 60, 0, 255]))
        .save(assets.join("ridges_orm.png"))
        .unwrap();
    let mut material = engine.new_material().unwrap();
    material.albedo_map = engine.asset_project_path("ridges.png").unwrap();
    material.orm_map = engine.asset_project_path("ridges_orm.png").unwrap();
    material.normal_map = engine.asset_project_path("ridges_n.png").unwrap();
    let file = assets.join("Ridges.mat");
    engine
        .save_material(&file.to_string_lossy(), &material)
        .unwrap();
    harness.dispatch(Message::AssetRefresh);
    let row = harness
        .app
        .assets
        .iter()
        .position(|asset| asset.relative_path == "Ridges.mat")
        .expect("the material is in Assets");
    harness.app.asset_selected = Some(row);
    for index in 0..4 {
        harness.dispatch(Message::TerrainPaint(Paint::SelectLayer(index)));
        harness.click(id::TP_USE_ASSET);
        let layer = &harness.app.terrain_paint.palette[index];
        assert_eq!(layer.albedo, material.albedo_map);
        assert_eq!(layer.normal, material.normal_map);
        assert_eq!(layer.orm, material.orm_map);
    }
    // A low sun and a close look: without a light the relief has nothing to catch.
    create_prefab_labelled(&mut harness, "Directional Light");
    for (axis, degrees) in ["-30", "90", "0"].into_iter().enumerate() {
        harness.dispatch(Message::Inspector(panels::inspector::Edit::TransformText {
            kind: 1,
            axis,
            value: degrees.to_owned(),
        }));
    }
    let terrain = harness.app.terrain_paint.entity.unwrap();
    let engine = harness.app.engine.as_ref().unwrap();
    let half = engine.terrain(terrain).unwrap().size.map(|size| size * 0.5);
    let ground = engine.terrain_height(terrain, half[0], half[1]).unwrap();
    harness.dispatch(Message::SetCamera(doppio_engine::Camera {
        focus: [0.0, ground, 0.0],
        distance: 6.0,
        pitch: 0.9,
        ..doppio_engine::Camera::default()
    }));
    let shot = |harness: &mut Harness| {
        let engine = harness.app.engine.as_mut().unwrap();
        (0..6).fold(Vec::new(), |_, _| {
            render_entity_view_sized(engine, 320, 200)
        })
    };
    let glossy = shot(&mut harness);
    // Two pictures of one view are never quite equal: what they differ by is the yardstick.
    let again = shot(&mut harness);
    for index in 0..4 {
        harness.dispatch(Message::TerrainPaint(Paint::SelectLayer(index)));
        harness.dispatch(Message::TerrainPaint(Paint::LayerOrm(String::new())));
    }
    let with = shot(&mut harness);
    // The same ground, polished: the roughness picture alone changes how it answers the light.
    let moved = |a: &[u8], b: &[u8]| a.iter().zip(b).filter(|(a, b)| a.abs_diff(**b) > 3).count();
    let (noise, shine) = (moved(&glossy, &again), moved(&glossy, &with));
    assert!(shine > 1000 && shine > noise * 3, "{shine} against {noise}");
    // The terrain's own normal map is of another ground: it stays out of layers that have relief.
    let own = "Normal Map Path";
    let strange = doppio_engine::FieldValue::String(material.normal_map.clone());
    let engine = harness.app.engine.as_mut().unwrap();
    super::forest_benchmark::set(engine, terrain, "Terrain", own, strange);
    let mixed = moved(&with, &shot(&mut harness));
    assert!(mixed <= noise * 2 + 100, "{mixed} against {noise}");
    for index in 0..4 {
        harness.dispatch(Message::TerrainPaint(Paint::SelectLayer(index)));
        harness.dispatch(Message::TerrainPaint(Paint::LayerNormal(String::new())));
    }
    let without = shot(&mut harness);
    let changed = with
        .iter()
        .zip(&without)
        .filter(|(a, b)| a.abs_diff(**b) > 6)
        .count();
    assert!(changed > with.len() / 50, "{changed} of {}", with.len());
    std::fs::remove_dir_all(root).ok();
}

/// A developer builds a twig with nodes, bakes it into a card and dresses a tree with it. `CARD_OUT` keeps the pictures.
#[test]
fn a_twig_becomes_a_card_that_a_tree_wears() {
    use crate::uikit::panels::nature_generator::Edit as Nature;
    let Some(mut harness) = engine_harness() else {
        return;
    };
    let root = test_temp_root("twig-card");
    std::fs::create_dir_all(&root).unwrap();
    harness.app.project_recent_file = root.join("recent.txt");
    harness.dispatch(Message::Project(project_manager::Edit::CreateAt {
        name: "Twigs".to_owned(),
        location: root.display().to_string(),
        template: "3D".to_owned(),
    }));
    let assets = harness.app.asset_root_dir().unwrap();
    let mut file = String::new();
    for twig in ["Autumn Twig", "Fir Spray", "Pine Tuft", "Broadleaf Twig"] {
        let presets = &harness.app.nature.presets;
        let index = presets.iter().position(|p| p.name == twig).unwrap();
        harness.dispatch(Message::NatureGen(Nature::ApplyPreset(index)));
        harness.dispatch(Message::NatureGen(Nature::SetName(format!("My {twig}"))));
        harness.dispatch(Message::NatureGen(Nature::BakeCard {
            columns: 4,
            rows: 2,
        }));
        let status = harness.app.nature.status.clone().unwrap_or_default();
        assert!(status.starts_with("Baked "), "{twig}: {status}");
        file = status["Baked ".len()..]
            .split(':')
            .next()
            .unwrap()
            .to_owned();
        let engine = harness.app.engine.as_ref().unwrap();
        let material = engine
            .load_material(&assets.join(&file).to_string_lossy())
            .unwrap();
        for map in [
            &material.albedo_map,
            &material.normal_map,
            &material.orm_map,
        ] {
            let picture = engine.resolve_path(map).unwrap();
            assert!(Path::new(&picture).is_file(), "{map}");
            if let Ok(out) = std::env::var("CARD_OUT") {
                let name = Path::new(&picture).file_name().unwrap().to_owned();
                std::fs::copy(&picture, Path::new(&out).join(name)).unwrap();
            }
        }
        // Every cell holds a twig, and no two are the same.
        let picture = engine.resolve_path(&material.albedo_map).unwrap();
        let picture = image::open(picture).unwrap().to_rgba8();
        let (w, h) = (picture.width() / 4, picture.height() / 2);
        let mut seen = std::collections::HashSet::new();
        for cell in 0..8 {
            let view = image::imageops::crop_imm(&picture, cell % 4 * w, cell / 4 * h, w, h);
            let view = view.to_image();
            let filled = view.pixels().filter(|p| p[3] > 128).count();
            let share = filled as f32 / (w * h) as f32;
            assert!((0.06..0.8).contains(&share), "{twig} {cell}: {share}");
            assert!(seen.insert(view.into_raw()), "{twig}: cell {cell} repeats");
        }
    }

    let presets = &harness.app.nature.presets;
    let oak = presets
        .iter()
        .position(|p| p.name == "Natural Oak")
        .unwrap();
    harness.dispatch(Message::NatureGen(Nature::ApplyPreset(oak)));
    // The preset's materials arrive as Your Material nodes; the one that feeds the leaves gets the new file.
    let graph = &harness.app.nature.graph;
    let picture = |node: &crate::uikit::nature::graph::NatureNode| {
        node.strings
            .first()
            .is_some_and(|file| crate::uikit::nature::sprigs::is_twig_atlas(file))
    };
    let own = graph.nodes.iter().find(|n| picture(n)).unwrap().id;
    harness.dispatch(Message::NatureGen(Nature::SetString(own, 0, file.clone())));
    let nature = &harness.app.nature;
    let model = nature.graph.build(nature.quality).unwrap();
    let leaves = model.parts.iter().find(|p| p.name == "leaves").unwrap();
    assert!(
        matches!(&leaves.material, crate::uikit::nature::mesh::MaterialSpec::Project(path, (4, 2)) if *path == file),
        "{:?}",
        leaves.material
    );
    // Each card shows one cell of the picture, not the whole sheet.
    let widest = leaves
        .indices
        .as_chunks::<3>()
        .0
        .iter()
        .map(|t| {
            let u = [0, 1, 2].map(|k| leaves.uvs[t[k] as usize][0]);
            u.iter().fold(f32::MIN, |a, b| a.max(*b)) - u.iter().fold(f32::MAX, |a, b| a.min(*b))
        })
        .fold(0.0, f32::max);
    assert!(widest <= 0.26, "{widest}");
    std::fs::remove_dir_all(root).ok();
}

/// The light a brown or green ground sends up is a control of the Sky, and it reaches the picture.
#[test]
fn the_ground_lights_what_faces_down() {
    let Some(mut harness) = engine_harness() else {
        return;
    };
    let cube = create_prefab_labelled(&mut harness, "Cube");
    create_prefab_labelled(&mut harness, "Sky");
    let set = |harness: &mut Harness, name: &str, value: doppio_engine::FieldValue| {
        let app = &harness.app;
        let component = app.components.iter().position(|c| c.info.name == "Skybox");
        let component = component.expect("the Sky is selected");
        let id = app.components[component].info.type_id;
        let kind = app.component_types.iter().find(|t| t.id == id).unwrap();
        let field = kind.fields.iter().position(|f| f.name == name);
        let field = field.expect("the Sky has the control");
        harness.dispatch(Message::SetComponentField {
            component,
            field,
            value,
        });
    };
    set(
        &mut harness,
        "Ground Color",
        doppio_engine::FieldValue::Vec3([0.9, 0.1, 0.1]),
    );
    let at = harness.app.entities.iter().find(|e| e.id == cube);
    let at = at.unwrap().position;
    // From below: the face that looks at the ground fills the middle of the picture.
    harness.dispatch(Message::SetCamera(doppio_engine::Camera {
        focus: at,
        distance: 2.5,
        pitch: -1.2,
        ..doppio_engine::Camera::default()
    }));
    let red_over_blue = |harness: &mut Harness| {
        let engine = harness.app.engine.as_mut().unwrap();
        let pixels = (0..8).fold(Vec::new(), |_, _| {
            render_entity_view_sized(engine, 160, 160)
        });
        let middle = (60..100).flat_map(|y| (60..100).map(move |x| (y * 160 + x) * 4));
        let sum = |c: usize| {
            middle
                .clone()
                .map(|o| f32::from(pixels[o + c]))
                .sum::<f32>()
        };
        sum(0) / sum(2).max(1.0)
    };
    let without = red_over_blue(&mut harness);
    set(
        &mut harness,
        "Ground Bounce",
        doppio_engine::FieldValue::F32(1.0),
    );
    let with = red_over_blue(&mut harness);
    assert!(with > without * 1.5, "{without} {with}");
}

/// With a depth, what stands up in a layer's relief hides what lies behind it: seen from the side, white tops cover part of
/// the black pits between them. Seen flat, tops and pits keep their share.
#[test]
fn deep_ground_hides_its_pits_from_the_side() {
    use crate::uikit::panels::{terrain_generator, terrain_paint, terrain_paint::Edit as Paint};
    let Some(mut harness) = engine_harness() else {
        return;
    };
    let root = test_temp_root("deep-ground");
    std::fs::create_dir_all(&root).unwrap();
    harness.app.project_recent_file = root.join("recent.txt");
    harness.dispatch(Message::Project(project_manager::Edit::CreateAt {
        name: "Deep".to_owned(),
        location: root.display().to_string(),
        template: "3D".to_owned(),
    }));
    harness.dispatch(Message::TerrainGen(terrain_generator::Edit::Place));
    harness.dispatch(Message::ShowTerrainPaint);
    harness.dispatch(Message::TerrainPaint(Paint::EnableLayers(true)));
    let assets = harness.app.asset_root_dir().unwrap();
    let top = |x: u32, y: u32| (x / 32 + y / 32).is_multiple_of(2);
    image::RgbaImage::from_fn(256, 256, |x, y| {
        let level = if top(x, y) { 230 } else { 0 };
        image::Rgba([level, level, level, 255])
    })
    .save(assets.join("tops.png"))
    .unwrap();
    image::RgbaImage::from_fn(256, 256, |x, y| {
        image::Rgba([128, 128, 255, if top(x, y) { 250 } else { 0 }])
    })
    .save(assets.join("tops_n.png"))
    .unwrap();
    let engine = harness.app.engine.as_ref().unwrap();
    let paths = ["tops.png", "tops_n.png"].map(|file| engine.asset_project_path(file).unwrap());
    let depth = |harness: &mut Harness, metres: f32| {
        for index in 0..4 {
            harness.dispatch(Message::TerrainPaint(Paint::SelectLayer(index)));
            harness.dispatch(Message::TerrainPaint(Paint::LayerNumber(
                terrain_paint::LayerNumber::Depth,
                metres,
            )));
            assert_eq!(harness.app.terrain_paint.palette[index].depth_m, metres);
        }
    };
    for index in 0..4 {
        harness.dispatch(Message::TerrainPaint(Paint::SelectLayer(index)));
        harness.dispatch(Message::TerrainPaint(Paint::LayerAlbedo(paths[0].clone())));
        harness.dispatch(Message::TerrainPaint(Paint::LayerNormal(paths[1].clone())));
        harness.dispatch(Message::TerrainPaint(Paint::LayerNumber(
            terrain_paint::LayerNumber::Tile,
            1.0,
        )));
    }
    let terrain = harness.app.terrain_paint.entity.unwrap();
    // A high sun: pits are black because of their colour, not of a shadow.
    create_prefab_labelled(&mut harness, "Directional Light");
    harness.dispatch(Message::Inspector(panels::inspector::Edit::TransformText {
        kind: 1,
        axis: 0,
        value: "-80".to_owned(),
    }));
    let engine = harness.app.engine.as_mut().unwrap();
    let mut settings = engine.viewport_settings().unwrap();
    settings.show_grid = false;
    engine.set_viewport_settings(settings).unwrap();
    let half = engine.terrain(terrain).unwrap().size.map(|size| size * 0.5);
    // The most level spot away from the border.
    let height = |x: f32, z: f32| engine.terrain_height(terrain, x, z).unwrap();
    let steepness = |[x, z]: [f32; 2]| {
        let around = [(3.0, 0.0), (-3.0, 0.0), (0.0, 3.0), (0.0, -3.0)];
        let steps = around.map(|(dx, dz)| (height(x + dx, z + dz) - height(x, z)).abs());
        steps.into_iter().fold(0.0, f32::max)
    };
    let spots = (2..19).flat_map(|i| (2..19).map(move |j| [i, j].map(|k| k as f32 * 0.1)));
    let [x, z] = spots
        .map(|[u, v]| [u * half[0], v * half[1]])
        .min_by(|a, b| steepness(*a).total_cmp(&steepness(*b)))
        .unwrap();
    let focus = [x - half[0], height(x, z), z - half[1]];
    // The share of the middle of the picture that is pit.
    let pits = |harness: &mut Harness, name: &str, pitch: f32| {
        harness.dispatch(Message::SetCamera(doppio_engine::Camera {
            focus,
            distance: 3.0,
            pitch,
            ..doppio_engine::Camera::default()
        }));
        let engine = harness.app.engine.as_mut().unwrap();
        let pixels = (0..8).fold(Vec::new(), |_, _| {
            render_entity_view_sized(engine, 320, 200)
        });
        if let Ok(out) = std::env::var("DEEP_OUT") {
            let file = format!("{out}/{name}.png");
            image::save_buffer(file, &pixels, 320, 200, image::ColorType::Rgba8).unwrap();
        }
        let middle = (70..130).flat_map(|y| (100..220).map(move |x| (y * 320 + x) * 4));
        let dark = middle.clone().filter(|o| pixels[o + 1] < 40).count();
        dark as f32 / middle.count() as f32
    };
    let flat = pits(&mut harness, "flat_side", 0.45);
    let flat_above = pits(&mut harness, "flat_above", 1.4);
    depth(&mut harness, 0.08);
    let deep = pits(&mut harness, "deep_side", 0.45);
    let deep_above = pits(&mut harness, "deep_above", 1.4);
    assert!(deep < flat * 0.75, "from the side: {flat} {deep}");
    assert!(
        deep_above > flat_above * 0.8,
        "from above: {flat_above} {deep_above}"
    );
    depth(&mut harness, 0.0);
    let again = pits(&mut harness, "flat_again", 0.45);
    assert!((again - flat).abs() < 0.02, "{flat} {again}");
    std::fs::remove_dir_all(root).ok();
}

/// Trees modelled in the Nature Generator and planted with Terrain Vegetation shade the sky below them, as much as the Sky's
/// Canopy Shade says; without trees the same control changes nothing.
#[test]
fn planted_trees_shade_the_sky_below_them() {
    use crate::uikit::panels::nature_generator::Edit as Nature;
    use crate::uikit::panels::terrain_generator;
    use crate::uikit::panels::terrain_vegetation::{Edit, SpeciesNumber};
    let Some(mut harness) = engine_harness() else {
        return;
    };
    let root = test_temp_root("canopy");
    std::fs::create_dir_all(&root).unwrap();
    harness.app.project_recent_file = root.join("recent.txt");
    harness.dispatch(Message::Project(project_manager::Edit::CreateAt {
        name: "Canopy".to_owned(),
        location: root.display().to_string(),
        template: "3D".to_owned(),
    }));
    harness.dispatch(Message::TerrainGen(terrain_generator::Edit::Place));
    let presets = &harness.app.nature.presets;
    let tree = presets.iter().position(|p| p.name == "Young Tree").unwrap();
    harness.dispatch(Message::NatureGen(Nature::ApplyPreset(tree)));
    harness.dispatch(Message::NatureGen(Nature::Export));
    let assets = harness.app.assets.iter();
    let recipe = assets
        .map(|asset| asset.relative_path.clone())
        .find(|path| path.ends_with("young_tree.generator.nature"))
        .expect("the recipe is in Assets");
    harness.dispatch(Message::ShowTerrainVegetation);
    for edit in [
        Edit::Enable(true),
        Edit::AddSpecies,
        Edit::RecipeVariants(1),
        Edit::Recipe(recipe),
        Edit::Number(SpeciesNumber::Density, 900.0),
        Edit::Number(SpeciesNumber::Radius, 1.0),
        Edit::Number(SpeciesNumber::MinScale, 1.5),
        Edit::Number(SpeciesNumber::MaxScale, 1.5),
    ] {
        harness.dispatch(Message::TerrainVegetation(edit));
    }
    paint_species_everywhere(&mut harness);
    let terrain = harness.app.terrain_vegetation.entity.unwrap();
    let engine = harness.app.engine.as_ref().unwrap();
    let half = engine.terrain(terrain).unwrap().size.map(|size| size * 0.5);
    let ground = engine.terrain_height(terrain, half[0], half[1]).unwrap();
    create_prefab_labelled(&mut harness, "Sky");
    let shade = |harness: &mut Harness, amount: f32| {
        let app = &harness.app;
        let component = app.components.iter().position(|c| c.info.name == "Skybox");
        let component = component.expect("the Sky is selected");
        let id = app.components[component].info.type_id;
        let kind = app.component_types.iter().find(|t| t.id == id).unwrap();
        let field = kind.fields.iter().position(|f| f.name == "Canopy Shade");
        harness.dispatch(Message::SetComponentField {
            component,
            field: field.expect("the Sky has the control"),
            value: doppio_engine::FieldValue::F32(amount),
        });
    };
    // A look down at the ground between the trunks.
    harness.dispatch(Message::SetCamera(doppio_engine::Camera {
        focus: [0.0, ground, 0.0],
        distance: 1.5,
        pitch: 1.2,
        ..doppio_engine::Camera::default()
    }));
    let light = |harness: &mut Harness| {
        let engine = harness.app.engine.as_mut().unwrap();
        let pixels = (0..10).fold(Vec::new(), |_, _| {
            render_entity_view_sized(engine, 160, 160)
        });
        let green = pixels.iter().skip(1).step_by(4);
        green.map(|v| f32::from(*v)).sum::<f32>() / (160.0 * 160.0)
    };
    let open = light(&mut harness);
    shade(&mut harness, 1.0);
    let shaded = light(&mut harness);
    assert!(shaded < open * 0.8, "with trees: {open} {shaded}");
    harness.dispatch(Message::TerrainVegetation(Edit::Visible(false)));
    let bare = light(&mut harness);
    shade(&mut harness, 0.0);
    let bare_open = light(&mut harness);
    assert!(
        (bare - bare_open).abs() < 1.0,
        "without: {bare} {bare_open}"
    );
    std::fs::remove_dir_all(root).ok();
}

/// The grading reaches the picture of the editor, undoes in one step and comes back with the scene.
#[test]
fn the_color_grading_panel_changes_the_picture_of_the_light_room() {
    use crate::uikit::panels::grading::{presets, Amount, Edit, Tone};
    let Some(mut harness) = engine_harness() else {
        return;
    };
    let root = test_temp_root("grading");
    open_tab(&mut harness, &root);
    // Its card is further down the list than the test window shows.
    harness.dispatch(Message::Project(project_manager::Edit::ExampleBuild(
        position_of_example("light_room"),
    )));
    while harness.app.example_run.is_some() {
        harness.app.pump_example();
    }
    let project = harness.app.project.active.as_ref().unwrap().root.clone();
    let floor = |harness: &mut Harness| patch(&look_at_the_coloured_room(harness, false), 250, 330);
    let plain = floor(&mut harness);

    harness.dispatch(Message::ShowGrading);
    harness.click(id::GRADING_ADD);
    let grade = |harness: &mut Harness, edit| harness.dispatch(Message::Grading(edit));
    let near = |a: [f32; 3], b: [f32; 3]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 2.0);
    let added = floor(&mut harness);
    assert!(near(added, plain), "neutral: {plain:?} {added:?}");

    let mono = presets()
        .iter()
        .position(|p| p.name == "Black and white")
        .unwrap();
    let before = harness.app.grading.settings.clone();
    grade(&mut harness, Edit::Preset(mono));
    assert_ne!(harness.app.grading.settings, before);
    harness.dispatch(Message::Undo);
    assert_eq!(harness.app.grading.settings, before, "one step back");
    grade(&mut harness, Edit::Preset(mono));
    let wall = patch(&look_at_the_coloured_room(&mut harness, true), 235, 30);
    assert!((wall[0] - wall[1]).abs() < 2.0, "no colour left: {wall:?}");
    grade(&mut harness, Edit::Preset(0));

    grade(&mut harness, Edit::Amount(Amount::Exposure, 1.6));
    for tone in Tone::ALL {
        grade(&mut harness, Edit::Tone(tone, 2, 0.5));
    }
    let graded = floor(&mut harness);
    assert!(graded[0] > plain[0] + 10.0, "{plain:?} {graded:?}");
    assert!(graded[2] / graded[0] < plain[2] / plain[0] - 0.1);

    // A table that swaps every colour for its opposite.
    let mut cube = "LUT_3D_SIZE 2\n".to_owned();
    for i in 0..8 {
        cube += &format!("{} {} {}\n", 1 - (i & 1), 1 - ((i >> 1) & 1), 1 - (i >> 2));
    }
    std::fs::write(project.join("Assets/Raw/negative.cube"), cube).unwrap();
    harness.app.refresh_assets();
    assert_eq!(harness.app.grading_luts(), ["negative.cube"]);
    grade(&mut harness, Edit::Lut("negative.cube".to_owned()));
    let negative = floor(&mut harness);
    for (a, b) in negative.iter().zip(graded) {
        assert!((a - (255.0 - b)).abs() < 3.0, "{negative:?} {graded:?}");
    }

    harness.dispatch(Message::SaveScene);
    let saved = harness.app.grading.settings.clone();
    harness.dispatch(Message::Project(project_manager::Edit::OpenPath(
        project.display().to_string(),
    )));
    assert_eq!(harness.app.grading.settings, saved);
    assert!(near(floor(&mut harness), negative));
    std::fs::remove_dir_all(root).ok();
}

#[test]
fn every_grading_preset_is_recognised_and_keeps_the_scene() {
    use crate::uikit::panels::grading::{current_preset, presets, Amount, Settings};
    let mut scene = Settings::default();
    scene.amounts[Amount::Exposure as usize] = 2.0;
    scene.lut = "look.cube".to_owned();
    for preset in presets() {
        let look = preset.settings.clone().keep_scene_of(&scene);
        assert_eq!(current_preset(&look), Some(preset.name));
        assert_eq!(look.lut, "look.cube");
    }
}

#[cfg(feature = "agent")]
#[test]
fn agents_reach_every_grading_value() {
    use crate::uikit::panels::grading::{Amount, Edit, Tone};
    let edit = |field: &str, value| super::super::agent::grading_edit(field, &value);
    for amount in Amount::ALL {
        let found = edit(amount.spec().key, serde_json::json!(0.5));
        assert!(matches!(found, Ok(Edit::Amount(a, _)) if a == *amount));
    }
    assert!(matches!(
        edit("midtones_g", serde_json::json!(0.5)),
        Ok(Edit::Tone(Tone::Midtones, 1, _))
    ));
    assert!(edit("preset", serde_json::json!("film")).is_ok());
    assert!(edit("nothing", serde_json::json!(1)).is_err());
}

/// The Sun Hall: the air shows the lamp's cone and the sun's beams, and the sky stays outside.
#[test]
fn the_sun_hall_has_rays_in_the_air_and_no_sky_on_its_inner_walls() {
    use crate::uikit::panels::environment::{Amount, Edit, Flag};
    let Some(mut harness) = engine_harness() else {
        return;
    };
    let root = test_temp_root("sun-hall");
    open_tab(&mut harness, &root);
    // Its card is further down the list than the test window shows.
    harness.dispatch(Message::Project(project_manager::Edit::ExampleBuild(
        position_of_example("sun_hall"),
    )));
    while let Some(run) = &harness.app.example_run {
        assert_eq!(run.error, None);
        harness.app.pump_example();
    }
    let project = harness.app.project.active.as_ref().unwrap().root.clone();
    harness.dispatch(Message::Project(project_manager::Edit::OpenPath(
        project.display().to_string(),
    )));
    harness.dispatch(Message::Performance(
        crate::uikit::panels::performance::Edit::Grid(false),
    ));
    let look = |harness: &mut Harness, camera: &str| {
        select_named(harness, camera);
        harness.dispatch(Message::ViewFromSelection);
        let engine = harness.app.engine.as_mut().unwrap();
        (0..40).fold(Vec::new(), |_, _| {
            render_entity_view_sized(engine, 640, 360)
        })
    };
    let air = |harness: &mut Harness, edit| harness.dispatch(Message::Environment(edit));

    // The end wall behind the lamp's cone (over the metal ball), and beside it.
    let along = "Camera · Along the Hall";
    let cone = |image: &[u8]| patch(image, 285, 158)[2] - patch(image, 325, 150)[2];
    let rays = look(&mut harness, along);
    air(&mut harness, Edit::Amount(Amount::FogLight, 0.0));
    let still = look(&mut harness, along);
    assert!(
        cone(&rays) > cone(&still) + 10.0,
        "{} {}",
        cone(&rays),
        cone(&still)
    );
    air(&mut harness, Edit::Amount(Amount::FogLight, 2.0));

    // The floor in the dark end mirrors the dark wall over it, not the sunlit one its probe was captured beside.
    use crate::uikit::panels::photon;
    let reflections = |harness: &mut Harness, on| {
        harness.dispatch(Message::Photon(photon::Edit::Flag(
            photon::Flag::Reflections,
            on,
        )));
    };
    air(&mut harness, Edit::Flag(Flag::FogEnabled, false));
    let floor = |image: &[u8]| patch(image, 624, 300)[1];
    let traced = look(&mut harness, "Camera · From the Dark End");
    reflections(&mut harness, false);
    let probed = look(&mut harness, "Camera · From the Dark End");
    reflections(&mut harness, true);
    assert!(
        floor(&probed) > floor(&traced) + 30.0,
        "{} {}",
        floor(&probed),
        floor(&traced)
    );

    // The sun comes in through windows narrower than Photon's voxels can keep open, and bounces off what it falls on.
    let bounced = patch(&look(&mut harness, along), 110, 150)[1];
    assert!(
        bounced > 13.5,
        "the sun is missing from the bounce: {bounced}"
    );

    // The wall beside the camera is lit by what bounces alone: no patch of sky with an edge.
    let wall = look(&mut harness, "Camera · From the Dark End");
    let at = |x: usize, y: usize| i32::from(wall[(y * 640 + x) * 4 + 2]);
    for y in 60..330 {
        for x in 70..225 {
            let step = (at(x, y) - at(x + 1, y))
                .abs()
                .max((at(x, y) - at(x, y + 1)).abs());
            assert!(step <= 3, "a step of {step} at {x} {y}");
        }
    }
    std::fs::remove_dir_all(root).ok();
}

#[cfg(feature = "agent")]
#[test]
fn agents_reach_the_painting_of_vegetation() {
    use crate::uikit::panels::terrain_vegetation::Edit;
    use doppio_engine::VegTool;
    let brush =
        |field: &str, value| super::super::agent::terrain_vegetation_brush_edit(field, &value);
    for (name, tool) in [
        ("cover", VegTool::Cover),
        ("paint area", VegTool::Cover),
        ("uncover", VegTool::Uncover),
        ("paint", VegTool::Paint),
        ("thin", VegTool::Thin),
    ] {
        assert_eq!(
            brush("tool", serde_json::json!(name)),
            Ok(Edit::Tool(tool)),
            "{name}"
        );
    }
    assert_eq!(
        brush("also", serde_json::json!({"species": 2, "on": true})),
        Ok(Edit::Also(2, true))
    );
    assert_eq!(
        brush("also", serde_json::json!({"species": 2, "on": false})),
        Ok(Edit::Also(2, false))
    );
    assert!(brush("also", serde_json::json!(true)).is_err());
}
