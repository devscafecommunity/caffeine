//! Terrain Vegetation panel: the species palette of a terrain and the brush that paints it on the ground.
//!
//! The palette works like a colour picker: pick a species, drag on the terrain, and it grows where the brush went. What
//! is painted is where the species lives; the engine arranges the plants there from the seed, with the room each needs, so
//! nothing overlaps. Nothing places itself here: a whole world grown by rules is the World Composer's work.
//!
//! A pure view. The vegetation lives in the engine (`doppio_engine::VegSpecies`); the app
//! (`windows/main/terrainvegetation.rs`) reads it, applies every edit through the engine's species calls and records one
//! undo step (a slider drag folds into one), and a stroke goes through the same mouse path as sculpting and painting. The
//! panel draws what it is given and reports an [`Edit`].

use super::terrain_paint::{BrushAmount, RuleCorner};
use crate::uikit::components::{
    button, checkbox, dropdown, palette_row, scroll, slider, status, text_field,
};
use crate::uikit::id::{self, UiId};
use crate::uikit::theme::{self, ChipTone};
use doppio_engine::{VegAdaptTarget, VegInfo, VegSpecies, VegTool};
use iced::widget::{column, container, row, text};
use iced::{Element, Length};
use std::collections::HashSet;
use std::rc::Rc;

/// The masks a species rule can name.
pub const RULE_MASKS: [&str; 3] = ["slope", "height", "curvature"];

/// A number of the selected species.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SpeciesNumber {
    Density,
    Radius,
    Priority,
    MinScale,
    MaxScale,
    Tilt,
    Sink,
    Jitter,
    TintR,
    TintG,
    TintB,
    Distance,
}

impl SpeciesNumber {
    pub const ALL: [SpeciesNumber; 12] = [
        SpeciesNumber::Density,
        SpeciesNumber::Radius,
        SpeciesNumber::Priority,
        SpeciesNumber::MinScale,
        SpeciesNumber::MaxScale,
        SpeciesNumber::Tilt,
        SpeciesNumber::Sink,
        SpeciesNumber::Jitter,
        SpeciesNumber::TintR,
        SpeciesNumber::TintG,
        SpeciesNumber::TintB,
        SpeciesNumber::Distance,
    ];

    pub fn key(self) -> &'static str {
        match self {
            SpeciesNumber::Density => "density",
            SpeciesNumber::Radius => "radius",
            SpeciesNumber::Priority => "priority",
            SpeciesNumber::MinScale => "min_scale",
            SpeciesNumber::MaxScale => "max_scale",
            SpeciesNumber::Tilt => "tilt",
            SpeciesNumber::Sink => "sink",
            SpeciesNumber::Jitter => "tint_jitter",
            SpeciesNumber::TintR => "tint_r",
            SpeciesNumber::TintG => "tint_g",
            SpeciesNumber::TintB => "tint_b",
            SpeciesNumber::Distance => "distance",
        }
    }

    pub fn from_key(key: &str) -> Option<SpeciesNumber> {
        let wanted = key.to_lowercase().replace('-', "_");
        SpeciesNumber::ALL.into_iter().find(|n| n.key() == wanted)
    }

    pub fn label(self) -> &'static str {
        match self {
            SpeciesNumber::Density => "Per hectare",
            SpeciesNumber::Radius => "Room (m)",
            SpeciesNumber::Priority => "Priority",
            SpeciesNumber::MinScale => "Smallest",
            SpeciesNumber::MaxScale => "Largest",
            SpeciesNumber::Tilt => "Lean to ground",
            SpeciesNumber::Sink => "Sink (m)",
            SpeciesNumber::Jitter => "Colour jitter",
            SpeciesNumber::TintR => "Tint red",
            SpeciesNumber::TintG => "Tint green",
            SpeciesNumber::TintB => "Tint blue",
            SpeciesNumber::Distance => "Drawn to (m)",
        }
    }

    pub fn range(self) -> std::ops::RangeInclusive<f32> {
        match self {
            SpeciesNumber::Density => 0.0..=50000.0,
            SpeciesNumber::Radius => 0.0..=30.0,
            SpeciesNumber::Priority => -100.0..=100.0,
            SpeciesNumber::MinScale | SpeciesNumber::MaxScale => 0.05..=20.0,
            SpeciesNumber::Tilt | SpeciesNumber::Jitter => 0.0..=1.0,
            SpeciesNumber::Sink => -2.0..=5.0,
            SpeciesNumber::TintR | SpeciesNumber::TintG | SpeciesNumber::TintB => 0.0..=1.0,
            SpeciesNumber::Distance => 10.0..=2000.0,
        }
    }

    pub fn step(self) -> f32 {
        match self {
            SpeciesNumber::Density => 5.0,
            SpeciesNumber::Priority => 1.0,
            SpeciesNumber::Distance => 5.0,
            SpeciesNumber::Radius
            | SpeciesNumber::MinScale
            | SpeciesNumber::MaxScale
            | SpeciesNumber::Sink => 0.05,
            _ => 0.01,
        }
    }

    pub fn id(self) -> UiId {
        match self {
            SpeciesNumber::Density => id::TV_DENSITY,
            SpeciesNumber::Radius => id::TV_RADIUS,
            SpeciesNumber::Priority => id::TV_PRIORITY,
            SpeciesNumber::MinScale => id::TV_SCALE_MIN,
            SpeciesNumber::MaxScale => id::TV_SCALE_MAX,
            SpeciesNumber::Tilt => id::TV_TILT,
            SpeciesNumber::Sink => id::TV_SINK,
            SpeciesNumber::Jitter => id::TV_JITTER,
            SpeciesNumber::TintR => id::TV_TINT_R,
            SpeciesNumber::TintG => id::TV_TINT_G,
            SpeciesNumber::TintB => id::TV_TINT_B,
            SpeciesNumber::Distance => id::TV_DISTANCE,
        }
    }

    pub fn get(self, s: &VegSpecies) -> f32 {
        match self {
            SpeciesNumber::Density => s.density_per_ha,
            SpeciesNumber::Radius => s.radius_m,
            SpeciesNumber::Priority => s.priority as f32,
            SpeciesNumber::MinScale => s.min_scale,
            SpeciesNumber::MaxScale => s.max_scale,
            SpeciesNumber::Tilt => s.tilt,
            SpeciesNumber::Sink => s.sink_m,
            SpeciesNumber::Jitter => s.tint_jitter,
            SpeciesNumber::TintR => s.tint[0],
            SpeciesNumber::TintG => s.tint[1],
            SpeciesNumber::TintB => s.tint[2],
            SpeciesNumber::Distance => s.max_distance_m,
        }
    }

    /// Writes `value` kept inside the range; the largest scale never goes under the smallest.
    pub fn set(self, s: &mut VegSpecies, value: f32) {
        let range = self.range();
        let value = value.clamp(*range.start(), *range.end());
        match self {
            SpeciesNumber::Density => s.density_per_ha = value,
            SpeciesNumber::Radius => s.radius_m = value,
            SpeciesNumber::Priority => s.priority = value.round() as i32,
            SpeciesNumber::MinScale => {
                s.min_scale = value;
                s.max_scale = s.max_scale.max(value);
            }
            SpeciesNumber::MaxScale => {
                s.max_scale = value;
                s.min_scale = s.min_scale.min(value);
            }
            SpeciesNumber::Tilt => s.tilt = value,
            SpeciesNumber::Sink => s.sink_m = value,
            SpeciesNumber::Jitter => s.tint_jitter = value,
            SpeciesNumber::TintR => s.tint[0] = value,
            SpeciesNumber::TintG => s.tint[1] = value,
            SpeciesNumber::TintB => s.tint[2] = value,
            SpeciesNumber::Distance => s.max_distance_m = value,
        }
    }
}

/// A change the panel asks for.
/// The parts of the tab that open and close. The palette and the brush are always open.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Section {
    Species,
    Rules,
    Adapt,
    Arrangement,
    Terrain,
}

impl Section {
    /// What is seldom touched starts closed, so the palette and the brush fit without scrolling.
    pub const CLOSED_AT_FIRST: [Section; 4] = [
        Section::Rules,
        Section::Adapt,
        Section::Arrangement,
        Section::Terrain,
    ];

    pub fn key(self) -> &'static str {
        match self {
            Section::Species => "species",
            Section::Rules => "rules",
            Section::Adapt => "adapt",
            Section::Arrangement => "arrangement",
            Section::Terrain => "terrain",
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Edit {
    Active(bool),
    /// Opens or closes a section of the tab.
    ToggleSection(Section),
    /// Vegetation on or off for the terrain.
    Enable(bool),
    Select(usize),
    AddSpecies,
    /// Adds a species with these settings (the agent action; the panel's button adds a plain one).
    AddSpeciesWith {
        name: String,
        meshes: Vec<String>,
        tint: [f32; 3],
        density_per_ha: f32,
        radius_m: f32,
    },
    AddSpeciesFromAsset,
    AddVariantFromAsset,
    /// Appends a variant by project path (the agent action).
    AddVariant(String),
    RemoveVariant(usize),
    RemoveSpecies,
    Name(String),
    Material(String),
    Number(SpeciesNumber, f32),
    Procedural(bool),
    /// The species grows only where the brush painted it (on also turns its growth on).
    Painted(bool),
    Visible(bool),
    /// The recipe the species' variants are baked from (a project path); setting it bakes at once.
    Recipe(String),
    /// How many variants (1 to 8) a bake makes.
    RecipeVariants(u32),
    /// Bakes the selected species' recipe now.
    BakeRecipe,
    /// Bakes again every species whose recipe file changed since it was baked.
    SyncRecipes,
    /// Adds an adaptation by a mask: scale (`tint` false) or colour.
    AddAdapt {
        mask: String,
        tint: bool,
    },
    /// Adds an adaptation with its two ends set (the agent action; the panel adds one that changes nothing).
    AddAdaptWith {
        mask: String,
        tint: bool,
        at0: [f32; 3],
        at1: [f32; 3],
    },
    RemoveAdapt(usize),
    /// A number of an adaptation: `at1` false is the value at mask 0, true at mask 1; `channel` 0 is the scale or red.
    AdaptValue {
        index: usize,
        at1: bool,
        channel: usize,
        value: f32,
    },
    AddRule(String),
    RemoveRule(usize),
    Rule(usize, RuleCorner, f32),
    Tool(VegTool),
    /// Paint area: this species (palette index) is painted together with the selected one, or no longer.
    Also(usize, bool),
    Brush(BrushAmount, f32),
    Per100(f32),
    Amount(f32),
    /// Erase, scale...: act on this species only (-1 for all).
    Only(i32),
    Respect(bool),
    Shared(bool),
    Seed(u64),
    Reseed,
    Bake,
    Rederive,
}

pub struct View<'a> {
    pub active: bool,
    pub terrain: Option<&'a str>,
    pub info: Option<VegInfo>,
    pub species: &'a [VegSpecies],
    pub selected: usize,
    pub tool: VegTool,
    /// The species (palette indices) painted together with the selected one.
    pub also: &'a [usize],
    /// The sections that are closed.
    pub collapsed: &'a HashSet<Section>,
    pub radius: f32,
    pub strength: f32,
    pub spacing: f32,
    pub per_100m2: f32,
    pub amount: f32,
    pub only: i32,
    pub respect_rules: bool,
    pub shared_shape: bool,
    pub seed: u64,
    /// The terrain's masks (slope, height, curvature and the stored ones), for the adaptations.
    pub masks: &'a [String],
    pub recipe_variants: u32,
    pub status: Option<&'a str>,
}

/// The one-line summary under the panel title.
pub fn summary(active: bool, info: Option<VegInfo>) -> String {
    match info {
        Some(info) if info.enabled => format!(
            "{} · {} species",
            if active { "On" } else { "Off" },
            info.species_count
        ),
        _ => "vegetation off".to_owned(),
    }
}

fn card<'a, Message: 'a>(title: &'a str, body: Element<'a, Message>) -> Element<'a, Message> {
    container(column![text(title).size(11).color(theme::TEXT), body].spacing(5))
        .padding([6, 8])
        .width(Length::Fill)
        .style(theme::component_card)
        .into()
}

/// A card that opens and closes on its header.
fn section<'a, Message: Clone + 'a>(
    collapsed: &HashSet<Section>,
    section: Section,
    title: &'a str,
    body: Element<'a, Message>,
    toggle: Message,
) -> Element<'a, Message> {
    crate::uikit::components::card::view(
        title,
        "",
        collapsed.contains(&section),
        id::terrain_vegetation_section(section.key()).into(),
        container(body).padding([5, 8]).into(),
        toggle,
    )
}

fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / (1024.0 * 1024.0))
}

pub fn view<'a, Message: Clone + 'a>(
    view: View<'a>,
    on_edit: impl Fn(Edit) -> Message + 'a,
) -> Element<'a, Message> {
    let emit: Rc<dyn Fn(Edit) -> Message + 'a> = Rc::new(on_edit);
    let mut content = column![].spacing(6).width(Length::Fill);

    let Some(terrain) = view.terrain else {
        content = content.push(status::note(
            "No terrain in the scene. Add one from the Hierarchy's + menu, then select it.",
        ));
        return scroll::vertical(container(content).padding(8)).into();
    };
    let enabled = view.info.is_some_and(|info| info.enabled);

    let active_emit = emit.clone();
    content = content.push(
        row![
            status::chip(
                if view.active { "Planting" } else { "Off" },
                if view.active {
                    ChipTone::Success
                } else {
                    ChipTone::Neutral
                },
            ),
            checkbox::inline(id::TV_ACTIVE, "Brush on", view.active, move |on| {
                active_emit(Edit::Active(on))
            },),
        ]
        .spacing(8)
        .align_y(iced::Alignment::Center),
    );
    if !enabled {
        let enable_emit = emit.clone();
        content = content.push(card(
            "Vegetation",
            column![
                text(format!(
                    "{terrain} has no vegetation yet. Turning it on gives it a palette of species (trees, plants, rocks): pick one and paint it on the ground. The plants are arranged for you where you painted, with room between them. They are terrain data, not entities."
                ))
                .size(10)
                .color(theme::TEXT_MUTED),
                button::primary(id::TV_ENABLE, "Turn on vegetation", enable_emit(Edit::Enable(true))),
            ]
            .spacing(6)
            .into(),
        ));
        if let Some(note) = view.status {
            content = content.push(status::note(note));
        }
        return scroll::vertical(container(content).padding(8)).into();
    }

    // The palette.
    let info = view.info.unwrap_or_default();
    let mut list = column![].spacing(2);
    for (index, species) in view.species.iter().enumerate() {
        let select_emit = emit.clone();
        let detail = format!(
            "{}{}{}",
            match (species.procedural, species.painted) {
                (true, true) => "painted",
                (true, false) => "everywhere",
                (false, _) => "by hand",
            },
            if species.manual_instances > 0 {
                format!(" · {} placed", species.manual_instances)
            } else {
                String::new()
            },
            if species.visible { "" } else { " · hidden" }
        );
        list = list.push(palette_row::view(
            id::terrain_vegetation_species(index),
            index,
            &species.name,
            species.tint,
            &detail,
            view.selected == index,
            select_emit(Edit::Select(index)),
        ));
    }
    let add_emit = emit.clone();
    let add_asset_emit = emit.clone();
    let disable_emit = emit.clone();
    let palette = column![
        list,
        row![
            button::primary(id::TV_ADD, "Add species", add_emit(Edit::AddSpecies)),
            button::compact(
                id::TV_ADD_ASSET,
                "From selected asset",
                add_asset_emit(Edit::AddSpeciesFromAsset)
            ),
        ]
        .spacing(6),
    ]
    .spacing(5);
    content = content.push(card("Species", palette.into()));

    // The brush.
    let names: Vec<String> = std::iter::once("All species".to_owned())
        .chain(
            view.species
                .iter()
                .enumerate()
                .map(|(i, s)| format!("{i}  {}", s.name)),
        )
        .collect();
    let only_lookup = names.clone();
    let only_emit = emit.clone();
    let tool_options: Vec<String> = VegTool::ALL.iter().map(|t| t.label().to_owned()).collect();
    let tool_lookup = tool_options.clone();
    let tool_emit = emit.clone();
    let respect_emit = emit.clone();
    let shared_emit = emit.clone();
    let mut brush = column![dropdown::property(
        id::TV_TOOL,
        "Tool",
        tool_options,
        Some(view.tool.label().to_owned()),
        move |picked: String| {
            tool_emit(Edit::Tool(
                tool_lookup
                    .iter()
                    .position(|o| *o == picked)
                    .map_or(VegTool::Paint, |i| VegTool::ALL[i]),
            ))
        },
    )]
    .spacing(4);
    if !matches!(view.tool, VegTool::Paint | VegTool::Cover) {
        brush = brush.push(dropdown::property(
            id::TV_ONLY,
            "Acts on",
            names.clone(),
            names.get((view.only + 1).max(0) as usize).cloned(),
            move |picked: String| {
                only_emit(Edit::Only(
                    only_lookup
                        .iter()
                        .position(|n| *n == picked)
                        .map_or(-1, |i| i as i32 - 1),
                ))
            },
        ));
    }
    for (amount, value, slider_id) in [
        (BrushAmount::Radius, view.radius, id::TV_BRADIUS),
        (BrushAmount::Strength, view.strength, id::TV_BSTRENGTH),
        (BrushAmount::Spacing, view.spacing, id::TV_BSPACING),
    ] {
        let amount_emit = emit.clone();
        brush = brush.push(slider::property_step(
            slider_id,
            amount.label(),
            amount.range(),
            value,
            amount.step(),
            move |v| amount_emit(Edit::Brush(amount, v)),
        ));
    }
    if matches!(view.tool, VegTool::Cover) {
        // Only what stops the brush is said: a species that cannot be painted, or none to paint.
        let blocked = match view.species.get(view.selected) {
            Some(species) if species.procedural && species.painted => None,
            Some(species) => Some(format!(
                "{} is not a painted species: press Grow only where painted.",
                species.name
            )),
            None => Some("Add a species to paint.".to_owned()),
        };
        if let Some(blocked) = blocked {
            brush = brush.push(text(blocked).size(10).color(theme::WARNING));
        }
        // A mixed wood in one stroke: the other painted species the brush lays down with the selected one.
        let others: Vec<usize> = (0..view.species.len())
            .filter(|i| {
                *i != view.selected && view.species[*i].procedural && view.species[*i].painted
            })
            .collect();
        if !others.is_empty() {
            brush = brush.push(
                text("Painted together with it")
                    .size(10)
                    .color(theme::TEXT_MUTED),
            );
        }
        for index in others {
            let also_emit = emit.clone();
            brush = brush.push(checkbox::property(
                id::terrain_vegetation_also(index),
                view.species[index].name.clone(),
                view.also.contains(&index),
                move |on| also_emit(Edit::Also(index, on)),
            ));
        }
    }
    if matches!(view.tool, VegTool::Paint) {
        let per_emit = emit.clone();
        brush = brush.push(slider::property_step(
            id::TV_PER100,
            "Per 100 m2",
            0.0..=100.0,
            view.per_100m2,
            0.1,
            move |v| per_emit(Edit::Per100(v)),
        ));
        brush = brush.push(checkbox::property(
            id::TV_RESPECT,
            "Only where the species' rules allow",
            view.respect_rules,
            move |on| respect_emit(Edit::Respect(on)),
        ));
    }
    if matches!(view.tool, VegTool::Scale | VegTool::Rotate) {
        let amount_emit = emit.clone();
        let (label, range) = if matches!(view.tool, VegTool::Scale) {
            ("Scale by", -1.0..=2.0)
        } else {
            ("Turn (deg)", -180.0..=180.0)
        };
        brush = brush.push(slider::property_step(
            id::TV_AMOUNT,
            label,
            range,
            view.amount,
            0.05,
            move |v| amount_emit(Edit::Amount(v)),
        ));
    }
    brush = brush.push(checkbox::property(
        id::TV_SHARED,
        "Shape from the Terrain Brush",
        view.shared_shape,
        move |on| shared_emit(Edit::Shared(on)),
    ));
    content = content.push(card("Brush", brush.into()));

    // The selected species.
    if let Some(species) = view.species.get(view.selected) {
        let name_emit = emit.clone();
        let material_emit = emit.clone();
        let procedural_emit = emit.clone();
        let visible_emit = emit.clone();
        let variant_emit = emit.clone();
        let remove_emit = emit.clone();
        let mut body = column![
            text_field::property(id::TV_NAME, "Name", &species.name, move |t| name_emit(
                Edit::Name(t)
            )),
            text_field::property(id::TV_MATERIAL, "Material", &species.material, move |t| {
                material_emit(Edit::Material(t))
            }),
        ]
        .spacing(4);
        // Variants: the meshes the species is drawn with (a recipe is baked into them by the Nature Generator).
        for (index, mesh) in species.meshes.iter().enumerate() {
            let drop_emit = emit.clone();
            body = body.push(
                row![
                    text(format!("Variant {index}"))
                        .size(10)
                        .color(theme::TEXT_MUTED)
                        .width(Length::Fixed(60.0)),
                    text(mesh.clone()).size(10),
                    iced::widget::space::horizontal(),
                    button::compact(
                        id::terrain_vegetation_variant(index, "remove"),
                        "Remove",
                        drop_emit(Edit::RemoveVariant(index))
                    ),
                ]
                .spacing(4)
                .align_y(iced::Alignment::Center),
            );
        }
        if species.meshes.is_empty() {
            body = body.push(
                text("No mesh yet: the species is not drawn.")
                    .size(10)
                    .color(theme::TEXT_MUTED),
            );
        }
        body = body.push(button::compact(
            id::TV_VARIANT_ADD,
            "Add variant from selected asset",
            variant_emit(Edit::AddVariantFromAsset),
        ));
        for number in SpeciesNumber::ALL {
            let number_emit = emit.clone();
            body = body.push(slider::property_step(
                number.id(),
                number.label(),
                number.range(),
                number.get(species),
                number.step(),
                move |v| number_emit(Edit::Number(number, v)),
            ));
        }
        // The recipe the variants come from.
        let recipe_emit = emit.clone();
        let variants_emit = emit.clone();
        let bake_emit = emit.clone();
        body = body.push(text_field::property(
            id::TV_RECIPE,
            "Recipe",
            &species.recipe,
            move |t| recipe_emit(Edit::Recipe(t)),
        ));
        if !species.recipe.is_empty() {
            body = body.push(slider::property_step(
                id::TV_RECIPE_VARIANTS,
                "Variants",
                1.0..=8.0,
                view.recipe_variants as f32,
                1.0,
                move |v| variants_emit(Edit::RecipeVariants(v.round() as u32)),
            ));
            body = body.push(button::compact(
                id::TV_RECIPE_BAKE,
                "Bake from recipe",
                bake_emit(Edit::BakeRecipe),
            ));
            body = body.push(
                text(if species.recipe_hash == 0 {
                    "Not baked yet.".to_owned()
                } else {
                    format!(
                        "Baked from the recipe; {} sub-mesh materials.",
                        species.slot_materials.len()
                    )
                })
                .size(10)
                .color(theme::TEXT_MUTED),
            );
        }
        // A species grows where it was painted. One from an older scene, or made for a whole world, may still cover the
        // terrain by itself, and one may hold only single plants: both can be turned into a painted one.
        if !(species.procedural && species.painted) {
            body = body.push(
                text(if species.procedural {
                    "Covers the whole terrain by itself."
                } else {
                    "Holds only plants placed by hand."
                })
                .size(10)
                .color(theme::TEXT_MUTED),
            );
            body = body.push(button::compact(
                id::TV_PROCEDURAL,
                "Grow only where painted",
                procedural_emit(Edit::Painted(true)),
            ));
        }
        body = body.push(checkbox::property(
            id::TV_VISIBLE,
            "Drawn",
            species.visible,
            move |on| visible_emit(Edit::Visible(on)),
        ));
        body = body.push(button::danger(
            id::TV_REMOVE,
            "Remove species",
            remove_emit(Edit::RemoveSpecies),
        ));
        content = content.push(section(
            view.collapsed,
            Section::Species,
            "Selected species",
            body.into(),
            emit(Edit::ToggleSection(Section::Species)),
        ));

        // The built-in masks and the terrain's own (painted, or written by Terrain Path).
        let mask_options: Vec<String> = if view.masks.is_empty() {
            RULE_MASKS.iter().map(|m| (*m).to_owned()).collect()
        } else {
            view.masks.to_vec()
        };

        // Where it may stand.
        let rule_add_emit = emit.clone();
        let mut rules = column![dropdown::property(
            id::TV_RULE_ADD,
            "Add rule on",
            mask_options.clone(),
            None,
            move |picked: String| rule_add_emit(Edit::AddRule(picked)),
        )]
        .spacing(4);
        if species.rules.is_empty() {
            rules = rules.push(
                text("No rules: it grows wherever it is painted.")
                    .size(10)
                    .color(theme::TEXT_MUTED),
            );
        }
        for (index, rule) in species.rules.iter().enumerate() {
            let remove_rule_emit = emit.clone();
            let mut block = column![row![
                text(format!("{} (0..1)", rule.mask))
                    .size(10)
                    .color(theme::TEXT),
                iced::widget::space::horizontal(),
                button::compact(
                    id::terrain_vegetation_rule(index, "remove"),
                    "Remove",
                    remove_rule_emit(Edit::RemoveRule(index))
                ),
            ]
            .align_y(iced::Alignment::Center)]
            .spacing(3);
            for corner in RuleCorner::ALL {
                let corner_emit = emit.clone();
                let value = match corner {
                    RuleCorner::Rise0 => rule.rise0,
                    RuleCorner::Rise1 => rule.rise1,
                    RuleCorner::Fall1 => rule.fall1,
                    RuleCorner::Fall0 => rule.fall0,
                };
                block = block.push(slider::property_step(
                    id::terrain_vegetation_rule(index, corner.key()),
                    corner.label(),
                    0.0..=1.0,
                    value,
                    0.01,
                    move |v| corner_emit(Edit::Rule(index, corner, v)),
                ));
            }
            rules = rules.push(block);
        }
        content = content.push(section(
            view.collapsed,
            Section::Rules,
            "Where it grows",
            rules.into(),
            emit(Edit::ToggleSection(Section::Rules)),
        ));

        // How the ground changes it.
        let scale_add_emit = emit.clone();
        let tint_add_emit = emit.clone();
        let mut adapt = column![
            dropdown::property(
                id::TV_ADAPT_SCALE_ADD,
                "Size by",
                mask_options.clone(),
                None,
                move |picked: String| {
                    scale_add_emit(Edit::AddAdapt {
                        mask: picked,
                        tint: false,
                    })
                }
            ),
            dropdown::property(
                id::TV_ADAPT_TINT_ADD,
                "Colour by",
                mask_options,
                None,
                move |picked: String| {
                    tint_add_emit(Edit::AddAdapt {
                        mask: picked,
                        tint: true,
                    })
                }
            ),
        ]
        .spacing(4);
        for (index, term) in species.adapt.iter().enumerate() {
            let remove_adapt_emit = emit.clone();
            let is_tint = matches!(term.target, VegAdaptTarget::Tint);
            let mut block = column![row![
                text(format!(
                    "{} {} (0..1)",
                    if is_tint { "colour by" } else { "size by" },
                    term.mask
                ))
                .size(10)
                .color(theme::TEXT),
                iced::widget::space::horizontal(),
                button::compact(
                    id::terrain_vegetation_adapt(index, "remove"),
                    "Remove",
                    remove_adapt_emit(Edit::RemoveAdapt(index))
                ),
            ]
            .align_y(iced::Alignment::Center)]
            .spacing(3);
            let channels: &[(&str, usize)] = if is_tint {
                &[("red", 0), ("green", 1), ("blue", 2)]
            } else {
                &[("size", 0)]
            };
            for (at1, label) in [(false, "At 0"), (true, "At 1")] {
                for (name, channel) in channels {
                    let value_emit = emit.clone();
                    let (channel, at_index) = (*channel, index);
                    let current = if at1 {
                        term.at1[channel]
                    } else {
                        term.at0[channel]
                    };
                    let key = format!(
                        "{}{}",
                        if is_tint { &name[..1] } else { "s" },
                        u8::from(at1)
                    );
                    block = block.push(slider::property_step(
                        id::terrain_vegetation_adapt(index, &key),
                        format!("{label} {name}"),
                        if is_tint { 0.0..=2.0 } else { 0.05..=4.0 },
                        current,
                        0.01,
                        move |v| {
                            value_emit(Edit::AdaptValue {
                                index: at_index,
                                at1,
                                channel,
                                value: v,
                            })
                        },
                    ));
                }
            }
            adapt = adapt.push(block);
        }
        content = content.push(section(
            view.collapsed,
            Section::Adapt,
            "How the ground changes it",
            adapt.into(),
            emit(Edit::ToggleSection(Section::Adapt)),
        ));
    }

    // The procedural source.
    let seed_emit = emit.clone();
    let reseed_emit = emit.clone();
    let bake_emit = emit.clone();
    let rederive_emit = emit.clone();
    let source = column![
        slider::property_step(
            id::TV_SEED,
            "Seed",
            0.0..=9999.0,
            (view.seed % 10000) as f32,
            1.0,
            move |v| { seed_emit(Edit::Seed(v.round() as u64)) }
        ),
        row![
            button::compact(id::TV_RESEED, "Reseed", reseed_emit(Edit::Reseed)),
            button::compact(id::TV_BAKE, "Bake selected", bake_emit(Edit::Bake)),
            button::compact(
                id::TV_REDERIVE,
                "Re-derive selected",
                rederive_emit(Edit::Rederive)
            ),
        ]
        .spacing(6),
    ]
    .spacing(5);
    content = content.push(section(
        view.collapsed,
        Section::Arrangement,
        "Arrangement",
        source.into(),
        emit(Edit::ToggleSection(Section::Arrangement)),
    ));
    // What the vegetation holds and costs, and the way to turn it off: seldom needed, so last.
    let totals = column![
        text(format!(
            "{} placed by hand · {} edited · {} on the GPU",
            info.manual_instances,
            info.overrides,
            megabytes(info.gpu_bytes)
        ))
        .size(10)
        .color(theme::TEXT_MUTED),
        button::compact(
            id::TV_DISABLE,
            "Stop drawing vegetation",
            disable_emit(Edit::Enable(false))
        ),
    ]
    .spacing(5);
    content = content.push(section(
        view.collapsed,
        Section::Terrain,
        "Terrain",
        totals.into(),
        emit(Edit::ToggleSection(Section::Terrain)),
    ));

    if let Some(note) = view.status {
        content = content.push(status::note(note));
    }
    scroll::vertical(container(content).padding(8)).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn species() -> VegSpecies {
        VegSpecies::default()
    }

    #[test]
    fn species_numbers_round_trip_and_stay_in_range() {
        for number in SpeciesNumber::ALL {
            let mut s = species();
            let range = number.range();
            number.set(&mut s, *range.end() + 1.0e6);
            assert_eq!(number.get(&s), *range.end(), "{}", number.label());
            number.set(&mut s, *range.start() - 1.0e6);
            assert_eq!(number.get(&s), *range.start(), "{}", number.label());
            assert_eq!(SpeciesNumber::from_key(number.key()), Some(number));
        }
    }

    #[test]
    fn the_largest_scale_never_goes_under_the_smallest() {
        let mut s = species();
        SpeciesNumber::MinScale.set(&mut s, 5.0);
        assert!(s.max_scale >= 5.0);
        SpeciesNumber::MaxScale.set(&mut s, 2.0);
        assert!(s.min_scale <= 2.0);
        assert!(s.min_scale <= s.max_scale);
    }

    #[test]
    fn every_widget_id_is_catalogued() {
        for number in SpeciesNumber::ALL {
            assert!(
                id::description(number.id().key()).is_some(),
                "{}",
                number.key()
            );
        }
        for key in [
            "terrain_vegetation.palette.species.3",
            "terrain_vegetation.species.variant.1.remove",
            "terrain_vegetation.species.rule.0.rise0",
            "terrain_vegetation.brush.also.2",
            "terrain_vegetation.section",
        ] {
            assert!(id::description(key).is_some(), "{key}");
        }
    }

    #[test]
    fn the_summary_says_when_vegetation_is_off() {
        assert_eq!(summary(true, None), "vegetation off");
        let on = VegInfo {
            enabled: true,
            species_count: 3,
            ..VegInfo::default()
        };
        assert_eq!(summary(true, Some(on)), "On · 3 species");
        assert_eq!(summary(false, Some(on)), "Off · 3 species");
    }
}
