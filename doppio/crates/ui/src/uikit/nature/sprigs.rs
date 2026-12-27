//! Twig cards: leaf atlases whose cells hold a **whole sprig** (a stalk with five to nine leaves) or a
//! **spray of needles**, instead of one leaf.
//!
//! A crown of single-leaf cards either has leaves three times too large or needs a hundred thousand
//! triangles to look full. Production trees fill their crowns with cards of small twigs; these atlases
//! are composed here from the leaf pictures of the library atlases (one leaf shape per sprig, so a tree
//! does not mix species) and from drawn needles. The cells keep the roles of the leaf atlas — 4 is the
//! dark, shaded sprig, 5 the young shoot and 6 the dry one — so the Leaves node treats both alike.
//!
//! Pictures follow the texture generator's convention: `u` to the right, `v = row / size`, the stalk
//! at the bottom (`v` ≈ 0.96) and the tip at the top, like a leaf picture.

use super::mesh::Rng;

pub const BROADLEAF_SPRIGS: &str = "Atlas · Broadleaf Sprigs";
pub const AUTUMN_SPRIGS: &str = "Atlas · Autumn Sprigs";
pub const CONIFER_SPRAYS: &str = "Atlas · Conifer Sprays";
pub const PINE_NEEDLES: &str = "Atlas · Pine Needles";

/// Columns and rows of every twig atlas.
pub const LAYOUT: (u32, u32) = (4, 2);

/// The leaf atlas a sprig atlas is composed from (`None` for the needle sprays, which are drawn).
pub fn source_leaves(name: &str) -> Option<&'static str> {
    match name {
        BROADLEAF_SPRIGS => Some("Atlas · Broadleaf"),
        AUTUMN_SPRIGS => Some("Atlas · Autumn"),
        _ => None,
    }
}

/// True for a twig atlas (by card name, or by the file a library card was baked into).
pub fn is_twig_atlas(name: &str) -> bool {
    let lower = name.to_lowercase();
    lower.contains("sprig") || lower.contains("spray") || lower.contains("needles")
}

/// The drawn needle atlas by card name: `Some(true)` long pine needles, `Some(false)` fir sprays.
pub fn needle_kind(name: &str) -> Option<bool> {
    match name {
        PINE_NEEDLES => Some(true),
        CONIFER_SPRAYS => Some(false),
        _ => None,
    }
}

/// An RGBA picture with straight (not premultiplied) alpha, drawn "over".
struct Canvas {
    size: usize,
    rgba: Vec<[f32; 4]>,
}

impl Canvas {
    fn new(size: usize) -> Self {
        Canvas {
            size,
            rgba: vec![[0.0; 4]; size * size],
        }
    }

    fn over(&mut self, x: usize, y: usize, rgb: [f32; 3], alpha: f32) {
        if alpha <= 0.0 || x >= self.size || y >= self.size {
            return;
        }
        let dst = &mut self.rgba[y * self.size + x];
        let a = alpha.min(1.0);
        let out_a = a + dst[3] * (1.0 - a);
        if out_a <= 1e-6 {
            return;
        }
        for c in 0..3 {
            dst[c] = (rgb[c] * a + dst[c] * dst[3] * (1.0 - a)) / out_a;
        }
        dst[3] = out_a;
    }

    /// An anti-aliased round-ended segment from `a` to `b` (in 0..1 units), `width` wide, coloured
    /// from `ca` at `a` to `cb` at `b`.
    fn segment(&mut self, a: [f32; 2], b: [f32; 2], width: [f32; 2], ca: [f32; 3], cb: [f32; 3]) {
        let s = self.size as f32;
        let (ax, ay, bx, by) = (a[0] * s, a[1] * s, b[0] * s, b[1] * s);
        let (w0, w1) = (width[0] * s * 0.5, width[1] * s * 0.5);
        let pad = w0.max(w1) + 1.5;
        let (x0, x1) = (ax.min(bx) - pad, ax.max(bx) + pad);
        let (y0, y1) = (ay.min(by) - pad, ay.max(by) + pad);
        let (dx, dy) = (bx - ax, by - ay);
        let len2 = (dx * dx + dy * dy).max(1e-6);
        for y in (y0.max(0.0) as usize)..=(y1.min(s - 1.0) as usize) {
            for x in (x0.max(0.0) as usize)..=(x1.min(s - 1.0) as usize) {
                let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
                let t = (((px - ax) * dx + (py - ay) * dy) / len2).clamp(0.0, 1.0);
                let (qx, qy) = (ax + dx * t - px, ay + dy * t - py);
                let d = (qx * qx + qy * qy).sqrt();
                let half = w0 + (w1 - w0) * t;
                let coverage = (half + 0.5 - d).clamp(0.0, 1.0);
                if coverage > 0.0 {
                    let rgb = [
                        ca[0] + (cb[0] - ca[0]) * t,
                        ca[1] + (cb[1] - ca[1]) * t,
                        ca[2] + (cb[2] - ca[2]) * t,
                    ];
                    self.over(x, y, rgb, coverage);
                }
            }
        }
    }

    /// Stamps a leaf picture with its stalk at `base`, pointing along `dir` (unit, image units),
    /// `length` long, tinted by `tint`. `picture` is a square RGBA image `res` texels across.
    fn leaf(
        &mut self,
        (picture, res): (&[u8], usize),
        base: [f32; 2],
        dir: [f32; 2],
        length: f32,
        squash: f32,
        tint: [f32; 3],
    ) {
        let s = self.size as f32;
        let perp = [-dir[1], dir[0]];
        // A leaf tilted away from the card is foreshortened across its blade.
        let squash = squash.clamp(0.2, 1.0);
        // The leaf picture runs from its stalk at v = 0.95 to its tip at v = 0.05 (0.9 of its height).
        let scale = length / 0.9;
        let reach = scale * 0.75;
        let centre = [
            base[0] + dir[0] * length * 0.5,
            base[1] + dir[1] * length * 0.5,
        ];
        let (x0, x1) = ((centre[0] - reach) * s, (centre[0] + reach) * s);
        let (y0, y1) = ((centre[1] - reach) * s, (centre[1] + reach) * s);
        for y in (y0.max(0.0) as usize)..=(y1.min(s - 1.0).max(0.0) as usize) {
            for x in (x0.max(0.0) as usize)..=(x1.min(s - 1.0).max(0.0) as usize) {
                let p = [
                    (x as f32 + 0.5) / s - base[0],
                    (y as f32 + 0.5) / s - base[1],
                ];
                let along = (p[0] * dir[0] + p[1] * dir[1]) / scale;
                let across = (p[0] * perp[0] + p[1] * perp[1]) / (scale * squash);
                let (u, v) = (0.5 + across, 0.95 - along);
                if !(0.0..1.0).contains(&u) || !(0.0..1.0).contains(&v) {
                    continue;
                }
                let texel = sample(picture, res, u, v);
                if texel[3] > 0.0 {
                    let rgb = [
                        (texel[0] * tint[0]).min(1.0),
                        (texel[1] * tint[1]).min(1.0),
                        (texel[2] * tint[2]).min(1.0),
                    ];
                    self.over(x, y, rgb, texel[3]);
                }
            }
        }
    }

    fn into_rgba8(self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.rgba.len() * 4);
        for p in self.rgba {
            // Colour under transparent texels bleeds from the leaf so mip-maps do not fringe white.
            let rgb = if p[3] > 0.0 {
                p
            } else {
                [0.1, 0.18, 0.06, 0.0]
            };
            out.extend([
                (rgb[0].clamp(0.0, 1.0) * 255.0).round() as u8,
                (rgb[1].clamp(0.0, 1.0) * 255.0).round() as u8,
                (rgb[2].clamp(0.0, 1.0) * 255.0).round() as u8,
                (p[3].clamp(0.0, 1.0) * 255.0).round() as u8,
            ]);
        }
        out
    }
}

/// Bilinear sample of an RGBA8 picture in 0..1 (straight alpha, colour weighted by alpha).
fn sample(picture: &[u8], res: usize, u: f32, v: f32) -> [f32; 4] {
    let (fx, fy) = (u * res as f32 - 0.5, v * res as f32 - 0.5);
    let (x0, y0) = (fx.floor(), fy.floor());
    let (tx, ty) = (fx - x0, fy - y0);
    let mut acc = [0.0f32; 4];
    for (dx, dy, w) in [
        (0, 0, (1.0 - tx) * (1.0 - ty)),
        (1, 0, tx * (1.0 - ty)),
        (0, 1, (1.0 - tx) * ty),
        (1, 1, tx * ty),
    ] {
        let x = (x0 as i32 + dx).clamp(0, res as i32 - 1) as usize;
        let y = (y0 as i32 + dy).clamp(0, res as i32 - 1) as usize;
        let i = (y * res + x) * 4;
        let a = picture[i + 3] as f32 / 255.0;
        for c in 0..3 {
            acc[c] += picture[i + c] as f32 / 255.0 * a * w;
        }
        acc[3] += a * w;
    }
    let alpha = acc[3];
    if alpha > 1e-5 {
        for c in acc.iter_mut().take(3) {
            *c /= alpha;
        }
    }
    acc
}

/// Which leaf picture and tint each sprig cell uses: one leaf shape for the ordinary sprigs (a tree
/// has one species), the atlas's own dark, young and dry leaves for cells 4, 5 and 6.
fn sprig_recipe(name: &str, cell: usize) -> (usize, [f32; 3]) {
    let autumn = name == AUTUMN_SPRIGS;
    match cell {
        4 => (4, [1.0; 3]),
        5 => (5, [1.0; 3]),
        6 => (6, [1.0; 3]),
        _ if autumn => {
            // Red, orange, gold and rust from the same leaf shape.
            let tints = [
                [1.0, 1.0, 1.0],
                [1.25, 2.1, 1.4],
                [1.35, 3.2, 2.2],
                [1.1, 1.4, 1.2],
                [1.0; 3],
                [1.0; 3],
                [1.0; 3],
                [1.2, 1.7, 1.3],
            ];
            (0, tints[cell])
        }
        _ => {
            let tints = [
                [1.0, 1.0, 1.0],
                [1.08, 1.05, 0.9],
                [0.94, 1.0, 1.05],
                [1.04, 0.98, 0.86],
                [1.0; 3],
                [1.0; 3],
                [1.0; 3],
                [0.97, 1.03, 0.96],
            ];
            (0, tints[cell])
        }
    }
}

/// What a sprig is drawn with: its colours, or the surface data that goes over them (see `texture_graph::surface_of`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ink {
    Colour,
    Surface,
}

/// Composes a 4 x 2 sprig atlas from the eight leaf pictures (`res` x `res` RGBA8 each) of a library
/// leaf atlas. Each cell is `cell` pixels square; the atlas is `4 * cell` x `2 * cell`.
pub fn sprig_atlas(
    name: &str,
    leaves: &[Vec<u8>],
    res: usize,
    cell: usize,
    ink: Ink,
) -> (Vec<u8>, u32, u32) {
    let pictures: Vec<Vec<u8>> = (0..8)
        .map(|k| {
            let (picture, tint) = sprig_recipe(name, k);
            let leaf = leaves
                .get(picture)
                .or(leaves.first())
                .cloned()
                .unwrap_or_default();
            sprig((&leaf, res), cell, k as u32, tint, ink)
        })
        .collect();
    tile(&pictures, cell)
}

/// One sprig: a curved brown stalk with leaves alternately left and right, angled towards the tip,
/// smaller towards the tip, and one leaf at the end.
fn sprig((leaf, res): (&[u8], usize), size: usize, seed: u32, tint: [f32; 3], ink: Ink) -> Vec<u8> {
    let mut canvas = Canvas::new(size);
    if leaf.len() < res * res * 4 {
        return canvas.into_rgba8();
    }
    let mut rng = Rng::new(seed.wrapping_mul(7919).wrapping_add(17));
    let leaves = [7usize, 9, 8, 10, 8, 7, 8, 10][seed as usize % 8];
    let bend = rng.range(-0.14, 0.14);
    let stalk = |t: f32| -> [f32; 2] { [0.5 + bend * t * t, 0.97 - 0.7 * t] };
    // The stalk as data: raised, dull and opaque.
    let (wood, bark_tip) = match ink {
        Ink::Colour => ([0.24, 0.17, 0.1], [0.3, 0.32, 0.12]),
        Ink::Surface => ([0.8, 0.8, 0.0], [0.8, 0.7, 0.2]),
    };
    let steps = 12;
    for i in 0..steps {
        let (t0, t1) = (i as f32 / steps as f32, (i + 1) as f32 / steps as f32);
        let w = |t: f32| 0.014 * (1.0 - 0.6 * t);
        canvas.segment(stalk(t0), stalk(t1), [w(t0), w(t1)], wood, bark_tip);
    }
    // Leaves: from the lowest to the tip, so the upper ones overlap the lower ones. Each sits on a
    // short stalk, alternately left and right, opening wide near the base and closing towards the
    // tip; some are tilted out of the card (foreshortened).
    let mut placed = Vec::new();
    for i in 0..leaves {
        let t = 0.12 + 0.88 * i as f32 / (leaves - 1) as f32;
        let terminal = i + 1 == leaves;
        let at = stalk(t.min(1.0));
        let side = if i % 2 == 0 { -1.0 } else { 1.0 };
        let angle: f32 = if terminal {
            bend * 0.8
        } else {
            side * rng.range(0.8, 1.25) * (1.0 - 0.35 * t)
        };
        // Up the picture is -v.
        let dir = [angle.sin(), -angle.cos()];
        let petiole = if terminal { 0.0 } else { 0.025 };
        let base = [at[0] + dir[0] * petiole, at[1] + dir[1] * petiole];
        if petiole > 0.0 {
            canvas.segment(at, base, [0.006, 0.005], wood, bark_tip);
        }
        let length = 0.31 * (1.0 - 0.3 * t) * rng.range(0.88, 1.08);
        let squash = if terminal { 1.0 } else { rng.range(0.6, 1.0) };
        let shade = rng.range(0.9, 1.06) * (0.92 + 0.08 * squash);
        placed.push((
            base,
            dir,
            length,
            squash,
            match ink {
                Ink::Colour => tint.map(|c| c * shade),
                Ink::Surface => [1.0; 3],
            },
        ));
    }
    for (base, dir, length, squash, tint) in placed {
        canvas.leaf((leaf, res), base, dir, length, squash, tint);
    }
    canvas.into_rgba8()
}

/// A 4 x 2 needle atlas, drawn: long pine needles in bundles (`long`), or flat fir and spruce sprays
/// of short needles. Cell 4 is shaded, 5 a young shoot, 6 a browning one.
pub fn needle_atlas(cell: usize, long: bool) -> (Vec<u8>, u32, u32) {
    let pictures: Vec<Vec<u8>> = (0..8).map(|k| needles(cell, k as u32, long)).collect();
    tile(&pictures, cell)
}

fn needles(size: usize, seed: u32, long: bool) -> Vec<u8> {
    let mut canvas = Canvas::new(size);
    let mut rng = Rng::new(seed.wrapping_mul(104_729).wrapping_add(3));
    // Colours before the leaf lift (x1.45) the baker applies to every card picture.
    let (base_c, tip_c) = match seed {
        4 => ([0.05, 0.12, 0.05], [0.1, 0.2, 0.08]),
        5 => ([0.14, 0.28, 0.08], [0.34, 0.48, 0.16]),
        6 => ([0.2, 0.18, 0.07], [0.38, 0.29, 0.12]),
        _ => (
            [0.07, 0.17, 0.06],
            [
                0.16 + rng.range(-0.02, 0.03),
                0.31 + rng.range(-0.03, 0.03),
                0.12,
            ],
        ),
    };
    let wood = [0.22, 0.15, 0.08];
    let bend = rng.range(-0.1, 0.1);
    let reach = if long { 0.78 } else { 0.86 };
    let stalk = |t: f32| -> [f32; 2] { [0.5 + bend * t * t, 0.97 - reach * t] };
    for i in 0..14 {
        let (t0, t1) = (i as f32 / 14.0, (i + 1) as f32 / 14.0);
        canvas.segment(
            stalk(t0),
            stalk(t1),
            [0.014 * (1.0 - 0.5 * t0), 0.014 * (1.0 - 0.5 * t1)],
            wood,
            wood,
        );
    }
    let needle = |canvas: &mut Canvas, at: [f32; 2], angle: f32, len: f32, width: f32| {
        let tip = [at[0] + angle.sin() * len, at[1] - angle.cos() * len];
        canvas.segment(at, tip, [width, width * 0.45], base_c, tip_c);
    };
    if long {
        // Pine: long needles in bundles, a bottle brush seen from above, fuller towards the tip.
        for i in 0..150 {
            let t = 0.05 + 0.95 * (i as f32 / 150.0).powf(0.8);
            let at = stalk(t);
            let side = if i % 2 == 0 { -1.0 } else { 1.0 };
            let angle = if rng.next() < 0.25 {
                rng.range(-0.4, 0.4)
            } else {
                side * rng.range(0.45, 1.15)
            };
            let len = 0.27 * (1.0 - 0.35 * t) * rng.range(0.8, 1.15);
            needle(&mut canvas, at, angle, len, 0.013);
        }
    } else {
        // Fir and spruce: a flat spray of side shoots, every shoot and the stalk set with short needles.
        let shoots = 7;
        for k in 0..shoots * 2 {
            let t = 0.12 + 0.8 * (k / 2) as f32 / shoots as f32 + rng.range(-0.02, 0.02);
            let side = if k % 2 == 0 { -1.0 } else { 1.0 };
            let from = stalk(t);
            let angle = side * rng.range(0.75, 1.0);
            let len = 0.3 * (1.0 - 0.6 * t) * rng.range(0.85, 1.1);
            let to = [from[0] + angle.sin() * len, from[1] - angle.cos() * len];
            canvas.segment(from, to, [0.007, 0.004], wood, wood);
            let count = (len * 120.0) as usize;
            for j in 0..count {
                let f = (j as f32 + 0.5) / count as f32;
                let at = [
                    from[0] + (to[0] - from[0]) * f,
                    from[1] + (to[1] - from[1]) * f,
                ];
                let off = if j % 2 == 0 { -1.0 } else { 1.0 } * rng.range(0.6, 1.1);
                needle(
                    &mut canvas,
                    at,
                    angle + off,
                    0.07 * rng.range(0.8, 1.15),
                    0.012,
                );
            }
        }
        for i in 0..70 {
            let t = 0.05 + 0.95 * i as f32 / 70.0;
            let side = if i % 2 == 0 { -1.0 } else { 1.0 };
            needle(
                &mut canvas,
                stalk(t),
                side * rng.range(0.4, 1.0),
                0.08,
                0.013,
            );
        }
    }
    canvas.into_rgba8()
}

/// Lays eight square cells out as a 4 x 2 atlas, row by row.
fn tile(cells: &[Vec<u8>], cell: usize) -> (Vec<u8>, u32, u32) {
    let (cols, rows) = (LAYOUT.0 as usize, LAYOUT.1 as usize);
    let (width, height) = (cell * cols, cell * rows);
    let mut pixels = vec![0u8; width * height * 4];
    for (index, tile) in cells.iter().enumerate().take(cols * rows) {
        let (cx, cy) = (index % cols, index / cols);
        for y in 0..cell {
            let from = y * cell * 4;
            let to = ((cy * cell + y) * width + cx * cell) * 4;
            pixels[to..to + cell * 4].copy_from_slice(&tile[from..from + cell * 4]);
        }
    }
    (pixels, width as u32, height as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A plain leaf-shaped picture (an ellipse, stalk at the bottom) for tests without the generator.
    fn ellipse(res: usize) -> Vec<u8> {
        let mut out = vec![0u8; res * res * 4];
        for y in 0..res {
            for x in 0..res {
                let (u, v) = ((x as f32 + 0.5) / res as f32, (y as f32 + 0.5) / res as f32);
                let inside = ((u - 0.5) / 0.2).powi(2) + ((v - 0.5) / 0.45).powi(2) < 1.0;
                if inside {
                    out[(y * res + x) * 4..(y * res + x) * 4 + 4]
                        .copy_from_slice(&[60, 120, 40, 255]);
                }
            }
        }
        out
    }

    fn coverage(pixels: &[u8], width: usize, cell: (usize, usize), size: usize) -> f32 {
        let mut covered = 0;
        for y in 0..size {
            for x in 0..size {
                let i = ((cell.1 * size + y) * width + cell.0 * size + x) * 4;
                if pixels[i + 3] > 128 {
                    covered += 1;
                }
            }
        }
        covered as f32 / (size * size) as f32
    }

    #[test]
    fn sprig_cells_hold_several_leaves_and_a_stalk_at_the_base() {
        let leaves: Vec<Vec<u8>> = (0..8).map(|_| ellipse(64)).collect();
        let (pixels, w, h) = sprig_atlas(BROADLEAF_SPRIGS, &leaves, 64, 128, Ink::Colour);
        assert_eq!((w, h), (512, 256));
        for k in 0..8 {
            let share = coverage(&pixels, w as usize, (k % 4, k / 4), 128);
            // A sprig fills far more of its cell than one leaf picture would (about a quarter).
            assert!(share > 0.1 && share < 0.8, "cell {k}: {share}");
        }
        // The stalk reaches the bottom centre (the card's base), and the corners stay empty.
        let at = |x: usize, y: usize| pixels[(y * w as usize + x) * 4 + 3];
        assert!(at(64, 122) > 128, "stalk at the base");
        assert_eq!(at(1, 1), 0);
        assert!(
            is_twig_atlas(BROADLEAF_SPRIGS)
                && is_twig_atlas("materials/nature/atlas___conifer_sprays.mat")
        );
        assert!(is_twig_atlas(PINE_NEEDLES) && needle_kind(PINE_NEEDLES) == Some(true));
        assert!(!is_twig_atlas("Atlas · Broadleaf"));
        // Deterministic.
        assert_eq!(
            sprig_atlas(BROADLEAF_SPRIGS, &leaves, 64, 128, Ink::Colour).0,
            pixels
        );
    }

    #[test]
    fn needle_sprays_are_green_thin_and_differ_per_cell() {
        let (pixels, w, _) = needle_atlas(128, false);
        assert_ne!(needle_atlas(64, true).0, needle_atlas(64, false).0);
        let mut seen = std::collections::HashSet::new();
        for k in 0..8 {
            let share = coverage(&pixels, w as usize, (k % 4, k / 4), 128);
            assert!(share > 0.08 && share < 0.6, "cell {k}: {share}");
            let mut cell = Vec::new();
            for y in 0..128 {
                let i = ((k / 4 * 128 + y) * w as usize + (k % 4) * 128) * 4;
                cell.extend_from_slice(&pixels[i..i + 128 * 4]);
            }
            seen.insert(cell);
        }
        assert_eq!(seen.len(), 8);
        // Needles are green: more green than red in the ordinary cells.
        let (mut r, mut g) = (0u64, 0u64);
        for p in pixels.chunks(4).filter(|p| p[3] > 200) {
            r += p[0] as u64;
            g += p[1] as u64;
        }
        assert!(g > r, "green {g} vs red {r}");
    }
}
