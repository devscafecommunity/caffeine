//! Cubes and plain materials, the parts the lighting examples are built from.

use super::{prefab, rename, rotate, send, Act, Message};
use crate::uikit::panels::{inspector, material};

#[derive(Clone, Copy)]
pub(super) struct Paint {
    pub name: &'static str,
    pub rgb: [f32; 3],
    pub glow: f32,
}

pub(super) struct Block {
    pub name: &'static str,
    pub at: [f32; 3],
    pub size: [f32; 3],
    pub turn: f32,
}

pub(super) const fn block(name: &'static str, at: [f32; 3], size: [f32; 3], turn: f32) -> Block {
    Block {
        name,
        at,
        size,
        turn,
    }
}

fn mix(edit: material::Edit) -> Act {
    send(Message::Material(edit))
}

/// Makes a material in the Material panel; it stays open, ready to be applied.
pub(super) fn new_material(paint: Paint) -> Vec<Act> {
    use material::Edit;
    let mut acts = vec![mix(Edit::New), mix(Edit::Name(paint.name.to_owned()))];
    acts.extend((0..3).map(|k| mix(Edit::Albedo(k, paint.rgb[k]))));
    acts.extend([
        mix(Edit::Metallic(0.0)),
        mix(Edit::Roughness(1.0)),
        mix(Edit::Reflectance(0.0)),
    ]);
    if paint.glow > 0.0 {
        acts.extend((0..3).map(|k| mix(Edit::Emission(k, paint.rgb[k]))));
        acts.push(mix(Edit::EmissionStrength(paint.glow)));
    }
    acts.push(mix(Edit::Save));
    acts
}

/// The open material as a polished one: `metallic` 0 or 1, saved again.
pub(super) fn polish(metallic: f32, roughness: f32) -> Vec<Act> {
    use material::Edit;
    vec![
        mix(Edit::Metallic(metallic)),
        mix(Edit::Roughness(roughness)),
        mix(Edit::Reflectance(0.04)),
        mix(Edit::Save),
    ]
}

pub(super) fn transform(kind: usize, values: [f32; 3]) -> impl Iterator<Item = Act> {
    values.into_iter().enumerate().map(move |(axis, value)| {
        send(Message::Inspector(inspector::Edit::TransformText {
            kind,
            axis,
            value: value.to_string(),
        }))
    })
}

/// A cube of the palette, sized in the Inspector, with the open material. `group` is its name prefix and place along x.
pub(super) fn build(group: (&str, f32), block: &Block) -> Vec<Act> {
    shape("Cube", group, block)
}

/// The same with another shape of the palette.
pub(super) fn shape(label: &'static str, group: (&str, f32), block: &Block) -> Vec<Act> {
    let mut acts = vec![
        prefab(label),
        rename(&format!("{} · {}", group.0, block.name)),
    ];
    let [x, y, z] = block.at;
    acts.extend(transform(0, [x + group.1, y, z]));
    acts.extend(transform(2, block.size));
    acts.extend(rotate([0.0, block.turn, 0.0]));
    acts.push(mix(material::Edit::Apply));
    acts
}
