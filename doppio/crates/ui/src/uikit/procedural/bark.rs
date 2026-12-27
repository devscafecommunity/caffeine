//! Bark: the plated, furrowed kind of oaks and pines, and the smooth papery kind of birches.

use super::*;

const OUT_BARK: &[PortDef] = &[
    port("Color"),
    scalar_port("Value"),
    scalar_port("Variation"),
];

const PLATES_P: &[ParamSpec] = &[
    int("columns", "Plates around", 4, 48, 17),
    int("rows", "Plates along", 2, 24, 3),
    float("furrow", "Furrow width", 0.02, 0.8, 0.42, 0.01),
    float("cracks", "Cracks", 0.0, 1.0, 0.55, 0.01),
    float("pieces_across", "Pieces across a plate", 1.0, 6.0, 1.8, 0.1),
    float("pieces_along", "Pieces along a plate", 1.0, 8.0, 3.7, 0.1),
    float("scales", "Lifting scales", 0.0, 1.0, 0.25, 0.01),
    float("fibre", "Fibres", 0.0, 1.0, 0.34, 0.01),
    float("warp", "Meander", 0.0, 2.0, 1.0, 0.01),
    float("moss", "Moss in the furrows", 0.0, 1.0, 0.5, 0.01),
    int("seed", "Seed", 0, 9999, 1),
];
const PLATES_C: &[ColorSpec] = &[
    color("dark", "Furrows", [0.13, 0.10, 0.08, 1.0]),
    color("light", "Plate faces", [0.50, 0.45, 0.38, 1.0]),
    color("moss", "Moss", [0.20, 0.27, 0.10, 1.0]),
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

/// Tileable cells: how far a point is from the border between two plates (0 on it, 1 a cell's width away, in whichever
/// direction the border runs) and a random number for its plate.
fn periodic_plates(u: f32, v: f32, cells: (i32, i32), seed: u32) -> (f32, f32) {
    let (x, y) = (u * cells.0 as f32, v * cells.1 as f32);
    let (ix, iy) = (x.floor() as i32, y.floor() as i32);
    // Distance, offset and plate number of the two nearest centres.
    let far = (f32::MAX, [0.0f32; 2], 0.0f32);
    let (mut near, mut next) = (far, far);
    for (ox, oy) in (-1..=1).flat_map(|oy| (-1..=1).map(move |ox| (ox, oy))) {
        let (cx, cy) = (ix + ox, iy + oy);
        let (wx, wy) = (cx.rem_euclid(cells.0), cy.rem_euclid(cells.1));
        let dx = cx as f32 + 0.1 + 0.8 * pn_hash(wx, wy, seed) - x;
        let dy = cy as f32 + 0.1 + 0.8 * pn_hash(wx, wy, seed + 17) - y;
        let found = (dx.hypot(dy), [dx, dy], pn_hash(wx, wy, seed + 31));
        if found.0 < near.0 {
            (next, near) = (near, found);
        } else if found.0 < next.0 {
            next = found;
        }
    }
    // Cells are stretched along the trunk: measure across the border in units of their width.
    let (ex, ey) = (next.1[0] - near.1[0], next.1[1] - near.1[1]);
    let length = ex.hypot(ey).max(1e-4);
    let stretch = (ex / length).hypot(ey / length * cells.1 as f32 / cells.0 as f32);
    ((next.0 - near.0) / stretch.max(0.05), near.2)
}

fn outputs(planes: Pixels, colour: impl Fn(&[f32; 4]) -> [f32; 4]) -> Vec<Pixels> {
    vec![
        planes.iter().map(colour).collect(),
        planes.iter().map(|p| gray(p[0])).collect(),
        planes.iter().map(|p| gray(p[1])).collect(),
    ]
}

/// The dead outer layer of an old trunk: long plates with cracked, fibrous faces between furrows.
fn eval_plates(a: &Args) -> Vec<Pixels> {
    let cells = (a.i(0), a.i(1));
    let (furrow, cracked) = (a.f(2), a.f(3));
    let pieces = (
        (cells.0 as f32 * a.f(4)).round() as i32,
        (cells.1 as f32 * a.f(5)).round() as i32,
    );
    let (scales, fibres, meander, moss) = (a.f(6), a.f(7), a.f(8), a.f(9));
    let seed = (a.i(10) as u32).wrapping_mul(3571).wrapping_add(11);
    let planes = par_fill(a.res, |_, _, u, v| {
        // Two sizes of warp: furrows meander, and their walls are ragged.
        let warp = |cells, amount: f32, k: u32| {
            (periodic_fbm(u, v, cells, 3, seed + k) - 0.5) * amount * meander
        };
        let wu = u + warp((5, 4), 0.10, 1) + warp((40, 22), 0.03, 41);
        let wv = v + warp((4, 5), 0.16, 2) + warp((30, 30), 0.03, 42);
        let (border, id) = periodic_plates(wu, wv, cells, seed + 3);
        let wall = smoothstep(0.0, furrow, border);
        let (crack, piece) = periodic_plates(wu, wv, pieces, seed + 5);
        let crack = (1.0 - smoothstep(0.0, 0.16, crack)) * cracked;
        let fibre = periodic_fbm(wu, v, (120, 9), 3, seed + 7) - 0.5;
        let grain = periodic_fbm(u, v, (150, 110), 2, seed + 9) - 0.5;
        // Scales: contour steps of a slow field, each lying a little lower than the one before.
        let step = fract(periodic_fbm(wu, wv, (14, 12), 3, seed + 11) * 5.0);
        let face = 0.68 + 0.16 * (id - 0.5) + 0.10 * (piece - 0.5) + scales * 0.16 * (step - 0.5)
            - 0.22 * crack * wall
            + fibres * fibre
            + 0.10 * grain;
        let floor = 0.10 + 0.12 * (fibre + grain + 0.5);
        let height = clamp01(floor + (face - floor) * wall.powf(0.7));
        let edge = scales * smoothstep(0.88, 1.0, step) * 0.35;
        let tone =
            0.5 + 0.5 * (id - 0.5) + 0.35 * (piece - 0.5) + 2.0 * fibres * fibre + 0.5 * grain
                - edge;
        let damp = smoothstep(0.55, 0.8, periodic_fbm(u, v, (6, 6), 3, seed + 13));
        let mossy = (1.0 - smoothstep(0.0, 0.35, height)) * damp * moss;
        [height, clamp01(tone), mossy, 1.0]
    });
    let (dark, light, green) = (a.color(0), a.color(1), a.color(2));
    outputs(planes, |p| {
        let lit = smoothstep(0.1, 0.9, p[0]) * (0.55 + 0.45 * p[1]);
        mix4(mix4(dark, light, lit), green, p[2])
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
