//! Generated surfaces: a full PBR texture set (albedo, normal + height, occlusion/roughness/metal) for
//! one part, driven by the [`MeshMaps`] baked from its own geometry.
//!
//! Layers for **rock**: stone colour with strata, fine grain, cracks that follow ridged noise and
//! deepen in crevices, edge wear on convex curvature, lichen crusts on exposed faces, moss in
//! cavities and on top, and settled dust. Noise is evaluated in 3D at the baked positions, so there
//! are no seams.

use super::bake::MeshMaps;
use super::mesh::*;

#[derive(Debug, Clone, PartialEq)]
pub struct SurfaceSpec {
    /// 0 .. 1 amount of each layer.
    pub moss: f32,
    pub lichen: f32,
    pub cracks: f32,
    pub wear: f32,
    pub dust: f32,
    /// Pattern frequency (features per metre scale).
    pub scale: f32,
    /// 0 = cool grey stone, 1 = warm brown sandstone.
    pub warmth: f32,
    /// Texture size: 256, 512, 1024 or 2048.
    pub resolution: u32,
    pub seed: u32,
}

impl Default for SurfaceSpec {
    fn default() -> Self {
        SurfaceSpec {
            moss: 0.5,
            lichen: 0.4,
            cracks: 0.5,
            wear: 0.5,
            dust: 0.3,
            scale: 1.0,
            warmth: 0.4,
            resolution: 1024,
            seed: 1,
        }
    }
}

impl SurfaceSpec {
    /// File-name stem for the generated maps.
    pub fn slug(&self) -> String {
        let q = |v: f32| (v * 100.0).round() as i32;
        format!(
            "rock_m{}_l{}_c{}_w{}_d{}_s{}_t{}_r{}_{}",
            q(self.moss),
            q(self.lichen),
            q(self.cracks),
            q(self.wear),
            q(self.dust),
            q(self.scale),
            q(self.warmth),
            self.resolution,
            self.seed
        )
    }
}

/// RGBA8 images, `res` x `res`, top row first.
pub struct SurfaceMaps {
    pub res: usize,
    /// Base colour; alpha 255.
    pub albedo: Vec<u8>,
    /// Tangent-space normal (OpenGL convention, +Y up); alpha holds the height for parallax and
    /// displacement.
    pub normal: Vec<u8>,
    /// Packed occlusion (R), roughness (G), metallic (B).
    pub orm: Vec<u8>,
}

fn smoothstep(a: f32, b: f32, x: f32) -> f32 {
    let t = ((x - a) / (b - a)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn contrast(x: f32, k: f32) -> f32 {
    ((x - 0.5) * k + 0.5).clamp(0.0, 1.0)
}

fn blend(a: V3, b: V3, t: f32) -> V3 {
    lerp(a, b, t.clamp(0.0, 1.0))
}

/// Generates the rock texture set for the maps of one part.
pub fn rock(maps: &MeshMaps, spec: &SurfaceSpec) -> SurfaceMaps {
    let res = maps.res;
    let n = res * res;
    let seed = spec.seed.wrapping_mul(7919);
    let freq = spec.scale.max(0.05) * 2.0 / maps.size.max(0.05) * 3.0;
    let stone_cool = [0.46, 0.46, 0.45];
    let stone_dark = [0.29, 0.28, 0.27];
    let stone_warm = [0.58, 0.50, 0.40];
    let warm_dark = [0.36, 0.29, 0.22];
    let moss_a = [0.17, 0.30, 0.07];
    let moss_b = [0.34, 0.46, 0.12];
    let lichen_a = [0.62, 0.66, 0.38];
    let lichen_b = [0.80, 0.78, 0.62];
    let dust_c = [0.58, 0.52, 0.40];

    let mut albedo = vec![[0.0f32; 3]; n];
    let mut rough = vec![0.8f32; n];
    let mut occlusion = vec![1.0f32; n];
    let mut height = vec![0.5f32; n];
    for o in 0..n {
        if !maps.covered[o] {
            continue;
        }
        let p = maps.position[o];
        let nrm = maps.normal[o];
        let q = mul(p, freq);
        let curv = maps.curvature[o];
        let cavity = 1.0 - maps.ao[o];
        let up = nrm[1].max(0.0);

        // Stone: two tones broken up by low-frequency noise, faint strata, fine grain.
        let tone = contrast(fbm3(mul(q, 0.8), seed, 4), 2.4);
        let strata = 0.5 + 0.5 * ((p[1] * freq * 1.3 + fbm3(mul(q, 0.5), seed + 3, 3) * 5.0).sin());
        let base_light = blend(stone_cool, stone_warm, spec.warmth);
        let base_dark = blend(stone_dark, warm_dark, spec.warmth);
        let mut colour = blend(base_dark, base_light, tone * 0.75 + strata * 0.25);
        let grain = fbm3(mul(q, 16.0), seed + 9, 3);
        let speckle = noise3(mul(q, 55.0), seed + 13);
        let brightness = 0.86 + grain * 0.28 + (speckle - 0.5) * 0.18;
        colour = mul(colour, brightness);

        // Height: rolling surface, grain, cracks.
        let ridged = 1.0 - (2.0 * fbm3(mul(q, 3.2), seed + 5, 4) - 1.0).abs();
        let crack_line = smoothstep(0.86, 0.975, ridged) * spec.cracks;
        let crack = (crack_line * (0.55 + cavity)).clamp(0.0, 1.0);
        colour = mul(colour, 1.0 - crack * 0.62);
        let mut h = 0.45 + (fbm3(mul(q, 5.0), seed + 21, 5) - 0.5) * 0.9 + (grain - 0.5) * 0.35;
        h -= crack * 0.55;
        h += curv.max(0.0) * 0.12;

        // Edge wear: convex edges lighten and smooth.
        let wear_noise = fbm3(mul(q, 7.0), seed + 31, 3);
        let wear =
            smoothstep(0.08, 0.55, curv) * spec.wear * smoothstep(0.25, 0.7, wear_noise + 0.25);
        colour = blend(colour, mul(base_light, 1.28), wear * 0.7);

        // Dust settles on upward faces and in shallow hollows.
        let dust = spec.dust
            * up
            * up
            * (0.35 + 0.65 * smoothstep(0.3, 0.7, fbm3(mul(q, 2.5), seed + 41, 3)));
        colour = blend(colour, dust_c, dust * 0.55);

        // Lichen crusts on exposed, mostly upward faces.
        let lich_field = fbm3(mul(q, 4.5), seed + 51, 4);
        let crust = noise3(mul(q, 38.0), seed + 57);
        let lichen = smoothstep(0.58, 0.68, lich_field + (crust - 0.5) * 0.12)
            * spec.lichen
            * (0.35 + 0.65 * up)
            * (1.0 - cavity * 0.6);
        let lichen_colour = blend(lichen_a, lichen_b, crust);
        colour = blend(colour, lichen_colour, lichen * 0.85);
        h += lichen * 0.06 * crust;

        // Moss: cavities, upward faces and moisture patches.
        let moss_field = fbm3(mul(q, 3.0), seed + 61, 4);
        let potential = cavity * 1.25 + up * 0.75 + (moss_field - 0.5) * 1.0 - curv.max(0.0) * 0.8;
        let threshold = 1.2 - spec.moss * 0.95;
        let moss =
            smoothstep(threshold, threshold + 0.22, potential) * smoothstep(0.0, 0.25, spec.moss);
        let tuft = fbm3(mul(q, 24.0), seed + 67, 3);
        let moss_colour = blend(moss_a, moss_b, tuft);
        colour = blend(colour, moss_colour, moss * 0.95);
        h += moss * (0.18 + 0.25 * tuft);

        let mut r = 0.84 + (grain - 0.5) * 0.2;
        r -= wear * 0.22;
        r = r * (1.0 - moss) + 0.96 * moss;
        r = r * (1.0 - lichen * 0.5) + 0.9 * lichen * 0.5;
        r *= 1.0 - cavity * 0.15;

        // Occlusion: the baked AO plus fine cavities from the height.
        let micro = (1.0 - crack * 0.7) * (0.82 + 0.18 * smoothstep(0.2, 0.7, h));
        occlusion[o] = (maps.ao[o].powf(0.9) * micro).clamp(0.0, 1.0);
        albedo[o] = [
            colour[0].clamp(0.0, 1.0),
            colour[1].clamp(0.0, 1.0),
            colour[2].clamp(0.0, 1.0),
        ];
        rough[o] = r.clamp(0.2, 1.0);
        height[o] = h.clamp(0.0, 1.0);
    }

    // Normal map from the height (tangent space, OpenGL convention).
    // Keeps the slope the same at every resolution (the height changes less per texel).
    let strength = res as f32 / 256.0 * 0.6;
    let sample = |x: i32, y: i32| {
        height[y.clamp(0, res as i32 - 1) as usize * res + x.clamp(0, res as i32 - 1) as usize]
    };
    let mut out = SurfaceMaps {
        res,
        albedo: vec![255; n * 4],
        normal: vec![255; n * 4],
        orm: vec![255; n * 4],
    };
    for y in 0..res {
        for x in 0..res {
            let o = y * res + x;
            let (xi, yi) = (x as i32, y as i32);
            let dx = (sample(xi + 1, yi) - sample(xi - 1, yi)) * 0.5 * strength;
            let dy = (sample(xi, yi + 1) - sample(xi, yi - 1)) * 0.5 * strength;
            // Texture rows follow +v here (the engine does not flip V), so green is -dh/drow.
            let nv = normalize([-dx, -dy, 1.0]);
            let enc = |v: f32| ((v * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
            out.normal[o * 4..o * 4 + 4].copy_from_slice(&[
                enc(nv[0]),
                enc(nv[1]),
                enc(nv[2]),
                (height[o] * 255.0).round() as u8,
            ]);
            let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            out.albedo[o * 4..o * 4 + 4].copy_from_slice(&[
                byte(albedo[o][0]),
                byte(albedo[o][1]),
                byte(albedo[o][2]),
                255,
            ]);
            out.orm[o * 4..o * 4 + 4].copy_from_slice(&[
                byte(occlusion[o]),
                byte(rough[o]),
                0,
                255,
            ]);
        }
    }
    out
}

// ------------------------------------------------------------------------ bark

/// Which tree the bark belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BarkKind {
    /// Deep, irregular furrows with a little moss in the cracks.
    Oak,
    /// Big flat plates split by horizontal cracks.
    Pine,
    /// Smooth pale bark with dark horizontal lenticels and papery strips.
    Birch,
}

impl BarkKind {
    /// Maps a library bark name (`Oak Bark`, `Pine Bark`, `Birch Bark`) to a kind.
    pub fn from_name(name: &str) -> Option<Self> {
        let lower = name.to_lowercase();
        if !lower.contains("bark") {
            return None;
        }
        Some(if lower.contains("pine") {
            BarkKind::Pine
        } else if lower.contains("birch") {
            BarkKind::Birch
        } else {
            BarkKind::Oak
        })
    }
}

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

/// The dead outer layer of an old trunk: long plates with cracked, fibrous faces between furrows.
struct Plates {
    /// Plates around the trunk and along one repeat.
    cells: (i32, i32),
    /// Smaller plates each one breaks into.
    cracks: (i32, i32),
    /// Share of a plate's width its furrow takes.
    furrow: f32,
    /// Depth of the cracks, 0..1.
    cracked: f32,
    /// Thin scales lifting off the face, as pines have.
    scales: f32,
}

const OAK: Plates = Plates {
    cells: (17, 3),
    cracks: (30, 11),
    furrow: 0.42,
    cracked: 0.55,
    scales: 0.25,
};
const PINE: Plates = Plates {
    cells: (8, 5),
    cracks: (17, 15),
    furrow: 0.22,
    cracked: 1.0,
    scales: 1.0,
};

/// Height, tone and roughness of plated bark.
fn plated(p: &Plates, (u, v): (f32, f32), seed: u32) -> (f32, f32, f32) {
    // Two sizes of warp: furrows meander, and their walls are ragged.
    let warp = |cells, amount: f32, k: u32| (periodic_fbm(u, v, cells, 3, seed + k) - 0.5) * amount;
    let wu = u + warp((5, 4), 0.10, 1) + warp((40, 22), 0.03, 41);
    let wv = v + warp((4, 5), 0.16, 2) + warp((30, 30), 0.03, 42);
    let (border, id) = periodic_plates(wu, wv, p.cells, seed + 3);
    let wall = smoothstep(0.0, p.furrow, border);
    let (crack, piece) = periodic_plates(wu, wv, p.cracks, seed + 5);
    let crack = (1.0 - smoothstep(0.0, 0.16, crack)) * p.cracked;
    let fibre = periodic_fbm(wu, v, (120, 9), 3, seed + 7) - 0.5;
    let grain = periodic_fbm(u, v, (150, 110), 2, seed + 9) - 0.5;
    // Scales: contour steps of a slow field, each lying a little lower than the one before.
    let field = periodic_fbm(wu, wv, (14, 12), 3, seed + 11) * 5.0;
    let step = field - field.floor();
    let face = 0.68 + 0.16 * (id - 0.5) + 0.10 * (piece - 0.5) + p.scales * 0.16 * (step - 0.5)
        - 0.22 * crack * wall
        + 0.34 * fibre
        + 0.10 * grain;
    let floor = 0.10 + 0.12 * (fibre + grain + 0.5);
    let height = floor + (face - floor) * wall.powf(0.7);
    let edge = p.scales * smoothstep(0.88, 1.0, step) * 0.35;
    let tone = 0.5 + 0.5 * (id - 0.5) + 0.35 * (piece - 0.5) + 0.7 * fibre + 0.5 * grain - edge;
    (height.clamp(0.0, 1.0), tone.clamp(0.0, 1.0), 0.95)
}

/// A tileable bark texture set (`res` x `res`): one repeat covers the trunk once around (U) and
/// one repeat of the pattern along it (V). Height drives the normal map (and its alpha for
/// parallax and micro self-shadowing) and the occlusion in the furrows.
pub fn bark(kind: BarkKind, res: usize, seed: u32) -> SurfaceMaps {
    let n = res * res;
    let seed = seed.wrapping_mul(3571).wrapping_add(11);
    let mut albedo = vec![[0.0f32; 3]; n];
    let mut rough = vec![0.9f32; n];
    let mut occlusion = vec![1.0f32; n];
    let mut height = vec![0.5f32; n];
    let (dark, light, moss) = match kind {
        BarkKind::Oak => ([0.13, 0.10, 0.08], [0.50, 0.45, 0.38], [0.20, 0.27, 0.10]),
        BarkKind::Pine => ([0.17, 0.10, 0.07], [0.56, 0.40, 0.29], [0.16, 0.22, 0.08]),
        BarkKind::Birch => ([0.10, 0.09, 0.08], [0.86, 0.84, 0.78], [0.30, 0.34, 0.18]),
    };
    for y in 0..res {
        for x in 0..res {
            let (u, v) = (x as f32 / res as f32, y as f32 / res as f32);
            // Domain warp so furrows meander instead of running ruler-straight.
            let warp_u = (periodic_fbm(u, v, (4, 3), 2, seed + 1) - 0.5) * 0.12;
            let warp_v = (periodic_fbm(u, v, (3, 4), 2, seed + 2) - 0.5) * 0.18;
            let (wu, wv) = ((u + warp_u).rem_euclid(1.0), (v + warp_v).rem_euclid(1.0));
            let (h, tone, rg) = match kind {
                BarkKind::Oak => plated(&OAK, (u, v), seed),
                BarkKind::Pine => plated(&PINE, (u, v), seed),
                BarkKind::Birch => {
                    // Mostly smooth; thin dark horizontal marks and papery curls.
                    let marks = periodic_fbm(u, v, (3, 28), 2, seed + 3);
                    let lenticel = smoothstep(0.62, 0.78, marks);
                    let paper = periodic_fbm(wu, wv, (6, 5), 3, seed + 6);
                    (
                        (0.62 + paper * 0.25 - lenticel * 0.35).clamp(0.0, 1.0),
                        1.0 - lenticel,
                        0.7,
                    )
                }
            };
            let o = y * res + x;
            height[o] = h;
            // Crevices are dark and a little mossy on the shaded low parts; ridges catch the light.
            let lit = smoothstep(0.1, 0.9, h);
            let mut c = blend(dark, light, lit * (0.55 + 0.45 * tone));
            let mossy = smoothstep(0.35, 0.0, h)
                * smoothstep(0.55, 0.8, periodic_fbm(u, v, (6, 6), 3, seed + 7));
            let moss_amount = match kind {
                BarkKind::Oak => 0.55,
                BarkKind::Pine => 0.2,
                BarkKind::Birch => 0.12,
            };
            c = blend(c, moss, mossy * moss_amount);
            albedo[o] = c;
            rough[o] = (rg - lit * 0.12).clamp(0.4, 1.0);
            occlusion[o] = (0.3 + 0.7 * smoothstep(0.0, 0.7, h)).clamp(0.0, 1.0);
        }
    }
    let mut out = SurfaceMaps {
        res,
        albedo: vec![255; n * 4],
        normal: vec![255; n * 4],
        orm: vec![255; n * 4],
    };
    let strength = res as f32 / 256.0 * 0.9;
    // Tileable height lookup: the texture wraps, so the normals do not break at the seam.
    let sample = |x: i32, y: i32| {
        height[y.rem_euclid(res as i32) as usize * res + x.rem_euclid(res as i32) as usize]
    };
    for y in 0..res {
        for x in 0..res {
            let o = y * res + x;
            let (xi, yi) = (x as i32, y as i32);
            let dx = (sample(xi + 1, yi) - sample(xi - 1, yi)) * 0.5 * strength;
            let dy = (sample(xi, yi + 1) - sample(xi, yi - 1)) * 0.5 * strength;
            let nv = normalize([-dx, -dy, 1.0]);
            let enc = |v: f32| ((v * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
            out.normal[o * 4..o * 4 + 4].copy_from_slice(&[
                enc(nv[0]),
                enc(nv[1]),
                enc(nv[2]),
                (height[o] * 255.0).round() as u8,
            ]);
            let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
            out.albedo[o * 4..o * 4 + 4].copy_from_slice(&[
                byte(albedo[o][0]),
                byte(albedo[o][1]),
                byte(albedo[o][2]),
                255,
            ]);
            out.orm[o * 4..o * 4 + 4].copy_from_slice(&[
                byte(occlusion[o]),
                byte(rough[o]),
                0,
                255,
            ]);
        }
    }
    let (target, saturation) = match kind {
        BarkKind::Oak => (0.115, 0.85),
        BarkKind::Pine => (0.12, 0.8),
        BarkKind::Birch => (0.45, 1.0),
    };
    set_luminance(&mut out.albedo, target, saturation);
    out
}

// ----------------------------------------------------------------------- leaves

/// A tangent-space normal map for a leaf / petal card image (RGBA8, `width` x `height`), derived
/// from the card itself: veins and texture detail from the luminance, a soft rounded profile from
/// the alpha edge, so a flat card catches light like a leaf with a midrib and a curved blade.
/// Alpha holds the **height** (veins stand proud of the blade, the blade rises from its edge), so
/// the leaf has depth for parallax and self-shadowing, like the bark's.
pub fn card_normal(albedo: &[u8], width: usize, height: usize) -> Vec<u8> {
    let luma = |x: i32, y: i32| {
        let x = x.clamp(0, width as i32 - 1) as usize;
        let y = y.clamp(0, height as i32 - 1) as usize;
        let i = (y * width + x) * 4;
        let l =
            (albedo[i] as f32 * 0.3 + albedo[i + 1] as f32 * 0.59 + albedo[i + 2] as f32 * 0.11)
                / 255.0;
        // Transparent pixels count as the card's edge level so the cut line does not light up.
        let a = albedo[i + 3] as f32 / 255.0;
        l * a + 0.5 * (1.0 - a)
    };
    let alpha = |x: i32, y: i32| {
        let x = x.clamp(0, width as i32 - 1) as usize;
        let y = y.clamp(0, height as i32 - 1) as usize;
        albedo[(y * width + x) * 4 + 3] as f32 / 255.0
    };
    let strength = width as f32 / 128.0 * 1.4;
    let mut out = vec![255u8; width * height * 4];
    for y in 0..height as i32 {
        for x in 0..width as i32 {
            // Veins are usually darker or lighter than the blade: use luminance as relief.
            let mut dx = (luma(x + 1, y) - luma(x - 1, y)) * 0.5 * strength;
            let mut dy = (luma(x, y + 1) - luma(x, y - 1)) * 0.5 * strength;
            // A broad rounded edge: the blade slopes down toward the cut-out border.
            let k = 4;
            dx += (alpha(x + k, y) - alpha(x - k, y)) * 0.12;
            dy += (alpha(x, y + k) - alpha(x, y - k)) * 0.12;
            let nv = normalize([-dx, -dy, 1.0]);
            let enc = |v: f32| ((v * 0.5 + 0.5).clamp(0.0, 1.0) * 255.0).round() as u8;
            let o = (y as usize * width + x as usize) * 4;
            out[o] = enc(nv[0]);
            out[o + 1] = enc(nv[1]);
            out[o + 2] = enc(nv[2]);
            // Height: luminance relief (veins) over a dome that is highest away from the cut edge.
            let mut dome = 0.0;
            for (ox, oy) in [(-6, 0), (6, 0), (0, -6), (0, 6), (0, 0)] {
                dome += alpha(x + ox, y + oy);
            }
            let relief = ((luma(x, y) - 0.5) * 1.4 + 0.5).clamp(0.0, 1.0);
            let height = relief * 0.6 + (dome / 5.0) * 0.4;
            out[o + 3] = (height.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
    out
}

/// The normal map (relief in its alpha) and the occlusion / roughness / metallic map of a leaf picture, from the surface
/// data baked over it: red relief, green roughness, blue light let through, alpha the mask. The second map's alpha holds
/// the light let through, which the engine multiplies a translucent material's glow by. `leaf` is the length of a leaf in
/// the picture, in pixels: relief is a share of the leaf, not of the picture.
pub fn blade_maps(data: &[u8], width: usize, height: usize, leaf: f32) -> (Vec<u8>, Vec<u8>) {
    const RELIEF: f32 = 0.045;
    let at = |x: i32, y: i32, channel: usize| {
        let x = x.clamp(0, width as i32 - 1) as usize;
        let y = y.clamp(0, height as i32 - 1) as usize;
        data[(y * width + x) * 4 + channel] as f32 / 255.0
    };
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    let mut normal = Vec::with_capacity(data.len());
    let mut orm = Vec::with_capacity(data.len());
    for y in 0..height as i32 {
        for x in 0..width as i32 {
            let here = at(x, y, 0);
            // Past the cut there is no surface: the relief stays level with the margin.
            let relief = |x, y| if at(x, y, 3) > 0.5 { at(x, y, 0) } else { here };
            let slope = |a: f32, b: f32| (a - b) * 0.5 * RELIEF * leaf;
            let n = normalize([
                -slope(relief(x + 1, y), relief(x - 1, y)),
                -slope(relief(x, y + 1), relief(x, y - 1)),
                1.0,
            ]);
            normal.extend([n[0], n[1], n[2]].map(|v| byte(v * 0.5 + 0.5)));
            normal.push(byte(here));
            let inside = at(x, y, 3) > 0.0;
            let (roughness, through) = if inside {
                (at(x, y, 1), at(x, y, 2))
            } else {
                (0.55, 1.0)
            };
            orm.extend([byte(0.75 + 0.35 * here), byte(roughness), 0, byte(through)]);
        }
    }
    (normal, orm)
}

fn to_linear(c: f32) -> f32 {
    if c <= 0.04045 {
        c / 12.92
    } else {
        ((c + 0.055) / 1.055).powf(2.4)
    }
}

fn to_srgb(c: f32) -> f32 {
    if c <= 0.003_130_8 {
        c * 12.92
    } else {
        1.055 * c.powf(1.0 / 2.4) - 0.055
    }
}

fn luminance(rgb: [f32; 3]) -> f32 {
    rgb[0] * 0.2126 + rgb[1] * 0.7152 + rgb[2] * 0.0722
}

/// An sRGB colour `gain` times as bright (in linear light) with a share of its saturation kept.
pub fn relight(rgb: [f32; 3], gain: f32, saturation: f32) -> [f32; 3] {
    let linear = rgb.map(|c| to_linear(c) * gain);
    let grey = luminance(linear);
    linear.map(|c| to_srgb((grey + (c - grey) * saturation).clamp(0.0, 1.0)))
}

/// Mean linear luminance of the opaque pixels of an RGBA8 sRGB picture.
pub fn mean_luminance(rgba: &[u8]) -> f32 {
    let (mut sum, mut count) = (0.0f64, 0u32);
    for p in rgba.chunks_exact(4).filter(|p| p[3] > 127) {
        sum += luminance([p[0], p[1], p[2]].map(|c| to_linear(c as f32 / 255.0))) as f64;
        count += 1;
    }
    (sum / count.max(1) as f64) as f32
}

/// Scales a picture so its opaque part reflects `target` of the light (mean linear luminance), as measured on the real
/// material. Colours picked by eye drift far from that, and then no light suits two materials at once.
pub fn set_luminance(rgba: &mut [u8], target: f32, saturation: f32) {
    let gain = target / mean_luminance(rgba).max(1e-4);
    for p in rgba.chunks_exact_mut(4) {
        let rgb = relight(
            [p[0], p[1], p[2]].map(|c| c as f32 / 255.0),
            gain,
            saturation,
        );
        for (out, value) in p.iter_mut().zip(rgb) {
            *out = (value * 255.0).round() as u8;
        }
    }
}
