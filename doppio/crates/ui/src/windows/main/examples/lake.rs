//! The Lake: a mountain basin filled with clear, still water over a bed that shelves away from the shore, with boulders in
//! the shallows, reeds on the banks and pines above them. The place to judge water: what is seen through it, the line where
//! it meets the ground and what it mirrors.

use super::{
    field, ground_material, paint, plants, position_of, prefab, rename, rotate, save_the_scene,
    send, step, terrain_param, Act, App, Message, Step, SKY, SKY_FILE,
};
use crate::uikit::panels::{
    nature_generator, performance, terrain_generator, terrain_paint, terrain_vegetation,
    water_generator,
};
use doppio_engine::{Camera, FieldValue};

const SIZE_M: f32 = 800.0;
const HEIGHT_M: f32 = 140.0;
/// The sea level of the Highland Lake preset, as a share of the height: the basin it carves is closed at this level.
const SEA: f32 = 0.07;
const LEVEL_M: f32 = SEA * HEIGHT_M;
/// The middle of the lake the basin holds: the shore is walked from here.
const MIDDLE: [f32; 2] = [77.0, -142.0];
/// What each layer of the terrain wears, from the material library: the layer's word, the material, its name, the size of
/// one tile and the depth of its relief, both in metres, and how much of its colour is kept.
const GROUND: [(&str, &str, &str, f32, f32, f32); 4] = [
    ("mud", "River Pebbles", "Lake Bed", 1.0, 0.02, 1.0),
    ("dirt", "Gravel", "Shore Gravel", 1.5, 0.02, 1.0),
    ("grass", "Meadow Grass", "Meadow", 2.0, 0.02, 1.0),
    // Pale granite in full sun is white: the rock of the mountains is darker.
    ("rock", "Cliff Granite", "Bare Rock", 4.0, 0.05, 0.6),
];
/// How far one sees into the water. Still water leaves no foam on its shore.
const CLARITY_M: f32 = 5.0;
/// The directions the shore is walked in, from the middle of the lake.
const SPOKES: usize = 36;

/// A number of the first node of a kind in the terrain graph, as its parameters panel sets it.
fn terrain_node(op: &'static str, key: &'static str, value: f32) -> Act {
    Box::new(move |app| {
        let nodes = &app.terraingen.graph.nodes;
        let node = &nodes[position_of(nodes, op, |n| n.op == op)?];
        let index = position_of(node.def().params, key, |p| p.key == key)?;
        Ok(Message::TerrainGen(terrain_generator::Edit::SetParam(
            node.id, index, value,
        )))
    })
}

fn water_param(key: &'static str, value: f32) -> Act {
    Box::new(move |app| {
        let output = app
            .watergen
            .graph
            .output_node()
            .ok_or("the graph has no Output node")?;
        let params = crate::uikit::water::find("output")
            .map(|def| def.params)
            .unwrap_or_default();
        let index = position_of(params, key, |p| p.key == key)?;
        Ok(Message::WaterGen(water_generator::Edit::SetParam(
            output, index, value,
        )))
    })
}

/// The height of the ground at (x, z), with the middle of the terrain at the origin.
fn ground(app: &App, x: f32, z: f32) -> Result<f32, String> {
    let (engine, terrain) = app
        .engine
        .as_ref()
        .zip(app.terraingen.placed)
        .ok_or("there is no terrain")?;
    let half = SIZE_M * 0.5;
    engine
        .terrain_height(terrain, x + half, z + half)
        .map_err(|error| format!("the ground has no height there: {error:?}"))
}

/// Walking out from the middle of the lake along `turn`, the first place where the ground is `above` metres over the
/// water (under it, for a negative number). The bank does not rise that far on every side.
fn shore(app: &App, turn: f32, above: f32) -> Option<[f32; 2]> {
    let (sin, cos) = turn.sin_cos();
    (5..SIZE_M as i32)
        .map(|r| [MIDDLE[0] + r as f32 * sin, MIDDLE[1] + r as f32 * cos])
        .take_while(|[x, z]| x.abs().max(z.abs()) < SIZE_M * 0.5 - 8.0)
        .find(|[x, z]| ground(app, *x, *z).is_ok_and(|height| height >= LEVEL_M + above))
}

/// The line `above` metres over the water, round the lake: what the brush is dragged along.
fn shoreline(app: &App, above: f32) -> Result<Vec<[f32; 2]>, String> {
    let line: Vec<[f32; 2]> = (0..=SPOKES)
        .filter_map(|k| {
            let turn = std::f32::consts::TAU * (k % SPOKES) as f32 / SPOKES as f32;
            shore(app, turn, above)
        })
        .collect();
    (line.len() > SPOKES / 2)
        .then_some(line)
        .ok_or_else(|| format!("the bank is {above} m over the water on too few sides"))
}

/// A plant of the shore: a model of the Nature Generator, painted along a line of the bank.
struct Plant {
    preset: &'static str,
    /// How high over the water the brush is dragged, and how wide it is.
    above: f32,
    radius: f32,
    per_ha: f32,
    scale: [f32; 2],
    /// Where it grows, by masks of the terrain: the mask and the four corners of its rule (rises from, to; falls from,
    /// to). With no rule it grows wherever it is painted.
    rules: &'static [(&'static str, [f32; 4])],
}

/// The terrain's `wetness` mask is 1 under the water and falls to 0 a few metres over it: dry ground, and the damp bank
/// without the water.
const DRY: (&str, [f32; 4]) = ("wetness", [0.0, 0.0, 0.05, 0.3]);
const BANK: (&str, [f32; 4]) = ("wetness", [0.3, 0.5, 0.8, 0.9]);
/// Nothing grows on a rock face.
const GENTLE: (&str, [f32; 4]) = ("slope", [0.0, 0.0, 0.3, 0.4]);

/// The biggest first: where two want the same spot, the bigger one has it.
const PLANTS: [Plant; 4] = [
    // Dry ground only.
    Plant {
        preset: "Pine",
        above: 8.0,
        radius: 30.0,
        per_ha: 260.0,
        scale: [0.8, 1.25],
        rules: &[DRY, GENTLE],
    },
    // At the waterline, in the water and out of it.
    Plant {
        preset: "Mossy Rock",
        above: 0.0,
        radius: 8.0,
        per_ha: 260.0,
        scale: [0.35, 1.4],
        rules: &[],
    },
    // The damp bank, not the water.
    Plant {
        preset: "Tall Grass",
        above: 1.5,
        radius: 8.0,
        per_ha: 22_000.0,
        scale: [0.8, 1.5],
        rules: &[BANK, GENTLE],
    },
    Plant {
        preset: "Pebble",
        above: 0.0,
        radius: 5.0,
        per_ha: 9_000.0,
        scale: [0.5, 1.6],
        rules: &[],
    },
];

/// Models the plant, puts it on the terrain's palette with the Nature Generator's **Paint on terrain**, and drags the brush
/// once round the lake.
fn plant(index: usize) -> Step {
    use nature_generator::Edit as Nature;
    use terrain_paint::{BrushAmount, RuleCorner};
    use terrain_vegetation::{Edit, SpeciesNumber as Number};
    let kind = &PLANTS[index];
    let mut acts: Vec<Act> = vec![
        Box::new(|app: &App| {
            position_of(&app.entities, "terrain", |e| e.name == "Lake Basin")
                .map(Message::SelectEntity)
        }),
        Box::new(move |app: &App| {
            position_of(&app.nature.presets, kind.preset, |p| p.name == kind.preset)
                .map(|i| Message::NatureGen(Nature::ApplyPreset(i)))
        }),
        send(Message::NatureGen(Nature::PaintOnTerrain)),
    ];
    acts.extend(
        [
            (Number::Density, kind.per_ha),
            (Number::MinScale, kind.scale[0]),
            (Number::MaxScale, kind.scale[1]),
        ]
        .map(|(number, value)| plants(Edit::Number(number, value))),
    );
    for (rule, (mask, [rise0, rise1, fall1, fall0])) in kind.rules.iter().enumerate() {
        acts.push(plants(Edit::AddRule((*mask).to_owned())));
        // The top corners first: a corner cannot pass the one above it.
        acts.extend(
            [
                (RuleCorner::Fall0, *fall0),
                (RuleCorner::Fall1, *fall1),
                (RuleCorner::Rise1, *rise1),
                (RuleCorner::Rise0, *rise0),
            ]
            .map(|(corner, value)| plants(Edit::Rule(rule, corner, value))),
        );
    }
    acts.push(plants(Edit::Brush(BrushAmount::Radius, kind.radius)));
    acts.push(plants(Edit::Brush(BrushAmount::Strength, 1.0)));
    acts.push(Box::new(move |app: &App| {
        let line = shoreline(app, kind.above)?;
        Ok(Message::TerrainVegetationStroke {
            terrain: None,
            points: line
                .iter()
                .map(|[x, z]| [*x as f64, 0.0, *z as f64])
                .collect(),
        })
    }));
    step(
        format!("model the {} and paint it along the shore", kind.preset),
        acts,
    )
    .expect(move |app| {
        let state = &app.terrain_vegetation;
        let species = state
            .species
            .iter()
            .position(|s| s.name == kind.preset)
            .ok_or_else(|| {
                app.nature
                    .status
                    .clone()
                    .unwrap_or_else(|| format!("the {} is not on the palette", kind.preset))
            })?;
        let (engine, terrain) = app
            .engine
            .as_ref()
            .zip(state.entity)
            .ok_or("there is no terrain")?;
        if state.species[species].rules.len() != kind.rules.len() {
            return Err(state.status.clone().unwrap_or("a rule is missing".into()));
        }
        let [x, z] = shoreline(app, kind.above)?[0];
        let half = SIZE_M * 0.5;
        let painted = engine
            .veg_coverage(terrain, species as u32, x + half, z + half)
            .unwrap_or(0.0);
        (painted > 0.9)
            .then_some(())
            .ok_or_else(|| format!("the {} was not painted on the shore", kind.preset))
    })
}

/// A camera on the spoke `turn`, where the ground is `above` metres over the water, `eye` metres over whichever of the
/// two is higher. It looks at the middle of the lake, turned by `aside` and down by `pitch`.
fn camera(name: &'static str, turn: f32, above: f32, eye: f32, aside: f32, pitch: f32) -> Step {
    let view: Act = Box::new(move |app| {
        let [x, z] = shore(app, turn, above).ok_or("the bank does not rise that far there")?;
        let at = [x, ground(app, x, z)?.max(LEVEL_M) + eye, z];
        let yaw = (MIDDLE[0] - x).atan2(MIDDLE[1] - z) + aside;
        let ahead = super::super::view_direction(yaw, pitch);
        let distance = 2.0;
        Ok(Message::SetCamera(Camera {
            yaw,
            pitch,
            distance,
            focus: [0, 1, 2].map(|k| at[k] + ahead[k] * distance),
        }))
    });
    step(
        format!("place the {name}"),
        vec![
            view,
            prefab("Camera"),
            rename(name),
            send(Message::AlignWithView),
        ],
    )
}

pub(super) fn steps() -> Vec<Step> {
    let mut steps = vec![
        step(
            "shape the basin in the Terrain Generator",
            vec![
                send(Message::ShowTerrainGenerator),
                Box::new(|app: &App| {
                    position_of(&app.terraingen.presets, "Highland Lake preset", |p| {
                        p.name == "Highland Lake"
                    })
                    .map(|i| Message::TerrainGen(terrain_generator::Edit::ApplyPreset(i)))
                }),
                send(Message::TerrainGen(terrain_generator::Edit::SetName(
                    "Lake Basin".to_owned(),
                ))),
                // Ridges down to fifty metres, not to twelve: slopes one can walk, not a field of spikes.
                terrain_node("ridged", "octaves", 4.0),
                // And fewer gullies: at this size every one of them is a groove a few metres wide.
                terrain_node("hydraulic", "droplets", 12.0),
                terrain_param("size_x", SIZE_M),
                terrain_param("size_z", SIZE_M),
                terrain_param("max_height", HEIGHT_M),
                terrain_param("sea", SEA),
                terrain_param("beach", 0.01),
                terrain_param("resolution", 2.0),
            ],
        ),
        step(
            "place the terrain",
            vec![
                send(Message::SetCamera(Camera {
                    focus: [0.0; 3],
                    ..Camera::default()
                })),
                send(Message::TerrainGen(terrain_generator::Edit::Place)),
            ],
        )
        .expect(|app| {
            let placed = app.terraingen.placed.is_some();
            placed.then_some(()).ok_or_else(|| {
                app.terraingen
                    .status
                    .clone()
                    .unwrap_or_else(|| "nothing was placed".to_owned())
            })
        }),
        step(
            "turn layers on in Terrain Paint",
            vec![
                send(Message::ShowTerrainPaint),
                send(Message::TerrainPaint(terrain_paint::Edit::EnableLayers(
                    true,
                ))),
            ],
        ),
    ];
    // The terrain is still the selection: a new material goes to what is selected, and the water keeps its own.
    for (slot, material, name, tile, depth, keeps) in GROUND {
        use terrain_paint::{Edit as Paint, LayerNumber};
        steps.extend(ground_material(material, slot, name));
        let mut acts = vec![
            paint(Paint::LayerNumber(LayerNumber::Tile, tile)),
            paint(Paint::LayerNumber(LayerNumber::Depth, depth)),
        ];
        acts.extend(
            [LayerNumber::TintR, LayerNumber::TintG, LayerNumber::TintB]
                .map(|channel| paint(Paint::LayerNumber(channel, keeps))),
        );
        steps.push(step(format!("set the size and the tint of {name}"), acts));
    }
    steps.extend([
        step(
            "make the water in the Water Generator",
            vec![
                send(Message::ShowWaterGenerator),
                Box::new(|app: &App| {
                    position_of(&app.watergen.presets, "Calm Lake preset", |p| {
                        p.name == "Calm Lake"
                    })
                    .map(|i| Message::WaterGen(water_generator::Edit::ApplyPreset(i)))
                }),
                send(Message::WaterGen(water_generator::Edit::SetName(
                    "Lake".to_owned(),
                ))),
                // Over the whole terrain: what lies under the level is under water.
                water_param("size_x", SIZE_M),
                water_param("size_z", SIZE_M),
                water_param("level", LEVEL_M),
                water_param("clarity", CLARITY_M),
                water_param("shore_foam", 0.0),
            ],
        ),
        step(
            "fill the basin",
            vec![
                // The water is placed where the view looks.
                send(Message::SetCamera(Camera {
                    focus: [0.0, LEVEL_M, 0.0],
                    ..Camera::default()
                })),
                send(Message::WaterGen(water_generator::Edit::Place)),
            ],
        )
        .expect(|app| {
            let status = app.watergen.status.clone().unwrap_or_default();
            if !status.starts_with("Placed") {
                return Err(status);
            }
            let engine = app.engine.as_ref().ok_or("the engine is gone")?;
            let lake = position_of(&app.entities, "lake", |e| e.name == "Lake")?;
            let water = engine
                .water(app.entities[lake].id)
                .map_err(|error| format!("the lake has no water: {error:?}"))?;
            let bed = ground(app, MIDDLE[0], MIDDLE[1])?;
            if bed > LEVEL_M - 2.0 {
                return Err(format!(
                    "the middle of the lake is {} m under the water, not 2",
                    LEVEL_M - bed
                ));
            }
            (water.clarity == CLARITY_M && water.shore_foam == 0.0)
                .then_some(())
                .ok_or_else(|| "the water did not take its clarity".to_owned())
        }),
    ]);
    steps.extend((0..PLANTS.len()).map(plant));
    steps.push(step("light the scene", {
        let mut acts = vec![prefab("Directional Light"), rename("Sun")];
        acts.extend(rotate([-38.0, 150.0, 0.0]));
        acts.push(field("Light", "Intensity", FieldValue::F32(8.0)));
        acts.push(field(
            "Light",
            "Color",
            FieldValue::Color([1.0, 0.95, 0.86, 1.0]),
        ));
        acts
    }));
    steps.push(step(
        "hang the sky",
        vec![
            send(Message::ImportExampleFile {
                path: SKY_FILE.to_owned(),
                bytes: SKY,
            }),
            prefab("Sky"),
            field(
                "Skybox",
                "Custom Texture Path",
                FieldValue::String(format!("Assets/Raw/{SKY_FILE}")),
            ),
            field("Skybox", "Exposure", FieldValue::F32(3.0)),
            field("Skybox", "Ground Bounce", FieldValue::F32(1.0)),
        ],
    ));
    steps.push(step(
        "turn on shadows in the Performance panel",
        vec![send(Message::Performance(performance::Edit::Shadows(true)))],
    ));
    // On the bank, looking across; over the shallows, looking down into them; and from above the pines, over the lake.
    steps.push(camera("Camera · Shore", 0.3, 0.4, 1.6, 0.2, 0.08));
    steps.push(camera("Camera · Shallows", -0.5, -0.4, 2.2, 1.0, 0.5));
    steps.push(
        camera("Camera · Overlook", 3.6, 6.0, 40.0, 0.0, 0.42).expect(|app| {
            let engine = app.engine.as_ref().ok_or("the engine is gone")?;
            let lake = position_of(&app.entities, "lake", |e| e.name == "Lake")?;
            let material = engine
                .entity_material(app.entities[lake].id)
                .unwrap_or_default();
            material
                .contains("Water/")
                .then_some(())
                .ok_or_else(|| format!("the lake wears {material}, not its water material"))
        }),
    );
    steps.push(save_the_scene());
    steps
}
