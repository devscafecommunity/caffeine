//! Color Grading panel: the look of the finished picture, in the scene and in the game.
//!
//! It edits the grading fields of one reflected component, `Post Process`: the whole picture (exposure, contrast,
//! saturation, temperature, tint), a colour and a gain for shadows, midtones and highlights, and a `.cube` lookup table.
//! The panel is a pure view: the app (`windows/main/grading.rs`) reads the component, applies every edit through the
//! engine's reflected component API and records an undo step. The numbers are a table ([`Amount`]).

use crate::uikit::components::{button, checkbox, color_picker, dropdown, scroll, slider, status};
use crate::uikit::id::{self, UiId};
use crate::uikit::theme;
use iced::widget::{column, container, text};
use iced::{Element, Length};
use std::rc::Rc;

/// The reflected component the panel edits.
pub const COMPONENT: &str = "Post Process";
/// The switches a graded picture needs: the component's own and the grading's.
pub const ENABLED: &str = "Enabled";
pub const GRADING_ENABLED: &str = "Color Grading: Enabled";
pub const LUT_PATH: &str = "Color Lut: Path";
pub const NO_LUT: &str = "None";

pub struct AmountSpec {
    pub field: &'static str,
    pub key: &'static str,
    pub label: &'static str,
    pub min: f32,
    pub max: f32,
    pub default: f32,
    pub id: UiId,
}

macro_rules! amounts {
    ($( $name:ident => ($field:expr, $key:expr, $label:expr, $min:expr, $max:expr, $default:expr, $id:expr) ),* $(,)?) => {
        /// A number of the grading.
        #[derive(Debug, Clone, Copy, PartialEq, Eq)]
        pub enum Amount { $($name),* }
        impl Amount {
            pub const ALL: &'static [Amount] = &[$(Amount::$name),*];
            pub const COUNT: usize = Amount::ALL.len();
            pub fn spec(self) -> AmountSpec {
                match self {
                    $(Amount::$name => AmountSpec { field: $field, key: $key, label: $label, min: $min, max: $max, default: $default, id: $id }),*
                }
            }
        }
    };
}

amounts! {
    Exposure => ("Color Grading: Exposure", "exposure", "Exposure", 0.0, 8.0, 1.0, id::GRADING_EXPOSURE),
    Contrast => ("Color Grading: Contrast", "contrast", "Contrast", 0.5, 2.0, 1.0, id::GRADING_CONTRAST),
    Saturation => ("Color Grading: Saturation", "saturation", "Saturation", 0.0, 2.0, 1.0, id::GRADING_SATURATION),
    Temperature => ("Color Grading: Temperature", "temperature", "Temperature", -1.0, 1.0, 0.0, id::GRADING_TEMPERATURE),
    Tint => ("Color Grading: Tint", "tint", "Tint", -1.0, 1.0, 0.0, id::GRADING_TINT),
    ShadowsGain => ("Color Tones: Shadows Gain", "shadows_gain", "Gain", 0.0, 2.0, 1.0, id::GRADING_SHADOWS_GAIN),
    MidtonesGain => ("Color Tones: Midtones Gain", "midtones_gain", "Gain", 0.0, 2.0, 1.0, id::GRADING_MIDTONES_GAIN),
    HighlightsGain => ("Color Tones: Highlights Gain", "highlights_gain", "Gain", 0.0, 2.0, 1.0, id::GRADING_HIGHLIGHTS_GAIN),
    LutStrength => ("Color Lut: Strength", "lut_strength", "Strength", 0.0, 1.0, 1.0, id::GRADING_LUT_STRENGTH),
}

/// A part of the picture with a colour of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tone {
    Shadows,
    Midtones,
    Highlights,
}

impl Tone {
    pub const ALL: [Tone; 3] = [Tone::Shadows, Tone::Midtones, Tone::Highlights];

    pub fn label(self) -> &'static str {
        ["Shadows", "Midtones", "Highlights"][self as usize]
    }
    pub fn key(self) -> &'static str {
        ["shadows", "midtones", "highlights"][self as usize]
    }
    pub fn gain(self) -> Amount {
        [
            Amount::ShadowsGain,
            Amount::MidtonesGain,
            Amount::HighlightsGain,
        ][self as usize]
    }
    /// The component's field of one channel (0 red, 1 green, 2 blue).
    pub fn field(self, axis: usize) -> String {
        format!("Color Tones: {} {}", self.label(), ["R", "G", "B"][axis])
    }
    pub fn id(self, axis: usize) -> UiId {
        UiId::dynamic(format!("grading.{}.color.{axis}", self.key()))
    }
}

/// Every field the panel edits, as typed values.
#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub enabled: bool,
    pub amounts: [f32; Amount::COUNT],
    pub tones: [[f32; 3]; 3],
    /// The `.cube` file, as the project lists it (empty = none).
    pub lut: String,
}

impl Default for Settings {
    /// The grading that changes nothing.
    fn default() -> Self {
        let mut amounts = [0.0; Amount::COUNT];
        for amount in Amount::ALL {
            amounts[*amount as usize] = amount.spec().default;
        }
        Settings {
            enabled: true,
            amounts,
            tones: [[1.0; 3]; 3],
            lut: String::new(),
        }
    }
}

impl Settings {
    pub fn amount(&self, amount: Amount) -> f32 {
        self.amounts[amount as usize]
    }

    fn with(mut self, amounts: &[(Amount, f32)], tones: [[f32; 3]; 3]) -> Self {
        for (amount, value) in amounts {
            self.amounts[*amount as usize] = *value;
        }
        self.tones = tones;
        self
    }

    /// This look on another scene: the exposure and the lookup table belong to the scene, not to the look.
    pub fn keep_scene_of(mut self, scene: &Settings) -> Self {
        for amount in [Amount::Exposure, Amount::LutStrength] {
            self.amounts[amount as usize] = scene.amount(amount);
        }
        self.lut = scene.lut.clone();
        self.enabled = scene.enabled;
        self
    }
}

pub struct Preset {
    pub name: &'static str,
    pub settings: Settings,
}

/// The looks, in the order the dropdown lists them. The first one changes nothing.
pub fn presets() -> Vec<Preset> {
    use Amount::{Contrast, Saturation, ShadowsGain, Temperature};
    const WHITE: [f32; 3] = [1.0; 3];
    let look = |name, amounts: &[(Amount, f32)], tones| Preset {
        name,
        settings: Settings::default().with(amounts, tones),
    };
    vec![
        look("Neutral", &[], [WHITE; 3]),
        look(
            "Warm afternoon",
            &[(Temperature, 0.2), (Contrast, 1.05), (Saturation, 1.05)],
            [[0.92, 0.94, 1.0], WHITE, [1.0, 0.95, 0.84]],
        ),
        look(
            "Cold morning",
            &[(Temperature, -0.2), (Saturation, 0.85)],
            [[0.86, 0.94, 1.0], WHITE, [0.96, 0.98, 1.0]],
        ),
        look(
            "Film",
            &[(Contrast, 1.12), (Saturation, 0.92)],
            [[0.82, 0.97, 1.0], WHITE, [1.0, 0.94, 0.82]],
        ),
        look(
            "Faded",
            &[(Contrast, 0.85), (Saturation, 0.75), (ShadowsGain, 1.35)],
            [[1.0, 0.96, 0.94], WHITE, [1.0, 0.98, 0.92]],
        ),
        look(
            "Black and white",
            &[(Contrast, 1.15), (Saturation, 0.0)],
            [WHITE; 3],
        ),
    ]
}

/// The preset the settings equal, if any.
pub fn current_preset(settings: &Settings) -> Option<&'static str> {
    presets()
        .into_iter()
        .find(|preset| preset.settings.clone().keep_scene_of(settings) == *settings)
        .map(|preset| preset.name)
}

/// A change the panel asks for.
#[derive(Debug, Clone)]
pub enum Edit {
    /// Adds the component on a new entity (when the scene has none).
    Add,
    Enabled(bool),
    Amount(Amount, f32),
    Tone(Tone, usize, f32),
    /// A project file, or empty for none.
    Lut(String),
    /// Index into [`presets`].
    Preset(usize),
}

pub struct View<'a> {
    /// `None` while the scene has no `Post Process` component.
    pub settings: Option<&'a Settings>,
    pub status: Option<&'a str>,
    /// The project's `.cube` files.
    pub luts: Vec<String>,
}

/// The one-line summary beside the panel title.
pub fn summary(settings: Option<&Settings>) -> String {
    match settings {
        None => "none".to_owned(),
        Some(s) if !s.enabled => "Off".to_owned(),
        Some(s) => current_preset(s).unwrap_or("Custom").to_owned(),
    }
}

fn card<'a, Message: 'a>(title: &'a str, body: Element<'a, Message>) -> Element<'a, Message> {
    container(column![text(title).size(11).color(theme::TEXT), body].spacing(5))
        .padding([6, 8])
        .width(Length::Fill)
        .style(theme::component_card)
        .into()
}

fn note<'a, Message: 'a>(words: &'a str) -> Element<'a, Message> {
    text(words).size(9).color(theme::TEXT_MUTED).into()
}

pub fn view<'a, Message: Clone + 'a>(
    view: View<'a>,
    on_edit: impl Fn(Edit) -> Message + 'a,
) -> Element<'a, Message> {
    let emit: Rc<dyn Fn(Edit) -> Message + 'a> = Rc::new(on_edit);
    let mut content = column![].spacing(6).width(Length::Fill);

    let Some(settings) = view.settings else {
        content = content.push(card(
            "Color grading",
            column![
                note("This scene shows its colours as they are. Add a grading to change the look of the whole picture."),
                button::primary(id::GRADING_ADD, "Add color grading", emit(Edit::Add)),
            ]
            .spacing(6)
            .into(),
        ));
        if let Some(words) = view.status {
            content = content.push(status::note(words));
        }
        return scroll::vertical(container(content).padding(8)).into();
    };

    let amount = |which: Amount| {
        let spec = which.spec();
        let emit = emit.clone();
        slider::property_step(
            spec.id,
            spec.label,
            spec.min..=spec.max,
            settings.amount(which),
            0.01,
            move |value| emit(Edit::Amount(which, value)),
        )
    };

    let names: Vec<String> = presets().iter().map(|p| p.name.to_owned()).collect();
    let lookup = names.clone();
    let preset_emit = emit.clone();
    let enabled_emit = emit.clone();
    content = content.push(card(
        "Look",
        column![
            checkbox::property(
                id::GRADING_ENABLED,
                "Color grading on",
                settings.enabled,
                move |on| enabled_emit(Edit::Enabled(on)),
            ),
            dropdown::property(
                id::GRADING_PRESET,
                "Preset",
                names,
                current_preset(settings).map(str::to_owned),
                move |choice: String| preset_emit(Edit::Preset(
                    lookup.iter().position(|name| *name == choice).unwrap_or(0)
                )),
            ),
            note("A preset leaves the exposure and the lookup table as they are."),
        ]
        .spacing(4)
        .into(),
    ));
    content = content.push(card(
        "Whole picture",
        column![
            amount(Amount::Exposure),
            amount(Amount::Contrast),
            amount(Amount::Saturation),
            amount(Amount::Temperature),
            amount(Amount::Tint),
        ]
        .spacing(4)
        .into(),
    ));
    for (index, tone) in Tone::ALL.into_iter().enumerate() {
        let emit = emit.clone();
        content = content.push(card(
            tone.label(),
            column![
                color_picker::rgb(
                    "Color",
                    settings.tones[index],
                    move |axis| tone.id(axis).into(),
                    move |axis, value| emit(Edit::Tone(tone, axis, value)),
                ),
                amount(tone.gain()),
            ]
            .spacing(4)
            .into(),
        ));
    }

    let mut files = vec![NO_LUT.to_owned()];
    files.extend(view.luts);
    let chosen = if settings.lut.is_empty() {
        NO_LUT.to_owned()
    } else {
        settings.lut.clone()
    };
    // A table that is no longer in the project still shows: the scene asks for it.
    if !files.contains(&chosen) {
        files.push(chosen.clone());
    }
    let lut_emit = emit.clone();
    content = content.push(card(
        "Lookup table",
        column![
            dropdown::property(
                id::GRADING_LUT,
                "File",
                files,
                Some(chosen),
                move |choice: String| {
                    lut_emit(Edit::Lut(if choice == NO_LUT {
                        String::new()
                    } else {
                        choice
                    }))
                },
            ),
            amount(Amount::LutStrength),
            note("3D .cube files made for display colours (sRGB), as DaVinci Resolve or Photoshop export them. Put them in the project's assets."),
        ]
        .spacing(4)
        .into(),
    ));
    if let Some(words) = view.status {
        content = content.push(status::note(words));
    }
    scroll::vertical(container(content).padding(8)).into()
}
