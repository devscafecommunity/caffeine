//! The scripting API registry (`src/caffeine/script/api/*.json`) as the editor reads it.
//!
//! The engine declares each scripted function there once: its Lua and Dryad names, typed
//! parameters, result and text. The script editor's hover cards and completion are built from
//! these files, so the editor cannot say something else than the engine does.

use serde::Deserialize;
use std::sync::OnceLock;

/// One registry file per namespace, embedded at build time. A test fails when the folder holds a
/// file that is not listed here.
const SOURCES: &[&str] = &[
    include_str!("../../../../../src/caffeine/script/api/animation.json"),
    include_str!("../../../../../src/caffeine/script/api/assets.json"),
    include_str!("../../../../../src/caffeine/script/api/audio.json"),
    include_str!("../../../../../src/caffeine/script/api/component.json"),
    include_str!("../../../../../src/caffeine/script/api/core.json"),
    include_str!("../../../../../src/caffeine/script/api/debug.json"),
    include_str!("../../../../../src/caffeine/script/api/draw2d.json"),
    include_str!("../../../../../src/caffeine/script/api/effects.json"),
    include_str!("../../../../../src/caffeine/script/api/entity.json"),
    include_str!("../../../../../src/caffeine/script/api/events.json"),
    include_str!("../../../../../src/caffeine/script/api/forwardrender.json"),
    include_str!("../../../../../src/caffeine/script/api/gameState.json"),
    include_str!("../../../../../src/caffeine/script/api/hierarchy.json"),
    include_str!("../../../../../src/caffeine/script/api/input.json"),
    include_str!("../../../../../src/caffeine/script/api/map.json"),
    include_str!("../../../../../src/caffeine/script/api/math.json"),
    include_str!("../../../../../src/caffeine/script/api/native.json"),
    include_str!("../../../../../src/caffeine/script/api/navigation.json"),
    include_str!("../../../../../src/caffeine/script/api/particles.json"),
    include_str!("../../../../../src/caffeine/script/api/physics3d.json"),
    include_str!("../../../../../src/caffeine/script/api/pick.json"),
    include_str!("../../../../../src/caffeine/script/api/postprocess.json"),
    include_str!("../../../../../src/caffeine/script/api/procedural.json"),
    include_str!("../../../../../src/caffeine/script/api/random.json"),
    include_str!("../../../../../src/caffeine/script/api/scene.json"),
    include_str!("../../../../../src/caffeine/script/api/session.json"),
    include_str!("../../../../../src/caffeine/script/api/time.json"),
    include_str!("../../../../../src/caffeine/script/api/ui.json"),
    include_str!("../../../../../src/caffeine/script/api/world.json"),
];

/// One parameter: its name and its registry type (`number`, `entity`, `string`…).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Param {
    pub name: String,
    pub kind: String,
}

/// One scripted function, as the registry declares it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Function {
    /// `hierarchy`.
    pub namespace: String,
    /// `caffeine.hierarchy.setParent`, when the function exists in Lua.
    pub lua: Option<String>,
    /// `caffeine_hierarchy_set_parent`, when it exists in Dryad.
    pub dryad: Option<String>,
    /// The call as the reference shows it: `setParent(entity, parent) -> boolean`.
    pub signature: String,
    pub params: Vec<Param>,
    /// What it does, in English.
    pub doc: String,
    /// Bound to both languages by the engine's table of scripted functions, from this declaration.
    pub table: bool,
}

#[derive(Deserialize)]
struct RawNamespace {
    namespace: String,
    #[serde(default)]
    table: bool,
    functions: Vec<RawFunction>,
}

#[derive(Deserialize)]
struct RawFunction {
    lua: Option<String>,
    dryad: Option<String>,
    signature: String,
    #[serde(default)]
    params: Vec<RawParam>,
    en: String,
    table: Option<bool>,
}

#[derive(Deserialize)]
struct RawParam {
    name: String,
    #[serde(rename = "type")]
    kind: String,
}

fn parse(source: &str) -> Vec<Function> {
    let namespace: RawNamespace =
        serde_json::from_str(source).expect("the scripting API registry is valid JSON");
    let in_table = namespace.table;
    let name = namespace.namespace;
    namespace
        .functions
        .into_iter()
        .map(|function| Function {
            namespace: name.clone(),
            lua: function.lua,
            dryad: function.dryad,
            signature: function.signature,
            params: function
                .params
                .into_iter()
                .map(|param| Param {
                    name: param.name,
                    kind: param.kind,
                })
                .collect(),
            doc: function.en,
            table: function.table.unwrap_or(in_table),
        })
        .collect()
}

/// Every function of the registry, namespace by namespace.
pub fn functions() -> &'static [Function] {
    static ALL: OnceLock<Vec<Function>> = OnceLock::new();
    ALL.get_or_init(|| SOURCES.iter().flat_map(|source| parse(source)).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_file_of_the_registry_is_embedded() {
        let folder = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../../src/caffeine/script/api");
        let on_disk = std::fs::read_dir(&folder)
            .expect("the registry folder")
            .filter_map(Result::ok)
            .filter(|file| file.path().extension().is_some_and(|ext| ext == "json"))
            .count();
        assert_eq!(
            on_disk,
            SOURCES.len(),
            "list every file of src/caffeine/script/api in script_api::SOURCES"
        );
        let mut namespaces: Vec<&str> = functions()
            .iter()
            .map(|function| function.namespace.as_str())
            .collect();
        namespaces.dedup();
        assert_eq!(namespaces.len(), SOURCES.len(), "one namespace per file");
    }

    #[test]
    fn a_function_of_the_table_is_in_both_languages_with_typed_parameters() {
        let table: Vec<&Function> = functions().iter().filter(|f| f.table).collect();
        assert!(
            table.len() >= 32,
            "the table holds {} functions",
            table.len()
        );
        const TYPES: [&str; 8] = [
            "number", "integer", "boolean", "string", "entity", "numbers", "strings", "entities",
        ];
        for function in table {
            assert!(
                function.lua.is_some() && function.dryad.is_some(),
                "{} is not in both languages",
                function.signature
            );
            for param in &function.params {
                assert!(
                    TYPES.contains(&param.kind.as_str()),
                    "{}: parameter {} has type {}",
                    function.signature,
                    param.name,
                    param.kind
                );
            }
        }
    }

    #[test]
    fn what_moved_into_the_table_reached_dryad() {
        let dryad: Vec<&str> = functions()
            .iter()
            .filter_map(|function| function.dryad.as_deref())
            .collect();
        for native in [
            "caffeine_entity_is_alive",
            "caffeine_time_seed",
            "caffeine_game_state_push",
        ] {
            assert!(dryad.contains(&native), "{native} is missing");
        }
    }
}
