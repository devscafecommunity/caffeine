//! The example projects of the Project Manager.
//!
//! An example is not a folder of files: it is a list of editor steps (`windows/main/examples.rs`) that Doppio plays with the
//! same messages its buttons send. Building one exercises the tools, and the project it leaves is edited like any other.

use crate::uikit::project::{self, ProjectInfo};
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

/// Written at the root of an example once every step of it worked.
const MARKER: &str = "example.json";

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ExampleInfo {
    pub key: &'static str,
    pub name: &'static str,
    pub description: &'static str,
    /// The systems it puts to work.
    pub systems: &'static str,
    /// Raise it when the steps change: pictures and timings of different versions do not compare.
    pub version: u32,
}

pub const EXAMPLES: &[ExampleInfo] = &[
    ExampleInfo {
    key: "forest",
    name: "Forest",
    description: "The forest benchmark, built in front of you: half a kilometre of hills, a footpath, a clearing, \
                  fourteen species painted on the ground with the vegetation brush, and five cameras.",
    systems: "Terrain Generator · Material Generator · Terrain Paint · Terrain Path · Nature Generator · Terrain Vegetation · Sky · Lights · \
              Performance · Color Grading · Cameras",
    version: 24,
    },
    ExampleInfo {
        key: "lake",
        name: "Lake",
        description: "A mountain basin filled with clear, still water: the bed shows through the shallows and is lost in \
                      the deep, with boulders at the waterline, reeds on the banks and pines above them.",
        systems: "Terrain Generator · Terrain Paint · Water Generator · Nature Generator · Terrain Vegetation · Sky · \
                  Lights · Performance · Cameras",
        version: 1,
    },
    ExampleInfo {
        key: "light_room",
        name: "Light Room",
        description: "Two closed rooms with a glowing panel in the ceiling, one white and one with a red and a green wall: \
                      the place to judge light that bounces.",
        systems: "Material · Area Light · Inspector · Photon · Performance · Cameras",
        version: 2,
    },
    ExampleInfo {
        key: "sun_hall",
        name: "Sun Hall",
        description: "A hall with a low sun through tall windows and a slatted roof, haze in the air and a lamp in the dark \
                      end: the place to judge light rays, fog and reflections.",
        systems: "Material · Inspector · Environment · Photon · Performance · Cameras",
        version: 2,
    },
];

#[derive(Serialize, Deserialize)]
struct Marker {
    example: String,
    version: u32,
}

/// Records that `root` holds a finished build of `example`.
pub fn mark_built(root: &Path, example: &ExampleInfo) -> Result<(), String> {
    let marker = Marker {
        example: example.key.to_owned(),
        version: example.version,
    };
    let text = serde_json::to_string_pretty(&marker).map_err(|error| error.to_string())?;
    std::fs::write(root.join(MARKER), text).map_err(|error| error.to_string())
}

/// The finished build of `example` in `location`, newest version first.
pub fn find_built(location: &Path, example: &ExampleInfo) -> Option<(ProjectInfo, u32)> {
    project::scan_projects(location)
        .into_iter()
        .filter_map(|info| {
            let text = std::fs::read_to_string(info.root.join(MARKER)).ok()?;
            let marker: Marker = serde_json::from_str(&text).ok()?;
            (marker.example == example.key).then_some((info, marker.version))
        })
        .max_by_key(|(_, version)| *version)
}

/// A project name that is free in `location`: `Forest`, `Forest 2`, ... An earlier build is never overwritten.
pub fn free_name(location: &Path, example: &ExampleInfo) -> String {
    let taken = |name: &str| -> bool { PathBuf::from(location).join(name).exists() };
    std::iter::once(example.name.to_owned())
        .chain((2..).map(|n| format!("{} {n}", example.name)))
        .find(|name| !taken(name))
        .expect("there is always a next number")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_finished_build_is_offered_to_open_and_none_is_overwritten() {
        let root = std::env::temp_dir().join(format!("doppio-examples-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let forest = &EXAMPLES[0];
        assert_eq!(free_name(&root, forest), "Forest");
        let info = project::create_project(&root, "Forest", "3D").unwrap();
        assert!(find_built(&root, forest).is_none(), "not finished yet");
        assert_eq!(free_name(&root, forest), "Forest 2");
        mark_built(&info.root, forest).unwrap();
        let (found, version) = find_built(&root, forest).unwrap();
        assert_eq!((found.name.as_str(), version), ("Forest", forest.version));
        std::fs::remove_dir_all(root).ok();
    }
}
