//! Cards baked from a model: a twig, a spray, a tuft of anything the graph can build is looked at from the front and
//! written as one picture per variation, with the relief, roughness and thickness it has. Trees then wear the pictures
//! on a few bent quads, which is how a crown holds a hundred thousand leaves.
//!
//! The model stands on its stalk at the origin and is seen from +Z, without perspective.

use super::mesh::*;

/// How a part looks up close: the maps of its material, all the same size (a plain colour is one pixel).
#[derive(Debug, Clone)]
pub struct Skin {
    pub size: (usize, usize),
    pub colour: Vec<u8>,
    /// Empty when the material has none.
    pub normal: Vec<u8>,
    /// Occlusion, roughness, metallic, and in the alpha the light let through. Empty when the material has none.
    pub orm: Vec<u8>,
    pub roughness: f32,
    /// Light passes through it (leaves, petals); wood stops it.
    pub thin: bool,
}

#[derive(Debug, Clone)]
pub struct CardMaps {
    pub width: u32,
    pub height: u32,
    pub colour: Vec<u8>,
    /// Alpha holds the height.
    pub normal: Vec<u8>,
    /// Occlusion, roughness, metallic, light let through.
    pub orm: Vec<u8>,
    /// What a cell measures, so a card can have the size of the real thing.
    pub metres: f32,
}

/// Pixels across a cell are drawn twice as fine and averaged.
const FINE: usize = 2;
/// How much of the light one more leaf behind the first lets by.
const BEHIND: f32 = 0.45;

fn texel(map: &[u8], (w, h): (usize, usize), u: f32, v: f32) -> [f32; 4] {
    let (x, y) = (u * w as f32 - 0.5, v * h as f32 - 0.5);
    let (x0, y0) = (x.floor(), y.floor());
    let (fx, fy) = (x - x0, y - y0);
    let at = |dx: i32, dy: i32| {
        let x = (x0 as i32 + dx).rem_euclid(w as i32) as usize;
        let y = (y0 as i32 + dy).rem_euclid(h as i32) as usize;
        &map[(y * w + x) * 4..][..4]
    };
    let mut out = [0.0; 4];
    for (dx, dy, weight) in [
        (0, 0, (1.0 - fx) * (1.0 - fy)),
        (1, 0, fx * (1.0 - fy)),
        (0, 1, (1.0 - fx) * fy),
        (1, 1, fx * fy),
    ] {
        for (channel, value) in out.iter_mut().zip(at(dx, dy)) {
            *channel += *value as f32 / 255.0 * weight;
        }
    }
    out
}

#[derive(Clone, Copy)]
struct Texel {
    colour: V3,
    normal: V3,
    depth: f32,
    roughness: f32,
    through: f32,
    layers: u32,
}

const EMPTY: Texel = Texel {
    colour: [0.0; 3],
    normal: [0.0, 0.0, 1.0],
    depth: f32::MIN,
    roughness: 0.0,
    through: 1.0,
    layers: 0,
};

/// The part of the model a cell shows, the same for all variations.
struct Frame {
    bottom: f32,
    metres: f32,
}

/// The stalk's end lies a little above the lower edge of the cell.
const FOOT: f32 = 0.97;

impl Frame {
    fn around(variants: &[Vec<(Part, usize)>]) -> Frame {
        let (mut bottom, mut top, mut side) = (0.0f32, 0.01f32, 0.01f32);
        for (part, _) in variants.iter().flatten() {
            for p in &part.positions {
                (bottom, top) = (bottom.min(p[1]), top.max(p[1]));
                side = side.max(p[0].abs());
            }
        }
        Frame {
            bottom,
            metres: ((top - bottom) / (FOOT - 0.03)).max(side / 0.48),
        }
    }

    /// Cell coordinates, 0..1 from the top left corner.
    fn place(&self, p: V3) -> [f32; 2] {
        [
            0.5 + p[0] / self.metres,
            FOOT - (p[1] - self.bottom) / self.metres,
        ]
    }
}

fn draw(cell: &mut [Texel], res: usize, frame: &Frame, part: &Part, skin: &Skin) {
    let size = res as f32;
    for corner in part.indices.chunks_exact(3) {
        let ids = [0, 1, 2].map(|k| corner[k] as usize);
        let world = ids.map(|i| part.positions[i]);
        let at = world.map(|p| frame.place(p).map(|v| v * size));
        let uv = ids.map(|i| part.uvs[i]);
        let edge = |a: [f32; 2], b: [f32; 2], p: [f32; 2]| {
            (b[0] - a[0]) * (p[1] - a[1]) - (b[1] - a[1]) * (p[0] - a[0])
        };
        let area = edge(at[0], at[1], at[2]);
        if area.abs() < 1e-6 {
            continue;
        }
        // The axes the picture's rows and columns run along on this triangle.
        let (e1, e2) = (sub(world[1], world[0]), sub(world[2], world[0]));
        let (d1, d2) = (
            [uv[1][0] - uv[0][0], uv[1][1] - uv[0][1]],
            [uv[2][0] - uv[0][0], uv[2][1] - uv[0][1]],
        );
        let det = d1[0] * d2[1] - d2[0] * d1[1];
        let det = if det.abs() < 1e-9 { 1e-9 } else { det };
        let tangent = normalize(mul(sub(mul(e1, d2[1]), mul(e2, d1[1])), det.signum()));
        let bitangent = normalize(mul(sub(mul(e2, d1[0]), mul(e1, d2[0])), det.signum()));
        let face = normalize(cross(e1, e2));
        let face = if face[2] < 0.0 { mul(face, -1.0) } else { face };

        let bound = |axis: usize| {
            let values = at.map(|p| p[axis]);
            let low = values.into_iter().fold(f32::MAX, f32::min).floor().max(0.0);
            let high = values.into_iter().fold(f32::MIN, f32::max).ceil().min(size);
            low as usize..high.max(0.0) as usize
        };
        for y in bound(1) {
            for x in bound(0) {
                let p = [x as f32 + 0.5, y as f32 + 0.5];
                let share = [
                    edge(at[1], at[2], p) / area,
                    edge(at[2], at[0], p) / area,
                    edge(at[0], at[1], p) / area,
                ];
                if share.iter().any(|s| *s < 0.0) {
                    continue;
                }
                let blend =
                    |f: &dyn Fn(usize) -> f32| -> f32 { (0..3).map(|k| share[k] * f(k)).sum() };
                let (u, v) = (blend(&|k| uv[k][0]), blend(&|k| uv[k][1]));
                let look = texel(&skin.colour, skin.size, u, v);
                if skin.thin && look[3] < 0.5 {
                    continue;
                }
                let (mut roughness, mut through) = (skin.roughness, f32::from(u8::from(skin.thin)));
                if !skin.orm.is_empty() {
                    let orm = texel(&skin.orm, skin.size, u, v);
                    roughness = orm[1];
                    through *= orm[3];
                }
                let out = &mut cell[y * res + x];
                out.through *= if out.layers > 0 {
                    through * BEHIND
                } else {
                    through
                };
                out.layers += 1;
                let depth = blend(&|k| world[k][2]);
                if depth <= out.depth {
                    continue;
                }
                let bump = match skin.normal.is_empty() {
                    true => [0.0, 0.0, 1.0],
                    false => {
                        let n = texel(&skin.normal, skin.size, u, v);
                        [n[0], n[1], n[2]].map(|c| c * 2.0 - 1.0)
                    }
                };
                let paint = |c: usize| match part.colors.is_empty() {
                    true => 1.0,
                    false => blend(&|k| part.colors[ids[k]][c]),
                };
                out.colour = [0, 1, 2].map(|c| (look[c] * paint(c)).min(1.0));
                out.normal = normalize(add(
                    add(mul(tangent, bump[0]), mul(bitangent, bump[1])),
                    mul(face, bump[2]),
                ));
                out.depth = depth;
                out.roughness = roughness;
            }
        }
    }
}

/// How open each point is: what stands in front of it nearby takes light away.
fn openness(cell: &[Texel], res: usize, metres: f32) -> Vec<f32> {
    let reach = [0.012, 0.03].map(|r| r * res as f32);
    (0..cell.len())
        .map(|o| {
            let here = cell[o].depth;
            if cell[o].layers == 0 {
                return 1.0;
            }
            let (x, y) = ((o % res) as f32, (o / res) as f32);
            let mut shut = 0.0;
            for k in 0..16 {
                let (s, c) = (k as f32 * 2.399_963).sin_cos();
                let (px, py) = (x + c * reach[k % 2], y + s * reach[k % 2]);
                if px < 0.0 || py < 0.0 || px >= res as f32 || py >= res as f32 {
                    continue;
                }
                let there = &cell[py as usize * res + px as usize];
                if there.layers > 0 {
                    shut += ((there.depth - here) / (metres * 0.03)).clamp(0.0, 1.0);
                }
            }
            1.0 - 0.75 * shut / 16.0
        })
        .collect()
}

/// The roles the cells of a 4 x 2 card have in a crown: the fifth is worn in the shade, the sixth by young shoots and the
/// seventh is dry and rare.
fn role(layout: (u32, u32), cell: usize) -> V3 {
    match (layout, cell) {
        ((4, 2), 4) => [0.62, 0.68, 0.72],
        ((4, 2), 5) => [1.22, 1.16, 0.85],
        ((4, 2), 6) => [1.45, 0.95, 0.6],
        _ => [1.0; 3],
    }
}

/// Bakes `layout` cells of `res` pixels, one per variation. A variation is parts with the index of their skin.
pub fn render(
    variants: &[Vec<(Part, usize)>],
    skins: &[Skin],
    layout: (u32, u32),
    res: usize,
) -> CardMaps {
    let frame = Frame::around(variants);
    let (cols, rows) = (layout.0 as usize, layout.1 as usize);
    let (width, height) = (cols * res, rows * res);
    let mut maps = CardMaps {
        width: width as u32,
        height: height as u32,
        colour: vec![0; width * height * 4],
        normal: vec![0; width * height * 4],
        orm: vec![0; width * height * 4],
        metres: frame.metres,
    };
    let byte = |v: f32| (v.clamp(0.0, 1.0) * 255.0).round() as u8;
    for index in 0..cols * rows {
        let fine = res * FINE;
        let mut cell = vec![EMPTY; fine * fine];
        if let Some(variant) = variants.get(index % variants.len().max(1)) {
            for (part, skin) in variant {
                draw(&mut cell, fine, &frame, part, &skins[*skin]);
            }
        }
        let open = openness(&cell, fine, frame.metres);
        let covered = || cell.iter().filter(|t| t.layers > 0);
        let count = covered().count().max(1) as f32;
        // Under the cut-out edge the picture goes on in its mean colour, or small sizes get a dark or pale rim.
        let mean = covered().fold([0.0; 3], |sum, t| add(sum, mul(t.colour, 1.0 / count)));
        let (near, far) = covered().fold((f32::MIN, f32::MAX), |(near, far), t| {
            (near.max(t.depth), far.min(t.depth))
        });
        let tint = role(layout, index);
        let (left, top) = (index % cols * res, index / cols * res);
        for y in 0..res {
            for x in 0..res {
                let fine_at = (0..FINE * FINE)
                    .map(|k| (y * FINE + k / FINE) * fine + x * FINE + k % FINE)
                    .filter(|o| cell[*o].layers > 0);
                let (mut n, mut share) = ([0.0f32; 3], 0.0f32);
                let (mut colour, mut data) = ([0.0f32; 3], [0.0f32; 4]);
                for o in fine_at {
                    let t = &cell[o];
                    share += 1.0;
                    colour = add(colour, t.colour);
                    n = add(n, t.normal);
                    let level = (t.depth - far) / (near - far).max(1e-4);
                    for (sum, value) in
                        data.iter_mut()
                            .zip([open[o], t.roughness, t.through, level])
                    {
                        *sum += value;
                    }
                }
                let to = ((top + y) * width + left + x) * 4;
                let (colour, n, data) = if share > 0.0 {
                    (
                        mul(colour, 1.0 / share),
                        normalize(n),
                        data.map(|v| v / share),
                    )
                } else {
                    (mean, [0.0, 0.0, 1.0], [1.0, 0.6, 1.0, 0.0])
                };
                // Rows run down the picture and up the twig.
                let put = |map: &mut [u8], v: [f32; 4]| {
                    map[to..to + 4].copy_from_slice(&v.map(byte));
                };
                put(
                    &mut maps.colour,
                    [
                        colour[0] * tint[0],
                        colour[1] * tint[1],
                        colour[2] * tint[2],
                        share / (FINE * FINE) as f32,
                    ],
                );
                put(
                    &mut maps.normal,
                    [
                        n[0] * 0.5 + 0.5,
                        -n[1] * 0.5 + 0.5,
                        n[2] * 0.5 + 0.5,
                        0.2 + 0.8 * data[3],
                    ],
                );
                put(&mut maps.orm, [data[0], data[1], 0.0, data[2]]);
            }
        }
    }
    maps
}

#[cfg(test)]
mod tests {
    use super::*;

    fn skin(rgba: [u8; 4], thin: bool) -> Skin {
        Skin {
            size: (1, 1),
            colour: rgba.to_vec(),
            normal: Vec::new(),
            orm: Vec::new(),
            roughness: 0.5,
            thin,
        }
    }

    /// A square standing on the ground, `z` metres towards the viewer, its face turned by `lean`.
    fn square(half: f32, z: f32, lean: f32) -> Part {
        let solid = MaterialSpec::Solid {
            rgb: [1.0; 3],
            roughness: 0.5,
        };
        let mut part = Part::new("leaves", solid, [1.0; 3]);
        let corner = |x: f32, y: f32| [x, y, z - x * lean];
        let ids = [(-half, 0.0), (half, 0.0), (half, 1.0), (-half, 1.0)].map(|(x, y)| {
            part.vertex(
                corner(x, y),
                [0.0, 0.0, 1.0],
                [x / half * 0.5 + 0.5, 1.0 - y],
            )
        });
        part.quad(ids[0], ids[1], ids[2], ids[3]);
        part
    }

    #[test]
    fn the_nearest_leaf_shows_and_leaves_behind_it_take_light_away() {
        let skins = [skin([200, 0, 0, 255], true), skin([0, 200, 0, 255], true)];
        let card = render(
            &[vec![(square(0.4, 0.0, 0.0), 0), (square(0.1, 0.1, 0.0), 1)]],
            &skins,
            (1, 1),
            64,
        );
        let at = |map: &[u8], x: usize, y: usize| -> [u8; 4] {
            map[(y * 64 + x) * 4..][..4].try_into().unwrap()
        };
        assert_eq!(at(&card.colour, 32, 32)[..2], [0, 200], "the near one");
        assert_eq!(at(&card.colour, 14, 32)[..2], [200, 0]);
        assert_eq!(at(&card.colour, 1, 1)[3], 0, "cut out");
        assert!(at(&card.orm, 32, 32)[3] < at(&card.orm, 14, 32)[3]);
        assert!(
            at(&card.normal, 32, 32)[3] > at(&card.normal, 14, 32)[3],
            "higher"
        );
        assert!((card.metres - 1.0 / 0.94).abs() < 0.01, "{}", card.metres);
    }

    #[test]
    fn a_leaf_turned_to_the_side_has_a_normal_that_says_so() {
        let card = render(
            &[vec![(square(0.4, 0.0, 0.6), 0)]],
            &[skin([90, 90, 90, 255], true)],
            (1, 1),
            32,
        );
        let n = &card.normal[(16 * 32 + 16) * 4..][..4];
        assert!(n[0] > 170 && n[1].abs_diff(128) < 3, "{n:?}");
    }
}
