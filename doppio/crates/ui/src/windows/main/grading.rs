//! Editor side of the **Color Grading** pane: reads the scene's `Post Process` component into the panel's typed
//! [`Settings`], writes every edit through the engine's reflected component API (so the Inspector, scripts and the panel
//! never disagree) and records an undo step per edit. A preset writes the whole look in one step.

use super::{add_component, component_type_id, set_component_field, App, LogLevel, PaneKind};
use crate::uikit::panels::grading::{
    presets, Amount, Edit, Settings, Tone, COMPONENT, ENABLED, GRADING_ENABLED, LUT_PATH,
};
use doppio_engine::{Engine, FieldValue};
use std::collections::HashMap;

#[derive(Default)]
pub(super) struct GradingState {
    /// The entity that carries the component, when the scene has it.
    pub entity: Option<u32>,
    pub settings: Option<Settings>,
    pub status: Option<String>,
}

type Write = (String, FieldValue);

fn read_settings(engine: &Engine, entity: u32) -> Option<Settings> {
    let index = engine
        .entity_components(entity)
        .iter()
        .position(|component| component.name == COMPONENT)?;
    let kind = engine
        .component_types()
        .into_iter()
        .find(|kind| kind.name == COMPONENT)?;
    let values: HashMap<String, FieldValue> = kind
        .fields
        .into_iter()
        .map(|field| field.name)
        .zip(engine.component_values(entity, index as u32))
        .collect();
    let number = |field: &str, default: f32| match values.get(field) {
        Some(FieldValue::F32(value)) => *value,
        _ => default,
    };
    let on = |field: &str| !matches!(values.get(field), Some(FieldValue::Bool(false)));

    let mut settings = Settings {
        enabled: on(ENABLED) && on(GRADING_ENABLED),
        ..Settings::default()
    };
    for amount in Amount::ALL {
        let spec = amount.spec();
        settings.amounts[*amount as usize] = number(spec.field, spec.default);
    }
    for tone in Tone::ALL {
        settings.tones[tone as usize] = std::array::from_fn(|axis| number(&tone.field(axis), 1.0));
    }
    if let Some(FieldValue::String(path)) = values.get(LUT_PATH) {
        settings.lut = path.clone();
    }
    Some(settings)
}

fn write_enabled(on: bool) -> Vec<Write> {
    let mut writes = vec![(GRADING_ENABLED.to_owned(), FieldValue::Bool(on))];
    if on {
        writes.push((ENABLED.to_owned(), FieldValue::Bool(true)));
    }
    writes
}

fn write_amount(amount: Amount, value: f32) -> Write {
    let spec = amount.spec();
    (
        spec.field.to_owned(),
        FieldValue::F32(value.clamp(spec.min, spec.max)),
    )
}

fn write_tone(tone: Tone, axis: usize, value: f32) -> Write {
    (tone.field(axis), FieldValue::F32(value.clamp(0.0, 1.0)))
}

fn write_look(settings: &Settings) -> Vec<Write> {
    let amounts = Amount::ALL
        .iter()
        .map(|amount| write_amount(*amount, settings.amount(*amount)));
    let tones = Tone::ALL.into_iter().flat_map(|tone| {
        (0..3).map(move |axis| write_tone(tone, axis, settings.tones[tone as usize][axis]))
    });
    amounts.chain(tones).collect()
}

impl App {
    /// Reads the scene's grading again (after an edit, an undo, a scene load).
    pub(super) fn refresh_grading(&mut self) {
        let found = self.engine.as_ref().and_then(|engine| {
            self.entities
                .iter()
                .find_map(|entity| Some((entity.id, read_settings(engine, entity.id)?)))
        });
        let (entity, settings) = found.unzip();
        self.grading.entity = entity;
        self.grading.settings = settings;
    }

    /// The project's lookup tables, as components store them.
    pub(super) fn grading_luts(&self) -> Vec<String> {
        self.assets
            .iter()
            .filter(|asset| {
                !asset.is_directory && asset.relative_path.to_ascii_lowercase().ends_with(".cube")
            })
            .map(|asset| asset.relative_path.clone())
            .collect()
    }

    pub(super) fn edit_grading(&mut self, edit: Edit) {
        self.grading.status = None;
        let (writes, name, key) = match edit {
            Edit::Add => return self.add_grading(),
            Edit::Enabled(on) => (write_enabled(on), "Color grading".to_owned(), None),
            Edit::Amount(amount, value) => (
                vec![write_amount(amount, value)],
                format!("Grading {}", amount.spec().key),
                Some(amount.spec().key.to_owned()),
            ),
            Edit::Tone(tone, axis, value) => (
                vec![write_tone(tone, axis.min(2), value)],
                format!("Grading {} color", tone.key()),
                Some(format!("{}:{axis}", tone.key())),
            ),
            Edit::Lut(path) => (
                vec![(LUT_PATH.to_owned(), FieldValue::String(path))],
                "Grading lookup table".to_owned(),
                None,
            ),
            Edit::Preset(index) => {
                let (Some(preset), Some(current)) = (
                    presets().into_iter().nth(index),
                    self.grading.settings.as_ref(),
                ) else {
                    return;
                };
                let look = preset.settings.keep_scene_of(current);
                (
                    write_look(&look),
                    format!("Grading preset {}", preset.name),
                    None,
                )
            }
        };
        let Some(entity) = self.grading.entity else {
            return;
        };
        self.write_grading(entity, writes, name, key);
    }

    fn write_grading(
        &mut self,
        entity: u32,
        writes: Vec<Write>,
        name: String,
        key: Option<String>,
    ) {
        let result = match self.engine.as_mut() {
            Some(engine) => component_type_id(engine, COMPONENT)
                .ok_or_else(|| format!("component {COMPONENT} is not available"))
                .and_then(|type_id| {
                    writes.into_iter().try_for_each(|(field, value)| {
                        set_component_field(engine, entity, type_id, &field, value)
                    })
                }),
            None => Err("The engine is not available".to_owned()),
        };
        self.refresh_grading();
        self.refresh_components();
        match result {
            // Sliders send a stream of values: one undo step per field, not per value.
            Ok(()) => self.commit(name, key.map(|key| format!("grading:{key}"))),
            Err(error) => {
                self.log(LogLevel::Error, format!("Color grading: {error}"));
                self.grading.status = Some(format!("Could not change the grading: {error}"));
            }
        }
    }

    /// Adds the component on a new entity (when the scene has none).
    fn add_grading(&mut self) {
        if self.grading.entity.is_some() {
            return;
        }
        let selected = self.selected;
        self.add_entity_named("Post Process".to_owned());
        let Some(entity) = self.entities.last().map(|entity| entity.id) else {
            return;
        };
        if let Some(Err(error)) = self
            .engine
            .as_mut()
            .map(|engine| add_component(engine, entity, COMPONENT))
        {
            self.log(LogLevel::Error, format!("Color grading: {error}"));
        }
        // The new entity is a tool, not a selection the user made.
        self.selected = selected.min(self.entities.len().saturating_sub(1));
        self.write_grading(
            entity,
            write_enabled(true),
            "Add color grading".to_owned(),
            None,
        );
    }

    pub(super) fn show_grading_pane(&mut self) {
        self.panes.restore();
        let shown = self.panes.iter_mut().find_map(|(_, group)| {
            let index = group
                .pages
                .iter()
                .position(|page| *page == PaneKind::Grading)?;
            group.active = index;
            Some(())
        });
        if shown.is_none() {
            let beside = self
                .panes
                .iter_mut()
                .find(|(_, group)| group.pages.contains(&PaneKind::Inspector));
            if let Some((_, group)) = beside {
                group.pages.push(PaneKind::Grading);
                group.active = group.pages.len() - 1;
            }
        }
        self.refresh_grading();
    }
}
