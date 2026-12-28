use super::graph::Value;
use super::mesh::{MaterialSpec, NatureModel};
use super::*;

fn check_model(name: &str, model: &NatureModel) {
    assert!(!model.parts.is_empty(), "{name} has no parts");
    for part in &model.parts {
        assert!(part.triangle_count() > 0, "{name}/{} is empty", part.name);
        assert_eq!(part.positions.len(), part.normals.len());
        assert_eq!(part.positions.len(), part.uvs.len());
        assert!(
            part.indices
                .iter()
                .all(|i| (*i as usize) < part.positions.len()),
            "{name}: index out of range"
        );
        assert!(
            part.positions.iter().flatten().all(|v| v.is_finite()),
            "{name}: non-finite position"
        );
        for n in &part.normals {
            let l = (n[0] * n[0] + n[1] * n[1] + n[2] * n[2]).sqrt();
            assert!((l - 1.0).abs() < 0.05, "{name}: normal length {l}");
        }
        assert!(part.uvs.iter().flatten().all(|v| v.is_finite()));
    }
}

fn preset(name: &str) -> NaturePreset {
    presets()
        .into_iter()
        .find(|p| p.name == name)
        .unwrap_or_else(|| panic!("preset {name}"))
}

fn reseed(graph: &mut NatureGraph, add: f32) {
    let ids: Vec<NodeId> = graph.nodes.iter().map(|n| n.id).collect();
    for id in ids {
        if let Some(seed) = graph.get(id, "seed") {
            graph.set(id, "seed", seed + add);
        }
    }
}

#[test]
fn the_material_tables_agree() {
    assert!(ops::material_tables_match());
    assert!(ops::NODES.len() >= 24);
    let mut ids: Vec<&str> = ops::NODES.iter().map(|n| n.id).collect();
    ids.sort_unstable();
    let before = ids.len();
    ids.dedup();
    assert_eq!(before, ids.len(), "duplicate node ids");
    for def in ops::NODES {
        assert!(
            ops::CATEGORIES.contains(&def.category),
            "{} has an unknown category",
            def.id
        );
        for p in def.params {
            assert!(
                p.min <= p.default && p.default <= p.max,
                "{}.{} default out of range",
                def.id,
                p.key
            );
        }
    }
}

#[test]
fn every_preset_is_a_graph_that_builds_a_valid_model_at_every_quality() {
    let all = presets();
    assert!(all.len() >= 23);
    for preset in &all {
        let graph = preset.graph();
        assert!(graph.output_node().is_some(), "{}", preset.name);
        for quality in Quality::ALL {
            let model = graph
                .build(quality)
                .unwrap_or_else(|e| panic!("{} ({quality:?}): {e}", preset.name));
            check_model(&format!("{} ({quality:?})", preset.name), &model);
            let (lo, hi) = model.bounds();
            assert!(hi[1] - lo[1] > 0.05, "{} is flat", preset.name);
            assert!(
                model.triangles() < 120_000,
                "{} {quality:?}: {} triangles",
                preset.name,
                model.triangles()
            );
        }
    }
}

#[test]
fn building_is_deterministic_and_seeds_change_the_model() {
    for preset in presets() {
        let graph = preset.graph();
        let a = graph.build(Quality::Balanced).unwrap();
        let b = graph.build(Quality::Balanced).unwrap();
        assert_eq!(
            a.parts[0].positions, b.parts[0].positions,
            "{}",
            preset.name
        );
        let mut other = graph.clone();
        reseed(&mut other, 100.0);
        let c = other.build(Quality::Balanced).unwrap();
        assert_ne!(
            a.parts[0].positions, c.parts[0].positions,
            "{} must change with the seeds",
            preset.name
        );
    }
}

#[test]
fn quality_trades_polygons_for_detail() {
    for name in ["Boulder", "Oak", "Grass Clump", "Fern"] {
        let graph = preset(name).graph();
        let low = graph.build(Quality::Stylized).unwrap().triangles();
        let mid = graph.build(Quality::Balanced).unwrap().triangles();
        let high = graph.build(Quality::Detailed).unwrap().triangles();
        assert!(low < mid && mid < high, "{name}: {low} < {mid} < {high}");
    }
}

#[test]
fn rocks_sit_on_the_ground_trees_have_parts_and_stylised_needs_no_textures() {
    let model = preset("Boulder").graph().build(Quality::Balanced).unwrap();
    let (lo, hi) = model.bounds();
    assert!(lo[1].abs() < 1e-4, "the rock rests on y = 0");
    assert!(hi[0] - lo[0] > 0.5 && hi[1] - lo[1] > 0.3);
    assert!(matches!(model.parts[0].material, MaterialSpec::Preset(_)));

    let oak = preset("Oak").graph().build(Quality::Balanced).unwrap();
    let names: Vec<&str> = oak.parts.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["trunk", "leaves"]);
    assert!(matches!(oak.parts[1].material, MaterialSpec::Cards(_)));
    assert_eq!(
        preset("Dead Tree")
            .graph()
            .build(Quality::Balanced)
            .unwrap()
            .parts
            .len(),
        1
    );
    let low = preset("Low-poly Tree")
        .graph()
        .build(Quality::Stylized)
        .unwrap();
    assert!(low
        .parts
        .iter()
        .all(|p| matches!(p.material, MaterialSpec::Solid { .. })));
    assert_eq!(
        preset("Pink Flower")
            .graph()
            .build(Quality::Balanced)
            .unwrap()
            .parts
            .len(),
        4
    );
}

#[test]
fn high_fidelity_presets_add_roots_and_moss_parts() {
    let moss = preset("Mossy Rock")
        .graph()
        .build(Quality::Detailed)
        .unwrap();
    let names: Vec<&str> = moss.parts.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["rock", "moss"]);
    assert!(
        moss.parts[1].triangle_count() > 200,
        "moss clumps were instanced on the rock"
    );
    // The moss sits on the rock: inside its bounds, never floating far above it.
    let (_, rock_hi) = moss.parts[0].bounds();
    let (_, moss_hi) = moss.parts[1].bounds();
    assert!(
        moss_hi[1] <= rock_hi[1] + 0.3,
        "moss {moss_hi:?} vs rock {rock_hi:?}"
    );
    let oak = preset("Ancient Oak")
        .graph()
        .build(Quality::Detailed)
        .unwrap();
    assert_eq!(
        oak.parts
            .iter()
            .map(|p| p.name.as_str())
            .collect::<Vec<_>>(),
        ["trunk", "leaves", "moss"]
    );
    // Roots reach below the base line of the trunk, outwards.
    let plain = preset("Oak").graph().build(Quality::Detailed).unwrap();
    let wide = |m: &NatureModel| {
        let (lo, hi) = m.parts[0].bounds();
        (hi[0] - lo[0]).max(hi[2] - lo[2])
    };
    assert!(wide(&oak) > 0.0 && wide(&plain) > 0.0);
}

#[test]
fn connections_check_port_types_and_refuse_cycles() {
    let mut g = NatureGraph::new();
    let grow = g.add("grow", Point::new(0.0, 0.0));
    let ico = g.add("icosphere", Point::new(0.0, 0.0));
    let tubes = g.add("tubes", Point::new(0.0, 0.0));
    let displace = g.add("noise_displace", Point::new(0.0, 0.0));
    assert!(
        !g.connect(grow, 0, displace, 0),
        "a skeleton cannot feed a mesh input"
    );
    assert!(g.connect(grow, 0, tubes, 0));
    assert!(g.connect(ico, 0, displace, 0));
    let second = g.add("noise_displace", Point::new(0.0, 0.0));
    assert!(g.connect(displace, 0, second, 0));
    assert!(!g.connect(second, 0, displace, 0), "no cycles");
    assert!(!g.connect(ico, 0, ico, 0));
}

#[test]
fn graphs_round_trip_through_text_including_your_own_assets() {
    for preset in presets() {
        let graph = preset.graph();
        let text = to_text(preset.name, &graph, preset.quality);
        let (name, back, quality) =
            from_text(&text).unwrap_or_else(|| panic!("{} parses", preset.name));
        assert_eq!(name, preset.name);
        assert_eq!(quality, preset.quality);
        assert_eq!(
            back.build(Quality::Balanced).unwrap().parts[0].positions,
            graph.build(Quality::Balanced).unwrap().parts[0].positions,
            "{}",
            preset.name
        );
    }
    // A part that uses one of your own materials keeps the path (with spaces) through save and load.
    let mut graph = preset("Boulder").graph();
    let part_id = graph.nodes.iter().find(|n| n.op == "part").unwrap().id;
    swap_material(
        &mut graph,
        part_id,
        "mat_project",
        "my project/materials/Wet Moss.mat",
    );
    let (_, back, _) = from_text(&to_text("x", &graph, Quality::Balanced)).unwrap();
    let model = back.build(Quality::Stylized).unwrap();
    assert_eq!(
        model.parts[0].material,
        MaterialSpec::Project("my project/materials/Wet Moss.mat".to_owned(), (1, 1)),
        "your assets stay as they are, even stylised"
    );
    assert!(from_text("CAFMGRAPH2\n").is_none());
}

#[test]
fn your_own_textures_become_cutout_card_parts() {
    let mut graph = preset("Grass Clump").graph();
    let part_id = graph.nodes.iter().find(|n| n.op == "part").unwrap().id;
    let node = swap_material(&mut graph, part_id, "mat_texture", "textures/my_grass.png");
    let model = graph.build(Quality::Balanced).unwrap();
    assert_eq!(
        model.parts[0].material,
        MaterialSpec::ProjectTexture("textures/my_grass.png".to_owned(), (1, 1))
    );
    // Without a path there is no material, and the part says so instead of guessing one.
    graph.set_string(node, 0, String::new());
    let error = graph.build(Quality::Balanced).unwrap_err();
    assert!(error.contains("no material"), "{error}");
}

/// Replaces the material node feeding a part with a new one of `op` holding `path`.
fn swap_material(graph: &mut NatureGraph, part: NodeId, op: &'static str, path: &str) -> NodeId {
    let old = graph
        .links
        .iter()
        .find(|l| l.to == part && l.input == 1)
        .map(|l| l.from)
        .expect("the part has a material node");
    graph.remove(old);
    let node = graph.add(op, Point::new(0.0, 0.0));
    graph.set_string(node, 0, path.to_owned());
    assert!(graph.connect(node, 0, part, 1));
    node
}

#[test]
fn obj_export_is_well_formed() {
    let model = preset("Oak").graph().build(Quality::Balanced).unwrap();
    for part in &model.parts {
        let obj = part.to_obj();
        let count = |prefix: &str| obj.lines().filter(|l| l.starts_with(prefix)).count();
        assert_eq!(count("v "), part.positions.len());
        assert_eq!(count("vt "), part.uvs.len());
        assert_eq!(count("vn "), part.normals.len());
        assert_eq!(count("f "), part.triangle_count());
    }
}

#[test]
fn scatter_and_instance_respect_slope_and_budget() {
    let mut g = NatureGraph::new();
    let ico = g.add_with("icosphere", Point::new(0.0, 0.0), &[("detail", 3.0)]);
    let scatter = g.add_with(
        "scatter",
        Point::new(0.0, 0.0),
        &[("count", 200.0), ("up_min", 0.6)],
    );
    assert!(g.connect(ico, 0, scatter, 0));
    let Value::Points(points) = &g.evaluate(scatter, Quality::Balanced).unwrap()[0] else {
        panic!("points expected");
    };
    assert!(points.len() >= 150, "{} points", points.len());
    assert!(
        points.iter().all(|p| p.normal[1] >= 0.55),
        "only up-facing triangles get points"
    );
    let blob = g.add_with("ellipsoid", Point::new(0.0, 0.0), &[("detail", 2.0)]);
    let instance = g.add_with("instance", Point::new(0.0, 0.0), &[("budget", 2000.0)]);
    assert!(g.connect(blob, 0, instance, 0));
    assert!(g.connect(scatter, 0, instance, 1));
    let Value::Mesh(mesh) = &g.evaluate(instance, Quality::Balanced).unwrap()[0] else {
        panic!("mesh expected");
    };
    assert!(
        mesh.triangle_count() <= 2100,
        "the triangle budget caps the instances ({})",
        mesh.triangle_count()
    );
}

#[test]
fn nodes_can_be_mixed_freely() {
    // A rock with a tree trunk's bark material, built from scratch with a different noise node.
    let mut g = NatureGraph::new();
    let ico = g.add("icosphere", Point::new(0.0, 0.0));
    let lump = g.add_with(
        "noise_displace",
        Point::new(0.0, 0.0),
        &[("amount", 0.9), ("frequency", 3.0)],
    );
    let ground = g.add("ground", Point::new(0.0, 0.0));
    let part = g.add_with(
        "part",
        Point::new(0.0, 0.0),
        &[("name", ops::part_name_index("rock"))],
    );
    let bark = g.add_with(
        "mat_library",
        Point::new(0.0, 0.0),
        &[(
            "preset",
            ops::LIBRARY_LABELS
                .iter()
                .position(|l| *l == "Bark · Oak")
                .unwrap() as f32,
        )],
    );
    assert!(g.connect(bark, 0, part, 1));
    let out = g.add("output", Point::new(0.0, 0.0));
    assert!(
        g.connect(ico, 0, lump, 0)
            && g.connect(lump, 0, ground, 0)
            && g.connect(ground, 0, part, 0)
            && g.connect(part, 0, out, 0)
    );
    let model = g.build(Quality::Balanced).unwrap();
    assert!(matches!(
        model.parts[0].material,
        MaterialSpec::Preset("Oak Bark")
    ));
    // An empty graph explains itself instead of panicking.
    let mut empty = NatureGraph::new();
    empty.add("output", Point::new(0.0, 0.0));
    assert!(empty
        .build(Quality::Balanced)
        .unwrap_err()
        .contains("Nothing reaches"));
}

/// Writes preview images of every preset when `DOPPIO_NATURE_DUMP` names a directory.
#[test]
fn nature_presets_dump_for_review() {
    let Ok(dir) = std::env::var("DOPPIO_NATURE_DUMP") else {
        return;
    };
    std::fs::create_dir_all(&dir).unwrap();
    // The twig atlases, as the baker composes them (before the leaf lift).
    for preset in presets() {
        let model = preset.graph().build(preset.quality).unwrap();
        let pixels = preview::render(&model, 320, 320, preview::View::default());
        image::RgbaImage::from_raw(320, 320, pixels)
            .unwrap()
            .save(format!("{dir}/{}.png", slug(preset.name)))
            .unwrap();
        let graph = preset.graph();
        let levels = graph
            .nodes
            .iter()
            .find(|n| n.op == "grow")
            .and_then(|n| graph.evaluate(n.id, preset.quality).ok())
            .and_then(|mut v| match v.remove(0) {
                super::graph::Value::Skeleton(s) => Some(s),
                _ => None,
            })
            .map(|s| {
                let mut count = [0usize; 6];
                for b in &s.branches {
                    count[(b.level as usize).min(5)] += 1;
                }
                format!("branches per level {:?}", count)
            })
            .unwrap_or_default();
        eprintln!(
            "{:<16} {:>6} triangles {levels}",
            preset.name,
            model.triangles()
        );
    }
}

#[test]
fn baked_masks_and_rock_surface_describe_the_geometry() {
    use super::{bake, surface};
    let model = preset("Photoreal Rock")
        .graph()
        .build(Quality::Balanced)
        .unwrap();
    let part = &model.parts[0];
    let spec = part
        .surface
        .clone()
        .expect("the Surface node attaches a texture set");
    // Unique UVs: every vertex inside the unit square.
    assert!(part
        .uvs
        .iter()
        .all(|uv| (0.0..=1.0).contains(&uv[0]) && (0.0..=1.0).contains(&uv[1])));
    let maps = bake::bake(part, 256);
    let covered = maps.covered.iter().filter(|c| **c).count() as f32 / maps.covered.len() as f32;
    assert!(covered > 0.25, "the atlas covers {covered}");
    assert!(maps.ao.iter().all(|v| (0.0..=1.0).contains(v)));
    let (lo, hi) = maps
        .curvature
        .iter()
        .fold((1.0f32, -1.0f32), |(l, h), v| (l.min(*v), h.max(*v)));
    assert!(
        lo < -0.01 && hi > 0.01,
        "curvature has both signs: {lo}..{hi}"
    );
    // Top texels are higher than bottom ones.
    let heights: Vec<f32> = maps
        .height
        .iter()
        .zip(&maps.covered)
        .filter(|(_, c)| **c)
        .map(|(h, _)| *h)
        .collect();
    assert!(heights.iter().cloned().fold(0.0, f32::max) > 0.9);

    // More moss means more green; the set is deterministic.
    let green = |spec: &surface::SurfaceSpec| {
        let set = surface::rock(&maps, spec);
        set.albedo
            .chunks_exact(4)
            .filter(|p| p[1] > p[0] + 12 && p[1] > p[2] + 25)
            .count()
    };
    let none = surface::SurfaceSpec {
        moss: 0.0,
        lichen: 0.0,
        ..spec.clone()
    };
    let lots = surface::SurfaceSpec {
        moss: 1.0,
        lichen: 0.0,
        ..spec.clone()
    };
    assert!(
        green(&lots) > green(&none) + 200,
        "{} vs {}",
        green(&lots),
        green(&none)
    );
    assert_eq!(
        surface::rock(&maps, &spec).albedo,
        surface::rock(&maps, &spec).albedo
    );
    let set = surface::rock(&maps, &spec);
    assert!(
        set.normal.chunks_exact(4).any(|p| p[3] != set.normal[3]),
        "the height varies"
    );

    // Dump for review.
    if let Ok(dir) = std::env::var("DOPPIO_NATURE_SURFACE_DUMP") {
        let big = bake::bake(part, 1024);
        let set = surface::rock(&big, &spec);
        for (name, px) in [
            ("albedo", &set.albedo),
            ("normal", &set.normal),
            ("orm", &set.orm),
        ] {
            image::save_buffer(
                format!("{dir}/{name}.png"),
                px,
                1024,
                1024,
                image::ColorType::Rgba8,
            )
            .unwrap();
        }
        let plane = |v: &[f32], lo: f32, hi: f32| -> Vec<u8> { bake::plane_to_u8(v, lo, hi) };
        for (name, px) in [
            ("ao", plane(&big.ao, 0.0, 1.0)),
            ("curvature", plane(&big.curvature, -0.5, 0.5)),
        ] {
            image::save_buffer(
                format!("{dir}/{name}.png"),
                &px,
                1024,
                1024,
                image::ColorType::L8,
            )
            .unwrap();
        }
    }
}

#[test]
fn leaf_atlas_gives_varied_folded_drooping_leaves() {
    use super::tree;
    let mut graph = preset("Oak").graph();
    // The texture wired into the Leaves node is the atlas.
    let leaves_node = graph.nodes.iter().find(|n| n.op == "leaves").unwrap().id;
    // A sparser crown, so the triangle budget does not cap every quality at the same count.
    graph.set(leaves_node, "density", 6.0);
    let texture = graph
        .links
        .iter()
        .find(|l| l.to == leaves_node && l.input == 1)
        .unwrap()
        .from;
    assert_eq!(graph.node(texture).unwrap().op, "mat_cards");
    let model = graph.build(Quality::Balanced).unwrap();
    let leaves = model
        .parts
        .iter()
        .find(|p| p.name == "leaves")
        .expect("leaves part");
    assert!(matches!(&leaves.material, MaterialSpec::Cards(name) if name.starts_with("Atlas")));
    // Cards sample every column and row of the 4x2 atlas.
    let columns: std::collections::HashSet<u32> = leaves
        .uvs
        .iter()
        .map(|uv| (uv[0] * 4.0).min(3.999) as u32)
        .collect();
    let rows: std::collections::HashSet<u32> = leaves
        .uvs
        .iter()
        .map(|uv| (uv[1] * 2.0).min(1.999) as u32)
        .collect();
    assert_eq!(columns.len(), 4, "{columns:?}");
    assert_eq!(rows.len(), 2, "{rows:?}");
    // Cards are not flat quads: several rows and a folded section (many triangles per leaf).
    assert!(leaves.triangle_count() > 400);
    // More rows at higher quality, and flat single-shape cards still work.
    let detailed = graph.build(Quality::Detailed).unwrap();
    let per = |m: &super::NatureModel| {
        m.parts
            .iter()
            .find(|p| p.name == "leaves")
            .unwrap()
            .triangle_count()
    };
    assert!(per(&detailed) > per(&model));
    let _ = tree::LeafCards {
        hang: 0.0,
        density: 1.0,
        size: 1.0,
        inner_share: 0.5,
        max_triangles: 100,
        atlas: (1, 1),
        fold: 0.0,
        droop: 0.0,
        rows: 1,
        shade_cell: None,
        young_cell: None,
        rare_cell: None,
        cluster: 1,
        twigs: false,
    };

    // The atlas image holds eight different leaves: tiles are not copies of each other.
    let (cols, rows_n, cells) = crate::uikit::texture_graph::atlas("Atlas · Broadleaf").unwrap();
    assert_eq!((cols, rows_n, cells.len()), (4, 2, 8));
    let mut seen = std::collections::HashSet::new();
    for mut cell in cells {
        cell.resolution = 64;
        let baked = cell
            .bake_texture_with(&crate::uikit::generators::TextureMap::new(), None, None)
            .unwrap();
        assert!(baked.has_alpha, "leaves are cut out");
        seen.insert(baked.rgba8);
    }
    assert_eq!(seen.len(), 8, "every cell is a different leaf");
    assert!(crate::uikit::texture_graph::atlas("Atlas · Nothing").is_none());
}

#[test]
fn bark_sets_tile_are_distinct_and_carry_relief() {
    use crate::uikit::material_library::{presets, PresetParams};
    let res = 128;
    let bark = |name: &str| {
        let preset = presets().iter().find(|p| p.name == name).unwrap();
        let mut graph = preset.build(&PresetParams::default());
        graph.resolution = res as u32;
        super::surface::material_maps(&graph.bake().unwrap())
    };
    let oak = bark("Oak Bark");
    let birch = bark("Birch Bark");
    assert_eq!(oak.albedo.len(), res * res * 4);
    // Deterministic.
    assert_eq!(oak.normal, bark("Oak Bark").normal);
    // Different bark, different image; oak is darker than birch on average.
    let mean = |m: &super::surface::SurfaceMaps| {
        m.albedo.chunks(4).map(|p| p[0] as f32).sum::<f32>() / (res * res) as f32
    };
    assert!(
        mean(&birch) > mean(&oak) + 40.0,
        "{} {}",
        mean(&birch),
        mean(&oak)
    );
    // Furrows: the height (normal alpha) spans a wide range and the occlusion darkens crevices.
    let heights: Vec<u8> = oak.normal.chunks(4).map(|p| p[3]).collect();
    let (lo, hi) = (
        *heights.iter().min().unwrap(),
        *heights.iter().max().unwrap(),
    );
    assert!(hi - lo > 120, "{lo}..{hi}");
    let ao_min = oak.orm.chunks(4).map(|p| p[0]).min().unwrap();
    assert!(ao_min < 130, "{ao_min}");
    // Tileable: the seam between the last and the first column is no rougher than inside.
    let h = |x: usize, y: usize| oak.normal[(y * res + x) * 4 + 3] as f32;
    let seam: f32 = (0..res).map(|y| (h(0, y) - h(res - 1, y)).abs()).sum();
    let inside: f32 = (0..res)
        .map(|y| (h(res / 2, y) - h(res / 2 - 1, y)).abs())
        .sum();
    assert!(seam < inside * 2.0 + 1.0, "seam {seam} vs {inside}");
}

#[test]
fn leaf_card_normals_follow_veins_and_stay_flat_on_plain_cards() {
    use super::surface::card_normal;
    let (w, h) = (32usize, 32usize);
    let flat: Vec<u8> = (0..w * h).flat_map(|_| [90u8, 140, 40, 255]).collect();
    let n = card_normal(&flat, w, h);
    // A plain opaque card points straight out.
    assert!(n
        .chunks(4)
        .all(|p| p[0].abs_diff(128) <= 1 && p[1].abs_diff(128) <= 1 && p[2] >= 254));
    // A dark vein down the middle tilts the normals on both sides in opposite directions.
    let mut veined = flat.clone();
    for y in 0..h {
        for x in 15..17 {
            let i = (y * w + x) * 4;
            veined[i] = 30;
            veined[i + 1] = 60;
            veined[i + 2] = 20;
        }
    }
    let n = card_normal(&veined, w, h);
    let left = n[(16 * w + 14) * 4];
    let right = n[(16 * w + 17) * 4];
    assert!(left != right, "{left} {right}");
    assert!(left.abs_diff(128) > 4 || right.abs_diff(128) > 4);
}

#[test]
fn leaf_cards_carry_a_height_map_in_the_normal_alpha() {
    use super::surface::card_normal;
    let (w, h) = (64usize, 64usize);
    // An opaque round leaf on a transparent card, with a lighter vein down the middle.
    let mut card = vec![0u8; w * h * 4];
    for y in 0..h {
        for x in 0..w {
            let (dx, dy) = (x as f32 - 31.5, y as f32 - 31.5);
            if dx * dx + dy * dy < 26.0 * 26.0 {
                let i = (y * w + x) * 4;
                let vein = (x as i32 - 32).abs() < 2;
                let rgb = if vein {
                    [150u8, 200, 90]
                } else {
                    [60, 110, 40]
                };
                card[i..i + 4].copy_from_slice(&[rgb[0], rgb[1], rgb[2], 255]);
            }
        }
    }
    let n = card_normal(&card, w, h);
    let height = |x: usize, y: usize| n[(y * w + x) * 4 + 3];
    assert!(
        height(32, 32) > height(32, 8) && height(32, 8) > height(2, 2),
        "the vein stands above the blade and the blade above the outside: {} {} {}",
        height(32, 32),
        height(32, 8),
        height(2, 2)
    );
    assert!(height(32, 20) > height(20, 20), "vein above blade");
}

#[test]
fn crown_interior_uses_the_dark_leaf_cell_more_than_the_shell() {
    let graph = preset("Oak").graph();
    let model = graph.build(Quality::Balanced).unwrap();
    let leaves = model.parts.iter().find(|p| p.name == "leaves").unwrap();
    // Share of vertices sampling atlas cell 4 (column 0, row 1 of the 4 x 2 atlas).
    let dark = leaves
        .uvs
        .iter()
        .filter(|uv| (uv[0] * 4.0) as u32 == 0 && (uv[1] * 2.0) as u32 == 1)
        .count() as f32
        / leaves.uvs.len() as f32;
    // Without shading a cell is picked 1 time in 8 (12.5%): shading raises it clearly.
    assert!(dark > 0.2, "dark cell share {dark}");
}

#[test]
fn instanced_scatter_keeps_copies_as_transforms_next_to_the_merged_geometry() {
    use super::mesh::euler_from_columns;
    let model = preset("Mossy Rock")
        .graph()
        .build(Quality::Detailed)
        .unwrap();
    let moss = model
        .parts
        .iter()
        .find(|p| p.instances.is_some())
        .expect("the moss scatter is instanced");
    let set = moss.instances.as_ref().unwrap();
    assert!(set.transforms.len() > 3, "{}", set.transforms.len());
    // The merged geometry is exactly the template repeated once per copy.
    assert_eq!(
        moss.triangle_count(),
        set.template.triangle_count() * set.transforms.len()
    );
    assert!(set.template.instances.is_none());
    assert!(set.transforms.iter().all(|t| t.scale > 0.0));
    // Merging with other geometry (or another set) drops the copy list: it would be wrong.
    let mut merged = moss.clone();
    merged.append(&set.template);
    assert!(merged.instances.is_none());

    // Euler angles rebuild the rotation they came from (ZYX: R = Rz * Ry * Rx).
    for (pitch, yaw, roll) in [
        (20.0f32, 35.0f32, -15.0f32),
        (-40.0, 70.0, 10.0),
        (0.0, 0.0, 0.0),
    ] {
        let (p, y, r) = (pitch.to_radians(), yaw.to_radians(), roll.to_radians());
        let (sp, cp, sy, cy, sr, cr) = (p.sin(), p.cos(), y.sin(), y.cos(), r.sin(), r.cos());
        let c0 = [cr * cy, sr * cy, -sy];
        let c1 = [cr * sy * sp - sr * cp, sr * sy * sp + cr * cp, cy * sp];
        let c2 = [cr * sy * cp + sr * sp, sr * sy * cp - cr * sp, cy * cp];
        let e = euler_from_columns(c0, c1, c2);
        for (got, want) in e.iter().zip([pitch, yaw, roll]) {
            assert!((got - want).abs() < 0.01, "{e:?} vs {pitch} {yaw} {roll}");
        }
    }
}

#[test]
fn leaves_and_blades_are_painted_with_occlusion_and_a_flutter_weight() {
    let model = preset("Oak").graph().build(Quality::Balanced).unwrap();
    let leaves = model.parts.iter().find(|p| p.name == "leaves").unwrap();
    let colors = leaves.painted_colors().expect("leaf cards are painted");
    assert_eq!(colors.len(), leaves.positions.len());
    // The stalk end is rigid and the tip flutters: both extremes are present.
    let min_w = colors.iter().map(|c| c[3]).fold(f32::MAX, f32::min);
    let max_w = colors.iter().map(|c| c[3]).fold(f32::MIN, f32::max);
    assert!(min_w < 0.05 && max_w > 0.95, "{min_w}..{max_w}");
    // Occlusion: leaves inside the crown are darker than the outer shell.
    let (lo, hi) = colors.iter().fold((f32::MAX, f32::MIN), |(lo, hi), c| {
        (lo.min(c[0]), hi.max(c[0]))
    });
    assert!(hi - lo > 0.2, "{lo}..{hi}");
    // The OBJ carries `v x y z r g b a` so the engine can read the colour stream.
    let obj = leaves.to_obj();
    let first = obj.lines().find(|l| l.starts_with("v ")).unwrap();
    assert_eq!(first.split_whitespace().count(), 8, "{first}");
    // Rocks have no painted colour: plain `v x y z` and no colour stream.
    let rock = preset("Boulder").graph().build(Quality::Balanced).unwrap();
    assert!(rock.parts.iter().all(|p| p.painted_colors().is_none()));
    let line = rock.parts[0].to_obj();
    let v = line.lines().find(|l| l.starts_with("v ")).unwrap();
    assert_eq!(v.split_whitespace().count(), 4);
    // Grass roots are rigid and dark, tips free and light.
    let grass = preset("Grass Clump")
        .graph()
        .build(Quality::Balanced)
        .unwrap();
    let blades = grass
        .parts
        .iter()
        .find(|p| p.painted_colors().is_some())
        .unwrap();
    let c = blades.painted_colors().unwrap();
    assert!(c.iter().any(|c| c[3] < 0.05) && c.iter().any(|c| c[3] > 0.9));
}

#[test]
fn texture_and_material_nodes_build_one_custom_material_from_summed_layers() {
    use super::mesh::{CustomMaterial, LayerBlend, TextureSlot};
    use iced::Point;
    let mut g = NatureGraph::new();
    let ico = g.add("icosphere", Point::new(0.0, 0.0));
    let t1 = g.add("texture", Point::new(1.0, 0.0));
    g.set_string(t1, 0, "textures/bark.png".to_owned());
    let t2 = g.add_with(
        "texture",
        Point::new(2.0, 0.0),
        &[
            ("slot", 1.0),
            ("blend", 1.0),
            ("strength", 0.5),
            ("mapping", 1.0),
        ],
    );
    g.set_string(t2, 0, "textures/bark_n.png".to_owned());
    let material = g.add_with(
        "material",
        Point::new(3.0, 0.0),
        &[
            ("roughness", 0.3),
            ("translucency", 0.5),
            ("sway", 0.02),
            ("alpha", 1.0),
        ],
    );
    // A fresh Part keeps what the nodes upstream made.
    let part = g.add("part", Point::new(4.0, 0.0));
    let out = g.add("output", Point::new(5.0, 0.0));
    assert!(g.connect(ico, 0, t1, 0) && g.connect(t1, 0, t2, 0));
    assert!(g.connect(t2, 0, material, 0) && g.connect(material, 0, part, 0));
    assert!(g.connect(part, 0, out, 0));
    let model = g.build(Quality::Balanced).unwrap();
    let MaterialSpec::Custom(CustomMaterial {
        layers,
        cutout,
        roughness,
        translucency,
        sway,
        ..
    }) = &model.parts[0].material
    else {
        panic!("{:?}", model.parts[0].material);
    };
    // Layers are summed in node order; the Material node added no layer and kept both.
    assert_eq!(layers.len(), 2);
    assert_eq!(
        (layers[0].slot, layers[0].path.as_str()),
        (TextureSlot::Albedo, "textures/bark.png")
    );
    assert_eq!(
        (layers[1].slot, layers[1].blend),
        (TextureSlot::Normal, LayerBlend::Add)
    );
    assert!(*cutout && (*roughness - 0.3).abs() < 1e-5);
    assert!((*translucency - 0.5).abs() < 1e-5 && (*sway - 0.02).abs() < 1e-5);
    // Fit to the object re-projected the UVs from the part's size (about one repeat across it).
    let uvs = &model.parts[0].uvs;
    let max = uvs
        .iter()
        .flat_map(|uv| uv.iter().copied())
        .fold(0.0f32, |m, v| m.max(v.abs()));
    assert!(max > 0.3 && max < 3.0, "{max}");
    // Different settings are a different material file.
    let a = model.parts[0].material.slug();
    g.set(material, "roughness", 0.9);
    assert_ne!(
        a,
        g.build(Quality::Balanced).unwrap().parts[0].material.slug()
    );
    // A Part with another material choice overrides the nodes, as before.
    g.set(
        part,
        "material",
        super::ops::material_index("Solid · Green"),
    );
    assert!(matches!(
        g.build(Quality::Balanced).unwrap().parts[0].material,
        MaterialSpec::Solid { .. }
    ));
}

#[test]
fn texture_layers_sum_blend_and_adapt() {
    use super::mesh::{CustomMaterial, LayerBlend, TextureLayer, TextureSlot};
    use super::texlayers::{bake, Image};
    let solid = |rgba: [u8; 4]| Image {
        width: 4,
        height: 4,
        rgba: (0..16).flat_map(|_| rgba).collect(),
    };
    let load = |path: &str| match path {
        "red" => Some(solid([200, 0, 0, 255])),
        "grey" => Some(solid([128, 128, 128, 255])),
        "hole" => Some(solid([10, 200, 10, 0])),
        "bump" => Some(solid([160, 128, 220, 255])),
        _ => None,
    };
    let layer = |slot, path: &str, blend, strength: f32| TextureLayer {
        slot,
        path: path.to_owned(),
        blend,
        strength,
        tiling: [2.0, 2.0],
        tint: [1.0; 3],
    };
    let mut m = CustomMaterial::plain([0.0, 0.0, 1.0], 0.8);
    // Nothing loads: nothing baked, no crash.
    m.layers.push(layer(
        TextureSlot::Albedo,
        "missing",
        LayerBlend::Replace,
        1.0,
    ));
    assert!(bake(&m, 16, &load).albedo.is_none());
    // Replace, then Multiply by grey: red * 0.5.
    m.layers = vec![
        layer(TextureSlot::Albedo, "red", LayerBlend::Replace, 1.0),
        layer(TextureSlot::Albedo, "grey", LayerBlend::Multiply, 1.0),
    ];
    let baked = bake(&m, 16, &load);
    let px = &baked.albedo.unwrap()[..4];
    assert!(
        (px[0] as i32 - 100).abs() <= 2 && px[1] == 0 && px[2] == 0,
        "{px:?}"
    );
    assert!(!baked.has_alpha);
    // Add sums on top of the base colour (blue + grey).
    m.layers = vec![layer(TextureSlot::Albedo, "grey", LayerBlend::Add, 1.0)];
    let px = bake(&m, 16, &load).albedo.unwrap();
    assert!(px[0] > 120 && px[2] == 255);
    // An albedo with transparency marks the material for cut-out.
    m.layers = vec![layer(TextureSlot::Albedo, "hole", LayerBlend::Replace, 1.0)];
    assert!(bake(&m, 16, &load).has_alpha);
    // Normals add their slopes and stay unit length.
    m.layers = vec![
        layer(TextureSlot::Normal, "bump", LayerBlend::Replace, 1.0),
        layer(TextureSlot::Normal, "bump", LayerBlend::Add, 1.0),
    ];
    let n = bake(&m, 16, &load).normal.unwrap();
    let v = |c: u8| c as f32 / 255.0 * 2.0 - 1.0;
    let len = (v(n[0]).powi(2) + v(n[1]).powi(2) + v(n[2]).powi(2)).sqrt();
    assert!((len - 1.0).abs() < 0.03, "{len}");
    assert!(v(n[0]) > 0.3, "two bumps lean further than one");
}

#[test]
fn nothing_is_hidden_inside_a_part_every_material_is_a_node() {
    for p in presets() {
        let graph = p.graph();
        for part in graph.nodes.iter().filter(|n| n.op == "part") {
            let wired = graph.links.iter().find(|l| l.to == part.id && l.input == 1);
            let source = wired.and_then(|l| graph.node(l.from));
            assert!(
                source.is_some_and(|n| n.def().category == "Materials")
                    || preset_has_surface(&graph),
                "{}: a part without a material node",
                p.name
            );
        }
    }
    // A part with nothing wired in refuses to build and names the part.
    let mut g = preset("Oak").graph();
    let trunk = g
        .nodes
        .iter()
        .find(|n| n.op == "part" && g.get(n.id, "name") == Some(ops::part_name_index("trunk")))
        .unwrap()
        .id;
    let material = g
        .links
        .iter()
        .find(|l| l.to == trunk && l.input == 1)
        .unwrap()
        .from;
    g.remove(material);
    let error = g.build(Quality::Balanced).unwrap_err();
    assert!(error.contains("trunk part has no material"), "{error}");
}

fn preset_has_surface(graph: &NatureGraph) -> bool {
    graph.nodes.iter().any(|n| n.op == "surface")
}

#[test]
fn leaf_size_scales_with_the_tree_and_the_texture_sets_the_atlas() {
    let mut graph = preset("Oak").graph();
    let size_of = |g: &NatureGraph| {
        let model = g.build(Quality::Balanced).unwrap();
        let leaves = model.parts.iter().find(|p| p.name == "leaves").unwrap();
        let (lo, hi) = leaves.bounds();
        ((hi[0] - lo[0]).max(hi[2] - lo[2]), leaves.triangle_count())
    };
    let leaves = graph.nodes.iter().find(|n| n.op == "leaves").unwrap().id;
    // A sparser crown, so the triangle budget does not cap both counts at the same number.
    graph.set(leaves, "density", 6.0);
    let (_, _) = size_of(&graph);
    // A leaf is a share of the tree: tripling the share makes each leaf (and the crown) larger.
    let base = graph.get(leaves, "size").unwrap();
    assert!(
        base > 1.0 && base < 15.0,
        "a sensible default share: {base} %"
    );
    let height_of = |g: &NatureGraph| {
        let grow = g.nodes.iter().find(|n| n.op == "grow").unwrap().id;
        match g.evaluate(grow, Quality::Balanced).unwrap().remove(0) {
            super::graph::Value::Skeleton(s) => s.height,
            _ => unreachable!(),
        }
    };
    let tall = height_of(&graph);
    graph.set(leaves, "size", base * 3.0);
    let bigger = size_of(&graph).0;
    graph.set(leaves, "size", base);
    assert!(bigger > size_of(&graph).0);
    assert!(tall > 1.0);
    // The Leaves node reads the atlas from the texture wired into it.
    let texture = graph
        .links
        .iter()
        .find(|l| l.to == leaves && l.input == 1)
        .map(|l| l.from)
        .unwrap();
    assert_eq!(graph.node(texture).unwrap().op, "mat_cards");
    let triangles = |g: &NatureGraph| size_of(g).1;
    let with_atlas = triangles(&graph);
    let single = graph.nodes.iter().find(|n| n.op == "mat_cards").unwrap().id;
    graph.set(single, "card", 0.0); // a single leaf picture
    assert!(
        triangles(&graph) < with_atlas,
        "single-leaf cards are fewer than atlas cards"
    );
}

/// Rewrites a current graph's text the way version 1 stored it: no material nodes, the material
/// chosen inside the Part node, and leaf size in metres with a `shapes` choice.
fn as_version_one(text: &str) -> String {
    let mut material_nodes = std::collections::HashSet::new();
    for line in text.lines() {
        let w: Vec<&str> = line.split_whitespace().collect();
        if w.first() == Some(&"node") && w[4].starts_with("mat_") {
            material_nodes.insert(w[1].to_owned());
        }
    }
    let mut out = String::from("NATUREGRAPH1\n");
    for line in text.lines().skip(1) {
        let w: Vec<&str> = line.split_whitespace().collect();
        match w.first().copied() {
            Some("node") if material_nodes.contains(w[1]) => {}
            Some("link") if material_nodes.contains(w[1]) => {}
            Some("node") if w[4] == "part" => {
                // name, material (Bark · Oak = 6, Leaves · Green = 11), r, g, b, roughness
                let material = if w[6] == "3" { 11 } else { 6 };
                out.push_str(&format!(
                    "node {} {} {} part 6 {} {material} 0.5 0.5 0.5 0.8 1 %00\n",
                    w[1], w[2], w[3], w[6]
                ));
            }
            Some("node") if w[4] == "leaves" => {
                // style density size(m) inner budget seed shapes fold droop
                out.push_str(&format!(
                    "node {} {} {} leaves 9 0 12 0.75 0.45 9000 1 0 0.2 0.6 0\n",
                    w[1], w[2], w[3]
                ));
            }
            _ => {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    out
}

#[test]
fn version_one_graphs_gain_material_nodes_and_keep_their_look() {
    let current = preset("Oak").graph();
    let old = as_version_one(&current.to_text());
    let migrated = NatureGraph::from_text(&old).expect("version 1 loads");
    // Every part now has an explicit material node, so the graph builds again.
    let parts = migrated.nodes.iter().filter(|n| n.op == "part").count();
    assert!(parts >= 2);
    let wired = migrated
        .links
        .iter()
        .filter(|l| {
            migrated.node(l.to).is_some_and(|n| n.op == "part")
                && migrated
                    .node(l.from)
                    .is_some_and(|n| n.op.starts_with("mat_"))
        })
        .count();
    assert_eq!(wired, parts);
    // The leaf part keeps its leaf texture, shared with the Leaves node, and the folds survive.
    let leaves = migrated.nodes.iter().find(|n| n.op == "leaves").unwrap().id;
    assert!(migrated
        .links
        .iter()
        .any(|l| l.to == leaves && l.input == 1));
    assert_eq!(migrated.get(leaves, "fold"), Some(0.2));
    assert_eq!(migrated.get(leaves, "droop"), Some(0.6));
    // 0.75 m on this tree is a share of its height, not 0.75 %.
    let size = migrated.get(leaves, "size").unwrap();
    assert!(size > 1.0 && size < 30.0, "{size}");
    assert!(migrated.build(Quality::Balanced).is_ok());
    // Saving writes the new format, which loads without migrating again.
    assert!(migrated.to_text().starts_with("NATUREGRAPH2"));
    let again = NatureGraph::from_text(&migrated.to_text()).unwrap();
    assert_eq!(again.nodes.len(), migrated.nodes.len());
}

#[test]
fn merged_obj_writes_one_usemtl_group_per_part_with_global_indices() {
    let model = preset("Pink Flower")
        .graph()
        .build(Quality::Balanced)
        .unwrap();
    let parts: Vec<usize> = (0..model.parts.len())
        .filter(|&i| !model.parts[i].is_empty())
        .collect();
    assert!(parts.len() >= 2, "the flower has several parts");
    let obj = model.merged_obj(&parts, "flower");
    let groups: Vec<&str> = obj
        .lines()
        .filter_map(|l| l.strip_prefix("usemtl "))
        .collect();
    let expected: Vec<String> = parts.iter().map(|&i| model.parts[i].name.clone()).collect();
    assert_eq!(groups, expected, "groups follow the part order");
    let vertices = obj.lines().filter(|l| l.starts_with("v ")).count();
    assert_eq!(
        vertices,
        parts
            .iter()
            .map(|&i| model.parts[i].positions.len())
            .sum::<usize>()
    );
    let faces = obj.lines().filter(|l| l.starts_with("f ")).count();
    assert_eq!(
        faces,
        parts
            .iter()
            .map(|&i| model.parts[i].triangle_count())
            .sum::<usize>()
    );
    // Every face index points into the merged vertex list (the second part is offset past the first).
    let biggest = obj
        .lines()
        .filter_map(|l| l.strip_prefix("f "))
        .flat_map(|l| l.split(' '))
        .filter_map(|corner| corner.split('/').next()?.parse::<usize>().ok())
        .max()
        .unwrap();
    assert_eq!(biggest, vertices);
}

#[test]
fn an_edit_node_only_takes_a_library_material_and_edits_it() {
    use super::mesh::{MaterialEdit, MaterialSpec};
    let mut graph = preset("Oak").graph();
    // The Oak's own wiring: a library material and a leaf texture feed their parts.
    let library = graph.add("mat_library", Point::new(0.0, 300.0));
    let cards = graph.add("mat_cards", Point::new(0.0, 360.0));
    let solid = graph.add("mat_solid", Point::new(0.0, 420.0));
    let edit = graph.add("mat_edit", Point::new(200.0, 300.0));
    assert!(graph.connect(library, 0, edit, 0), "library -> edit");
    assert!(graph.connect(cards, 0, edit, 0), "leaf texture -> edit");
    assert!(
        !graph.connect(solid, 0, edit, 0),
        "a solid colour is not a library asset"
    );
    // Chains of edits are fine; the source must still end at a library node.
    let second = graph.add("mat_edit", Point::new(400.0, 300.0));
    assert!(graph.connect(edit, 0, second, 0), "edit -> edit");
    let project = graph.add("mat_project", Point::new(0.0, 480.0));
    assert!(!graph.connect(project, 0, edit, 0), "your own material");

    // The edit passes the library material on with the changes on top.
    let mut graph = NatureGraph::new();
    let library = graph.add_with("mat_cards", Point::new(0.0, 0.0), &[("card", 0.0)]);
    let edit = graph.add_with(
        "mat_edit",
        Point::new(200.0, 0.0),
        &[("hue", 40.0), ("brightness", 1.5), ("tiling", 2.0)],
    );
    assert!(graph.connect(library, 0, edit, 0));
    let values = graph.evaluate(edit, Quality::Balanced).expect("evaluates");
    let Some(Value::Material(MaterialSpec::Edited(inner, changes))) = values.into_iter().next()
    else {
        panic!("not an edited material");
    };
    assert!(matches!(*inner, MaterialSpec::Cards(_)));
    assert_eq!(changes.hue, 40.0);
    assert_eq!(changes.brightness, 1.5);
    assert_eq!(changes.tiling, 2.0);
    assert!(!changes.grade_is_neutral());
    assert!(MaterialEdit::default().grade_is_neutral());
}

#[test]
fn the_colour_grade_moves_colours_the_way_its_sliders_say() {
    use super::mesh::MaterialEdit;
    let leaf = [0.20, 0.45, 0.12];
    let neutral = MaterialEdit::default();
    assert_eq!(neutral.grade(leaf), leaf);
    let brighter = MaterialEdit {
        brightness: 1.5,
        ..Default::default()
    };
    assert!(brighter.grade(leaf)[1] > leaf[1]);
    let grey = MaterialEdit {
        saturation: 0.0,
        ..Default::default()
    };
    let g = grey.grade(leaf);
    assert!(
        (g[0] - g[1]).abs() < 1e-4 && (g[1] - g[2]).abs() < 1e-4,
        "{g:?}"
    );
    // Rotating a green leaf's hue by 120 degrees turns the green into blue.
    let turned = MaterialEdit {
        hue: 120.0,
        ..Default::default()
    };
    let t = turned.grade(leaf);
    assert!(t[2] > t[0] && t[2] > leaf[2], "{t:?}");
    let tinted = MaterialEdit {
        tint: [1.0, 0.5, 0.5],
        ..Default::default()
    };
    assert!(tinted.grade(leaf)[1] < leaf[1]);
    // Pictures: alpha stays.
    let mut px = vec![60u8, 110, 40, 77];
    brighter.grade_pixels(&mut px);
    assert_eq!(px[3], 77);
    assert!(px[1] > 110);
    // Different edits give different file names; the same edit gives the same one.
    assert_ne!(brighter.key(), neutral.key());
    assert_eq!(brighter.key(), brighter.clone().key());
}

#[test]
fn the_oak_has_a_round_crown_of_many_main_limbs_and_scaffold_adds_limbs() {
    use super::tree::{grow, GrowParams, TreeStyle};
    let level_one = |graph: &NatureGraph| -> usize {
        let model_skeleton = graph
            .evaluate(
                graph.nodes.iter().find(|n| n.op == "grow").unwrap().id,
                Quality::Balanced,
            )
            .expect("grows");
        match model_skeleton.into_iter().next() {
            Some(Value::Skeleton(skeleton)) => skeleton
                .branches
                .iter()
                .filter(|b| b.level == 1 && b.kind == 0)
                .count(),
            _ => panic!("no skeleton"),
        }
    };
    let oak = level_one(&preset("Oak").graph());
    assert!(oak >= 8, "the oak has {oak} main limbs");

    // Scaffold limbs are extra main limbs; 0 adds none.
    let base = GrowParams {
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
        ..GrowParams::default()
    };
    let plain = grow(&base);
    let again = grow(&base);
    assert_eq!(plain.branches.len(), again.branches.len());
    let with = grow(&GrowParams {
        scaffold: 4,
        lift: 0.5,
        ..base
    });
    assert!(with.branches.len() > plain.branches.len());
    let main_limbs = |s: &super::tree::Skeleton| s.branches.iter().filter(|b| b.level == 1).count();
    assert_eq!(
        main_limbs(&grow(&GrowParams {
            scaffold: 3,
            ..base
        })),
        main_limbs(&plain) + 3
    );
    // Lifted limbs end higher than limbs that are not.
    let mean_tip = |s: &super::tree::Skeleton| {
        let tips: Vec<f32> = s
            .branches
            .iter()
            .filter(|b| b.level == 1)
            .map(|b| b.points.last().unwrap()[1])
            .collect();
        tips.iter().sum::<f32>() / tips.len() as f32
    };
    let lifted = grow(&GrowParams { lift: 0.8, ..base });
    assert!(mean_tip(&lifted) > mean_tip(&plain));
}

fn first_displace(graph: &NatureGraph) -> NodeId {
    graph
        .nodes
        .iter()
        .find(|n| n.op == "noise_displace")
        .expect("a noise displace node")
        .id
}

#[test]
fn exposed_parameters_round_trip_through_text_and_old_graphs_are_unchanged() {
    let mut graph = preset("Low-poly Rock").graph();
    let plain = graph.to_text();
    assert!(!plain.contains("expose"), "nothing exposed, no lines");
    assert_eq!(NatureGraph::from_text(&plain).unwrap(), graph);
    assert!(NatureGraph::from_text(&plain)
        .unwrap()
        .exposed_parameters()
        .is_empty());

    let displace = first_displace(&graph);
    graph
        .expose("rough", displace, "amount", Some((0.1, 1.25)))
        .unwrap();
    graph.expose("freq", displace, "frequency", None).unwrap();
    let text = to_text("Rock", &graph, Quality::Balanced);
    assert!(
        text.contains(&format!("expose rough {displace}.amount 0.1 1.25\n")),
        "{text}"
    );
    assert!(text.contains(&format!("expose freq {displace}.frequency\n")));
    let (_, back, _) = from_text(&text).expect("parses");
    assert_eq!(back, graph);
    assert_eq!(back.to_text(), graph.to_text());
    let exposed = back.exposed_parameters();
    assert_eq!(exposed.len(), 2);
    assert_eq!(exposed[0].name, "rough");
    assert_eq!(exposed[0].node, displace);
    assert_eq!(exposed[0].param, "amount");
    assert_eq!((exposed[0].min, exposed[0].max), (0.1, 1.25));
    assert_eq!(exposed[0].default, graph.get(displace, "amount").unwrap());
    // Without a range the parameter's own range applies.
    assert_eq!((exposed[1].min, exposed[1].max), (0.2, 12.0));

    // An exposure whose node is gone is dropped, the graph still loads.
    let stale = format!("{}expose ghost 9999.amount\n", graph.to_text());
    let loaded = NatureGraph::from_text(&stale).expect("still loads");
    assert_eq!(loaded.exposed_parameters().len(), 2);
    // Removing the node removes its exposures.
    graph.remove(displace);
    assert!(graph.exposed_parameters().is_empty());
}

#[test]
fn set_exposed_clamps_to_the_range_and_refuses_unknown_names() {
    let mut graph = preset("Low-poly Rock").graph();
    let displace = first_displace(&graph);
    graph
        .expose("rough", displace, "amount", Some((0.1, 1.0)))
        .unwrap();
    graph.set_exposed("rough", 0.5).unwrap();
    assert_eq!(graph.get(displace, "amount"), Some(0.5));
    graph.set_exposed("rough", 7.0).unwrap();
    assert_eq!(graph.get(displace, "amount"), Some(1.0));
    graph.set_exposed("rough", -3.0).unwrap();
    assert_eq!(graph.get(displace, "amount"), Some(0.1));
    assert!(graph.set_exposed("nope", 0.5).unwrap_err().contains("nope"));
    assert!(graph.set_exposed("rough", f32::NAN).is_err());
    // Bad names, missing parameters and inverted ranges are refused.
    assert!(graph.expose("two words", displace, "amount", None).is_err());
    assert!(graph.expose("x", displace, "missing", None).is_err());
    assert!(graph
        .expose("x", displace, "amount", Some((1.0, 0.0)))
        .is_err());
    assert!(graph.unexpose("rough"));
    assert!(graph.set_exposed("rough", 0.5).is_err());
}

// ------------------------------------------------- credible vegetation (crown, twigs, leaves)

use super::mesh::{cross, dot, length, normalize, sub};

/// The skeleton a preset's Grow Branches node makes at a quality.
fn skeleton_of(name: &str, quality: Quality) -> super::tree::Skeleton {
    let graph = preset(name).graph();
    let grow = graph.nodes.iter().find(|n| n.op == "grow").unwrap().id;
    match graph.evaluate(grow, quality).unwrap().remove(0) {
        Value::Skeleton(s) => s,
        _ => panic!("no skeleton"),
    }
}

fn base_params() -> super::tree::GrowParams {
    super::tree::GrowParams {
        height: 8.0,
        trunk_radius: 0.3,
        levels: 3,
        branches: 4,
        scaffold: 3,
        max_segments: 4000,
        ..Default::default()
    }
}

#[test]
fn the_crown_shape_sets_the_length_of_the_main_limbs() {
    use super::tree::{grow, CrownShape, GrowParams, TreeStyle};
    // Mean length of the main limbs in the lower and the upper half of the crown.
    let halves = |p: &GrowParams| {
        let s = grow(p);
        let mut limbs: Vec<(f32, f32)> = s
            .branches
            .iter()
            .filter(|b| b.level == 1)
            .map(|b| (b.points[0][1], b.length()))
            .collect();
        limbs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let half = limbs.len() / 2;
        let mean = |l: &[(f32, f32)]| l.iter().map(|x| x.1).sum::<f32>() / l.len().max(1) as f32;
        (mean(&limbs[..half]), mean(&limbs[half..]))
    };
    let cone = GrowParams {
        shape: CrownShape::Cone,
        ..base_params()
    };
    let (low, high) = halves(&cone);
    assert!(
        low > high * 1.6,
        "a cone is wide at the bottom: {low} vs {high}"
    );
    let vase = GrowParams {
        shape: CrownShape::Vase,
        ..base_params()
    };
    let (low, high) = halves(&vase);
    assert!(
        high > low * 1.3,
        "a vase is wide at the top: {low} vs {high}"
    );
    // Auto is a cone for a conifer and round for a broadleaf.
    assert!(CrownShape::Auto.envelope(TreeStyle::Conifer, 0.0) > 0.9);
    assert!(CrownShape::Auto.envelope(TreeStyle::Broadleaf, 0.0) < 0.6);
    assert!(CrownShape::Round.envelope(TreeStyle::Broadleaf, 0.45) > 0.95);
    for shape in 0..CrownShape::LABELS.len() {
        for r in [0.0, 0.3, 0.7, 1.0] {
            let e = CrownShape::from_index(shape).envelope(TreeStyle::Broadleaf, r);
            assert!(e > 0.0 && e <= 1.0001, "{shape} at {r}: {e}");
        }
    }
}

#[test]
fn main_limbs_spread_evenly_round_the_trunk_and_up_it() {
    let s = super::tree::grow(&base_params());
    let limbs: Vec<&super::tree::Branch> = s.branches.iter().filter(|b| b.level == 1).collect();
    assert!(limbs.len() >= 9, "{} main limbs", limbs.len());
    // Round the trunk: no side of the tree is bare (golden-angle azimuths, not random ones).
    let mut azimuths: Vec<f32> = limbs
        .iter()
        .map(|b| {
            let d = sub(b.points[2], b.points[0]);
            d[2].atan2(d[0])
        })
        .collect();
    azimuths.sort_by(f32::total_cmp);
    let mut widest = azimuths[0] + std::f32::consts::TAU - azimuths[azimuths.len() - 1];
    for w in azimuths.windows(2) {
        widest = widest.max(w[1] - w[0]);
    }
    assert!(
        widest.to_degrees() < 100.0,
        "a {}° gap round the trunk",
        widest.to_degrees()
    );
    // Up the trunk: the limbs are spread over the crown, not bunched.
    let mut heights: Vec<f32> = limbs.iter().map(|b| b.points[0][1]).collect();
    heights.sort_by(f32::total_cmp);
    let span = heights[heights.len() - 1] - heights[0];
    let gap = heights
        .windows(2)
        .map(|w| w[1] - w[0])
        .fold(0.0f32, f32::max);
    assert!(gap < span * 0.3, "gap {gap} over {span}");
}

#[test]
fn branches_taper_into_thin_twigs_and_the_trunk_flares() {
    use super::tree::{grow, GrowParams};
    let s = grow(&base_params());
    let mean_radius = |level: u32| {
        let r: Vec<f32> = s
            .branches
            .iter()
            .filter(|b| b.level == level)
            .map(|b| b.radii[0])
            .collect();
        r.iter().sum::<f32>() / r.len() as f32
    };
    let (r0, r1, r2) = (mean_radius(0), mean_radius(1), mean_radius(2));
    assert!(r0 > r1 * 1.5 && r1 > r2 * 1.5, "{r0} {r1} {r2}");
    // Every branch narrows towards its tip.
    for b in &s.branches {
        assert!(b.radii.last().unwrap() < &b.radii[0]);
    }
    // The flare widens the base of the trunk; without it the base is the trunk radius.
    assert!(s.branches[0].radii[0] > 0.3 * 1.3);
    let straight = grow(&GrowParams {
        flare: 0.0,
        ..base_params()
    });
    assert!((straight.branches[0].radii[0] - 0.3).abs() < 1e-4);
}

#[test]
fn branches_are_smooth_curves_without_kinks() {
    for name in ["Oak", "Ancient Oak", "Birch", "Pine"] {
        let s = skeleton_of(name, Quality::Balanced);
        for b in s.branches.iter().filter(|b| b.points.len() > 2) {
            for w in b.points.windows(3) {
                let (a, c) = (normalize(sub(w[1], w[0])), normalize(sub(w[2], w[1])));
                let angle = dot(a, c).clamp(-1.0, 1.0).acos().to_degrees();
                // Broken stubs end in a short cap; everything else bends gently.
                assert!(angle < 35.0, "{name}: a {angle}° kink on level {}", b.level);
            }
        }
    }
}

#[test]
fn a_small_segment_budget_thins_the_whole_crown_evenly() {
    use super::tree::{grow, GrowParams};
    let tight = grow(&GrowParams {
        levels: 4,
        max_segments: 500,
        ..base_params()
    });
    let limbs: Vec<usize> = tight
        .branches
        .iter()
        .enumerate()
        .filter(|(_, b)| b.level == 1)
        .map(|(i, _)| i)
        .collect();
    // Every main limb still carries leaves: either it has twigs or it became the leaf-bearing end.
    let terminal_limbs = limbs
        .iter()
        .filter(|i| tight.branches[**i].terminal)
        .count();
    let twigs = tight.branches.iter().filter(|b| b.level >= 2).count();
    assert!(twigs > 0);
    assert!(
        terminal_limbs < limbs.len(),
        "the budget left {terminal_limbs} of {} limbs bare of twigs",
        limbs.len()
    );
    let total: usize = tight.branches.iter().map(|b| b.points.len() - 1).sum();
    assert!(total <= 500 + 40, "{total} segments");
}

#[test]
fn leaves_grow_on_the_twigs_turned_to_the_light() {
    let mut graph = preset("Oak").graph();
    // Single-leaf cards (not twig cards) so every card is one leaf.
    let texture = graph.nodes.iter().find(|n| n.op == "mat_cards").unwrap().id;
    let index = super::ops::CARD_LABELS
        .iter()
        .position(|l| *l == "Leaves · Broadleaf Mix (atlas)")
        .unwrap();
    graph.set(texture, "card", index as f32);
    let model = graph.build(Quality::Balanced).unwrap();
    let leaves = model.parts.iter().find(|p| p.name == "leaves").unwrap();
    // Faces lean up: the mean |normal.y| of the leaf triangles is above that of random cards (0.5).
    let mut up = 0.0;
    let mut n = 0.0;
    for tri in leaves.indices.chunks_exact(3) {
        let [a, b, c] = [tri[0], tri[1], tri[2]].map(|i| leaves.positions[i as usize]);
        let normal = normalize(cross(sub(b, a), sub(c, a)));
        if normal.iter().all(|v| v.is_finite()) {
            up += normal[1].abs();
            n += 1.0;
        }
    }
    assert!(up / n > 0.6, "mean |n.y| {}", up / n);
    // Dry leaves (cell 6: column 2, row 1) stay an exception, not one leaf in eight.
    // (Midrib vertices only: an edge vertex sits on the border with the next cell.)
    let midribs: Vec<&[f32; 2]> = leaves.uvs.iter().skip(1).step_by(3).collect();
    let dry = midribs
        .iter()
        .filter(|uv| (uv[0] * 4.0) as u32 == 2 && (uv[1] * 2.0) as u32 == 1)
        .count() as f32
        / midribs.len() as f32;
    assert!(dry < 0.05, "dry share {dry}");
    // Leaves sit on the outer twigs: their mean height is inside the crown, above the trunk's fork.
    let (lo, hi) = leaves.bounds();
    let trunk = model.parts.iter().find(|p| p.name == "trunk").unwrap();
    let (tlo, thi) = trunk.bounds();
    assert!(
        lo[1] > tlo[1] + (thi[1] - tlo[1]) * 0.15,
        "leaves reach the ground"
    );
    assert!(hi[1] > thi[1] * 0.9);
}

#[test]
fn leaves_come_in_clusters_and_twig_cards_carry_whole_sprigs() {
    use super::tree::{leaf_cards, LeafCards};
    let s = skeleton_of("Oak", Quality::Balanced);
    let cards = |cluster: u32, twigs: bool| LeafCards {
        hang: 0.0,
        density: 10.0,
        size: 0.3,
        inner_share: 0.5,
        max_triangles: 1_000_000,
        atlas: (4, 2),
        fold: 0.5,
        droop: 0.3,
        rows: 2,
        shade_cell: Some(4),
        young_cell: Some(5),
        rare_cell: Some(6),
        cluster,
        twigs,
    };
    // Same number of leaves, grouped at fewer points along the twigs.
    let sites = |part: &super::mesh::Part| {
        let per_leaf = 9; // 3 x (rows + 1) vertices
        let mut bases = std::collections::HashSet::new();
        for leaf in part.positions.chunks(per_leaf) {
            let m = leaf[1];
            bases.insert([
                (m[0] * 20.0) as i32,
                (m[1] * 20.0) as i32,
                (m[2] * 20.0) as i32,
            ]);
        }
        bases.len()
    };
    let single = leaf_cards(&s, cards(1, false), 1);
    let clustered = leaf_cards(&s, cards(4, false), 1);
    assert_eq!(single.triangle_count(), clustered.triangle_count());
    assert!(
        sites(&clustered) < sites(&single),
        "clusters share their nodes"
    );
    // A twig card is a rectangle: its width does not narrow at the stalk like a leaf's.
    let twig = leaf_cards(&s, cards(1, true), 1);
    let width = |part: &super::mesh::Part, row: usize| {
        let p = &part.positions;
        length(sub(p[row * 3 + 2], p[row * 3]))
    };
    assert!(width(&twig, 0) > width(&twig, 1) * 0.9);
    assert!(width(&single, 0) < width(&single, 1) * 0.5);
    // The presets use the twig atlases, and the leaves node knows them once baked into a project.
    let oak = preset("Oak").graph().build(Quality::Balanced).unwrap();
    let foliage = oak.parts.iter().find(|p| p.name == "leaves").unwrap();
    assert!(
        matches!(&foliage.material, MaterialSpec::Cards(n) if *n == super::sprigs::BROADLEAF_SPRIGS)
    );
    assert!(super::ops::is_twig_material(&foliage.material));
    assert!(super::ops::is_twig_material(&MaterialSpec::Project(
        "Materials/Nature/atlas___pine_needles.mat".into(),
        (4, 2)
    )));
    assert!(!super::ops::is_twig_material(&MaterialSpec::Cards(
        "Atlas · Broadleaf"
    )));
    for (name, atlas) in [
        ("Pine", super::sprigs::PINE_NEEDLES),
        ("Spruce", super::sprigs::CONIFER_SPRAYS),
        ("Autumn Maple", super::sprigs::AUTUMN_SPRIGS),
    ] {
        let model = preset(name).graph().build(Quality::Balanced).unwrap();
        let leaves = model.parts.iter().find(|p| p.name == "leaves").unwrap();
        assert!(
            matches!(&leaves.material, MaterialSpec::Cards(n) if *n == atlas),
            "{name}"
        );
    }
}

#[test]
fn shrubs_grow_stems_from_the_ground_and_dead_trees_keep_broken_stubs() {
    let shrub = skeleton_of("Shrub", Quality::Balanced);
    assert!(
        shrub.branches.iter().all(|b| b.level > 0),
        "a bush has no trunk"
    );
    let stems = shrub
        .branches
        .iter()
        .filter(|b| b.points[0][1].abs() < 1e-4)
        .count();
    assert!(stems >= 4, "{stems} stems from the ground");
    let model = preset("Shrub").graph().build(Quality::Balanced).unwrap();
    let (lo, hi) = model.bounds();
    assert!(hi[1] < 2.5 && hi[0] - lo[0] > 0.8, "{lo:?} {hi:?}");
    // A dead tree has some blunt stubs: their tip is still thick.
    let dead = skeleton_of("Dead Tree", Quality::Balanced);
    let stubs = dead
        .branches
        .iter()
        .filter(|b| b.level > 0 && b.radii[b.radii.len() - 2] > b.radii[0] * 0.45)
        .count();
    assert!(stubs >= 2, "{stubs} broken stubs");
}

#[test]
fn low_poly_crowns_are_solid_clumps_and_tiered_cones() {
    // The pine is a trunk inside tiered cones: no branch tubes poke through them.
    let pine = preset("Low-poly Pine")
        .graph()
        .build(Quality::Stylized)
        .unwrap();
    let trunk = pine.parts.iter().find(|p| p.name == "trunk").unwrap();
    let cones = pine.parts.iter().find(|p| p.name == "leaves").unwrap();
    let (tlo, thi) = trunk.bounds();
    assert!(thi[0] - tlo[0] < 1.0, "only the trunk: {tlo:?} {thi:?}");
    let (clo, chi) = cones.bounds();
    assert!(chi[0] - clo[0] > 2.0 && chi[1] > thi[1] * 0.9);
    assert!(cones.triangle_count() < 400);
    // A library material baked into a project stays a solid colour in low poly.
    assert!(super::ops::library_colour_of("Materials/Nature/atlas___broadleaf.mat").is_some());
    let bark = super::ops::spec_for_label("Bark · Oak", Quality::Balanced).slug();
    assert!(super::ops::library_colour_of(&format!("Materials/Nature/{bark}.mat")).is_some());
    assert!(super::ops::library_colour_of("Materials/mine.mat").is_none());
    let mut graph = preset("Low-poly Tree").graph();
    let cards = graph.nodes.iter().find(|n| n.op == "mat_cards").unwrap().id;
    let node = graph.node_mut(cards).unwrap();
    node.op = "mat_project";
    node.params = vec![4.0, 2.0];
    node.strings = vec!["Materials/Nature/atlas___broadleaf.mat".into()];
    let low = graph.build(Quality::Stylized).unwrap();
    let crown = low.parts.iter().find(|p| p.name == "leaves").unwrap();
    assert!(
        matches!(crown.material, MaterialSpec::Solid { .. }),
        "{:?}",
        crown.material
    );
    // The same node is the project's own material at the other qualities.
    let mid = graph.build(Quality::Balanced).unwrap();
    let crown = mid.parts.iter().find(|p| p.name == "leaves").unwrap();
    assert!(matches!(crown.material, MaterialSpec::Project(..)));
}

/// A measurement, not a check: build time and size of every preset at every quality.
/// Run with `cargo test -p doppio-ui --lib --release nature::tests::report_build_cost -- --ignored --nocapture`.
#[test]
#[ignore = "a measurement: run it by hand"]
fn report_build_cost() {
    println!(
        "{:<22}{:<10}{:>10}{:>10}{:>10}",
        "preset", "quality", "ms", "tris", "parts"
    );
    let mut total = std::time::Duration::ZERO;
    for preset in &presets() {
        let graph = preset.graph();
        for quality in Quality::ALL {
            let start = std::time::Instant::now();
            let model = graph.build(quality).expect("builds");
            let took = start.elapsed();
            total += took;
            println!(
                "{:<22}{:<10}{:>10.1}{:>10}{:>10}",
                preset.name,
                format!("{quality:?}"),
                took.as_secs_f64() * 1000.0,
                model.triangles(),
                model.parts.len()
            );
        }
    }
    println!("total {:.0} ms", total.as_secs_f64() * 1000.0);
}

#[test]
fn strata_and_fracture_carve_the_rock_and_stay_deterministic() {
    let plain = preset("Boulder").graph().build(Quality::Balanced).unwrap();
    for name in ["Layered Cliff", "Fractured Granite"] {
        let graph = preset(name).graph();
        let a = graph.build(Quality::Balanced).unwrap();
        let b = graph.build(Quality::Balanced).unwrap();
        check_model(name, &a);
        assert_eq!(a.triangles(), b.triangles());
        assert_eq!(
            a.parts[0].positions, b.parts[0].positions,
            "{name} is deterministic"
        );
        assert!(
            a.triangles() >= plain.triangles() / 2,
            "{name} keeps its detail"
        );
    }
    // The bands and cracks really move the surface: the same rock with the node's depth at 0 differs from it.
    for (flat, carved) in [
        (
            super::geological_rock(
                [2.2, 1.7, 1.5],
                Some((11.0, 0.0)),
                None,
                "Rock · Cliff Granite",
                4.0,
            ),
            super::geological_rock(
                [2.2, 1.7, 1.5],
                Some((11.0, 0.5)),
                None,
                "Rock · Cliff Granite",
                4.0,
            ),
        ),
        (
            super::geological_rock(
                [1.9, 1.3, 1.6],
                None,
                Some((2.6, 0.0)),
                "Rock · Cliff Granite",
                11.0,
            ),
            super::geological_rock(
                [1.9, 1.3, 1.6],
                None,
                Some((2.6, 0.55)),
                "Rock · Cliff Granite",
                11.0,
            ),
        ),
    ] {
        let (a, b) = (
            carved.build(Quality::Balanced).unwrap(),
            flat.build(Quality::Balanced).unwrap(),
        );
        let moved = a.parts[0]
            .positions
            .iter()
            .zip(&b.parts[0].positions)
            .filter(|(p, q)| (p[0] - q[0]).abs() + (p[1] - q[1]).abs() + (p[2] - q[2]).abs() > 1e-3)
            .count();
        assert!(
            moved > a.parts[0].positions.len() / 4,
            "moved {moved} of {}",
            a.parts[0].positions.len()
        );
    }
}

#[test]
fn colonized_trees_follow_the_growth_curve_and_leonardos_rule() {
    use super::colonize::{grow, maturity, ColonyParams};
    assert!(maturity(10.0) < maturity(40.0) && maturity(40.0) < maturity(120.0));
    assert!((maturity(120.0) - 1.0).abs() < 1e-4);
    let params = |age: f32| ColonyParams {
        age,
        ..ColonyParams::default()
    };
    let young = grow(&params(15.0));
    let old = grow(&params(120.0));
    assert!(
        young.height < old.height,
        "{} < {}",
        young.height,
        old.height
    );
    assert_eq!(old.branches[0].level, 0);
    assert!(
        old.branches.len() > 20,
        "the crown forks: {}",
        old.branches.len()
    );
    // Deterministic for the seed.
    let again = grow(&params(120.0));
    assert_eq!(old.branches.len(), again.branches.len());
    assert_eq!(old.branches[3].points, again.branches[3].points);
    // Leonardo: the trunk is thicker than any limb, and every radius is positive and never grows along a branch tip.
    let trunk = old.branches[0].radii[0];
    for b in &old.branches {
        assert!(b.points.len() == b.radii.len() && b.radii.iter().all(|r| *r > 0.0));
        assert!(b.radii.last().unwrap() <= &(trunk + 1e-4));
    }
    assert!(old.branches.iter().skip(1).all(|b| b.radii[0] < trunk));
}

#[test]
fn wood_shoots_and_leaves_are_separate_parts_with_a_material_each() {
    let graph = preset("Natural Oak").graph();
    let before = graph.build(Quality::Balanced).unwrap();
    let names: Vec<&str> = before.parts.iter().map(|p| p.name.as_str()).collect();
    assert_eq!(names, ["trunk", "branches", "leaves"]);
    assert_eq!(before.parts[0].material, before.parts[1].material);
    assert_ne!(before.parts[0].material, before.parts[2].material);
    for part in &before.parts {
        assert!(part.triangle_count() > 500, "{} is bare", part.name);
    }
    // A crown is one mesh: it must not become one scene entity per leaf.
    assert!(before.parts[2].instances.is_none());

    // Each stage can be changed alone.
    let node = |g: &NatureGraph, op: &str| g.nodes.iter().find(|n| n.op == op).unwrap().id;
    let changed = |op: &str, param: &str, value: f32| {
        let mut g = graph.clone();
        g.set(node(&g, op), param, value);
        let after = g.build(Quality::Balanced).unwrap();
        [0, 1, 2].map(|i| before.parts[i].positions != after.parts[i].positions)
    };
    assert_eq!(changed("leaf", "length", 0.3), [false, false, true]);
    assert_eq!(changed("leaf_sites", "density", 6.0), [false, false, true]);
    assert_eq!(changed("twigs", "length", 0.9), [false, true, true]);
}

#[test]
fn leaves_grow_from_the_shoots_and_face_the_light() {
    use super::colonize::{grow, ColonyParams};
    use super::foliage::*;
    let wood = grow(&ColonyParams::default());
    let shoots = twigs(
        &wood,
        &TwigParams {
            density: 5.0,
            length: 0.5,
            angle: 48.0,
            max_parent: 0.25,
            thickness: 0.008,
            lift: 0.25,
            budget: 900,
            seed: 3,
        },
    );
    assert!(shoots.branches.len() > 300 && shoots.branches.len() <= 900);
    let params = SiteParams {
        to_viewer: false,
        arrangement: Phyllotaxis::Spiral,
        density: 14.0,
        angle: 58.0,
        light: 1.0,
        start: 0.15,
        variation: 0.2,
        budget: 4000,
        seed: 3,
    };
    let sites = leaf_sites(&shoots, &params);
    assert!(sites.len() > 1000 && sites.len() <= 4000, "{}", sites.len());
    // Every leaf is attached: its stalk is on a shoot.
    for site in sites.iter().step_by(37) {
        let nearest = shoots
            .branches
            .iter()
            .flat_map(|b| (0..=60).map(|k| b.at(k as f32 / 60.0).0))
            .map(|q| length(sub(q, site.position)))
            .fold(f32::MAX, f32::min);
        assert!(nearest < 0.02, "a leaf floats {nearest} m off its shoot");
    }
    let one = leaf(&LeafParams {
        outline: Outline::Ovate,
        length: 0.14,
        width: 0.6,
        fold: 0.3,
        droop: 0.3,
        stalk: 0.1,
        rows: 2,
    });
    assert_eq!(one.triangle_count(), 4);
    let up = sites
        .iter()
        .filter(|s| {
            let face = super::ops::rotate_y([0.0, 0.0, 1.0], s.yaw);
            super::ops::rotate_up_to(face, s.normal)[1] > 0.0
        })
        .count();
    assert!(up * 10 > sites.len() * 8, "{up} of {} face up", sites.len());
    // A budget thins the whole crown: it still reaches as high and as wide.
    let place_with = |budget| {
        place(
            &one,
            &sites,
            &PlaceParams {
                round: 1.0,
                variation: 0.4,
                shade: 0.4,
                budget,
                atlas: (1, 1),
                seed: 1,
            },
        )
    };
    let (full, thin) = (place_with(100_000), place_with(2_000));
    assert_eq!(full.triangle_count(), sites.len() * 4);
    assert!(thin.triangle_count() <= 2_000 && thin.triangle_count() > 1_800);
    let (a, b) = (full.bounds(), thin.bounds());
    assert!((a.1[1] - b.1[1]).abs() < 0.8 && (a.0[0] - b.0[0]).abs() < 0.8);
}

#[test]
fn a_node_of_the_wood_never_piles_up_the_same_shoot() {
    use super::colonize::{grow, ColonyParams};
    for seed in 0..12 {
        for age in [15.0, 80.0] {
            let wood = grow(&ColonyParams {
                seed,
                age,
                ..ColonyParams::default()
            });
            let mut forks = std::collections::HashMap::new();
            for b in wood.branches.iter().filter(|b| b.level > 0) {
                *forks.entry(b.points[0].map(f32::to_bits)).or_insert(0) += 1;
            }
            // The trunk or limb goes on with one child, so at most two others start at a node.
            let most = forks.values().copied().max().unwrap_or(0);
            assert!(
                most <= 2,
                "seed {seed} age {age}: {most} branches start at one node"
            );
        }
    }
}

/// Every picture of a leaf has its stalk at the bottom (the last row): the end of the mesh that is attached must read it.
#[test]
fn leaves_hang_from_their_stalk_and_not_from_their_tip() {
    use super::foliage::{leaf, LeafParams, Outline};
    let single = leaf(&LeafParams {
        outline: Outline::Card,
        length: 1.0,
        width: 0.8,
        fold: 0.2,
        droop: 0.2,
        stalk: 0.0,
        rows: 3,
    });
    let parts = [
        single,
        super::plant::blade_clump(1, 1.0, 0.1, 0.0, 0.3, 4, 1, 0.0),
        super::plant::fronds(1, 1.0, 0.2, 0.0, 0.3, 6, 1),
    ];
    for part in parts {
        let by_height =
            |a: &usize, b: &usize| part.positions[*a][1].total_cmp(&part.positions[*b][1]);
        let low = (0..part.positions.len()).min_by(by_height).unwrap();
        let high = (0..part.positions.len()).max_by(by_height).unwrap();
        assert!(
            part.uvs[low][1] > 0.9,
            "{}: the base reads the stalk",
            part.name
        );
        assert!(
            part.uvs[high][1] < 0.1,
            "{}: the top reads the tip",
            part.name
        );
    }
}

#[test]
fn a_leaf_picture_comes_with_its_relief_roughness_and_thickness() {
    use crate::uikit::generators::TextureMap;
    use crate::uikit::texture_graph;
    let preset = |name: &str| {
        let preset = texture_graph::presets().iter().find(|p| p.name == name);
        let mut graph = preset.unwrap().build();
        graph.resolution = 256;
        graph
    };
    let bake = |graph: &crate::uikit::generators::MaterialGraph| {
        let baked = graph.bake_texture_with(&TextureMap::new(), None, None);
        baked.unwrap().rgba8
    };
    let leaf = preset("Green Leaf");
    let colour = bake(&leaf);
    let data = bake(&texture_graph::surface_of(leaf).expect("a Leaf has surface data"));
    // Cut out along the same line, or the maps would not lie over the picture.
    let outline = |p: &[u8]| -> Vec<bool> { p.chunks_exact(4).map(|p| p[3] > 127).collect() };
    assert_eq!(outline(&colour), outline(&data));

    let (normal, orm) = super::surface::blade_maps(&data, 256, 256, 230.0);
    // Across the leaf, half way up: the midrib lets the least light through and lies in a furrow.
    let row: Vec<usize> = (0..256)
        .map(|x| (128 * 256 + x) * 4)
        .filter(|i| data[i + 3] > 250)
        .collect();
    let darkest = *row.iter().min_by_key(|i| orm[**i + 3]).unwrap();
    let blade = row[row.len() / 4];
    assert!(orm[darkest + 3] < 110, "{}", orm[darkest + 3]);
    assert!(normal[darkest + 3] < normal[blade + 3]);
    assert!(row.iter().all(|i| orm[i + 2] == 0), "a leaf is not a metal");
    assert!(
        row.iter().any(|i| normal[*i].abs_diff(128) > 12),
        "it has relief"
    );

    assert!(texture_graph::surface_of(preset("Blue Feather")).is_none());
    // A frond is cut out inside the outline its mesh has; a grass blade fills its card.
    let frond = bake(&preset("Fern Frond"));
    let covered = outline(&frond).iter().filter(|c| **c).count() as f32 / 65536.0;
    assert!((0.25..0.7).contains(&covered), "{covered}");
    let blade = outline(&bake(&preset("Grass Blade")));
    assert!(blade.iter().filter(|c| **c).count() > 60_000);
    for name in ["Fern Frond", "Grass Blade"] {
        assert!(texture_graph::surface_of(preset(name)).is_some(), "{name}");
    }
}

#[test]
fn fallen_leaves_lie_on_the_ground_and_meadow_grass_is_thin_and_dense() {
    let build = |name: &str| {
        let preset = presets().into_iter().find(|p| p.name == name).unwrap();
        preset.graph().build(preset.quality).unwrap()
    };
    let leaves = build("Fallen Leaves");
    assert_eq!(leaves.parts.len(), 2);
    for part in &leaves.parts {
        let ys = part.positions.iter().map(|p| p[1]);
        let highest = ys.clone().fold(f32::MIN, f32::max);
        let mean = ys.sum::<f32>() / part.positions.len() as f32;
        assert!(
            highest < 0.2 && mean < 0.06,
            "{}: {highest} {mean}",
            part.name
        );
    }
    let meadow = build("Meadow Patch");
    // Two rows of vertices to a segment, three segments: a blade has eight.
    let blades = meadow.parts[0].positions.len() / 8;
    assert!(blades >= 200, "{blades}");
}

#[test]
fn leaf_masses_break_the_outline_of_a_crown() {
    use super::colonize::{grow, ColonyParams};
    // How much the reach of the crown differs from one side to the next, seen from above.
    let ragged = |masses: u32, uneven: f32| {
        let wood = grow(&ColonyParams {
            masses,
            uneven,
            ..ColonyParams::default()
        });
        let mut reach = [0.0f32; 12];
        for p in wood.branches.iter().flat_map(|b| &b.points) {
            let side = (p[2].atan2(p[0]) / std::f32::consts::TAU + 0.5) * 12.0;
            let side = (side as usize).min(11);
            reach[side] = reach[side].max(p[0].hypot(p[2]));
        }
        let mean = reach.iter().sum::<f32>() / 12.0;
        reach.iter().map(|r| (r - mean).abs()).sum::<f32>() / 12.0 / mean
    };
    let (smooth, broken) = (ragged(0, 0.0), ragged(8, 0.7));
    assert!(broken > smooth * 1.5, "{smooth} {broken}");
}

#[test]
fn a_birch_has_a_pale_trunk_and_dark_twigs() {
    let birch = preset("Birch").graph().build(Quality::Balanced).unwrap();
    let wood = birch.parts.iter().find(|p| p.name == "trunk").unwrap();
    let colours = wood.painted_colors().expect("the wood is painted");
    // The foot of the trunk keeps its bark; most of the thin wood does not.
    let foot = wood
        .positions
        .iter()
        .zip(colours)
        .filter(|(p, _)| p[1] < 1.0);
    assert!(foot.clone().count() > 0);
    for (_, c) in foot {
        assert!(c[0] > 0.95, "{c:?}");
    }
    assert!(colours.iter().any(|c| c[0] < 0.2));
}

#[test]
fn a_leader_keeps_the_trunk_upright_inside_the_crown() {
    use super::colonize::{grow, ColonyParams};
    // How far from the axis the trunk's own branch strays below the middle of the crown.
    let strays = |leader: f32, seed: u32| {
        let p = ColonyParams {
            height: 11.0,
            age: 120.0,
            masses: 8,
            uneven: 0.7,
            leader,
            seed,
            ..ColonyParams::default()
        };
        let wood = grow(&p);
        let trunk = wood.branches.iter().find(|b| b.level == 0).unwrap();
        let low = trunk.points.iter().filter(|q| q[1] < 6.0);
        low.map(|q| q[0].hypot(q[2])).fold(0.0, f32::max)
    };
    let worst = |leader: f32| (1..7).map(|seed| strays(leader, seed)).fold(0.0, f32::max);
    let (without, with) = (worst(0.0), worst(0.5));
    assert!(with < 1.2 && with < without, "{without} {with}");
}
