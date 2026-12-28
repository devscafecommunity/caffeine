//! The Sun Hall: a hall open to a low sun through a row of tall windows and a slatted roof, with haze in the air and one
//! lamp in the dark end. The place to judge light rays, fog and shadows.

use super::blocks::{block, build, new_material, polish, shape, transform, Block, Paint};
use super::{field, prefab, rename, rotate, send, step, Act, Message, Step};
use crate::uikit::panels::{environment, performance, photon};
use doppio_engine::{Camera, FieldValue};

const STONE: Paint = Paint {
    name: "Sun Hall Stone",
    rgb: [0.62, 0.58, 0.52],
    glow: 0.0,
};
const WOOD: Paint = Paint {
    name: "Sun Hall Wood",
    rgb: [0.36, 0.23, 0.14],
    glow: 0.0,
};

const METAL: Paint = Paint {
    name: "Sun Hall Metal",
    rgb: [0.95, 0.93, 0.88],
    glow: 0.0,
};
const TILES: Paint = Paint {
    name: "Sun Hall Tiles",
    rgb: [0.3, 0.29, 0.28],
    glow: 0.0,
};

/// The hall runs along z from -12 to 12, 9 m wide and 6 m high; the sun comes in from +x.
const HALL: (&str, f32) = ("Hall", 0.0);
const LENGTH: f32 = 24.0;
const WINDOWS: usize = 6;

const SHELL: [Block; 7] = [
    block("Floor", [0.0, -0.15, 0.0], [40.0, 0.3, 40.0], 0.0),
    block("Shaded Wall", [-4.65, 3.0, 0.0], [0.3, 6.0, LENGTH], 0.0),
    block("Window Sill", [4.65, 0.4, 0.0], [0.3, 0.8, LENGTH], 0.0),
    block("Window Head", [4.65, 5.5, 0.0], [0.3, 1.0, LENGTH], 0.0),
    block("End Wall", [0.0, 3.0, -12.15], [9.6, 6.0, 0.3], 0.0),
    block("Front Wall", [0.0, 3.0, 12.15], [9.6, 6.0, 0.3], 0.0),
    block("Plinth", [-1.6, 0.5, -3.0], [1.4, 1.0, 1.4], 20.0),
];

/// Boards with a gap every three metres over the near half, solid over the far one.
fn roof() -> Vec<Block> {
    let mut roof = vec![block(
        "Roof",
        [0.0, 6.1, -6.0],
        [9.6, 0.2, LENGTH * 0.5],
        0.0,
    )];
    roof.extend((0..4).map(|k| {
        let z = 1.75 + 3.0 * k as f32;
        block("Roof Board", [0.0, 6.1, z], [9.6, 0.2, 2.5], 0.0)
    }));
    roof
}

/// What is left between them are windows a metre wide.
fn piers() -> impl Iterator<Item = Block> {
    (0..=WINDOWS).map(|k| {
        let z = LENGTH * (k as f32 / WINDOWS as f32 - 0.5);
        block("Pier", [4.65, 3.0, z], [0.5, 6.0, 3.0], 0.0)
    })
}

fn air(edit: environment::Edit) -> Act {
    send(Message::Environment(edit))
}

fn haze() -> Vec<Act> {
    use environment::{Amount, Edit, Flag};
    let mut acts = vec![
        air(Edit::Add),
        air(Edit::Flag(Flag::CloudsEnabled, false)),
        air(Edit::Flag(Flag::FogEnabled, true)),
    ];
    acts.extend(
        [
            (Amount::FogDensity, 0.04),
            (Amount::FogHeightFalloff, 0.03),
            (Amount::FogSkyBlend, 0.0),
            (Amount::FogMaxOpacity, 0.8),
            (Amount::FogLight, 2.0),
            (Amount::FogLightDistance, 60.0),
            (Amount::FogLightForward, 0.4),
        ]
        .map(|(amount, value)| air(Edit::Amount(amount, value))),
    );
    // The haze itself is dark: what is seen in the air is the light it catches.
    acts.extend(
        [0.10, 0.11, 0.13]
            .into_iter()
            .enumerate()
            .map(|(axis, value)| air(Edit::Tint(environment::Tint::Fog, axis, value))),
    );
    acts
}

fn camera(name: &str, view: Camera) -> Step {
    step(
        format!("place the {name} camera"),
        vec![
            send(Message::SetCamera(view)),
            prefab("Camera"),
            rename(&format!("Camera · {name}")),
            send(Message::AlignWithView),
        ],
    )
}

pub(super) fn steps() -> Vec<Step> {
    let mut stone = new_material(STONE);
    stone.extend(SHELL.iter().flat_map(|b| build(HALL, b)));
    stone.extend(piers().flat_map(|b| build(HALL, &b)));
    let mut wood = new_material(WOOD);
    wood.extend(roof().iter().flat_map(|b| build(HALL, b)));

    let mut mirrors = new_material(METAL);
    mirrors.extend(polish(1.0, 0.05));
    let ball = block("Metal Ball", [-1.6, 1.7, -3.0], [1.4, 1.4, 1.4], 0.0);
    mirrors.extend(shape("Sphere", HALL, &ball));
    mirrors.extend(new_material(TILES));
    mirrors.extend(polish(0.0, 0.12));
    let tiles = block("Tiles", [0.0, 0.01, 0.0], [9.0, 0.02, LENGTH], 0.0);
    mirrors.extend(build(HALL, &tiles));

    let mut sun = vec![prefab("Directional Light"), rename("Low Sun")];
    sun.extend(rotate([-35.0, 80.0, 0.0]));
    sun.push(field("Light", "Intensity", FieldValue::F32(6.0)));
    sun.push(field(
        "Light",
        "Color",
        FieldValue::Color([1.0, 0.86, 0.68, 1.0]),
    ));

    let mut lamp = vec![prefab("Spot Light"), rename("Lamp")];
    lamp.extend(transform(0, [-2.6, 5.6, -9.0]));
    lamp.extend(rotate([-90.0, 0.0, 0.0]));
    lamp.push(field("Light", "Intensity", FieldValue::F32(12.0)));

    vec![
        step("build the walls and the floor", stone),
        step("build the roof", wood),
        step("lay polished tiles and a metal ball", mirrors),
        step("set a low sun", sun),
        step("hang a lamp in the dark end", lamp),
        step("fill the air with haze", haze()),
        step(
            "turn on Photon and its reflections",
            vec![
                send(Message::Photon(photon::Edit::Add)),
                send(Message::Photon(photon::Edit::Flag(
                    photon::Flag::Reflections,
                    true,
                ))),
            ],
        ),
        step(
            "turn on shadows in the Performance panel",
            vec![send(Message::Performance(performance::Edit::Shadows(true)))],
        ),
        camera(
            "Along the Hall",
            Camera {
                yaw: std::f32::consts::PI,
                pitch: 0.02,
                distance: 10.0,
                focus: [-0.8, 2.4, 0.5],
            },
        ),
        camera(
            "From the Dark End",
            Camera {
                yaw: -0.35,
                pitch: 0.0,
                distance: 8.0,
                focus: [-0.6, 2.8, -4.0],
            },
        ),
        super::save_the_scene(),
    ]
}
