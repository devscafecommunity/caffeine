//! Bark: the plated, furrowed kind of oaks and pines, and the smooth papery kind of birches.

use super::*;

const OUT_BARK: &[PortDef] = &[
    port("Color"),
    scalar_port("Value"),
    scalar_port("Variation"),
];

const PLATES_P: &[ParamSpec] = &[
    int("columns", "Ridges around", 4, 48, 19),
    int("rows", "Joins along", 1, 24, 3),
    float("furrow", "Furrow width", 0.02, 1.0, 0.6, 0.01),
    float("cracks", "Cross cracks", 0.0, 1.0, 0.5, 0.01),
    float("scales", "Flaking layers", 0.0, 1.0, 0.45, 0.01),
    float("fibre", "Fibres", 0.0, 1.0, 0.7, 0.01),
    float("warp", "Meander", 0.0, 2.0, 1.0, 0.01),
    float("weather", "Weathering", 0.0, 1.0, 0.5, 0.01),
    float("moss", "Moss in the furrows", 0.0, 1.0, 0.15, 0.01),
    int("seed", "Seed", 0, 9999, 1),
];
const PLATES_C: &[ColorSpec] = &[
    color("dark", "Furrows", [0.17, 0.13, 0.10, 1.0]),
    color("light", "Outer bark", [0.46, 0.42, 0.37, 1.0]),
    color("moss", "Moss", [0.20, 0.27, 0.10, 1.0]),
    color("inner", "Inner bark", [0.40, 0.28, 0.20, 1.0]),
];
const PAPER_P: &[ParamSpec] = &[
    int("rows", "Marks along", 6, 64, 28),
    float("marks", "Marks", 0.0, 1.0, 0.5, 0.01),
    float("curls", "Papery curls", 0.0, 1.0, 0.5, 0.01),
    float("stains", "Stains", 0.0, 1.0, 0.35, 0.01),
    int("seed", "Seed", 0, 9999, 1),
];
const PAPER_C: &[ColorSpec] = &[
    color("dark", "Marks", [0.16, 0.14, 0.12, 1.0]),
    color("light", "Paper", [0.86, 0.84, 0.78, 1.0]),
    color("stain", "Stains", [0.62, 0.52, 0.40, 1.0]),
];

fn pn_hash(x: i32, y: i32, seed: u32) -> f32 {
    let mut h = seed.wrapping_mul(0x9E37_79B1)
        ^ (x as u32).wrapping_mul(0x85EB_CA6B)
        ^ (y as u32).wrapping_mul(0xC2B2_AE35);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2C1B_3C6D);
    h ^= h >> 12;
    h = h.wrapping_mul(0x297A_2D39);
    h ^= h >> 15;
    (h >> 8) as f32 / 16_777_215.0
}

/// Value noise that tiles with an integer period on both axes (0..1). `x`/`y` are in lattice
/// cells, so the image repeats seamlessly every `px` x `py` cells.
fn periodic_noise(x: f32, y: f32, px: i32, py: i32, seed: u32) -> f32 {
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let smooth = |t: f32| t * t * (3.0 - 2.0 * t);
    let (sx, sy) = (smooth(fx), smooth(fy));
    let wrap = |v: i32, p: i32| v.rem_euclid(p.max(1));
    let (ix, iy) = (x0 as i32, y0 as i32);
    let c = |dx: i32, dy: i32| pn_hash(wrap(ix + dx, px), wrap(iy + dy, py), seed);
    let top = c(0, 0) + (c(1, 0) - c(0, 0)) * sx;
    let bottom = c(0, 1) + (c(1, 1) - c(0, 1)) * sx;
    top + (bottom - top) * sy
}

fn periodic_fbm(u: f32, v: f32, cells: (i32, i32), octaves: u32, seed: u32) -> f32 {
    let (mut total, mut amp, mut norm) = (0.0, 1.0, 0.0);
    let (mut cx, mut cy) = cells;
    for o in 0..octaves.max(1) {
        total += periodic_noise(
            u * cx as f32,
            v * cy as f32,
            cx,
            cy,
            seed.wrapping_add(o * 53),
        ) * amp;
        norm += amp;
        amp *= 0.5;
        cx *= 2;
        cy *= 2;
    }
    total / norm
}

/// Smooth noise around 0 that tiles, `cells.0` x `cells.1` waves over the picture.
pub(super) fn waves(u: f32, v: f32, cells: (i32, i32), octaves: i32, seed: i32) -> f32 {
    let (mut total, mut share) = (0.0, 1.0);
    for o in 0..octaves {
        let (x, y) = (cells.0 << o, cells.1 << o);
        total += (perlin2(u, v, x, y, seed + o * 53) - 0.5) * share;
        share *= 0.5;
    }
    total
}

/// How far a point is from the nearest line where `field` crosses zero, in units of `unit` (picture widths). The lines of a
/// noise stretched along the trunk run on, fork, join and end like the furrows of bark; the borders of cells never do.
pub(super) fn to_line(field: impl Fn(f32, f32) -> f32, u: f32, v: f32, unit: f32) -> f32 {
    let step = unit * 0.12;
    let here = field(u, v);
    let (du, dv) = (field(u + step, v) - here, field(u, v + step) - here);
    here.abs() / (du.hypot(dv) / step * unit).max(0.12)
}

fn outputs(planes: Pixels, colour: impl Fn(&[f32; 4]) -> [f32; 4]) -> Vec<Pixels> {
    vec![
        planes.iter().map(colour).collect(),
        planes.iter().map(|p| gray(p[0])).collect(),
        planes.iter().map(|p| gray(p[1])).collect(),
    ]
}

/// The dead outer layer of an old trunk: ridges that fork and join, built of layers that flake off, cracked across.
fn eval_plates(a: &Args) -> Vec<Pixels> {
    let (columns, rows) = (a.i(0), a.i(1));
    let (furrow, cracked, flakes, fibres) = (a.f(2), a.f(3), a.f(4), a.f(5));
    let (meander, weather, moss) = (a.f(6), a.f(7), a.f(8));
    let seed = a.i(9).wrapping_mul(3571).wrapping_add(11);
    let unit = 1.0 / columns as f32;
    let planes = par_fill(a.res, |_, _, u, v| {
        // Furrows wander slowly, and their walls are a little ragged.
        let sway = |k: i32| {
            waves(u, v, (4, 2), 1, seed + k) * 0.9
                + waves(u, v, (columns * 2, columns), 3, seed + k + 3) * 0.1
        };
        let wu = u + sway(1) * unit * meander;
        let wv = v + sway(21) * unit * meander;
        // One furrow to a ridge, all the way along the trunk: noise pushes them sideways by less than they stand apart, so they never close into
        // cells the way the zero lines of plain noise do.
        let long = to_line(
            |x, y| {
                let push = 1.7 * waves(x, y, (columns / 4 + 1, rows), 1, seed + 41)
                    + 0.2 * waves(x, y, (columns, rows * 2), 1, seed + 43);
                (std::f32::consts::PI * (x * columns as f32 + push)).sin() / 3.0
            },
            wu,
            wv,
            unit,
        );
        // Slanting furrows join the long ones and cut the ridges into lenses.
        let short = to_line(
            |x, y| waves(x, y, (columns * 2 / 3 + 1, rows * 2), 1, seed + 61),
            wu,
            wv,
            unit,
        );
        // Only here and there, and shallower than the long ones.
        let joins = smoothstep(
            -0.12,
            0.1,
            waves(u, v, (columns / 2 + 1, rows * 2), 2, seed + 71),
        );
        let border = long.min(short * 1.3 + 0.08 + 0.6 * (1.0 - joins));
        // Deep and wide here, hardly open there.
        let open = furrow
            * (0.7 + 2.4 * waves(u, v, (columns / 2 + 1, rows * 2), 2, seed + 81)).clamp(0.12, 1.7);
        let ridge = 1.0 - (-(1.9 * border / open.max(0.01)).powf(1.5)).exp();

        // Layers: each lies on the one before and ends in a ragged edge.
        let relief = 0.5 + waves(wu, wv, (columns, rows * 2), 4, seed + 101) * 1.1;
        let layers = relief * 7.0;
        let ledge = smoothstep(0.0, 0.16, fract(layers));
        let layer = (layers.floor() + ledge) / 7.0;
        let edge = 1.0 - smoothstep(0.0, 0.3, fract(layers));

        let crack_line = waves(wu, wv, (columns, columns * 2), 2, seed + 121).abs();
        let crack_here = smoothstep(0.0, 0.18, waves(u, v, (columns, rows * 4), 2, seed + 141));
        let crack = (1.0 - smoothstep(0.0, 0.05, crack_line)) * crack_here * cracked;

        let fibre = waves(wu, v, (columns * 6, rows * 3), 4, seed + 161);
        let grain = waves(u, v, (columns * 9, columns * 5), 3, seed + 181);
        let face = 0.62 + flakes * 0.6 * (layer - 0.5) + 0.22 * fibres * fibre + 0.10 * grain
            - 0.25 * crack;
        let floor = 0.10 + 0.10 * (fibre + grain);
        let height = clamp01(floor + (face - floor) * ridge);

        // Where a layer fell off lately the bark is redder; old faces turn grey and grow pale crusts.
        let fresh = flakes * smoothstep(0.55, 0.25, layer) + 0.5 * crack + 0.25 * edge * flakes;
        let patch = 0.5 + waves(u, v, (5, 5), 4, seed + 201);
        let crust = smoothstep(0.5, 0.95, patch + 0.3 * grain + 0.5 * fibre) * weather * ridge;
        let tone = clamp01(
            0.55 + 0.7 * fibre * fibres + 0.35 * grain + 0.45 * (patch - 0.5) - 0.2 * edge * flakes,
        );
        let damp = smoothstep(0.5, 0.7, 0.5 + waves(u, v, (3, 3), 3, seed + 221));
        let mossy = (1.0 - smoothstep(0.1, 0.6, height)) * damp * moss;
        // Two numbers to a channel are all the colour needs: whole part and fraction.
        [
            height,
            tone,
            clamp01(fresh),
            (mossy * 100.0).floor() + clamp01(crust) * 0.99,
        ]
    });
    let (dark, light, green, inner) = (a.color(0), a.color(1), a.color(2), a.color(3));
    let pale = mix4(light, [0.62, 0.63, 0.57, 1.0], 0.55);
    outputs(planes, |p| {
        let (mossy, crust) = (p[3].floor() / 100.0, fract(p[3]));
        let outer = mix4(light, pale, crust);
        let face = tint_by(mix4(outer, inner, p[2] * 0.75), 0.72 + 0.5 * p[1]);
        // The furrows are dark because little light gets there, which the occlusion map says too: no black here.
        let floor = mix4(dark, face, 0.3);
        mix4(mix4(floor, face, smoothstep(0.05, 0.6, p[0])), green, mossy)
    })
}

fn tint_by(c: [f32; 4], k: f32) -> [f32; 4] {
    [
        clamp01(c[0] * k),
        clamp01(c[1] * k),
        clamp01(c[2] * k),
        c[3],
    ]
}

const FLAKES_P: &[ParamSpec] = &[
    int("columns", "Plates around", 3, 40, 10),
    int("rows", "Plates along", 2, 40, 6),
    int("layers", "Layers", 1, 6, 4),
    float("width", "Plate width", 0.2, 1.2, 0.62, 0.01),
    float("length", "Plate length", 0.2, 1.6, 0.85, 0.01),
    float("ragged", "Ragged edges", 0.0, 1.0, 0.6, 0.01),
    float("lift", "Lifted edges", 0.0, 1.0, 0.5, 0.01),
    float("fibre", "Fibres", 0.0, 1.0, 0.5, 0.01),
    float("weather", "Weathering", 0.0, 1.0, 0.5, 0.01),
    float("moss", "Moss in the gaps", 0.0, 1.0, 0.15, 0.01),
    int("seed", "Seed", 0, 9999, 1),
    float("furrows", "Long furrows", 0.0, 1.0, 0.0, 0.01),
    float("uneven", "Uneven widths", 0.0, 1.0, 0.0, 0.01),
];

/// Bark as it grows: plates of dead bark lying over older ones, each broken off along its own edge and lifted at one side.
/// Where none is left the furrow shows. Nothing here is a line that was drawn; the lines are the edges of the plates.
fn eval_flakes(a: &Args) -> Vec<Pixels> {
    let (columns, rows, layers) = (a.i(0).max(1), a.i(1).max(1), a.i(2).max(1));
    let (width, long, ragged, lift) = (a.f(3), a.f(4), a.f(5), a.f(6));
    let (fibres, weather, moss) = (a.f(7), a.f(8), a.f(9));
    let (furrows, uneven) = (a.f(11), a.f(12));
    let seed = a.i(10).wrapping_mul(2741).wrapping_add(17);
    let unit = 1.0 / columns as f32;
    let planes = par_fill(a.res, |_, _, u, v| {
        // The whole trunk leans a little one way, then the other.
        let u = u + waves(u, v, (2, 2), 2, seed + 1) * unit * 1.4;
        // Wide ridges beside narrow ones, widening and closing along the trunk. The push stays below a plate's own width.
        let u = u + uneven * waves(u, v, ((columns / 3).max(2), 1), 2, seed + 3) * unit * 1.5;
        let fibre = waves(u, v, (columns * 9, rows * 3), 4, seed + 5);
        let grain = waves(u, v, (columns * 14, columns * 12), 3, seed + 7);
        // Broken edges: long bites along the grain and small crumbs.
        let bite = waves(u, v, (columns * 2, rows * 3), 4, seed + 11);
        let crumb = waves(u, v, (columns * 7, columns * 5), 3, seed + 13);
        // The face of a plate: splits along the grain, and thin sheets with a sharp edge where one came off.
        let split_line = waves(u, v, (columns * 4, rows * 2), 3, seed + 17).abs();
        let split_here = smoothstep(
            -0.05,
            0.2,
            waves(u, v, (columns * 2, rows * 2), 2, seed + 19),
        );
        let split = (1.0 - smoothstep(0.0, 0.045, split_line)) * split_here;
        let sheets = (0.5 + waves(u, v, (columns * 2, rows * 2), 5, seed + 23)) * 5.0;
        let sheet = (sheets.floor() + smoothstep(0.0, 0.12, fract(sheets))) / 5.0 - 0.5;
        let sheet_edge = 1.0 - smoothstep(0.0, 0.25, fract(sheets));
        let mut height = 0.06 + 0.08 * (fibre + grain);
        let (mut tone, mut fresh) = (0.35 + 0.4 * fibre, 0.0f32);
        let mut on_plate = 0.0f32;
        // The dirt and shade a plate leaves on what lies right beside it, and how high that plate is.
        let (mut shade, mut shade_from) = (0.0f32, 0.0f32);
        for layer in 0..layers {
            let lseed = seed + 101 + layer * 211;
            // Every layer starts elsewhere, unless the gaps are to line up into furrows that run on.
            let x = u * columns as f32 + layer as f32 * 0.37 * (1.0 - furrows);
            let column = x.floor() as i32;
            for ox in -1..=1 {
                let cx = column + ox;
                let shift = rand01(wrap_i(cx, columns), 3, lseed + 1);
                let y = v * rows as f32 + shift;
                let row = y.floor() as i32;
                for oy in -1..=1 {
                    let cy = row + oy;
                    let (wx, wy) = (wrap_i(cx, columns), wrap_i(cy, rows));
                    let random = |k: i32| rand01(wx, wy, lseed + 10 + k);
                    // The upper layers have lost more of their plates.
                    if random(0) < 0.12 + 0.42 * layer as f32 / layers as f32 {
                        continue;
                    }
                    let half_w = 0.5 * width * (0.65 + 0.7 * random(1));
                    let half_l = 0.5 * long * (0.6 + 0.8 * random(2));
                    let px =
                        x - (cx as f32 + 0.5 + (random(3) - 0.5) * 0.55 * (1.0 - 0.7 * furrows));
                    let py = y - (cy as f32 + 0.5 + (random(4) - 0.5) * 0.5);
                    let px = px + py * (random(5) - 0.5) * 0.35;
                    let (sx, sy) = (px / half_w, py / half_l);
                    // Straight sides and blunt ends rather than an ellipse.
                    let reach = (sx.abs().powf(2.6) + sy.abs().powf(3.4)).powf(1.0 / 3.0);
                    let inside = 1.0 - reach + ragged * (0.95 * bite + 0.45 * crumb);
                    let base = (layer as f32 + 0.55 + 0.6 * random(6)) / (layers as f32 + 0.6);
                    if inside <= 0.0 {
                        let near = smoothstep(-0.22, 0.0, inside);
                        if near > 0.0 {
                            (shade, shade_from) = (shade.max(near), shade_from.max(base));
                        }
                        continue;
                    }
                    let curl = lift * (sx * (random(7) - 0.5) + sy * (random(8) - 0.5)) * 0.45;
                    let step = smoothstep(0.0, 0.07, inside);
                    let dome = (1.0 - reach.min(1.0)).sqrt();
                    let face =
                        curl + 0.30 * dome + 0.55 * sheet + 0.10 * bite + 0.45 * fibres * fibre
                            - 0.40 * split;
                    let own = 0.12 + 0.66 * base + face / layers as f32 + 0.03 * grain;
                    let top = height + (own - height) * step;
                    if top <= height {
                        continue;
                    }
                    height = top;
                    // What lies on top is not in the shade of what lies under it.
                    shade *= 1.0 - step;
                    let shade = 0.36
                        + 0.30 * random(9)
                        + 0.7 * fibres * fibre
                        + 0.10 * grain
                        + 0.25 * sheet
                        - 0.35 * split;
                    tone += (shade - tone) * step;
                    // A plate that lost the one above it lately is redder, and so is every fresh break.
                    let young =
                        0.25 * smoothstep(0.7, 0.95, random(10)) + 0.35 * sheet_edge + 0.3 * split;
                    fresh = fresh
                        + (young + 0.55 * (1.0 - smoothstep(0.03, 0.16, inside)) - fresh) * step;
                    on_plate = on_plate.max(step);
                }
            }
        }
        let patch = 0.5 + waves(u, v, (4, 3), 4, seed + 31);
        let crust = smoothstep(0.45, 0.9, patch + 0.35 * grain + 0.4 * crumb) * weather * on_plate;
        let damp = smoothstep(0.5, 0.7, 0.5 + waves(u, v, (3, 3), 3, seed + 37));
        let mossy = (1.0 - smoothstep(0.2, 0.55, height)) * damp * moss;
        [
            clamp01(height),
            clamp01(
                (tone + 0.25 * (patch - 0.5)) * (0.78 + 0.3 * smoothstep(0.1, 0.8, height))
                    - 0.22 * shade * shade * smoothstep(0.0, 0.4, shade_from),
            ),
            clamp01(fresh),
            (mossy * 100.0).floor() + clamp01(crust) * 0.99,
        ]
    });
    let (dark, light, green, inner) = (a.color(0), a.color(1), a.color(2), a.color(3));
    let pale = mix4(light, [0.62, 0.63, 0.57, 1.0], 0.55);
    outputs(planes, |p| {
        let (mossy, crust) = (p[3].floor() / 100.0, fract(p[3]));
        let outer = mix4(light, pale, crust);
        let face = tint_by(mix4(outer, inner, p[2] * 0.7), 0.55 + 0.85 * p[1]);
        let floor = mix4(dark, face, 0.6);
        mix4(mix4(floor, face, smoothstep(0.05, 0.5, p[0])), green, mossy)
    })
}

/// Smooth pale bark with dark marks across it and papery strips.
fn eval_paper(a: &Args) -> Vec<Pixels> {
    let (rows, marks, curls, stains) = (a.i(0), a.f(1), a.f(2), a.f(3));
    let seed = (a.i(4) as u32).wrapping_mul(3571).wrapping_add(11);
    let planes = par_fill(a.res, |_, _, u, v| {
        let threshold = 0.80 - 0.3 * marks;
        let field = periodic_fbm(u, v, (4, rows), 3, seed + 3);
        let mark =
            smoothstep(threshold, threshold + 0.09, field) * f32::from(u8::from(marks > 0.0));
        // Strips peel off in long, thin steps around the trunk.
        let strip = fract(periodic_fbm(u, v, (3, 14), 4, seed + 6) * 4.0);
        let peel = smoothstep(0.9, 1.0, strip) * curls;
        let grain = periodic_fbm(u, v, (30, 160), 2, seed + 8) - 0.5;
        let stain = smoothstep(0.5, 0.75, periodic_fbm(u, v, (4, 6), 4, seed + 10)) * stains;
        let height = 0.55 + 0.2 * curls * (strip - 0.5) - 0.3 * mark - 0.2 * peel + 0.12 * grain;
        [
            clamp01(height),
            clamp01(mark.max(0.55 * peel)),
            clamp01(stain - 0.3 * grain * stains),
            1.0,
        ]
    });
    let (dark, light, brown) = (a.color(0), a.color(1), a.color(2));
    outputs(planes, |p| mix4(mix4(light, brown, p[2]), dark, p[1]))
}

pub const OPS: &[OpDef] = &[
    op!(
        "bark_plates",
        "Bark Plates",
        "Realistic",
        true,
        NO_PORTS,
        OUT_BARK,
        PLATES_P,
        PLATES_C,
        eval_plates
    ),
    op!(
        "bark_flakes",
        "Bark Flakes",
        "Realistic",
        true,
        NO_PORTS,
        OUT_BARK,
        FLAKES_P,
        PLATES_C,
        eval_flakes
    ),
    op!(
        "bark_paper",
        "Papery Bark",
        "Realistic",
        true,
        NO_PORTS,
        OUT_BARK,
        PAPER_P,
        PAPER_C,
        eval_paper
    ),
];

#[cfg(test)]
mod tests {
    use crate::uikit::material_library::{presets, PresetParams};

    /// Bark runs along the trunk: the height changes faster round it than along it. Cells look the same both ways.
    #[test]
    fn furrows_run_along_the_trunk() {
        for name in ["Oak Bark", "Pine Bark"] {
            let preset = presets().iter().find(|p| p.name == name).unwrap();
            let mut graph = preset.build(&PresetParams::default());
            graph.resolution = 256;
            let height = graph.bake().unwrap().height;
            let change = |dx: usize, dy: usize| -> f32 {
                (0..256 * 256)
                    .map(|o| {
                        let (x, y) = ((o % 256 + dx) % 256, (o / 256 + dy) % 256);
                        (height[y * 256 + x] as f32 - height[o] as f32).abs()
                    })
                    .sum()
            };
            let (round, along) = (change(4, 0), change(0, 4));
            assert!(round > along * 1.35, "{name}: {round} against {along}");
        }
    }
}

#[cfg(test)]
mod flake_tests {
    use super::*;

    fn bake(set: &[(&str, f32)]) -> Vec<f32> {
        let op = crate::uikit::procedural::find("bark_flakes").expect("the op");
        let mut params: Vec<f32> = op.0.params.iter().map(|p| p.default).collect();
        for (key, value) in set {
            let at = op.0.params.iter().position(|p| p.key == *key).expect(key);
            params[at] = *value;
        }
        let colors: Vec<[f32; 4]> = op.0.colors.iter().map(|c| c.default).collect();
        let args = Args::new(128, &params, &colors, &[]);
        (op.0.eval)(&args)[1].iter().map(|p| p[0]).collect()
    }

    #[test]
    fn plates_tile_and_leave_furrows_between_them() {
        let height = bake(&[]);
        let at = |x: usize, y: usize| height[y * 128 + x];
        // The step across the seam is no bigger than the steps inside.
        let mean = |f: &dyn Fn(usize) -> f32| (0..128).map(f).sum::<f32>() / 128.0;
        let seam = mean(&|y| (at(127, y) - at(0, y)).abs());
        let inside = mean(&|y| (at(63, y) - at(64, y)).abs() + (at(31, y) - at(32, y)).abs());
        assert!(seam < inside * 1.5 + 0.02, "{seam} {inside}");
        // Narrower plates leave more of the furrow open.
        let low = |h: &[f32]| h.iter().filter(|v| **v < 0.2).count();
        assert!(low(&bake(&[("width", 0.3)])) > low(&bake(&[("width", 1.0)])));
        // Uneven widths push the plates about, and the picture still closes on itself.
        let uneven = bake(&[("uneven", 1.0)]);
        let moved = uneven
            .iter()
            .zip(&height)
            .filter(|(a, b)| (**a - **b).abs() > 0.05);
        assert!(moved.count() > 128 * 128 / 10);
        let gap = |x: usize, z: usize| mean(&|y| (uneven[y * 128 + x] - uneven[y * 128 + z]).abs());
        let steps = (8..120).map(|x| gap(x, x + 1)).sum::<f32>() / 112.0;
        assert!(gap(127, 0) < steps * 2.0 + 0.02, "{} {steps}", gap(127, 0));
    }
}
