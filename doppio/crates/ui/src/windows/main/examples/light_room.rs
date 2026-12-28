//! The Light Room: two closed rooms lit by a panel in the ceiling, one white and one with a red and a green wall.
//! The panel is a glowing material with an area light of the same brightness under it.
//!
//! There is no sun and no sky: whatever reaches a corner came from the panel or bounced off a wall, so a change in the
//! lighting shows here before anywhere else.

use super::{field, prefab, rename, rotate, send, step, Act, Message, Step};
use crate::uikit::panels::{inspector, material, performance, photon};
use doppio_engine::{Camera, FieldValue};

/// Inner size of a room, metres.
const SIDE: f32 = 5.5;
const WALL: f32 = 0.2;
const ROOMS: [(&str, f32); 2] = [("White", -5.0), ("Colour", 5.0)];

const WHITE: Paint = Paint {
    name: "Light Room White",
    rgb: [0.9, 0.9, 0.9],
    glow: 0.0,
};
const RED: Paint = Paint {
    name: "Light Room Red",
    rgb: [0.85, 0.12, 0.12],
    glow: 0.0,
};
const GREEN: Paint = Paint {
    name: "Light Room Green",
    rgb: [0.12, 0.7, 0.14],
    glow: 0.0,
};
const PANEL: Paint = Paint {
    name: "Light Room Panel",
    rgb: [1.0, 1.0, 1.0],
    glow: 12.0,
};

#[derive(Clone, Copy)]
struct Paint {
    name: &'static str,
    rgb: [f32; 3],
    glow: f32,
}

struct Block {
    name: &'static str,
    at: [f32; 3],
    size: [f32; 3],
    turn: f32,
}

const fn block(name: &'static str, at: [f32; 3], size: [f32; 3], turn: f32) -> Block {
    Block {
        name,
        at,
        size,
        turn,
    }
}

const OUT: f32 = SIDE * 0.5 + WALL * 0.5;
const FULL: f32 = SIDE + WALL * 2.0;

/// White in both rooms. The middle of a room's floor is its origin; the camera looks in from +z.
const SHELL: [Block; 6] = [
    block("Floor", [0.0, -WALL * 0.5, 0.0], [FULL, WALL, FULL], 0.0),
    block(
        "Ceiling",
        [0.0, SIDE + WALL * 0.5, 0.0],
        [FULL, WALL, FULL],
        0.0,
    ),
    block(
        "Back Wall",
        [0.0, SIDE * 0.5, -OUT],
        [FULL, SIDE, WALL],
        0.0,
    ),
    block("Tall Box", [-1.0, 1.65, -0.8], [1.5, 3.3, 1.5], 18.0),
    block("Short Box", [1.05, 0.8, 0.9], [1.6, 1.6, 1.6], -17.0),
    block("Leaning Board", [0.7, 1.3, -2.5], [1.9, 2.6, 0.1], 0.0),
];
const LEFT: Block = block(
    "Left Wall",
    [-OUT, SIDE * 0.5, 0.0],
    [WALL, SIDE, FULL],
    0.0,
);
const RIGHT: Block = block(
    "Right Wall",
    [OUT, SIDE * 0.5, 0.0],
    [WALL, SIDE, FULL],
    0.0,
);
const LAMP: Block = block(
    "Light Panel",
    [0.0, SIDE - 0.03, 0.0],
    [1.4, 0.06, 1.4],
    0.0,
);

fn mix(edit: material::Edit) -> Act {
    send(Message::Material(edit))
}

/// Makes a material in the Material panel; it stays open, ready to be applied.
fn new_material(paint: Paint) -> Vec<Act> {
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

fn transform(kind: usize, values: [f32; 3]) -> impl Iterator<Item = Act> {
    values.into_iter().enumerate().map(move |(axis, value)| {
        send(Message::Inspector(inspector::Edit::TransformText {
            kind,
            axis,
            value: value.to_string(),
        }))
    })
}

/// A cube of the palette, sized in the Inspector, with the open material.
fn build(room: (&str, f32), block: &Block) -> Vec<Act> {
    let mut acts = vec![
        prefab("Cube"),
        rename(&format!("{} · {}", room.0, block.name)),
    ];
    let [x, y, z] = block.at;
    acts.extend(transform(0, [x + room.1, y, z]));
    acts.extend(transform(2, block.size));
    acts.extend(rotate([0.0, block.turn, 0.0]));
    acts.push(mix(material::Edit::Apply));
    acts
}

pub(super) fn steps() -> Vec<Step> {
    let [white, colour] = ROOMS;
    let work: [(Paint, Vec<Act>); 4] = [
        (
            WHITE,
            ROOMS
                .iter()
                .flat_map(|room| SHELL.iter().flat_map(|b| build(*room, b)))
                .chain(build(white, &LEFT))
                .chain(build(white, &RIGHT))
                .collect(),
        ),
        (RED, build(colour, &LEFT)),
        (GREEN, build(colour, &RIGHT)),
        (PANEL, ROOMS.iter().flat_map(|r| build(*r, &LAMP)).collect()),
    ];
    let mut steps: Vec<Step> = work
        .into_iter()
        .map(|(paint, blocks)| {
            let mut acts = new_material(paint);
            acts.extend(blocks);
            step(format!("build what is made of {}", paint.name), acts)
        })
        .collect();
    for room in ROOMS {
        let mut acts = vec![
            prefab("Area Light"),
            rename(&format!("{} · Panel Light", room.0)),
        ];
        acts.extend(transform(0, [room.1, SIDE - 0.07, 0.0]));
        acts.extend(rotate([-90.0, 0.0, 0.0]));
        for side in ["Width", "Height"] {
            acts.push(field("Area Light", side, FieldValue::F32(LAMP.size[0])));
        }
        acts.push(field("Light", "Intensity", FieldValue::F32(PANEL.glow)));
        steps.push(step(
            format!("light the {} room with an area light", room.0),
            acts,
        ));
    }
    steps.push(step(
        "turn on Photon, without a sky",
        vec![
            send(Message::Photon(photon::Edit::Add)),
            send(Message::Photon(photon::Edit::Amount(
                photon::Amount::Sky,
                0.0,
            ))),
            send(Message::Photon(photon::Edit::Amount(
                photon::Amount::Ambient,
                0.0,
            ))),
        ],
    ));
    steps.push(step(
        "turn on shadows in the Performance panel",
        vec![send(Message::Performance(performance::Edit::Shadows(true)))],
    ));
    for (name, x) in ROOMS {
        steps.push(step(
            format!("place the camera of the {name} room"),
            vec![
                send(Message::SetCamera(Camera {
                    yaw: std::f32::consts::PI,
                    pitch: 0.0,
                    distance: 7.4,
                    focus: [x, SIDE * 0.5, 0.0],
                })),
                prefab("Camera"),
                rename(&format!("Camera · {name}")),
                send(Message::AlignWithView),
            ],
        ));
    }
    steps.push(super::save_the_scene());
    steps
}
