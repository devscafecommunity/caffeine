//! Parameterisable material presets built from the procedural node library.
//!
//! Every preset is a *recipe*: a base layer (pattern / noise, providing colour
//! and relief), a detail layer (grunge / noise, providing albedo variation,
//! roughness variation and micro relief) and a few PBR scalars. `build` turns
//! a recipe into a regular [`MaterialGraph`] so the user can keep editing it.
//! All ops involved are tileable, so every preset tiles seamlessly.

use super::generators::{MaterialGraph, NodeId, NodeKind, OutputOptions};
use super::procedural;
use iced::Point;

/// Knobs shared by every preset.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PresetParams {
    /// Added to every `seed` parameter in the recipe.
    pub seed: i32,
    /// Multiplies the density parameters (`scale`, `count`, `cells`, ...).
    pub scale: f32,
    /// Scales the amount of detail / relief (0 = clean, 2 = very worn).
    pub wear: f32,
}

impl Default for PresetParams {
    fn default() -> Self {
        Self {
            seed: 0,
            scale: 1.0,
            wear: 1.0,
        }
    }
}

type Overrides = &'static [(&'static str, f32)];
type Colors = &'static [[f32; 4]];

#[derive(Debug, Clone, Copy)]
struct Layer {
    op: &'static str,
    params: Overrides,
    colors: Colors,
}

#[derive(Debug, Clone, Copy)]
pub struct Preset {
    pub name: &'static str,
    pub category: &'static str,
    pub description: &'static str,
    base: Layer,
    detail: Layer,
    /// How strongly the detail darkens / varies the albedo (0..1).
    detail_mix: f32,
    /// Share of the detail layer in the height (0..1).
    relief: f32,
    roughness: (f32, f32),
    metallic: f32,
    /// Optional third layer laid over the surface (moss, foam, rust, wetness, lichen...).
    accent: Option<Accent>,
    /// Wire the base layer's third output into the Emissive input (lava).
    emissive: bool,
    /// Randomises the finished albedo (Variation nodes) so the surface looks lived-in.
    vary: Option<Vary>,
}

/// How the Variation nodes liven up a preset's albedo.
#[derive(Debug, Clone, Copy)]
pub struct Vary {
    /// Strength of the Perlin / Simplex drift of brightness, hue and saturation (0..1).
    noise: f32,
    /// Grid cells for per-cell tone variation (0 = none).
    cells: i32,
    /// Strength of the per-cell variation (0..1).
    cell_amount: f32,
    /// The base pattern exposes a cell-id output (port 2) that drives the per-cell variation, so
    /// bricks, stones and tiles vary individually instead of following an unrelated grid.
    cell_ids: bool,
}

const fn varied(p: Preset, noise: f32, cells: i32, cell_amount: f32, cell_ids: bool) -> Preset {
    Preset {
        vary: Some(Vary {
            noise,
            cells,
            cell_amount,
            cell_ids,
        }),
        ..p
    }
}

/// A layer blended over the finished surface through its own value as a mask.
#[derive(Debug, Clone, Copy)]
pub struct Accent {
    layer: Layer,
    /// Maximum share of the accent colour (0..1).
    strength: f32,
    /// Roughness the accent drives the surface towards.
    rough_to: f32,
    /// How much the accent's value adds to the height (0..1).
    relief: f32,
}

const fn accent(layer: Layer, strength: f32, rough_to: f32, relief: f32) -> Accent {
    Accent {
        layer,
        strength,
        rough_to,
        relief,
    }
}

const fn with_accent(p: Preset, accent: Accent) -> Preset {
    Preset {
        accent: Some(accent),
        ..p
    }
}

const fn glowing(p: Preset) -> Preset {
    Preset {
        emissive: true,
        ..p
    }
}

const fn c(r: f32, g: f32, b: f32) -> [f32; 4] {
    [r, g, b, 1.0]
}

const GRIME: Layer = Layer {
    op: "grunge",
    params: &[("scale", 6.0)],
    colors: &[c(0.45, 0.43, 0.40), c(1.0, 1.0, 1.0)],
};
const FINE: Layer = Layer {
    op: "perlin_fbm",
    params: &[("scale", 14.0), ("octaves", 5.0)],
    colors: &[c(0.62, 0.62, 0.62), c(1.0, 1.0, 1.0)],
};
const COARSE: Layer = Layer {
    op: "perlin_fbm",
    params: &[("scale", 4.0), ("octaves", 6.0)],
    colors: &[c(0.5, 0.5, 0.5), c(1.0, 1.0, 1.0)],
};
const DIRT: Layer = Layer {
    op: "dirt",
    params: &[("scale", 5.0)],
    colors: &[c(0.38, 0.33, 0.28), c(1.0, 1.0, 1.0)],
};
const SCRATCHED: Layer = Layer {
    op: "scratches",
    params: &[],
    colors: &[c(0.55, 0.55, 0.55), c(1.0, 1.0, 1.0)],
};

const fn layer(op: &'static str, params: Overrides, colors: Colors) -> Layer {
    Layer { op, params, colors }
}

#[allow(clippy::too_many_arguments)]
const fn preset(
    name: &'static str,
    category: &'static str,
    description: &'static str,
    base: Layer,
    detail: Layer,
    detail_mix: f32,
    relief: f32,
    roughness: (f32, f32),
    metallic: f32,
) -> Preset {
    Preset {
        name,
        category,
        description,
        base,
        detail,
        detail_mix,
        relief,
        roughness,
        metallic,
        accent: None,
        emissive: false,
        vary: None,
    }
}

static PRESETS: &[Preset] = &[
    // ------------------------------------------------------------- Stone
    preset(
        "Granite",
        "Stone",
        "Speckled igneous rock.",
        layer(
            "cells",
            &[("scale", 40.0), ("jitter", 1.0), ("contrast", 1.4)],
            &[c(0.30, 0.29, 0.30), c(0.72, 0.68, 0.66)],
        ),
        FINE,
        0.5,
        0.35,
        (0.35, 0.6),
        0.0,
    ),
    preset(
        "Marble",
        "Stone",
        "Polished marble with turbulent veins.",
        layer(
            "marble_veins",
            &[],
            &[c(0.90, 0.89, 0.87), c(0.22, 0.22, 0.25)],
        ),
        COARSE,
        0.2,
        0.1,
        (0.08, 0.25),
        0.0,
    ),
    preset(
        "Cobblestone",
        "Stone",
        "Rounded street cobbles with deep joints.",
        layer(
            "cobblestones",
            &[],
            &[c(0.07, 0.07, 0.06), c(0.52, 0.50, 0.47)],
        ),
        GRIME,
        0.6,
        0.3,
        (0.6, 0.9),
        0.0,
    ),
    preset(
        "Slate",
        "Stone",
        "Layered dark slate.",
        layer(
            "strata",
            &[("layers", 14.0)],
            &[c(0.14, 0.15, 0.17), c(0.36, 0.38, 0.41)],
        ),
        FINE,
        0.4,
        0.3,
        (0.45, 0.75),
        0.0,
    ),
    preset(
        "Cracked Stone",
        "Stone",
        "Stone plates split by cracks.",
        layer(
            "cracks",
            &[("scale", 6.0)],
            &[c(0.05, 0.05, 0.05), c(0.55, 0.53, 0.50)],
        ),
        GRIME,
        0.5,
        0.25,
        (0.55, 0.85),
        0.0,
    ),
    preset(
        "Sandstone",
        "Stone",
        "Soft sedimentary sandstone.",
        layer(
            "strata",
            &[("layers", 9.0), ("warp", 0.4)],
            &[c(0.55, 0.40, 0.25), c(0.82, 0.68, 0.46)],
        ),
        FINE,
        0.35,
        0.3,
        (0.7, 0.95),
        0.0,
    ),
    preset(
        "Flagstone",
        "Stone",
        "Irregular paving flags.",
        layer(
            "tiles",
            &[
                ("columns", 5.0),
                ("rows", 5.0),
                ("gap", 0.07),
                ("variation", 0.7),
            ],
            &[c(0.06, 0.06, 0.06), c(0.45, 0.45, 0.43)],
        ),
        GRIME,
        0.55,
        0.3,
        (0.6, 0.9),
        0.0,
    ),
    // ------------------------------------------------------------- Brick
    preset(
        "Red Brick",
        "Brick",
        "Classic running-bond brick wall.",
        layer(
            "bricks_pro",
            &[],
            &[c(0.55, 0.53, 0.50), c(0.55, 0.20, 0.13)],
        ),
        GRIME,
        0.5,
        0.3,
        (0.7, 0.95),
        0.0,
    ),
    preset(
        "Old Brick",
        "Brick",
        "Weathered brick, dirty and uneven.",
        layer(
            "bricks_pro",
            &[("variation", 0.9), ("rows", 14.0)],
            &[c(0.42, 0.40, 0.37), c(0.42, 0.20, 0.15)],
        ),
        DIRT,
        0.8,
        0.35,
        (0.75, 1.0),
        0.0,
    ),
    preset(
        "Stone Tiles",
        "Brick",
        "Square stone floor tiles.",
        layer("tiles", &[], &[c(0.08, 0.08, 0.08), c(0.68, 0.66, 0.62)]),
        FINE,
        0.35,
        0.2,
        (0.3, 0.6),
        0.0,
    ),
    preset(
        "Hex Tiles",
        "Brick",
        "Hexagonal ceramic tiles.",
        layer(
            "hex_tiles",
            &[],
            &[c(0.65, 0.65, 0.65), c(0.14, 0.34, 0.45)],
        ),
        FINE,
        0.25,
        0.15,
        (0.1, 0.35),
        0.0,
    ),
    // ---------------------------------------------------------- Concrete
    preset(
        "Concrete",
        "Concrete",
        "Cast concrete with air pockets.",
        layer(
            "concrete_pits",
            &[],
            &[c(0.34, 0.34, 0.33), c(0.62, 0.61, 0.60)],
        ),
        GRIME,
        0.5,
        0.3,
        (0.7, 0.95),
        0.0,
    ),
    preset(
        "Worn Concrete",
        "Concrete",
        "Stained, rough concrete.",
        layer(
            "grunge",
            &[("scale", 3.0)],
            &[c(0.30, 0.30, 0.29), c(0.66, 0.65, 0.63)],
        ),
        DIRT,
        0.7,
        0.4,
        (0.75, 1.0),
        0.0,
    ),
    // ------------------------------------------------------------ Ground
    preset(
        "Dead Grass",
        "Ground",
        "The mat of straw and fallen blades that lies on the soil under living grass.",
        layer(
            "thatch",
            &[],
            &[
                c(0.44, 0.41, 0.32),
                c(0.27, 0.32, 0.18),
                c(0.17, 0.14, 0.11),
            ],
        ),
        FINE,
        0.1,
        0.1,
        (0.8, 1.0),
        0.0,
    ),
    preset(
        "Trodden Path",
        "Ground",
        "Earth packed by feet, with grit and stones pressed into it.",
        layer(
            "trodden_soil",
            // Damp patches repeat with the picture: seen along a path they are a row of blots.
            &[("damp", 0.0), ("unevenness", 0.2)],
            &[
                c(0.25, 0.20, 0.155),
                c(0.44, 0.375, 0.30),
                c(0.52, 0.48, 0.42),
            ],
        ),
        FINE,
        0.1,
        0.1,
        (0.82, 1.0),
        0.0,
    ),
    preset(
        "Damp Path",
        "Ground",
        "The same trodden earth where water stays: darker, and it shines a little.",
        layer(
            "trodden_soil",
            // Damp patches repeat with the picture: seen along a path they are a row of blots.
            &[("damp", 0.0), ("unevenness", 0.2)],
            &[
                c(0.20, 0.158, 0.12),
                c(0.355, 0.295, 0.23),
                c(0.44, 0.405, 0.355),
            ],
        ),
        FINE,
        0.1,
        0.1,
        (0.4, 0.8),
        0.0,
    ),
    preset(
        "Dirt",
        "Ground",
        "Loose dry soil.",
        layer(
            "dirt",
            &[("scale", 7.0)],
            &[c(0.14, 0.09, 0.05), c(0.42, 0.30, 0.19)],
        ),
        FINE,
        0.4,
        0.5,
        (0.85, 1.0),
        0.0,
    ),
    preset(
        "Sand",
        "Ground",
        "Wind-blown dune ripples.",
        layer(
            "sand_ripples",
            &[],
            &[c(0.62, 0.50, 0.32), c(0.86, 0.74, 0.52)],
        ),
        FINE,
        0.2,
        0.3,
        (0.8, 1.0),
        0.0,
    ),
    preset(
        "Gravel",
        "Ground",
        "Small angular gravel.",
        layer(
            "cells",
            &[("scale", 24.0), ("contrast", 1.6)],
            &[c(0.18, 0.17, 0.16), c(0.62, 0.60, 0.57)],
        ),
        FINE,
        0.5,
        0.45,
        (0.7, 0.95),
        0.0,
    ),
    preset(
        "Mud",
        "Ground",
        "Wet churned mud.",
        layer(
            "warped_fbm",
            &[("scale", 5.0)],
            &[c(0.07, 0.05, 0.03), c(0.24, 0.17, 0.10)],
        ),
        FINE,
        0.3,
        0.5,
        (0.2, 0.5),
        0.0,
    ),
    preset(
        "Cracked Earth",
        "Ground",
        "Dried, cracked clay.",
        layer(
            "cracks",
            &[("scale", 5.0), ("width", 0.04)],
            &[c(0.08, 0.05, 0.03), c(0.52, 0.38, 0.25)],
        ),
        FINE,
        0.35,
        0.3,
        (0.8, 1.0),
        0.0,
    ),
    preset(
        "Snow",
        "Ground",
        "Wind-packed snow.",
        layer(
            "perlin_fbm",
            &[("scale", 6.0), ("octaves", 6.0)],
            &[c(0.80, 0.84, 0.90), c(0.98, 0.99, 1.0)],
        ),
        COARSE,
        0.1,
        0.6,
        (0.35, 0.6),
        0.0,
    ),
    // -------------------------------------------------------------- Wood
    preset(
        "Oak Planks",
        "Wood",
        "Floorboards with visible grain.",
        layer("planks", &[], &[c(0.04, 0.03, 0.02), c(0.52, 0.34, 0.18)]),
        FINE,
        0.3,
        0.2,
        (0.45, 0.7),
        0.0,
    ),
    preset(
        "Herringbone Parquet",
        "Wood",
        "Herringbone wooden floor.",
        layer(
            "herringbone",
            &[],
            &[c(0.07, 0.04, 0.02), c(0.45, 0.28, 0.14)],
        ),
        FINE,
        0.3,
        0.2,
        (0.35, 0.6),
        0.0,
    ),
    preset(
        "Wood Grain",
        "Wood",
        "Raw timber surface.",
        layer(
            "wood_grain",
            &[],
            &[c(0.22, 0.12, 0.06), c(0.62, 0.42, 0.22)],
        ),
        FINE,
        0.3,
        0.25,
        (0.5, 0.8),
        0.0,
    ),
    preset(
        "Basket Parquet",
        "Wood",
        "Basket-weave parquet.",
        layer(
            "basket_weave",
            &[],
            &[c(0.06, 0.04, 0.02), c(0.58, 0.40, 0.22)],
        ),
        FINE,
        0.3,
        0.2,
        (0.35, 0.6),
        0.0,
    ),
    // ------------------------------------------------------------- Metal
    preset(
        "Brushed Steel",
        "Metal",
        "Anisotropic brushed steel.",
        layer(
            "brushed_metal",
            &[],
            &[c(0.55, 0.56, 0.58), c(0.82, 0.83, 0.85)],
        ),
        SCRATCHED,
        0.3,
        0.3,
        (0.25, 0.5),
        1.0,
    ),
    preset(
        "Diamond Plate",
        "Metal",
        "Raised diamond tread plate.",
        layer(
            "diamond_plate",
            &[],
            &[c(0.45, 0.46, 0.48), c(0.78, 0.79, 0.82)],
        ),
        SCRATCHED,
        0.4,
        0.2,
        (0.3, 0.6),
        1.0,
    ),
    preset(
        "Hammered Copper",
        "Metal",
        "Hand-hammered copper sheet.",
        layer(
            "hammered_dents",
            &[],
            &[c(0.55, 0.25, 0.13), c(0.95, 0.52, 0.32)],
        ),
        FINE,
        0.3,
        0.25,
        (0.25, 0.5),
        1.0,
    ),
    preset(
        "Rusted Iron",
        "Metal",
        "Pitted iron covered in rust.",
        layer("rust", &[], &[c(0.22, 0.22, 0.24), c(0.55, 0.24, 0.09)]),
        DIRT,
        0.5,
        0.5,
        (0.55, 0.95),
        0.6,
    ),
    preset(
        "Corrugated Metal",
        "Metal",
        "Corrugated sheet metal.",
        layer(
            "corrugated",
            &[],
            &[c(0.38, 0.40, 0.42), c(0.68, 0.70, 0.72)],
        ),
        DIRT,
        0.5,
        0.2,
        (0.4, 0.75),
        1.0,
    ),
    preset(
        "Perforated Steel",
        "Metal",
        "Steel plate with round holes.",
        layer(
            "perforated",
            &[],
            &[c(0.04, 0.04, 0.05), c(0.62, 0.64, 0.67)],
        ),
        SCRATCHED,
        0.3,
        0.2,
        (0.3, 0.55),
        1.0,
    ),
    // ------------------------------------------------------------ Fabric
    preset(
        "Woven Fabric",
        "Fabric",
        "Plain-weave cloth.",
        layer(
            "fabric_weave",
            &[],
            &[c(0.10, 0.12, 0.20), c(0.30, 0.36, 0.55)],
        ),
        FINE,
        0.25,
        0.3,
        (0.85, 1.0),
        0.0,
    ),
    preset(
        "Leather",
        "Fabric",
        "Grained leather with pores.",
        layer(
            "leather_pores",
            &[],
            &[c(0.10, 0.05, 0.03), c(0.36, 0.20, 0.12)],
        ),
        COARSE,
        0.3,
        0.3,
        (0.4, 0.65),
        0.0,
    ),
    // ----------------------------------------------------------- Organic
    preset(
        "Moss",
        "Organic",
        "Dense moss carpet.",
        layer("moss", &[], &[c(0.07, 0.14, 0.04), c(0.30, 0.45, 0.12)]),
        FINE,
        0.4,
        0.5,
        (0.85, 1.0),
        0.0,
    ),
    preset(
        "Bark",
        "Organic",
        "Deeply furrowed tree bark.",
        layer(
            "ridged",
            &[("scale", 5.0), ("octaves", 6.0)],
            &[c(0.08, 0.05, 0.03), c(0.34, 0.24, 0.16)],
        ),
        FINE,
        0.3,
        0.4,
        (0.8, 1.0),
        0.0,
    ),
    preset(
        "Dragon Scales",
        "Organic",
        "Overlapping reptile scales.",
        layer("scales", &[], &[c(0.05, 0.14, 0.06), c(0.30, 0.55, 0.22)]),
        FINE,
        0.25,
        0.2,
        (0.35, 0.6),
        0.0,
    ),
    // ------------------------------------------------------------ Sci-fi
    preset(
        "Sci-fi Panels",
        "Sci-fi",
        "Armoured hull panels.",
        layer(
            "grid",
            &[("count", 6.0)],
            &[c(0.08, 0.09, 0.11), c(0.50, 0.54, 0.60)],
        ),
        SCRATCHED,
        0.4,
        0.25,
        (0.3, 0.6),
        0.9,
    ),
    preset(
        "Hex Armour",
        "Sci-fi",
        "Hexagonal armour plating.",
        layer(
            "hex_tiles",
            &[("columns", 8.0), ("rows", 8.0)],
            &[c(0.06, 0.07, 0.09), c(0.32, 0.38, 0.45)],
        ),
        SCRATCHED,
        0.4,
        0.25,
        (0.25, 0.5),
        0.9,
    ),
    preset(
        "Knurled Grip",
        "Sci-fi",
        "Machined knurled grip.",
        layer("knurl", &[], &[c(0.20, 0.21, 0.23), c(0.62, 0.64, 0.68)]),
        SCRATCHED,
        0.3,
        0.2,
        (0.3, 0.55),
        1.0,
    ),
    // -------------------------------------------------------------- Misc
    preset(
        "Water Ripples",
        "Misc",
        "Ripples on a water surface.",
        layer(
            "water_ripples",
            &[],
            &[c(0.02, 0.10, 0.16), c(0.30, 0.55, 0.65)],
        ),
        COARSE,
        0.1,
        0.1,
        (0.02, 0.12),
        0.0,
    ),
    preset(
        "Caustics",
        "Misc",
        "Light caustics on a pool floor.",
        layer("caustics", &[], &[c(0.05, 0.25, 0.35), c(0.85, 0.98, 1.0)]),
        COARSE,
        0.1,
        0.1,
        (0.2, 0.4),
        0.0,
    ),
    preset(
        "Truchet Maze",
        "Misc",
        "Truchet tile maze.",
        layer("truchet", &[], &[c(0.06, 0.06, 0.07), c(0.78, 0.74, 0.62)]),
        FINE,
        0.2,
        0.15,
        (0.4, 0.7),
        0.0,
    ),
    preset(
        "Polka Dots",
        "Misc",
        "Embossed dots.",
        layer("dots", &[], &[c(0.14, 0.12, 0.18), c(0.85, 0.80, 0.30)]),
        FINE,
        0.2,
        0.15,
        (0.4, 0.7),
        0.0,
    ),
    // ======================================================== Realistic Rock
    preset(
        "Cliff Granite",
        "Realistic Rock",
        "Old granite: rounded masses, broken faces, a few long fractures.",
        layer(
            "weathered_rock",
            &[("chips", 0.6), ("grain", 220.0), ("speckle", 0.35)],
            &[c(0.33, 0.32, 0.31),
                    c(0.60, 0.58, 0.55),
                    c(0.44, 0.38, 0.31),
                    c(0.62, 0.64, 0.52),
            ],
        ),
        FINE,
        0.1,
        0.08,
        (0.62, 0.92),
        0.0,
    ),
    preset(
        "Basalt Columns",
        "Realistic Rock",
        "Dark volcanic rock broken into angular blocks.",
        layer(
            "rock_fracture",
            &[
                ("cells", 6.0),
                ("crack", 0.12),
                ("tilt", 0.3),
                ("jitter", 0.6),
            ],
            &[c(0.05, 0.05, 0.06), c(0.26, 0.26, 0.29)],
        ),
        COARSE,
        0.35,
        0.3,
        (0.4, 0.78),
        0.0,
    ),
    preset(
        "Limestone Strata",
        "Realistic Rock",
        "Sedimentary limestone layers eroded by weather.",
        layer(
            "strata",
            &[("layers", 16.0), ("warp", 0.45), ("tone", 0.95)],
            &[c(0.50, 0.45, 0.36), c(0.88, 0.83, 0.72)],
        ),
        GRIME,
        0.4,
        0.3,
        (0.7, 0.95),
        0.0,
    ),
    preset(
        "Sandstone Canyon",
        "Realistic Rock",
        "Wind-carved red sandstone bands.",
        layer(
            "strata",
            &[
                ("layers", 22.0),
                ("warp", 0.7),
                ("tone", 0.6),
                ("grain", 0.6),
            ],
            &[c(0.50, 0.36, 0.26), c(0.84, 0.66, 0.48)],
        ),
        FINE,
        0.35,
        0.35,
        (0.8, 0.98),
        0.0,
    ),
    with_accent(
        preset(
            "Mossy Boulder",
            "Realistic Rock",
            "Granite boulder swallowed by damp moss.",
            layer(
                "weathered_rock",
                &[("lichen", 0.0), ("seed", 5.0)],
                &[c(0.27, 0.27, 0.25),
                    c(0.52, 0.50, 0.46),
                    c(0.44, 0.38, 0.31),
                    c(0.62, 0.64, 0.52),
                ],
            ),
            FINE,
            0.1,
            0.1,
            (0.6, 0.9),
            0.0,
        ),
        accent(
            layer(
                "moss",
                &[("scale", 5.0)],
                &[c(0.09, 0.12, 0.05), c(0.27, 0.32, 0.13)],
            ),
            0.92,
            0.95,
            0.4,
        ),
    ),
    with_accent(
        preset(
            "Lichen Granite",
            "Realistic Rock",
            "Weathered granite patched with pale lichen.",
            layer(
                "weathered_rock",
                &[("lichen", 0.6), ("seed", 9.0)],
                &[c(0.35, 0.34, 0.33),
                    c(0.62, 0.60, 0.56),
                    c(0.44, 0.38, 0.31),
                    c(0.62, 0.64, 0.52),
                ],
            ),
            FINE,
            0.1,
            0.08,
            (0.65, 0.95),
            0.0,
        ),
        accent(
            layer(
                "lichen",
                &[("colonies", 19.0), ("coverage", 0.35), ("ragged", 1.0)],
                &[c(0.45, 0.43, 0.40), c(0.60, 0.62, 0.50)],
            ),
            0.85,
            0.95,
            0.3,
        ),
    ),
    preset(
        "River Pebbles",
        "Realistic Rock",
        "Smooth, rounded river stones packed tightly.",
        layer(
            "river_pebbles",
            &[("cells", 10.0)],
            &[
                c(0.26, 0.24, 0.21),
                c(0.74, 0.69, 0.60),
                c(0.06, 0.05, 0.04),
            ],
        ),
        FINE,
        0.3,
        0.4,
        (0.3, 0.65),
        0.0,
    ),
    with_accent(
        preset(
            "Wet Pebbles",
            "Realistic Rock",
            "Pebbles at the water line, glossy where wet.",
            layer(
                "river_pebbles",
                &[("cells", 12.0), ("gap", 0.1)],
                &[
                    c(0.30, 0.28, 0.25),
                    c(0.70, 0.66, 0.58),
                    c(0.05, 0.04, 0.03),
                ],
            ),
            FINE,
            0.3,
            0.4,
            (0.3, 0.65),
            0.0,
        ),
        accent(
            layer(
                "clouds",
                &[("coverage", 0.5)],
                &[c(0.05, 0.05, 0.05), c(0.14, 0.13, 0.12)],
            ),
            0.75,
            0.04,
            0.0,
        ),
    ),
    glowing(preset(
        "Lava Flow",
        "Realistic Rock",
        "Cooling crust split by glowing magma.",
        layer("lava", &[], &[c(0.03, 0.025, 0.025), c(1.0, 0.38, 0.05)]),
        COARSE,
        0.3,
        0.3,
        (0.55, 0.92),
        0.0,
    )),
    preset(
        "Frozen Lake",
        "Realistic Rock",
        "Cracked ice sheet with trapped bubbles.",
        layer(
            "ice_cracks",
            &[],
            &[c(0.45, 0.66, 0.80), c(0.93, 0.97, 1.0)],
        ),
        FINE,
        0.2,
        0.2,
        (0.04, 0.3),
        0.0,
    ),
    // ======================================================= Realistic Water
    with_accent(
        preset(
            "Ocean Swell",
            "Realistic Water",
            "Deep ocean with rolling swell and foam on the crests.",
            layer(
                "water_waves",
                &[("waves", 10.0), ("frequency", 3.0), ("choppy", 0.6)],
                &[c(0.03, 0.14, 0.24), c(0.16, 0.48, 0.60)],
            ),
            COARSE,
            0.08,
            0.3,
            (0.02, 0.1),
            0.0,
        ),
        accent(
            layer(
                "foam",
                &[("threshold", 0.7)],
                &[c(0.02, 0.18, 0.26), c(0.96, 0.98, 0.99)],
            ),
            0.9,
            0.45,
            0.12,
        ),
    ),
    preset(
        "Calm Lake",
        "Realistic Water",
        "Glassy lake with faint wind ripples.",
        layer(
            "water_waves",
            &[
                ("waves", 6.0),
                ("frequency", 6.0),
                ("choppy", 0.1),
                ("falloff", 1.7),
            ],
            &[c(0.03, 0.12, 0.15), c(0.12, 0.34, 0.38)],
        ),
        COARSE,
        0.05,
        0.12,
        (0.01, 0.05),
        0.0,
    ),
    with_accent(
        preset(
            "Choppy Sea",
            "Realistic Water",
            "Wind-whipped sea breaking into foam.",
            layer(
                "water_waves",
                &[
                    ("waves", 12.0),
                    ("frequency", 5.0),
                    ("choppy", 0.95),
                    ("spread", 0.8),
                ],
                &[c(0.04, 0.16, 0.22), c(0.20, 0.50, 0.58)],
            ),
            COARSE,
            0.1,
            0.35,
            (0.04, 0.18),
            0.0,
        ),
        accent(
            layer(
                "foam",
                &[("threshold", 0.55), ("lace", 0.7)],
                &[c(0.03, 0.2, 0.26), c(0.97, 0.99, 1.0)],
            ),
            1.0,
            0.5,
            0.2,
        ),
    ),
    preset(
        "Tropical Shallows",
        "Realistic Water",
        "Clear turquoise shallows with dancing caustics.",
        layer(
            "water_waves",
            &[("waves", 6.0), ("frequency", 5.0), ("choppy", 0.2)],
            &[c(0.05, 0.40, 0.45), c(0.45, 0.85, 0.80)],
        ),
        layer("caustics", &[], &[c(0.2, 0.5, 0.55), c(0.95, 1.0, 1.0)]),
        0.45,
        0.2,
        (0.02, 0.1),
        0.0,
    ),
    with_accent(
        preset(
            "River Rapids",
            "Realistic Water",
            "Fast white water over a rocky bed.",
            layer(
                "water_waves",
                &[
                    ("waves", 12.0),
                    ("frequency", 4.0),
                    ("choppy", 0.85),
                    ("wind", 90.0),
                    ("spread", 0.3),
                ],
                &[c(0.06, 0.20, 0.22), c(0.26, 0.52, 0.52)],
            ),
            COARSE,
            0.12,
            0.35,
            (0.05, 0.2),
            0.0,
        ),
        accent(
            layer(
                "foam",
                &[("threshold", 0.5), ("lace", 0.8)],
                &[c(0.05, 0.2, 0.22), c(0.98, 1.0, 1.0)],
            ),
            1.0,
            0.55,
            0.25,
        ),
    ),
    preset(
        "Rain Puddle",
        "Realistic Water",
        "Muddy puddle with expanding rain rings.",
        layer(
            "water_ripples",
            &[("sources", 14.0), ("frequency", 26.0), ("decay", 6.0)],
            &[c(0.10, 0.09, 0.07), c(0.42, 0.38, 0.32)],
        ),
        COARSE,
        0.1,
        0.1,
        (0.01, 0.06),
        0.0,
    ),
    preset(
        "Wet Glass Droplets",
        "Realistic Water",
        "Condensation beads on a glass pane.",
        layer(
            "water_droplets",
            &[],
            &[c(0.12, 0.14, 0.16), c(0.85, 0.92, 0.98)],
        ),
        FINE,
        0.1,
        0.55,
        (0.04, 0.22),
        0.0,
    ),
    with_accent(
        preset(
            "Swamp Water",
            "Realistic Water",
            "Murky stagnant water crusted with algae.",
            layer(
                "water_waves",
                &[("waves", 5.0), ("frequency", 4.0), ("choppy", 0.15)],
                &[c(0.05, 0.08, 0.03), c(0.22, 0.30, 0.11)],
            ),
            COARSE,
            0.15,
            0.15,
            (0.05, 0.15),
            0.0,
        ),
        accent(
            layer(
                "clouds",
                &[("coverage", 0.55), ("scale", 4.0)],
                &[c(0.08, 0.18, 0.03), c(0.30, 0.46, 0.10)],
            ),
            0.85,
            0.7,
            0.25,
        ),
    ),
    // ====================================================== Realistic Nature
    preset(
        "Lawn Grass",
        "Realistic Nature",
        "Short, dense, healthy lawn.",
        layer(
            "grass_blades",
            &[
                ("cells", 22.0),
                ("layers", 4.0),
                ("length", 1.0),
                ("width", 0.12),
            ],
            &[
                c(0.05, 0.12, 0.03),
                c(0.36, 0.56, 0.14),
                c(0.10, 0.08, 0.05),
            ],
        ),
        FINE,
        0.2,
        0.5,
        (0.6, 0.88),
        0.0,
    ),
    preset(
        "Meadow Grass",
        "Realistic Nature",
        "Long meadow grass leaning in the breeze.",
        layer(
            "grass_blades",
            &[
                ("cells", 20.0),
                ("layers", 4.0),
                ("length", 1.5),
                ("lean", 0.8),
                ("curl", 0.5),
            ],
            &[
                c(0.04, 0.09, 0.02),
                c(0.50, 0.62, 0.18),
                c(0.06, 0.05, 0.03),
            ],
        ),
        FINE,
        0.25,
        0.55,
        (0.55, 0.85),
        0.0,
    ),
    preset(
        "Dry Grass",
        "Realistic Nature",
        "Sun-bleached straw-coloured grass.",
        layer(
            "grass_blades",
            &[
                ("cells", 22.0),
                ("layers", 4.0),
                ("length", 1.3),
                ("lean", 0.7),
                ("curl", 0.45),
            ],
            &[
                c(0.20, 0.14, 0.06),
                c(0.82, 0.70, 0.38),
                c(0.12, 0.09, 0.05),
            ],
        ),
        FINE,
        0.25,
        0.5,
        (0.65, 0.92),
        0.0,
    ),
    preset(
        "Tall Wild Grass",
        "Realistic Nature",
        "Tall tangled wild grass, deep shadows.",
        layer(
            "grass_blades",
            &[
                ("cells", 14.0),
                ("layers", 5.0),
                ("length", 2.0),
                ("width", 0.12),
                ("lean", 1.0),
                ("curl", 0.7),
            ],
            &[
                c(0.02, 0.06, 0.015),
                c(0.38, 0.55, 0.14),
                c(0.04, 0.03, 0.02),
            ],
        ),
        FINE,
        0.3,
        0.6,
        (0.55, 0.85),
        0.0,
    ),
    preset(
        "Pine Needles",
        "Realistic Nature",
        "Fine brown needle bed under conifers.",
        layer(
            "grass_blades",
            &[
                ("cells", 28.0),
                ("layers", 4.0),
                ("length", 1.1),
                ("width", 0.055),
                ("lean", 1.0),
                ("curl", 0.1),
            ],
            &[
                c(0.26, 0.14, 0.07),
                c(0.64, 0.42, 0.20),
                c(0.10, 0.06, 0.03),
            ],
        ),
        FINE,
        0.2,
        0.45,
        (0.65, 0.9),
        0.0,
    ),
    with_accent(
        preset(
            "Forest Floor",
            "Realistic Nature",
            "Fallen leaves over damp earth, moss in the cracks.",
            layer(
                "leaf_litter",
                &[("cells", 18.0), ("layers", 5.0), ("size", 0.8)],
                &[
                    c(0.25, 0.18, 0.13),
                    c(0.56, 0.45, 0.31),
                    c(0.16, 0.125, 0.09),
                ],
            ),
            DIRT,
            0.3,
            0.4,
            (0.7, 0.95),
            0.0,
        ),
        accent(
            layer(
                "moss",
                &[("scale", 9.0), ("coverage", 0.22), ("contrast", 2.0)],
                &[c(0.08, 0.10, 0.04), c(0.22, 0.25, 0.10)],
            ),
            0.55,
            0.9,
            0.2,
        ),
    ),
    preset(
        "Autumn Leaves",
        "Realistic Nature",
        "A deep drift of red and orange leaves.",
        layer(
            "leaf_litter",
            &[("cells", 7.0), ("layers", 4.0), ("size", 1.0)],
            &[
                c(0.45, 0.10, 0.04),
                c(0.88, 0.50, 0.10),
                c(0.07, 0.04, 0.02),
            ],
        ),
        FINE,
        0.2,
        0.45,
        (0.6, 0.88),
        0.0,
    ),
    // ====================================================== Realistic Ground
    preset(
        "Rich Soil",
        "Realistic Ground",
        "Crumbly garden soil with small stones.",
        layer(
            "soil_clumps",
            &[],
            &[c(0.15, 0.10, 0.06), c(0.48, 0.34, 0.21)],
        ),
        FINE,
        0.3,
        0.5,
        (0.8, 1.0),
        0.0,
    ),
    with_accent(
        preset(
            "Forest Mud",
            "Realistic Ground",
            "Wet churned mud with glossy puddled patches.",
            layer(
                "soil_clumps",
                &[("clumps", 9.0), ("grain", 0.4)],
                &[c(0.10, 0.07, 0.045), c(0.34, 0.24, 0.15)],
            ),
            COARSE,
            0.25,
            0.4,
            (0.7, 0.95),
            0.0,
        ),
        accent(
            layer(
                "clouds",
                &[("coverage", 0.45)],
                &[c(0.04, 0.03, 0.02), c(0.10, 0.08, 0.06)],
            ),
            0.8,
            0.06,
            0.0,
        ),
    ),
    preset(
        "Fresh Asphalt",
        "Realistic Ground",
        "New road asphalt with exposed aggregate.",
        layer(
            "asphalt",
            &[("cells", 60.0), ("density", 0.75)],
            &[c(0.10, 0.10, 0.11), c(0.52, 0.50, 0.48)],
        ),
        FINE,
        0.2,
        0.4,
        (0.75, 0.95),
        0.0,
    ),
    with_accent(
        preset(
            "Cracked Asphalt",
            "Realistic Ground",
            "Sun-faded asphalt split by frost cracks.",
            layer(
                "asphalt",
                &[("cells", 60.0), ("density", 0.7), ("wear", 0.9)],
                &[c(0.18, 0.18, 0.19), c(0.58, 0.56, 0.53)],
            ),
            GRIME,
            0.35,
            0.4,
            (0.8, 0.98),
            0.0,
        ),
        accent(
            layer(
                "cracks",
                &[("scale", 4.0), ("width", 0.03), ("plate_var", 0.0)],
                &[c(0.02, 0.02, 0.02), c(0.3, 0.3, 0.3)],
            ),
            0.85,
            0.95,
            0.7,
        ),
    ),
    // ======================================================== Realistic Wood
    preset(
        "Oak Bark",
        "Realistic Wood",
        "Deep-furrowed oak bark.",
        layer(
            "bark_flakes",
            &[
                ("columns", 16.0),
                ("rows", 7.0),
                ("width", 0.68),
                ("length", 1.15),
                ("lift", 0.4),
                ("furrows", 0.7),
                ("uneven", 0.6),
            ],
            &[
                c(0.17, 0.13, 0.10),
                c(0.46, 0.42, 0.37),
                c(0.20, 0.27, 0.10),
                c(0.40, 0.28, 0.20),
            ],
        ),
        FINE,
        0.15,
        0.1,
        (0.8, 1.0),
        0.0,
    ),
    preset(
        "Pine Bark",
        "Realistic Wood",
        "Plated, reddish pine bark.",
        layer(
            "bark_flakes",
            &[
                ("columns", 22.0),
                ("rows", 11.0),
                ("layers", 5.0),
                ("width", 0.8),
                ("length", 1.05),
                ("lift", 0.9),
                ("weather", 0.35),
            ],
            &[
                c(0.25, 0.18, 0.14),
                c(0.45, 0.38, 0.32),
                c(0.16, 0.22, 0.08),
                c(0.44, 0.31, 0.24),
            ],
        ),
        FINE,
        0.15,
        0.1,
        (0.75, 0.98),
        0.0,
    ),
    with_accent(
        preset(
            "Birch Bark",
            "Realistic Wood",
            "Pale birch bark with dark horizontal lenticels.",
            layer(
                "bark_paper",
                &[],
                &[
                    c(0.16, 0.14, 0.12),
                    c(0.86, 0.84, 0.78),
                    c(0.62, 0.52, 0.40),
                ],
            ),
            FINE,
            0.1,
            0.1,
            (0.6, 0.88),
            0.0,
        ),
        accent(
            layer(
                "lichen",
                &[("colonies", 4.0), ("coverage", 0.08)],
                &[c(0.88, 0.86, 0.80), c(0.50, 0.58, 0.32)],
            ),
            0.5,
            0.9,
            0.1,
        ),
    ),
    // ===================================================== Realistic Man-made
    preset(
        "Carbon Fibre",
        "Realistic Man-made",
        "2x2 twill carbon-fibre weave under clear coat.",
        layer(
            "carbon_fibre",
            &[],
            &[c(0.015, 0.015, 0.02), c(0.26, 0.28, 0.32)],
        ),
        FINE,
        0.05,
        0.35,
        (0.1, 0.3),
        0.0,
    ),
    preset(
        "Chipped Red Paint",
        "Realistic Man-made",
        "Red enamel chipped down to bare steel.",
        layer(
            "paint_chips",
            &[("scale", 12.0), ("coverage", 0.28)],
            &[c(0.62, 0.08, 0.06), c(0.42, 0.42, 0.43)],
        ),
        SCRATCHED,
        0.3,
        0.3,
        (0.3, 0.7),
        0.45,
    ),
    preset(
        "Chipped Blue Paint",
        "Realistic Man-made",
        "Flaking blue paint on a steel panel.",
        layer(
            "paint_chips",
            &[("scale", 12.0), ("coverage", 0.35)],
            &[c(0.10, 0.22, 0.50), c(0.45, 0.45, 0.47)],
        ),
        SCRATCHED,
        0.3,
        0.3,
        (0.3, 0.7),
        0.5,
    ),
    with_accent(
        preset(
            "Rusty Painted Panel",
            "Realistic Man-made",
            "Peeling paint with rust blooming underneath.",
            layer(
                "paint_chips",
                &[("scale", 10.0), ("coverage", 0.5)],
                &[c(0.20, 0.34, 0.22), c(0.40, 0.40, 0.40)],
            ),
            SCRATCHED,
            0.3,
            0.3,
            (0.4, 0.8),
            0.4,
        ),
        accent(
            layer(
                "rust",
                &[("scale", 5.0)],
                &[c(0.20, 0.08, 0.03), c(0.64, 0.28, 0.08)],
            ),
            0.85,
            0.9,
            0.3,
        ),
    ),
    with_accent(
        preset(
            "Mossy Brick Wall",
            "Realistic Man-made",
            "Old brick wall with moss in the mortar joints.",
            layer(
                "bricks_pro",
                &[],
                &[c(0.48, 0.45, 0.42), c(0.52, 0.22, 0.14)],
            ),
            GRIME,
            0.55,
            0.35,
            (0.75, 0.97),
            0.0,
        ),
        accent(
            layer(
                "moss",
                &[("scale", 6.0), ("coverage", 0.35)],
                &[c(0.05, 0.12, 0.03), c(0.26, 0.42, 0.10)],
            ),
            0.7,
            0.95,
            0.3,
        ),
    ),
    // ============================================================== Varied
    varied(
        preset(
            "Varied Brick Wall",
            "Varied",
            "Running-bond bricks where every brick has its own tone and the wall drifts in large patches.",
            layer("bricks_pro", &[], &[c(0.55, 0.53, 0.50), c(0.55, 0.20, 0.13)]),
            GRIME,
            0.5,
            0.3,
            (0.7, 0.95),
            0.0,
        ),
        0.9,
        14,
        0.8,
        true,
    ),
    varied(
        preset(
            "Varied Cobblestone",
            "Varied",
            "Cobblestones with per-stone tone and soft patches of weathering.",
            layer("cobblestones", &[], &[c(0.14, 0.13, 0.12), c(0.60, 0.57, 0.52)]),
            DIRT,
            0.45,
            0.35,
            (0.65, 0.95),
            0.0,
        ),
        1.0,
        12,
        0.7,
        true,
    ),
    varied(
        preset(
            "Varied Planks",
            "Varied",
            "Wooden planks with plank-to-plank colour and a Simplex drift along the boards.",
            layer("planks", &[], &[c(0.16, 0.09, 0.04), c(0.58, 0.38, 0.20)]),
            FINE,
            0.4,
            0.2,
            (0.45, 0.8),
            0.0,
        ),
        0.8,
        6,
        0.9,
        true,
    ),
    varied(
        preset(
            "Varied Hex Tiles",
            "Varied",
            "Hexagonal ceramic tiles where each tile is a slightly different shade.",
            layer("hex_tiles", &[], &[c(0.09, 0.09, 0.09), c(0.72, 0.70, 0.64)]),
            FINE,
            0.3,
            0.2,
            (0.25, 0.6),
            0.0,
        ),
        0.5,
        12,
        0.9,
        true,
    ),
    varied(
        preset(
            "WFC Brick Remix",
            "Varied",
            "A brick wall rebuilt by Wave Function Collapse: new, never-repeating arrangements of bricks obeying the sample's local rules.",
            layer("variation_wfc", &[("cells", 28.0), ("softness", 0.2)], &[]),
            GRIME,
            0.45,
            0.4,
            (0.7, 0.95),
            0.0,
        ),
        0.6,
        0,
        0.0,
        false,
    ),
    varied(
        preset(
            "Diamond-Square Badlands",
            "Varied",
            "Fractal sandstone terrain from the Diamond-Square algorithm, weathered by Simplex drift.",
            layer("variation_diamond_square", &[("exponent", 7.0), ("roughness", 0.8)], &[c(0.28, 0.17, 0.10), c(0.82, 0.62, 0.40)]),
            FINE,
            0.35,
            0.7,
            (0.8, 1.0),
            0.0,
        ),
        1.0,
        0,
        0.0,
        false,
    ),
    varied(
        preset(
            "Diamond-Square Moss Rock",
            "Varied",
            "Fractal grey rock with green patches blended in by noise.",
            layer("variation_diamond_square", &[("exponent", 6.0), ("roughness", 0.65), ("contrast", 1.8)], &[c(0.12, 0.12, 0.12), c(0.60, 0.58, 0.54)]),
            COARSE,
            0.4,
            0.6,
            (0.7, 0.95),
            0.0,
        ),
        1.0,
        0,
        0.0,
        false,
    ),
];

pub fn presets() -> &'static [Preset] {
    PRESETS
}

pub fn categories() -> Vec<&'static str> {
    let mut out: Vec<&'static str> = Vec::new();
    for preset in PRESETS {
        if !out.contains(&preset.category) {
            out.push(preset.category);
        }
    }
    out
}

/// Albedo calibration of the natural materials: how much light their colours are scaled by (linear) and the saturation
/// kept. The ramps were picked by eye and came out several times darker than the real thing, so ground went black in the
/// shade next to leaves. The resulting mean luminance is held by `natural_materials_reflect_like_the_real_thing`.
const ALBEDO: &[(&str, f32, f32)] = &[
    ("Dirt", 4.4, 0.6),
    ("Mud", 4.0, 0.85),
    ("Moss", 1.6, 0.85),
    ("Bark", 4.5, 0.8),
    ("Basalt Columns", 3.0, 1.0),
    ("Lawn Grass", 3.1, 0.75),
    ("Meadow Grass", 2.7, 0.75),
    ("Dry Grass", 4.6, 0.8),
    ("Dead Grass", 1.6, 0.9),
    ("Tall Wild Grass", 2.6, 0.75),
    ("Pine Needles", 4.4, 0.75),
    ("Forest Floor", 2.5, 0.7),
    ("Rich Soil", 2.1, 0.85),
    ("Forest Mud", 3.3, 0.85),
    ("Oak Bark", 1.25, 0.85),
    ("Pine Bark", 1.0, 0.85),
];

/// The last steps of a natural surface, all of them taken from its own relief: what separates a photograph of bark from a
/// drawing of it is less the pattern than how each spot of it answers the light.
#[derive(Debug, Clone, Copy)]
struct Finish {
    /// How far edges crumble along the slope of a noise (Slope Blur), in picture widths.
    chips: f32,
    /// Fine grain in the relief and the roughness; the colour does not get it.
    grain: f32,
    /// How pale worn edges are.
    wear: f32,
    /// Roughness of the ridges, polished by wind and touch, and of the hollows, full of dust.
    roughness: (f32, f32),
    /// Depth of the shade in the hollows. Above 1 the deepest ones go fully black, which no crack in daylight is: light
    /// bounces between its walls.
    occlusion: f32,
    /// How deep the relief is, as a share of the picture's width.
    depth: f32,
}

#[rustfmt::skip]
const FINISHES: &[(&str, Finish)] = &[
    ("Oak Bark", Finish { chips: 0.003, grain: 0.03, wear: 0.35, roughness: (0.55, 0.95), occlusion: 0.8, depth: 0.022 }),
    ("Pine Bark", Finish { chips: 0.003, grain: 0.03, wear: 0.30, roughness: (0.52, 0.94), occlusion: 0.8, depth: 0.014 }),
    ("Birch Bark", Finish { chips: 0.0, grain: 0.03, wear: 0.0, roughness: (0.45, 0.85), occlusion: 0.8, depth: 0.005 }),
    ("Cliff Granite", Finish { chips: 0.004, grain: 0.02, wear: 0.25, roughness: (0.48, 0.92), occlusion: 0.8, depth: 0.035 }),
    ("Mossy Boulder", Finish { chips: 0.004, grain: 0.02, wear: 0.15, roughness: (0.50, 0.96), occlusion: 0.8, depth: 0.035 }),
    ("Lichen Granite", Finish { chips: 0.004, grain: 0.02, wear: 0.20, roughness: (0.48, 0.92), occlusion: 0.8, depth: 0.035 }),
    ("Forest Floor", Finish { chips: 0.0, grain: 0.02, wear: 0.0, roughness: (0.66, 0.98), occlusion: 0.8, depth: 0.020 }),
    ("Dead Grass", Finish { chips: 0.0, grain: 0.02, wear: 0.0, roughness: (0.70, 0.98), occlusion: 0.8, depth: 0.012 }),
    ("Trodden Path", Finish { chips: 0.0, grain: 0.03, wear: 0.0, roughness: (0.74, 0.98), occlusion: 0.8, depth: 0.012 }),
    ("Damp Path", Finish { chips: 0.0, grain: 0.03, wear: 0.0, roughness: (0.38, 0.75), occlusion: 0.8, depth: 0.012 }),
];

/// Wires a finish between the raw colour and height and the output. Returns the nodes that carry colour, roughness, height
/// and occlusion.
fn add_finish(
    graph: &mut MaterialGraph,
    f: &Finish,
    colour: NodeId,
    height: NodeId,
    seed: i32,
) -> [NodeId; 4] {
    let seed = (31 + seed).clamp(0, 9999) as f32;
    let at = |column: f32, row: f32| Point::new(520.0 + column * 250.0, row);
    let mut relief = height;
    if f.chips > 0.0 {
        let slope = math(
            graph,
            "perlin_fbm",
            &[("scale", 20.0), ("octaves", 4.0), ("seed", seed)],
            at(-1.0, 360.0),
        );
        let chipped = math(
            graph,
            "slope_blur",
            &[("intensity", f.chips), ("mode", 1.0)],
            at(0.0, 160.0),
        );
        graph.connect(relief, 0, chipped, 0);
        graph.connect(slope, 1, chipped, 1);
        relief = chipped;
    }
    let grain = math(
        graph,
        "perlin_fbm",
        &[("scale", 64.0), ("octaves", 5.0), ("seed", seed + 1.0)],
        at(0.0, 460.0),
    );
    let grained = math(graph, "math_lerp", &[("factor", f.grain)], at(1.0, 160.0));
    graph.connect(relief, 0, grained, 0);
    graph.connect(grain, 1, grained, 1);

    let (smooth, coarse) = f.roughness;
    let from_relief = math(
        graph,
        "roughness_from_height",
        &[
            ("base", (smooth + coarse) * 0.5),
            ("range", coarse - smooth),
            ("cavity", 0.15),
            ("invert", 1.0),
        ],
        at(2.0, 60.0),
    );
    let rough = math(
        graph,
        "math_lerp",
        &[("factor", f.grain * 4.0)],
        at(3.0, 60.0),
    );
    graph.connect(grained, 0, from_relief, 0);
    graph.connect(from_relief, 0, rough, 0);
    graph.connect(grain, 1, rough, 1);

    let shade = math(
        graph,
        "ao_multiscale",
        &[("radius", 0.012), ("intensity", f.occlusion)],
        at(3.0, 360.0),
    );
    graph.connect(grained, 0, shade, 0);

    let mut worn = colour;
    if f.wear > 0.0 {
        let edges = math(
            graph,
            "edge_wear",
            &[("width", 0.006), ("amount", f.wear), ("scale", 24.0)],
            at(2.0, -260.0),
        );
        let paler = math(graph, "math_lerp", &[("b_value", 0.62)], at(3.0, -160.0));
        graph.connect(relief, 0, edges, 0);
        graph.connect(colour, 0, paler, 0);
        graph.connect(edges, 0, paler, 2);
        worn = paler;
    }
    [worn, rough, grained, shade]
}

/// Scales every colour of a graph's patterns by `gain` in linear light.
fn calibrate(graph: &mut MaterialGraph, layers: &[NodeId], gain: f32, saturation: f32) {
    for node in graph.nodes.iter_mut().filter(|n| layers.contains(&n.id)) {
        if let NodeKind::Proc { colors, .. } = &mut node.kind {
            for color in colors.iter_mut() {
                let rgb = crate::uikit::nature::surface::relight(
                    [color[0], color[1], color[2]],
                    gain,
                    saturation,
                );
                color[..3].copy_from_slice(&rgb);
            }
        }
    }
}

const DENSITY_KEYS: [&str; 5] = ["scale", "count", "columns", "rows", "cells"];

fn add_layer(
    graph: &mut MaterialGraph,
    layer: &Layer,
    params: &PresetParams,
    position: Point,
    density: bool,
) -> NodeId {
    let op = procedural::find(layer.op).unwrap_or_else(|| panic!("unknown op {}", layer.op));
    let NodeKind::Proc {
        op,
        params: mut values,
        mut colors,
    } = NodeKind::proc_default(op)
    else {
        unreachable!("proc_default returns Proc");
    };
    for (key, value) in layer.params {
        let index =
            op.0.params
                .iter()
                .position(|spec| spec.key == *key)
                .unwrap_or_else(|| panic!("op {} has no parameter {key}", layer.op));
        values[index] = *value;
    }
    for (index, color) in layer.colors.iter().enumerate() {
        if let Some(slot) = colors.get_mut(index) {
            *slot = *color;
        }
    }
    for (index, spec) in op.0.params.iter().enumerate() {
        if spec.key == "seed" {
            values[index] = (values[index] + params.seed as f32).clamp(spec.min, spec.max);
        } else if density && DENSITY_KEYS.contains(&spec.key) {
            let scaled = if matches!(spec.kind, procedural::ParamKind::Int) {
                (values[index] * params.scale).round().max(1.0)
            } else {
                values[index] * params.scale
            };
            values[index] = scaled.clamp(spec.min, spec.max);
        }
    }
    graph.add_node(
        NodeKind::Proc {
            op,
            params: values,
            colors,
        },
        position,
    )
}

fn math(graph: &mut MaterialGraph, id: &str, set: &[(&str, f32)], position: Point) -> NodeId {
    let op = procedural::find(id).unwrap_or_else(|| panic!("unknown op {id}"));
    let NodeKind::Proc {
        op,
        mut params,
        colors,
    } = NodeKind::proc_default(op)
    else {
        unreachable!("proc_default returns Proc");
    };
    for (key, value) in set {
        let index =
            op.0.params
                .iter()
                .position(|spec| spec.key == *key)
                .unwrap_or_else(|| panic!("op {id} has no parameter {key}"));
        params[index] = *value;
    }
    graph.add_node(NodeKind::Proc { op, params, colors }, position)
}

impl Preset {
    pub fn build(&self, params: &PresetParams) -> MaterialGraph {
        let mut graph = MaterialGraph {
            nodes: Vec::new(),
            links: Vec::new(),
            next_id: 1,
            resolution: 512,
        };
        let wear = params.wear.clamp(0.0, 3.0);
        let mix = (self.detail_mix * wear).clamp(0.0, 1.0);
        let relief = (self.relief * wear).clamp(0.0, 0.9);

        let base = add_layer(
            &mut graph,
            &self.base,
            params,
            Point::new(-520.0, -120.0),
            true,
        );
        let detail = add_layer(
            &mut graph,
            &self.detail,
            params,
            Point::new(-520.0, 180.0),
            false,
        );
        let shade = math(&mut graph, "math_multiply", &[], Point::new(-260.0, -150.0));
        let colour_raw = math(
            &mut graph,
            "math_lerp",
            &[("factor", mix)],
            Point::new(-20.0, -150.0),
        );
        let height_raw = math(
            &mut graph,
            "math_lerp",
            &[("factor", relief)],
            Point::new(-20.0, 20.0),
        );
        let rough_raw = math(
            &mut graph,
            "math_remap",
            &[("out_min", self.roughness.0), ("out_max", self.roughness.1)],
            Point::new(-20.0, 190.0),
        );
        let (colour, rough, height) = (colour_raw, rough_raw, height_raw);
        let mut coloured = vec![base];
        let (colour, rough, height) = match &self.accent {
            Some(accent) => {
                let layer = add_layer(
                    &mut graph,
                    &accent.layer,
                    params,
                    Point::new(-520.0, 480.0),
                    false,
                );
                coloured.push(layer);
                let mask = math(
                    &mut graph,
                    "math_remap",
                    &[(
                        "out_max",
                        (accent.strength * wear.clamp(0.3, 1.5)).clamp(0.0, 1.0),
                    )],
                    Point::new(-260.0, 480.0),
                );
                let lift = math(
                    &mut graph,
                    "math_remap",
                    &[(
                        "out_max",
                        (accent.relief * wear.clamp(0.3, 1.5)).clamp(0.0, 1.0),
                    )],
                    Point::new(-260.0, 620.0),
                );
                let tinted = math(&mut graph, "math_lerp", &[], Point::new(240.0, -150.0));
                let wet = math(
                    &mut graph,
                    "math_lerp",
                    &[("b_value", accent.rough_to)],
                    Point::new(240.0, 190.0),
                );
                let raised = math(&mut graph, "math_lerp", &[], Point::new(240.0, 20.0));
                graph.connect(layer, 1, mask, 0);
                graph.connect(layer, 1, lift, 0);
                graph.connect(colour, 0, tinted, 0);
                graph.connect(layer, 0, tinted, 1);
                graph.connect(mask, 0, tinted, 2);
                graph.connect(rough, 0, wet, 0);
                graph.connect(mask, 0, wet, 2);
                graph.connect(height, 0, raised, 0);
                graph.connect(layer, 1, raised, 1);
                graph.connect(lift, 0, raised, 2);
                (tinted, wet, raised)
            }
            None => (colour, rough, height),
        };
        let colour = match &self.vary {
            Some(vary) => {
                let seed = 1.0 + params.seed as f32;
                let amount = vary.noise * wear.clamp(0.5, 1.5);
                let drift = math(
                    &mut graph,
                    "variation_noise",
                    &[
                        ("brightness", (0.30 * amount).clamp(0.0, 1.0)),
                        ("hue", 14.0 * amount),
                        ("saturation", (0.28 * amount).clamp(0.0, 1.0)),
                        ("scale", 3.0),
                        ("seed", seed),
                    ],
                    Point::new(520.0, -150.0),
                );
                graph.connect(colour, 0, drift, 0);
                if vary.cells > 0 || vary.cell_ids {
                    let cells = math(
                        &mut graph,
                        "variation_cells",
                        &[
                            ("cells", vary.cells as f32),
                            ("brightness", (0.35 * vary.cell_amount).clamp(0.0, 1.0)),
                            ("hue", 8.0 * vary.cell_amount),
                            ("saturation", (0.22 * vary.cell_amount).clamp(0.0, 1.0)),
                            ("seed", seed),
                        ],
                        Point::new(780.0, -150.0),
                    );
                    graph.connect(drift, 0, cells, 0);
                    if vary.cell_ids {
                        graph.connect(base, 2, cells, 1);
                    }
                    cells
                } else {
                    drift
                }
            }
            None => colour,
        };
        let finish = FINISHES.iter().find(|(name, _)| *name == self.name);
        let (colour, rough, height, occlusion) = match finish {
            Some((_, finish)) => {
                let [colour, rough, height, shade] =
                    add_finish(&mut graph, finish, colour, height, params.seed);
                (colour, rough, height, Some(shade))
            }
            None => (colour, rough, height, None),
        };
        let right = match (finish.is_some(), self.vary.is_some()) {
            (true, _) => 1560.0,
            (_, true) => 1040.0,
            _ => 260.0,
        };
        let output = graph.add_node(
            NodeKind::Output {
                roughness: 0.5,
                metallic: self.metallic,
                height: 0.5,
                ao: 1.0,
                options: OutputOptions {
                    relief_depth: finish
                        .map_or(OutputOptions::default().relief_depth, |(_, f)| f.depth),
                    ..OutputOptions::default()
                },
            },
            Point::new(right, -20.0),
        );
        // Pattern ops: 0 = colour, 1 = value (relief).
        graph.connect(base, 0, shade, 0);
        graph.connect(detail, 0, shade, 1);
        graph.connect(base, 0, colour_raw, 0);
        graph.connect(shade, 0, colour_raw, 1);
        graph.connect(base, 1, height_raw, 0);
        graph.connect(detail, 1, height_raw, 1);
        graph.connect(detail, 1, rough_raw, 0);
        if self.emissive {
            graph.connect(base, 2, output, 5);
        }
        graph.connect(colour, 0, output, 0);
        graph.connect(rough, 0, output, 1);
        graph.connect(height, 0, output, 3);
        if let Some(occlusion) = occlusion {
            graph.connect(occlusion, 0, output, 4);
        }
        if let Some((_, gain, saturation)) = ALBEDO.iter().find(|(name, ..)| *name == self.name) {
            calibrate(&mut graph, &coloured, *gain, *saturation);
        }
        graph
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn std_dev(values: &[u8]) -> f32 {
        let n = values.len() as f32;
        let mean = values.iter().map(|v| *v as f32 / 255.0).sum::<f32>() / n;
        (values
            .iter()
            .map(|v| (*v as f32 / 255.0 - mean).powi(2))
            .sum::<f32>()
            / n)
            .sqrt()
    }

    fn bake(preset: &Preset, params: &PresetParams) -> crate::uikit::generators::BakedMaterial {
        let mut graph = preset.build(params);
        graph.resolution = 64;
        graph.bake().expect("preset bakes")
    }

    #[test]
    fn library_has_thirty_presets_across_categories() {
        assert!(presets().len() >= 70, "{}", presets().len());
        assert!(categories().len() >= 13);
        let mut names: Vec<_> = presets().iter().map(|p| p.name).collect();
        names.sort_unstable();
        names.dedup();
        assert_eq!(names.len(), presets().len(), "preset names are unique");
    }

    #[test]
    fn every_preset_bakes_with_relief() {
        for preset in presets() {
            let baked = bake(preset, &PresetParams::default());
            assert_eq!(baked.base.len(), 64 * 64 * 4, "{}", preset.name);
            let first = &baked.base[0..3];
            assert!(
                baked.base.chunks(4).any(|px| &px[0..3] != first),
                "{} has a constant base colour",
                preset.name
            );
            let deviation = std_dev(&baked.height);
            assert!(deviation > 0.02, "{} height std {deviation}", preset.name);
            assert!(std_dev(&baked.roughness) >= 0.0);
        }
    }

    #[test]
    fn presets_are_deterministic_and_seedable() {
        for preset in presets() {
            let a = bake(preset, &PresetParams::default());
            let b = bake(preset, &PresetParams::default());
            assert_eq!(a.base, b.base, "{}", preset.name);
            assert_eq!(a.height, b.height, "{}", preset.name);
        }
        let preset = &presets()[0];
        let other = bake(
            preset,
            &PresetParams {
                seed: 7,
                ..PresetParams::default()
            },
        );
        assert_ne!(bake(preset, &PresetParams::default()).base, other.base);
    }

    #[test]
    fn presets_survive_text_roundtrip() {
        for preset in presets() {
            let graph = preset.build(&PresetParams::default());
            let text = graph.to_text();
            let loaded = MaterialGraph::from_text(&text).expect("parses");
            assert_eq!(loaded.nodes.len(), graph.nodes.len(), "{}", preset.name);
            assert_eq!(loaded.links.len(), graph.links.len(), "{}", preset.name);
        }
    }

    #[test]
    fn output_options_roundtrip_and_channels_render() {
        use crate::uikit::generators::PreviewChannel;
        let mut graph = presets()[0].build(&PresetParams::default());
        let output = graph.output_node().expect("output");
        if let Some(NodeKind::Output { options, .. }) = graph.node_mut(output).map(|n| &mut n.kind)
        {
            options.auto_height = false;
            options.height_contrast = 2.5;
        }
        let loaded = MaterialGraph::from_text(&graph.to_text()).expect("parses");
        let output = loaded.output_node().expect("output");
        assert!(matches!(
            loaded.node(output).map(|n| &n.kind),
            Some(NodeKind::Output { options, .. })
                if !options.auto_height && (options.height_contrast - 2.5).abs() < 1e-4
        ));
        let baked = bake(&presets()[0], &PresetParams::default());
        for channel in PreviewChannel::ALL {
            assert!(!channel.label().is_empty());
            assert_eq!(baked.channel_rgba(channel).len(), 64 * 64 * 4);
        }
    }
}

#[cfg(test)]
mod varied_tests {
    use super::*;

    #[test]
    fn varied_presets_drive_cell_variation_from_the_patterns_own_cell_ids() {
        let preset = presets()
            .iter()
            .find(|p| p.name == "Varied Brick Wall")
            .expect("preset");
        let graph = preset.build(&PresetParams::default());
        let cells = graph
            .nodes
            .iter()
            .find(|n| matches!(&n.kind, NodeKind::Proc { op, .. } if op.def().id == "variation_cells"))
            .expect("cell variation node");
        let link = graph
            .links
            .iter()
            .find(|l| l.to == cells.id && l.input == 1)
            .expect("the cell-id input must be wired to the brick pattern");
        assert_eq!(link.output, 2, "the pattern's Variation output");
    }

    /// Mean luminance (linear) of a baked preset.
    fn luminance(name: &str) -> f32 {
        let preset = presets().iter().find(|p| p.name == name).unwrap();
        let mut graph = preset.build(&PresetParams::default());
        graph.resolution = 128;
        crate::uikit::nature::surface::mean_luminance(&graph.bake().unwrap().base)
    }

    #[test]
    fn hollows_of_finished_materials_are_shaded_but_never_black() {
        for (name, _) in FINISHES {
            let preset = presets().iter().find(|p| p.name == *name).expect(name);
            let mut graph = preset.build(&PresetParams::default());
            graph.resolution = 256;
            let darkest = graph.bake().expect("bakes").ao.into_iter().min().unwrap();
            assert!((40..180).contains(&darkest), "{name}: {darkest}");
        }
    }

    #[test]
    fn relief_is_as_steep_at_every_resolution_and_follows_its_depth() {
        let preset = presets().iter().find(|p| p.name == "Oak Bark").unwrap();
        // The mean lean of the surface, in degrees.
        let lean = |resolution: u32, depth: Option<f32>| {
            let mut graph = preset.build(&PresetParams::default());
            graph.resolution = resolution;
            for node in &mut graph.nodes {
                if let (NodeKind::Output { options, .. }, Some(depth)) = (&mut node.kind, depth) {
                    options.relief_depth = depth;
                }
            }
            let normal = graph.bake().expect("bakes").normal_rgba8(false);
            let up = |p: &[u8]| (f32::from(p[2]) / 127.5 - 1.0).clamp(0.0, 1.0).acos();
            normal.chunks(4).map(up).sum::<f32>().to_degrees() / (resolution * resolution) as f32
        };
        let (small, large) = (lean(256, None), lean(1024, None));
        assert!(small > 8.0, "{small}");
        assert!(
            large > small * 0.9,
            "more pixels flatten it: {small} {large}"
        );
        assert!(lean(256, Some(0.002)) < small * 0.4);
    }

    #[test]
    fn finished_materials_are_smoother_on_the_ridges_than_in_the_hollows() {
        for (name, _) in FINISHES {
            let preset = presets().iter().find(|p| p.name == *name).expect(name);
            let mut graph = preset.build(&PresetParams::default());
            graph.resolution = 256;
            let baked = graph.bake().expect("bakes");
            let mut spots: Vec<(u8, u8)> = baked
                .height
                .iter()
                .copied()
                .zip(baked.roughness.iter().copied())
                .collect();
            spots.sort_unstable();
            let mean = |part: &[(u8, u8)]| {
                part.iter().map(|(_, r)| f32::from(*r) / 255.0).sum::<f32>() / part.len() as f32
            };
            let fifth = spots.len() / 5;
            let (hollow, ridge) = (mean(&spots[..fifth]), mean(&spots[spots.len() - fifth..]));
            assert!(hollow - ridge > 0.06, "{name}: {hollow:.2} {ridge:.2}");
        }
    }

    #[test]
    fn natural_materials_reflect_like_the_real_thing() {
        for (name, low, high) in [
            ("Dirt", 0.10, 0.20),
            ("Cliff Granite", 0.14, 0.30),
            ("Trodden Path", 0.08, 0.18),
            ("Damp Path", 0.045, 0.10),
            ("Dead Grass", 0.07, 0.16),
            ("Mud", 0.04, 0.08),
            ("Moss", 0.05, 0.10),
            ("Bark", 0.07, 0.16),
            ("Basalt Columns", 0.04, 0.10),
            ("Lawn Grass", 0.05, 0.12),
            ("Meadow Grass", 0.06, 0.13),
            ("Dry Grass", 0.13, 0.26),
            ("Tall Wild Grass", 0.06, 0.13),
            ("Pine Needles", 0.05, 0.12),
            ("Forest Floor", 0.07, 0.15),
            ("Rich Soil", 0.06, 0.13),
            ("Forest Mud", 0.04, 0.08),
            ("Oak Bark", 0.08, 0.16),
            ("Pine Bark", 0.08, 0.16),
            ("Birch Bark", 0.3, 0.55),
        ] {
            let light = luminance(name);
            assert!(
                (low..=high).contains(&light),
                "{name}: {light:.3} is not in {low}..{high}"
            );
        }
    }
}
