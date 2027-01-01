//! Builds the example projects by playing editor steps.
//!
//! A step can only send [`Message`]s, the ones the panels send. Whatever an example cannot do that way, a user cannot do
//! either: fix the tool instead of reaching for the engine here. One step runs per viewport tick, so the scene grows in
//! front of the user, and the first step that fails stops the build and says why.

mod blocks;
mod lake;
mod light_room;
mod sun_hall;

use super::{App, LogLevel, Message};
use crate::uikit::example_projects::{self, ExampleInfo};
use crate::uikit::panels::{
    grading, inspector, nature_generator, performance, project_manager, terrain_generator,
    terrain_paint, terrain_path, terrain_vegetation,
};
use crate::uikit::{prefabs, recipe};
use doppio_engine::{Camera, FieldValue};

/// One message, made when its turn comes: it may depend on what the messages before it did.
type Act = Box<dyn Fn(&App) -> Result<Message, String>>;
type Check = Box<dyn Fn(&App) -> Result<(), String>>;
type Busy = fn(&App) -> bool;

pub(super) struct Step {
    label: String,
    acts: Vec<Act>,
    /// Work the acts left on a thread; the step ends when it does.
    busy: Busy,
    check: Check,
}

pub(super) struct Run {
    example: &'static ExampleInfo,
    steps: Vec<Step>,
    next: usize,
    /// The step's name has been on screen for a frame: a step blocks, so its name must be drawn before it runs.
    announced: bool,
    /// Where the log stood when the step was played; `None` before that.
    played: Option<usize>,
    pub error: Option<String>,
}

impl Run {
    pub fn title(&self) -> String {
        format!("Building the {} example", self.example.name)
    }

    pub fn label(&self) -> String {
        let step = self.steps.get(self.next).map_or("Finishing", |s| &s.label);
        let total = self.steps.len();
        format!("Step {} of {total}: {step}", (self.next + 1).min(total))
    }

    pub fn fraction(&self) -> f32 {
        self.next as f32 / self.steps.len().max(1) as f32
    }
}

fn step(label: impl Into<String>, acts: Vec<Act>) -> Step {
    Step {
        label: label.into(),
        acts,
        busy: |_| false,
        check: Box::new(|_| Ok(())),
    }
}

impl Step {
    fn wait_while(mut self, busy: Busy) -> Self {
        self.busy = busy;
        self
    }

    fn expect(mut self, check: impl Fn(&App) -> Result<(), String> + 'static) -> Self {
        self.check = Box::new(check);
        self
    }
}

fn send(message: Message) -> Act {
    Box::new(move |_| Ok(message.clone()))
}

fn paint(edit: terrain_paint::Edit) -> Act {
    send(Message::TerrainPaint(edit))
}

fn path(edit: terrain_path::Edit) -> Act {
    send(Message::TerrainPath(edit))
}

fn plants(edit: terrain_vegetation::Edit) -> Act {
    send(Message::TerrainVegetation(edit))
}

fn position_of<T>(items: &[T], what: &str, is: impl Fn(&T) -> bool) -> Result<usize, String> {
    items
        .iter()
        .position(is)
        .ok_or_else(|| format!("there is no {what}"))
}

/// The Create Entity palette.
fn prefab(label: &'static str) -> Act {
    Box::new(move |_| {
        position_of(prefabs::PREFABS, label, |p| p.label == label).map(Message::CreatePrefab)
    })
}

fn rename(name: &str) -> Act {
    send(Message::Inspector(inspector::Edit::Name(name.to_owned())))
}

/// A field of the selected entity, as the Inspector writes it.
fn field(component: &'static str, name: &'static str, value: FieldValue) -> Act {
    Box::new(move |app| {
        let index = position_of(&app.components, component, |c| c.info.name == component)?;
        let kind = app.components[index].info.type_id;
        let fields = app
            .component_types
            .iter()
            .find(|t| t.id == kind)
            .map(|t| t.fields.as_slice())
            .unwrap_or_default();
        Ok(Message::SetComponentField {
            component: index,
            field: position_of(fields, name, |f| f.name == name)?,
            value: value.clone(),
        })
    })
}

/// Types a rotation (degrees) into the Inspector.
fn rotate(degrees: [f32; 3]) -> Vec<Act> {
    (0..3)
        .map(|axis| {
            send(Message::Inspector(inspector::Edit::TransformText {
                kind: 1,
                axis,
                value: degrees[axis].to_string(),
            }))
        })
        .collect()
}

impl App {
    pub(super) fn build_example(&mut self, index: usize) {
        let Some(example) = example_projects::EXAMPLES.get(index) else {
            return;
        };
        if self.engine.is_none() {
            self.project.error =
                Some("Building an example needs the engine library (libcaffeine-capi)".to_owned());
            return;
        }
        let location = self.project.location.trim().to_owned();
        let name = example_projects::free_name(std::path::Path::new(&location), example);
        self.handle_project(project_manager::Edit::CreateAt {
            name,
            location,
            template: "3D".to_owned(),
        });
        if self.project.error.is_some() {
            return;
        }
        let steps = match example.key {
            "forest" => forest(),
            "lake" => lake::steps(),
            "light_room" => light_room::steps(),
            "sun_hall" => sun_hall::steps(),
            other => unreachable!("no steps for the example {other}"),
        };
        self.example_run = Some(Run {
            example,
            steps,
            next: 0,
            announced: false,
            played: None,
            error: None,
        });
    }

    pub(super) fn refresh_examples(&mut self) {
        let location = std::path::PathBuf::from(self.project.location.trim());
        self.project.examples = example_projects::EXAMPLES
            .iter()
            .map(|example| example_projects::find_built(&location, example))
            .collect();
    }

    /// Plays the next step of the example being built.
    pub(super) fn pump_example(&mut self) {
        let Some(mut run) = self.example_run.take() else {
            return;
        };
        if run.error.is_some() {
            self.example_run = Some(run);
            return;
        }
        if !run.announced {
            run.announced = true;
            self.example_run = Some(run);
            return;
        }
        let Some(step) = run.steps.get(run.next) else {
            self.finish_example(run.example);
            return;
        };
        let outcome = match run.played {
            None => {
                run.played = Some(self.log.len());
                self.play(step)
            }
            Some(_) if (step.busy)(self) => Ok(false),
            Some(logged) => self.judge(step, logged).map(|()| true),
        };
        match outcome {
            Ok(false) => {}
            Ok(true) => {
                run.next += 1;
                run.announced = false;
                run.played = None;
            }
            Err(error) => {
                let message = format!("{}: {error}", run.label());
                self.log(LogLevel::Error, format!("Example stopped. {message}"));
                run.error = Some(message);
            }
        }
        self.example_run = Some(run);
    }

    /// Sends the step's messages. The step is judged on a later tick, once its background work is over.
    fn play(&mut self, step: &Step) -> Result<bool, String> {
        for act in &step.acts {
            let message = act(self)?;
            self.update(message);
        }
        Ok(false)
    }

    fn judge(&self, step: &Step, logged: usize) -> Result<(), String> {
        let failed = self
            .log
            .iter()
            .skip(logged)
            .find(|entry| entry.level == LogLevel::Error);
        match failed {
            Some(entry) => Err(entry.text.clone()),
            None => (step.check)(self),
        }
    }

    fn finish_example(&mut self, example: &'static ExampleInfo) {
        let root = self.project.active.as_ref().map(|p| p.root.clone());
        let marked = root
            .ok_or_else(|| "the project was closed".to_owned())
            .and_then(|root| example_projects::mark_built(&root, example));
        match marked {
            Ok(()) => self.log(
                LogLevel::Action,
                format!("The {} example is ready", example.name),
            ),
            Err(error) => self.log(LogLevel::Error, format!("Example: {error}")),
        }
    }
}

fn save_the_scene() -> Step {
    step("save the scene", vec![send(Message::SaveScene)]).expect(|app| {
        let dirty = app.engine.as_ref().is_some_and(|e| e.is_dirty());
        (!dirty)
            .then_some(())
            .ok_or_else(|| "the scene still has unsaved changes".to_owned())
    })
}

// ------------------------------------------------------------------ Forest

/// Half a kilometre a side: room to paint a wood and leave ground open.
const SIZE_M: f32 = 512.0;

/// Where the footpath runs: its x at a z, metres from the middle.
fn trail_x(z: f32) -> f32 {
    12.0 * (z / 31.0).sin() + 5.0 * (z / 13.0).cos()
}

const CLEARING: [f32; 2] = [30.0, 22.0];

/// Brush strokes where the path stays damp: where along it they start, how far they run, how far to the side they keep
/// (metres), the brush's radius and its strength. Long thin passes over each other: water follows the path, and a single
/// dab of the brush is a round stain.
const DAMP: [[f32; 5]; 18] = [
    [-108.0, 15.0, 0.4, 0.6, 0.35],
    [-104.0, 8.0, -0.3, 0.45, 0.4],
    [-82.0, 19.0, -0.5, 0.55, 0.3],
    [-74.0, 9.0, -0.2, 0.7, 0.35],
    [-60.0, 17.0, 0.5, 0.5, 0.35],
    [-55.0, 8.0, 0.2, 0.7, 0.3],
    [-49.0, 14.0, -0.4, 0.45, 0.4],
    [-30.0, 12.0, 0.4, 0.6, 0.35],
    [-26.0, 5.0, 0.1, 0.5, 0.35],
    [-9.0, 16.0, -0.5, 0.55, 0.35],
    [-4.0, 7.0, -0.2, 0.7, 0.3],
    [6.0, 11.0, 0.5, 0.45, 0.4],
    [24.0, 18.0, 0.3, 0.6, 0.3],
    [31.0, 7.0, 0.0, 0.7, 0.35],
    [52.0, 13.0, -0.4, 0.5, 0.4],
    [57.0, 6.0, -0.1, 0.65, 0.3],
    [80.0, 17.0, 0.4, 0.55, 0.35],
    [86.0, 8.0, 0.1, 0.7, 0.3],
];

/// A preset of the Nature Generator as a species of the terrain.
struct Plant {
    /// What the species is called: two species may grow from one preset.
    name: &'static str,
    preset: &'static str,
    variants: u32,
    per_ha: f32,
    /// The room its trunk needs, metres. Not the crown's: neighbours' crowns touch.
    room: f32,
    scale: [f32; 2],
    distance: f32,
    home: Home,
    /// Multiplies the colour of its materials.
    tint: [f32; 3],
    /// How far each plant strays from it.
    jitter: f32,
}

/// Where a species grows; none grows on the footpath.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Home {
    Forest,
    Clearing,
    Everywhere,
    /// In the forest and over the edges of the path, where the wind leaves things.
    Drifts,
}

#[allow(clippy::too_many_arguments)]
const fn plant(
    preset: &'static str,
    variants: u32,
    per_ha: f32,
    room: f32,
    scale: [f32; 2],
    distance: f32,
    home: Home,
    tint: [f32; 3],
    jitter: f32,
) -> Plant {
    Plant {
        name: preset,
        preset,
        variants,
        per_ha,
        room,
        scale,
        distance,
        home,
        tint,
        jitter,
    }
}

const fn named(name: &'static str, plant: Plant) -> Plant {
    Plant { name, ..plant }
}

/// The biggest first: where two want the same spot, the earlier one gets it.
const PLANTS: [Plant; 14] = [
    plant(
        "Natural Oak",
        4,
        150.0,
        1.7,
        [0.55, 1.45],
        400.0,
        Home::Forest,
        [1.0, 0.92, 0.9],
        0.14,
    ),
    plant(
        "Spruce",
        3,
        70.0,
        1.4,
        [0.5, 1.5],
        400.0,
        Home::Forest,
        [0.86, 0.9, 0.95],
        0.08,
    ),
    plant(
        "Birch",
        3,
        50.0,
        1.2,
        [0.6, 1.3],
        400.0,
        Home::Forest,
        [1.0, 0.98, 0.84],
        0.12,
    ),
    plant(
        "Orchard Tree",
        3,
        25.0,
        1.5,
        [0.8, 1.2],
        400.0,
        Home::Forest,
        [0.98, 0.9, 0.86],
        0.12,
    ),
    plant(
        "Young Tree",
        3,
        160.0,
        0.7,
        [0.5, 1.7],
        200.0,
        Home::Forest,
        [1.0, 0.97, 0.84],
        0.16,
    ),
    plant(
        "Boulder",
        3,
        35.0,
        0.8,
        [0.4, 1.3],
        250.0,
        Home::Everywhere,
        [1.0; 3],
        0.05,
    ),
    plant(
        "Fractured Granite",
        2,
        12.0,
        1.6,
        [0.6, 1.4],
        250.0,
        Home::Forest,
        [1.0; 3],
        0.05,
    ),
    plant(
        "Shrub",
        3,
        260.0,
        0.5,
        [0.6, 1.2],
        130.0,
        Home::Forest,
        [0.98, 0.9, 0.88],
        0.14,
    ),
    plant(
        "Fallen Leaves",
        4,
        7000.0,
        0.3,
        [0.8, 1.2],
        45.0,
        Home::Drifts,
        [1.0; 3],
        0.12,
    ),
    plant(
        "Fern",
        3,
        2200.0,
        0.3,
        [0.7, 1.4],
        80.0,
        Home::Forest,
        [0.98, 0.9, 0.72],
        0.12,
    ),
    plant(
        "Tall Grass",
        2,
        3500.0,
        0.15,
        [0.6, 1.1],
        70.0,
        Home::Everywhere,
        [1.0, 0.93, 0.76],
        0.12,
    ),
    plant(
        "Grass Clump",
        3,
        30000.0,
        0.1,
        [0.7, 1.5],
        60.0,
        Home::Everywhere,
        [0.98, 0.9, 0.74],
        0.12,
    ),
    plant(
        "Meadow Patch",
        3,
        26000.0,
        0.1,
        [0.7, 1.3],
        60.0,
        Home::Clearing,
        [0.96, 0.9, 0.74],
        0.12,
    ),
    // At a low angle a picture of litter is a smear: around the camera the ground is covered with real leaves instead.
    named(
        "Leaf Carpet",
        plant(
            "Fallen Leaves",
            4,
            50000.0,
            0.0, // leaves lie under grass and against trunks
            [0.8, 1.2],
            18.0,
            Home::Drifts,
            [0.74, 0.66, 0.62],
            0.12,
        ),
    ),
];

/// The sky picture the example ships with (ambientCG, CC0).
const SKY: &[u8] = include_bytes!(
    "../../../../../../assets/hdr-assets-texture/DaySkyHDRI069B_1K/DaySkyHDRI069B_1K_TONEMAPPED.jpg"
);
const SKY_FILE: &str = "Sky/day.jpg";

fn terrain_param(key: &'static str, value: f32) -> Act {
    Box::new(move |app| {
        let graph = &app.terraingen.graph;
        let output = graph.output_node().ok_or("the graph has no Output node")?;
        let node = position_of(&graph.nodes, "Output node", |n| n.id == output)?;
        let index = position_of(graph.nodes[node].def().params, key, |p| p.key == key)?;
        Ok(Message::TerrainGen(terrain_generator::Edit::SetParam(
            output, index, value,
        )))
    })
}

/// Makes a material from the library in the Material Generator, bakes it and gives its picture to a terrain layer.
fn ground_material(preset: &'static str, slot: &'static str, name: &'static str) -> Vec<Step> {
    use crate::uikit::material_library;
    use crate::uikit::panels::{material, material_generator::Edit as Graph};
    use terrain_paint::Edit as Paint;
    let bake = step(
        format!("bake {preset} in the Material Generator"),
        vec![
            send(Message::Material(material::Edit::New)),
            send(Message::Material(material::Edit::Name(name.to_owned()))),
            send(Message::OpenGenerator),
            Box::new(move |_: &App| {
                position_of(material_library::presets(), preset, |p| p.name == preset)
                    .map(|i| Message::Generator(Graph::ApplyPreset(i)))
            }),
            send(Message::Generator(Graph::SetResolution(1024))),
            send(Message::Material(material::Edit::Save)),
            send(Message::Generator(Graph::Bake)),
        ],
    )
    .wait_while(|app| app.generator_bake.is_some())
    .expect(|app| baked_picture(app).map(|_| ()));
    let save = step(
        format!("use {name} as the {slot} layer"),
        vec![
            send(Message::Material(material::Edit::Save)),
            send(Message::ShowTerrainPaint),
            Box::new(move |app: &App| {
                layer(app, slot).map(|i| Message::TerrainPaint(Paint::SelectLayer(i)))
            }),
            Box::new(|app: &App| {
                app.material
                    .as_ref()
                    .and_then(|document| document.asset_path.clone())
                    .map(|path| Message::TerrainPaint(Paint::LayerLook(path)))
                    .ok_or_else(|| "the material was not saved".to_owned())
            }),
            paint(Paint::LayerName(name.to_owned())),
        ],
    )
    .expect(|app| {
        let engine = app.engine.as_ref().ok_or("the engine is gone")?;
        for layer in &app.terrain_paint.palette {
            let file = engine.resolve_path(&layer.albedo).unwrap_or_default();
            if !std::path::Path::new(&file).is_file() {
                return Err(format!(
                    "{}: there is no picture {}",
                    layer.name, layer.albedo
                ));
            }
        }
        Ok(())
    });
    vec![bake, save]
}

/// The colour map of the open material.
fn baked_picture(app: &App) -> Result<String, String> {
    app.material
        .as_ref()
        .map(|document| document.surface.albedo_map.clone())
        .filter(|path| !path.is_empty())
        .ok_or_else(|| {
            app.generator_status
                .clone()
                .unwrap_or_else(|| "the material has no picture".to_owned())
        })
}

/// The palette layer whose name holds `word`.
fn layer(app: &App, word: &str) -> Result<usize, String> {
    position_of(&app.terrain_paint.palette, &format!("{word} layer"), |l| {
        l.name.to_lowercase().contains(word)
    })
}

fn forest_plants() -> Vec<Step> {
    use nature_generator::Edit as Nature;
    use terrain_paint::RuleCorner;
    use terrain_vegetation::{Edit, SpeciesNumber as Number};
    let mut steps = Vec::new();
    let modelled = |k: usize| PLANTS[..k].iter().any(|p| p.preset == PLANTS[k].preset);
    for (_, kind) in PLANTS.iter().enumerate().filter(|(k, _)| !modelled(*k)) {
        steps.push(
            step(
                format!("model the {} in the Nature Generator", kind.preset),
                vec![
                    Box::new(|app: &App| {
                        position_of(&app.nature.presets, kind.preset, |p| p.name == kind.preset)
                            .map(|i| Message::NatureGen(Nature::ApplyPreset(i)))
                    }),
                    send(Message::NatureGen(Nature::Export)),
                ],
            )
            .expect(|app| recipe_of(app, kind.preset).map(|_| ())),
        );
    }
    steps.push(step(
        "turn vegetation on",
        vec![
            send(Message::ShowTerrainVegetation),
            plants(Edit::Enable(true)),
        ],
    ));
    for (index, kind) in PLANTS.iter().enumerate() {
        // Everything keeps off the footpath; the forest also keeps off the clearing.
        // The mask, and between which of its values the species thins out: full at the first, gone at the second.
        let masks: &[(&str, f32, f32)] = match kind.home {
            Home::Everywhere => &[("path", 0.1, 0.35)],
            Home::Forest => &[("path", 0.1, 0.35), ("clearing", 0.1, 0.35)],
            Home::Clearing => &[("path", 0.1, 0.35), ("clearing", 0.6, 0.25)],
            Home::Drifts => &[("path", 0.6, 0.95), ("clearing", 0.1, 0.35)],
        };
        let mut acts = vec![
            plants(Edit::AddSpecies),
            plants(Edit::Name(kind.name.to_owned())),
            plants(Edit::RecipeVariants(kind.variants)),
            Box::new(|app: &App| {
                recipe_of(app, kind.preset).map(|p| Message::TerrainVegetation(Edit::Recipe(p)))
            }),
        ];
        for (number, value) in [
            (Number::Density, kind.per_ha),
            (Number::Radius, kind.room),
            (Number::Priority, (PLANTS.len() - index) as f32),
            (Number::MinScale, kind.scale[0]),
            (Number::MaxScale, kind.scale[1]),
            (Number::Distance, kind.distance),
            (Number::TintR, kind.tint[0]),
            (Number::TintG, kind.tint[1]),
            (Number::TintB, kind.tint[2]),
            (Number::Jitter, kind.jitter),
            // What lies on the ground lies along it, also on a slope; what grows stands up.
            (
                Number::Tilt,
                if kind.home == Home::Drifts { 1.0 } else { 0.15 },
            ),
            // The ground is not as smooth as a patch of leaves: they lie on its bumps, not in them.
            (
                Number::Sink,
                if kind.home == Home::Drifts {
                    -0.015
                } else {
                    0.0
                },
            ),
        ] {
            acts.push(plants(Edit::Number(number, value)));
        }
        for (rule, (mask, full, gone)) in masks.iter().enumerate() {
            acts.push(plants(Edit::AddRule((*mask).to_owned())));
            // Gone below the mask's value and full above it, or the other way round.
            let corners = if full > gone {
                [*gone, *full, 1.0, 1.0]
            } else {
                [0.0, 0.0, *full, *gone]
            };
            // The top corners first: a corner cannot pass the one above it.
            for (corner, value) in [
                (RuleCorner::Fall0, corners[3]),
                (RuleCorner::Fall1, corners[2]),
                (RuleCorner::Rise1, corners[1]),
                (RuleCorner::Rise0, corners[0]),
            ] {
                acts.push(plants(Edit::Rule(rule, corner, value)));
            }
        }
        let rules = masks.len();
        steps.push(
            step(format!("plant the {}", kind.name), acts).expect(move |app| {
                let state = &app.terrain_vegetation;
                let species = state
                    .species
                    .get(index)
                    .ok_or("the species was not added")?;
                if species.meshes.len() != kind.variants as usize {
                    return Err(format!(
                        "{} of {} variants were baked",
                        species.meshes.len(),
                        kind.variants
                    ));
                }
                // The panel clamps what it takes: a value out of its range must not pass unnoticed.
                if species.density_per_ha != kind.per_ha
                    || species.priority != (PLANTS.len() - index) as i32
                {
                    return Err("the panel did not take the density or the priority".to_owned());
                }
                let kept = |k: usize| (species.rules[k].fall1, species.rules[k].rise1);
                if species.rules.len() == rules
                    && (0..rules).any(|k| {
                        let (_, full, gone) = masks[k];
                        let (fall, rise) = kept(k);
                        (if full > gone { rise } else { fall }) != full
                    })
                {
                    return Err("the panel did not take the corners of a rule".to_owned());
                }
                if species.rules.len() != rules {
                    return Err(state.status.clone().unwrap_or("a rule is missing".into()));
                }
                Ok(())
            }),
        );
    }
    // Nothing grows yet: a species lives where the brush paints it. The wood stops short of the east side, which stays
    // open ground with grass and stones only.
    steps.push(paint_plants(
        "paint the wood over the hills",
        &[Home::Forest, Home::Drifts],
        80.0,
        true,
    ));
    steps.push(paint_plants(
        "paint the grass and the stones everywhere",
        &[Home::Everywhere, Home::Clearing],
        SIZE_M * 0.5 - 16.0,
        false,
    ));
    steps
}

/// Covers the terrain with every species of these homes in one set of strokes, as the Terrain Vegetation brush does:
/// sweeps from the west side to `east`, one beside the other.
fn paint_plants(label: &str, homes: &'static [Home], east: f32, open_beyond: bool) -> Step {
    use terrain_paint::BrushAmount;
    use terrain_vegetation::Edit;
    const RADIUS: f32 = 80.0;
    let members: Vec<usize> = (0..PLANTS.len())
        .filter(|k| homes.contains(&PLANTS[*k].home))
        .collect();
    let half = SIZE_M * 0.5;
    let mut acts = vec![
        plants(Edit::Tool(doppio_engine::VegTool::Cover)),
        plants(Edit::Select(members[0])),
        plants(Edit::Brush(BrushAmount::Radius, RADIUS)),
        plants(Edit::Brush(BrushAmount::Strength, 1.0)),
    ];
    // The others are laid down by the same strokes.
    acts.extend(members[1..].iter().map(|k| plants(Edit::Also(*k, true))));
    let rows = (SIZE_M / RADIUS).ceil() as i32;
    for row in 0..=rows {
        let z = (-half + row as f32 * RADIUS).min(half);
        let stops = ((east + half) / (RADIUS * 0.5)).ceil() as i32;
        acts.push(send(Message::TerrainVegetationStroke {
            terrain: None,
            points: (0..=stops)
                .map(|k| {
                    let x = (-half + k as f32 * RADIUS * 0.5).min(east);
                    [x as f64, 0.0, z as f64]
                })
                .collect(),
        }));
    }
    acts.extend(members[1..].iter().map(|k| plants(Edit::Also(*k, false))));
    step(label, acts).expect(move |app| {
        let (engine, terrain) = app
            .engine
            .as_ref()
            .zip(app.terrain_vegetation.entity)
            .ok_or("there is no terrain")?;
        for index in &members {
            let painted = |x: f32, z: f32| {
                engine
                    .veg_coverage(terrain, *index as u32, x + half, z + half)
                    .unwrap_or(0.0)
            };
            let name = PLANTS[*index].name;
            if painted(0.0, 0.0) < 0.95 || painted(-half + 20.0, half - 20.0) < 0.95 {
                return Err(format!("the {name} was not painted over the hills"));
            }
            if open_beyond && painted(half - 30.0, 0.0) > 0.0 {
                return Err(format!("the {name} was painted on the open side"));
            }
        }
        Ok(())
    })
}

/// The recipe the Nature Generator saved for a preset, as the asset list names it.
fn recipe_of(app: &App, preset: &str) -> Result<String, String> {
    let file = recipe::file_name(&crate::uikit::nature::slug(preset), recipe::Kind::Nature);
    app.assets
        .iter()
        .find(|asset| asset.relative_path.rsplit('/').next() == Some(file.as_str()))
        .map(|asset| asset.relative_path.clone())
        .ok_or_else(|| {
            app.nature
                .status
                .clone()
                .unwrap_or_else(|| format!("{file} was not saved"))
        })
}

/// The viewport as someone `eye` metres above the ground sees it from (x, z), looking along `yaw` and down by `pitch`.
fn stand(x: f32, z: f32, eye: f32, yaw: f32, pitch: f32) -> Act {
    Box::new(move |app| {
        let ground = app
            .terrain_vegetation
            .entity
            .zip(app.engine.as_ref())
            .and_then(|(terrain, engine)| {
                // The engine measures from the terrain's corner; the scene has its middle at the origin.
                let half = SIZE_M * 0.5;
                engine.terrain_height(terrain, x + half, z + half).ok()
            })
            .ok_or("there is no ground to stand on")?;
        let distance = 2.0;
        let at = [x, ground + eye, z];
        let ahead = super::view_direction(yaw, pitch);
        Ok(Message::SetCamera(Camera {
            yaw,
            pitch,
            distance,
            focus: [0, 1, 2].map(|k| at[k] + ahead[k] * distance),
        }))
    })
}

fn camera(name: &'static str, x: f32, z: f32, eye: f32, yaw: f32, pitch: f32) -> Step {
    step(
        format!("place the {name}"),
        vec![
            stand(x, z, eye, yaw, pitch),
            prefab("Camera"),
            rename(name),
            send(Message::AlignWithView),
        ],
    )
}

fn forest() -> Vec<Step> {
    use terrain_paint::{BrushAmount, Edit as Paint};
    use terrain_path::Edit as Path;
    let mut steps = vec![
        step(
            "shape the hills in the Terrain Generator",
            vec![
                send(Message::ShowTerrainGenerator),
                Box::new(|app: &App| {
                    position_of(&app.terraingen.presets, "Rolling Hills preset", |p| {
                        p.name == "Rolling Hills"
                    })
                    .map(|i| Message::TerrainGen(terrain_generator::Edit::ApplyPreset(i)))
                }),
                send(Message::TerrainGen(terrain_generator::Edit::SetName(
                    "Forest Floor".to_owned(),
                ))),
                terrain_param("size_x", SIZE_M),
                terrain_param("size_z", SIZE_M),
                terrain_param("max_height", 24.0),
                terrain_param("resolution", 1.0),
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
                paint(Paint::EnableLayers(true)),
            ],
        )
        .expect(|app| {
            let layers = app.terrain_paint.palette.len();
            (layers >= 4)
                .then_some(())
                .ok_or_else(|| format!("the palette has {layers} layers, not 4"))
        }),
    ];
    // Leaves lie loose, soil is trodden flat: grass, rock, dirt and mud of the palette, in metres of relief.
    for (index, depth) in [0.015, 0.04, 0.015, 0.012].into_iter().enumerate() {
        steps.push(step(
            format!("set the size of layer {}", index + 1),
            vec![
                paint(Paint::SelectLayer(index)),
                paint(Paint::LayerNumber(terrain_paint::LayerNumber::Tile, 1.5)),
                paint(Paint::LayerNumber(terrain_paint::LayerNumber::Depth, depth)),
            ],
        ));
    }
    steps.extend(ground_material("Forest Floor", "mud", "Leaf Litter"));
    steps.extend(ground_material("Trodden Path", "dirt", "Footpath"));
    steps.push(step(
        "add a layer for damp soil",
        vec![
            paint(Paint::AddLayerWith {
                name: "damp".to_owned(),
                albedo: String::new(),
                tint: [1.0; 3],
                tile_size_m: 1.5,
            }),
            paint(Paint::LayerNumber(terrain_paint::LayerNumber::Depth, 0.012)),
        ],
    ));
    steps.extend(ground_material("Damp Path", "damp", "Damp Soil"));
    steps.extend(ground_material("Dead Grass", "grass", "Clearing Grass"));
    steps.extend(ground_material("Cliff Granite", "rock", "Bare Rock"));
    let [cx, cz] = CLEARING;
    steps.push(
        step(
            "paint the clearing as a mask",
            vec![
                paint(Paint::MakeMask {
                    name: "clearing".to_owned(),
                    from: None,
                }),
                paint(Paint::SelectMask("clearing".to_owned())),
                paint(Paint::MaskTarget(true)),
                paint(Paint::MaskValue(1.0)),
                paint(Paint::Brush(BrushAmount::Radius, 13.0)),
                paint(Paint::Brush(BrushAmount::Strength, 1.0)),
                send(Message::TerrainPaintStroke {
                    terrain: None,
                    points: [(-5.0, -4.0), (5.0, -1.0), (2.0, 6.0), (-5.0, 3.0)]
                        .map(|(x, z)| [(cx + x) as f64, 0.0, (cz + z) as f64])
                        .to_vec(),
                }),
                paint(Paint::MaskTarget(false)),
            ],
        )
        .expect(|app| {
            position_of(&app.terrain_paint.masks, "clearing mask", |m| {
                m.name == "clearing"
            })
            .map(|_| ())
        }),
    );
    // Litter everywhere, rock where it is steep, grass where the light comes in.
    steps.push(
        step(
            "layer the ground by rules",
            vec![
                Box::new(|app: &App| {
                    layer(app, "rock").map(|i| Message::TerrainPaint(Paint::SelectLayer(i)))
                }),
                paint(Paint::AddRule("slope".to_owned())),
                Box::new(|app: &App| {
                    layer(app, "grass").map(|i| Message::TerrainPaint(Paint::SelectLayer(i)))
                }),
                paint(Paint::AddRule("clearing".to_owned())),
                Box::new(|app: &App| {
                    layer(app, "litter").map(|i| Message::TerrainPaint(Paint::Fallback(i)))
                }),
                paint(Paint::ApplyRules),
            ],
        )
        .expect(|app| {
            let rules = app.terrain_paint.rules.len();
            (rules == 2)
                .then_some(())
                .ok_or_else(|| format!("{rules} of 2 rules were added"))
        }),
    );
    let mut acts = vec![
        send(Message::ShowTerrainPath),
        path(Path::Preset(0)),
        Box::new(|app: &App| {
            layer(app, "footpath").map(|i| Message::TerrainPath(Path::Layer(Some(i))))
        }),
        path(Path::WriteMask(true)),
        path(Path::MaskName("path".to_owned())),
    ];
    acts.extend((-12..=12).map(|i| {
        let z = i as f32 * 20.0;
        path(Path::AddPoint {
            world: [trail_x(z) as f64, 0.0, z as f64],
        })
    }));
    acts.push(path(Path::Apply));
    steps.push(
        step("lay the footpath with Terrain Path", acts).expect(|app| {
            position_of(&app.terrain_paint.masks, "path mask", |m| m.name == "path").map(|_| ())
        }),
    );
    steps.push(step("paint the damp stretches of the path", {
        let mut acts: Vec<Act> = vec![
            send(Message::ShowTerrainPaint),
            Box::new(|app: &App| {
                layer(app, "damp").map(|i| Message::TerrainPaint(Paint::SelectLayer(i)))
            }),
        ];
        for [z, length, aside, radius, strength] in DAMP {
            acts.push(paint(Paint::Brush(BrushAmount::Radius, radius)));
            acts.push(paint(Paint::Brush(BrushAmount::Strength, strength)));
            let points = (0..=12).map(|k| {
                let z = z + length * k as f32 / 12.0;
                let wander = 0.3 * (z * 1.7).sin() + 0.2 * (z * 0.63 + aside * 9.0).sin();
                [(trail_x(z) + aside + wander) as f64, 0.0, z as f64]
            });
            acts.push(send(Message::TerrainPaintStroke {
                terrain: None,
                points: points.collect(),
            }));
        }
        acts
    }));
    steps.extend(forest_plants());
    steps.push(step("light the scene", {
        let mut acts = vec![prefab("Directional Light"), rename("Sun")];
        acts.extend(rotate([-42.0, -60.0, 0.0]));
        acts.push(field("Light", "Intensity", FieldValue::F32(8.0)));
        acts.push(field(
            "Light",
            "Color",
            FieldValue::Color([1.0, 0.94, 0.84, 1.0]),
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
            field("Skybox", "Canopy Shade", FieldValue::F32(0.25)),
        ],
    ));
    steps.push(step(
        "turn on shadows in the Performance panel",
        vec![send(Message::Performance(performance::Edit::Shadows(true)))],
    ));
    steps.push(step(
        "grade the picture in the Color Grading tab",
        vec![
            send(Message::Grading(grading::Edit::Add)),
            send(Message::Grading(grading::Edit::Preset(1))),
        ],
    ));
    steps.push(camera("Camera · Canopy", -70.0, -100.0, 34.0, 0.55, 0.28));
    // From the open side, along the line where the brush stopped.
    steps.push(camera("Camera · Edge", 178.0, -210.0, 7.0, 0.0, 0.1));
    steps.push(camera(
        "Camera · Undergrowth",
        trail_x(8.0),
        8.0,
        1.0,
        -0.35,
        0.0,
    ));
    steps.push(camera(
        "Camera · Clearing",
        cx - 9.0,
        cz - 10.0,
        1.9,
        0.75,
        -0.12,
    ));
    steps.push(camera(
        "Camera · Trail",
        trail_x(-62.0),
        -62.0,
        1.8,
        0.25,
        0.0,
    ));
    steps.push(save_the_scene());
    steps
}

impl App {
    /// Drops a file that ships with Doppio into the project, as if the user had dragged it into Assets.
    pub(super) fn import_example_file(&mut self, path: &str, bytes: &[u8]) {
        let outcome = self
            .asset_root_dir()
            .ok_or_else(|| "no project is open".to_owned())
            .and_then(|root| {
                let file = root.join(path);
                let folder = file.parent().unwrap_or(&root);
                std::fs::create_dir_all(folder)
                    .and_then(|()| std::fs::write(&file, bytes))
                    .map_err(|error| error.to_string())
            });
        match outcome {
            Ok(()) => {
                self.refresh_assets();
                self.log(LogLevel::Action, format!("Imported {path}"));
            }
            Err(error) => self.log(LogLevel::Error, format!("Import {path}: {error}")),
        }
    }
}
