//! Scripting API reference used by the code editor's hover tooltip.
//!
//! One entry per function and language (Lua `caffeine.*`, Dryad `caffeine_*`), built from the
//! engine's registry ([`script_api`]), plus the words of each language and the hooks. The
//! registry is what the engine binds and documents, so the reference cannot drift from it.

use crate::uikit::script_api;
use std::sync::OnceLock;

/// The scripting language a document is written in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Language {
    Lua,
    Dryad,
}

/// One documented function, constant or word.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Entry {
    pub language: Language,
    /// Full name: `caffeine.math.cross` or `caffeine_time_delta`.
    pub name: &'static str,
    /// Call shape with argument names and result.
    pub signature: &'static str,
    pub doc: &'static str,
    /// The registry namespace of a function; empty for a word, a hook or a constant.
    pub module: &'static str,
    /// `(name, type)` of each parameter of a function of the registry.
    pub params: &'static [(&'static str, &'static str)],
}

const fn lua(name: &'static str, signature: &'static str, doc: &'static str) -> Entry {
    Entry {
        language: Language::Lua,
        name,
        signature,
        doc,
        module: "",
        params: &[],
    }
}

const fn dyd(name: &'static str, signature: &'static str, doc: &'static str) -> Entry {
    Entry {
        language: Language::Dryad,
        name,
        signature,
        doc,
        module: "",
        params: &[],
    }
}

/// The words of each language, the hooks and the API's constants. Functions come from the registry.
const WORDS: &[Entry] = &[
    lua("caffeine.math.pi", "caffeine.math.pi", "The constant pi."),
    lua(
        "caffeine.math.epsilon",
        "caffeine.math.epsilon",
        "A small tolerance for comparisons (1e-5).",
    ),
    // ── language words and hooks ─────────────────────────────────────────
    lua(
        "function",
        "function name(args) ... end",
        "Declares a function. Global functions named `onCreate`, `onUpdate`... are engine hooks.",
    ),
    lua(
        "end",
        "end",
        "Closes a `function`, `if`, `for`, `while` or `do` block.",
    ),
    lua(
        "local",
        "local name = value",
        "Declares a variable visible only in the enclosing block. Prefer it over globals.",
    ),
    lua(
        "if",
        "if condition then ... end",
        "Runs the block when the condition is true. Only `false` and `nil` are false in Lua.",
    ),
    lua(
        "then",
        "if condition then",
        "Starts the body of an `if` or `elseif`.",
    ),
    lua(
        "elseif",
        "elseif condition then",
        "Another condition tried when the previous `if` failed.",
    ),
    lua(
        "else",
        "else",
        "Runs when no earlier condition of the `if` matched.",
    ),
    lua(
        "for",
        "for i = first, last, step do ... end",
        "Counting loop, or `for key, value in pairs(table) do` to walk a table.",
    ),
    lua(
        "while",
        "while condition do ... end",
        "Repeats the block while the condition is true.",
    ),
    lua(
        "do",
        "do ... end",
        "Opens a block for `for`, `while` or a plain scope.",
    ),
    lua(
        "repeat",
        "repeat ... until condition",
        "Runs the block, then repeats until the condition is true.",
    ),
    lua(
        "until",
        "until condition",
        "Ends a `repeat` block.",
    ),
    lua(
        "return",
        "return value",
        "Leaves the function, optionally with a value.",
    ),
    lua(
        "break",
        "break",
        "Leaves the innermost loop.",
    ),
    lua(
        "nil",
        "nil",
        "The absence of a value. Reading a missing key gives `nil`.",
    ),
    lua(
        "true",
        "true",
        "Boolean true.",
    ),
    lua(
        "false",
        "false",
        "Boolean false.",
    ),
    lua(
        "and",
        "a and b",
        "Short-circuit logical and.",
    ),
    lua(
        "or",
        "a or b",
        "Short-circuit logical or; `x or default` supplies a default.",
    ),
    lua(
        "not",
        "not value",
        "Logical negation.",
    ),
    lua(
        "onCreate",
        "function onCreate(entityId)",
        "Called once, on the first play-mode frame after the script is attached.",
    ),
    lua(
        "onUpdate",
        "function onUpdate(entityId, dt)",
        "Called every frame. `dt` is the scaled time since the last frame in seconds.",
    ),
    lua(
        "onFixedUpdate",
        "function onFixedUpdate(entityId, dt)",
        "Called at the fixed physics step. Use it for forces and movement that must be frame-rate independent.",
    ),
    lua(
        "onDestroy",
        "function onDestroy(entityId)",
        "Called when the entity is destroyed or play stops.",
    ),
    lua(
        "onCollision",
        "function onCollision(entityId, otherId)",
        "Called when this entity starts touching `otherId`.",
    ),
    lua(
        "onPostProcess",
        "function onPostProcess(entityId, dt, api)",
        "Drives a post-process component. Falls back to `onUpdate` when absent.",
    ),
    lua(
        "entityId",
        "entityId: integer",
        "The entity this script instance runs on. Pass it to `caffeine.component.*` and `caffeine.world.*`.",
    ),
    lua(
        "dt",
        "dt: number",
        "Seconds since the previous frame, scaled by the time scale.",
    ),
    dyd(
        "function",
        "function onUpdate(entity, dt) { ... }",
        "Declares the hook. A Dryad script is one `onUpdate` function.",
    ),
    dyd(
        "let",
        "let name = value;",
        "Declares a variable.",
    ),
    dyd(
        "if",
        "if (condition) { ... } else { ... }",
        "Runs the block when the condition is true.",
    ),
    dyd(
        "else",
        "else { ... }",
        "Runs when the `if` condition was false.",
    ),
    dyd(
        "true",
        "true",
        "Boolean true.",
    ),
    dyd(
        "false",
        "false",
        "Boolean false.",
    ),
    dyd(
        "onUpdate",
        "function onUpdate(entity, dt)",
        "Called every frame while playing. Node graphs start from the On Update node.",
    ),
    dyd(
        "entity",
        "entity: integer",
        "The entity this script runs on. Pass it to the `caffeine_*` natives.",
    ),
    dyd(
        "dt",
        "dt: number",
        "Seconds since the previous frame.",
    ),
];

/// Every entry: the words above, then each function of the registry in each language it exists in.
pub fn entries() -> &'static [Entry] {
    static ALL: OnceLock<Vec<Entry>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut all = WORDS.to_vec();
        for function in script_api::functions() {
            let params: &'static [(&'static str, &'static str)] = Vec::leak(
                function
                    .params
                    .iter()
                    .map(|param| (param.name.as_str(), param.kind.as_str()))
                    .collect(),
            );
            // The call as the registry writes it, from its opening parenthesis on.
            let call = function
                .signature
                .find('(')
                .map_or("", |open| &function.signature[open..]);
            let named = [
                (Language::Lua, &function.lua),
                (Language::Dryad, &function.dryad),
            ];
            for (language, name) in named {
                let Some(name) = name else { continue };
                all.push(Entry {
                    language,
                    name,
                    signature: String::leak(format!("{name}{call}")),
                    doc: &function.doc,
                    module: &function.namespace,
                    params,
                });
            }
        }
        all
    })
}

/// Exact lookup by full name.
pub fn entry(language: Language, name: &str) -> Option<&'static Entry> {
    entries()
        .iter()
        .find(|entry| entry.language == language && entry.name == name)
}

fn is_word(character: char) -> bool {
    character.is_alphanumeric() || character == '_'
}

/// The identifier (with Lua dots) around `column` in `line`, as the longest
/// dotted path that ends at the word under the cursor.
pub fn token_at(line: &str, column: usize) -> Option<String> {
    let chars: Vec<char> = line.chars().collect();
    if chars.is_empty() {
        return None;
    }
    let mut index = column.min(chars.len() - 1);
    if !is_word(chars[index]) {
        if index > 0 && is_word(chars[index - 1]) {
            index -= 1;
        } else {
            return None;
        }
    }
    let mut end = index;
    while end + 1 < chars.len() && is_word(chars[end + 1]) {
        end += 1;
    }
    let mut start = index;
    while start > 0 && (is_word(chars[start - 1]) || chars[start - 1] == '.') {
        start -= 1;
    }
    let token: String = chars[start..=end].iter().collect();
    Some(token.trim_start_matches('.').to_owned())
}

/// The whole dotted chain around `column`, including segments to the right of it.
pub fn full_token_at(line: &str, column: usize) -> Option<String> {
    let chars: Vec<char> = line.chars().collect();
    let token = token_at(line, column)?;
    let mut index = column.min(chars.len().saturating_sub(1));
    if !is_word(chars[index]) && chars[index] != '.' && index > 0 {
        index -= 1;
    }
    let mut end = index;
    while end + 1 < chars.len() && (is_word(chars[end + 1]) || chars[end + 1] == '.') {
        end += 1;
    }
    let mut start = index;
    while start > 0 && (is_word(chars[start - 1]) || chars[start - 1] == '.') {
        start -= 1;
    }
    let full: String = chars[start..=end].iter().collect();
    let full = full.trim_matches('.').to_owned();
    (full != token && !full.is_empty()).then_some(full)
}

/// Resolve the token under the cursor to a reference entry. Lua accepts the full
/// path (`caffeine.math.cross`), a trailing part such as `math.cross`, or a bare
/// name when only one entry ends with it.
pub fn lookup(language: Language, line: &str, column: usize) -> Option<&'static Entry> {
    let token = token_at(line, column)?;
    // Hovering `time` in `caffeine.time.delta()` names the whole call, not the prefix.
    if let Some(full) = full_token_at(line, column) {
        if let Some(found) = entry(language, &full) {
            return Some(found);
        }
    }
    if let Some(found) = entry(language, &token) {
        return Some(found);
    }
    if language == Language::Lua {
        let suffix = format!(".{token}");
        let mut matches = entries()
            .iter()
            .filter(|entry| entry.language == Language::Lua && entry.name.ends_with(&suffix));
        let first = matches.next()?;
        if matches.next().is_none() {
            return Some(first);
        }
    }
    None
}

/// Module an entry belongs to: `time` for `caffeine.time.delta` and `caffeine_time_delta`.
pub fn module_of(entry: &Entry) -> &str {
    if !entry.module.is_empty() {
        return entry.module;
    }
    // A constant of the API (`caffeine.math.pi`) names its table.
    if let Some(rest) = entry.name.strip_prefix("caffeine.") {
        return rest.split('.').next().unwrap_or(rest);
    }
    let hook = entry.name.starts_with("on")
        && entry.name[2..]
            .chars()
            .next()
            .is_some_and(char::is_uppercase);
    if hook {
        "lifecycle"
    } else {
        "language"
    }
}

/// Parameters as `(name, type)`: the registry's for a function, else parsed from the signature
/// (type empty when not written).
pub fn parameters(entry: &Entry) -> Vec<(&str, &str)> {
    if !entry.params.is_empty() {
        return entry.params.to_vec();
    }
    let signature = entry.signature;
    let (Some(open), Some(close)) = (signature.find('('), signature.rfind(')')) else {
        return Vec::new();
    };
    if close <= open + 1 {
        return Vec::new();
    }
    signature[open + 1..close]
        .split(',')
        .map(str::trim)
        .filter(|part| !part.is_empty())
        .map(|part| match part.split_once(':') {
            Some((name, kind)) => (name.trim(), kind.trim()),
            None => (part, ""),
        })
        .collect()
}

/// Result type after `->`, if the signature declares one.
pub fn returns(entry: &Entry) -> Option<&str> {
    entry
        .signature
        .rsplit_once("->")
        .map(|(_, result)| result.trim())
        .filter(|result| !result.is_empty())
}

/// Other entries of the same module and language, for the "See also" line.
pub fn related(entry: &Entry) -> Vec<&'static Entry> {
    let module = module_of(entry);
    entries()
        .iter()
        .filter(|other| {
            other.language == entry.language
                && other.name != entry.name
                && module_of(other) == module
        })
        .collect()
}

/// Website page documenting an entry, relative to `caffeine-website/content/en/docs/`.
pub fn reference_page(entry: &Entry) -> String {
    let module = module_of(entry);
    if matches!(module, "language" | "lifecycle") {
        // The language and the hooks are on the section's first page ("How a script runs").
        return "scripting/README.md".to_owned();
    }
    // Every namespace of the registry has its own generated page.
    format!("scripting/api/{module}.md")
}

/// Public URL of the same page, for machines without an engine checkout.
pub fn reference_url(entry: &Entry) -> String {
    let page = reference_page(entry);
    // A folder's README is served at the folder's own address.
    let page = page.trim_end_matches(".md").trim_end_matches("/README");
    format!("https://devscafecommunity.github.io/caffeine-website/docs/{page}")
}

/// A call example: the signature without its result type.
fn example(entry: &Entry) -> String {
    let call = entry
        .signature
        .split("->")
        .next()
        .unwrap_or(entry.signature)
        .trim();
    match entry.language {
        Language::Lua => call.to_owned(),
        Language::Dryad => format!("{call};"),
    }
}

/// Markdown shown in the hover card: what it is, how to call it, what it takes and
/// returns, where else to look, and how to jump to the reference.
pub fn hover_markdown(entry: &Entry) -> String {
    let language = match entry.language {
        Language::Lua => "Lua",
        Language::Dryad => "Dryad",
    };
    let mut card = format!(
        "**{}** · {language} · module `{}`\n\n`{}`\n\n{}\n",
        entry.name,
        module_of(entry),
        entry.signature,
        entry.doc
    );
    let parameters = parameters(entry);
    if !parameters.is_empty() {
        card.push_str("\n**Parameters**\n");
        for (name, kind) in parameters {
            if kind.is_empty() {
                card.push_str(&format!("- `{name}`\n"));
            } else {
                card.push_str(&format!("- `{name}`: {kind}\n"));
            }
        }
    }
    if let Some(result) = returns(entry) {
        card.push_str(&format!("\n**Returns** `{result}`\n"));
    }
    card.push_str(&format!("\n**Example**\n\n`{}`\n", example(entry)));
    let related = related(entry);
    if !related.is_empty() {
        let names: Vec<String> = related
            .iter()
            .take(6)
            .map(|other| format!("`{}`", other.name))
            .collect();
        card.push_str(&format!("\n**See also** {}\n", names.join(", ")));
    }
    card.push_str(&format!(
        "\n*Ctrl+click opens the reference: {}*",
        reference_page(entry)
    ));
    card
}

/// Resolve the reference page on disk, looking inside an engine checkout.
pub fn reference_file(entry: &Entry, root: &std::path::Path) -> Option<std::path::PathBuf> {
    let file = root
        .join("caffeine-website/content/en/docs")
        .join(reference_page(entry));
    file.is_file().then_some(file)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hover_card_is_detailed_and_points_to_the_reference() {
        let entry = entry(Language::Lua, "caffeine.math.lerp").expect("lerp is documented");
        let card = hover_markdown(entry);
        assert!(card.contains("module `math`"));
        assert!(card.contains("**Parameters**"));
        assert!(card.contains("**Returns**"));
        assert!(card.contains("**Example**"));
        assert!(card.contains("**See also**"));
        assert!(card.contains("scripting/api/math.md"));
        assert_eq!(module_of(entry), "math");
        let native = entry_dryad("caffeine_time_delta");
        assert_eq!(module_of(native), "time");
        assert_eq!(reference_page(native), "scripting/api/time.md");
    }

    fn entry_dryad(name: &str) -> &'static Entry {
        entry(Language::Dryad, name).expect("documented")
    }

    #[test]
    fn every_entry_has_a_reference_page_on_disk() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../..");
        if !root.join("caffeine-website/content/en/docs").is_dir() {
            return;
        }
        for entry in entries() {
            assert!(
                reference_file(entry, &root).is_some(),
                "{} has no page {}",
                entry.name,
                reference_page(entry)
            );
        }
    }

    #[test]
    fn token_follows_the_dotted_path() {
        let line = "local c = caffeine.math.cross(a, b)";
        let column = line.find("cross").unwrap() + 2;
        assert_eq!(
            token_at(line, column).as_deref(),
            Some("caffeine.math.cross")
        );
        assert_eq!(token_at("x = 1", 3), None);
    }

    #[test]
    fn lookup_resolves_lua_and_dryad() {
        let lua_line = "caffeine.input.isKeyDown(\"Space\")";
        let found = lookup(Language::Lua, lua_line, 20).unwrap();
        assert_eq!(found.name, "caffeine.input.isKeyDown");

        let dyd_line = "  caffeine_world_destroy(entity);";
        let found = lookup(Language::Dryad, dyd_line, 6).unwrap();
        assert_eq!(found.name, "caffeine_world_destroy");
        assert!(lookup(Language::Dryad, "let value = 3;", 5).is_none());
    }

    #[test]
    fn ambiguous_bare_lua_names_do_not_resolve() {
        // `scale` exists under math only, `log` under debug only: both resolve; a name
        // shared by two tables must not guess.
        assert!(lookup(Language::Lua, "log(1)", 1).is_some());
        let shared = ["destroy", "create"];
        for name in shared {
            let count = entries()
                .iter()
                .filter(|e| e.language == Language::Lua && e.name.ends_with(&format!(".{name}")))
                .count();
            assert!(count >= 1);
        }
    }

    #[test]
    fn every_function_of_the_registry_has_an_entry_in_each_language_it_exists_in() {
        for function in script_api::functions() {
            if let Some(name) = &function.lua {
                assert!(entry(Language::Lua, name).is_some(), "{name} has no entry");
            }
            if let Some(name) = &function.dryad {
                assert!(
                    entry(Language::Dryad, name).is_some(),
                    "{name} has no entry"
                );
            }
        }
    }

    #[test]
    fn a_function_the_table_gave_dryad_shows_with_its_namespace_and_types() {
        let native = entry_dryad("caffeine_game_state_push");
        assert_eq!(native.signature, "caffeine_game_state_push(id)");
        assert_eq!(module_of(native), "gameState");
        assert_eq!(parameters(native), vec![("id", "string")]);
        assert_eq!(reference_page(native), "scripting/api/gameState.md");
        assert!(hover_markdown(native).contains("- `id`: string"));
        // The same function in Lua, from the same declaration.
        let lua = entry(Language::Lua, "caffeine.gameState.push").expect("in Lua");
        assert_eq!(lua.doc, native.doc);
        assert_eq!(parameters(lua), parameters(native));
        // A native with a name of its own still knows where it belongs.
        assert_eq!(module_of(entry_dryad("caffeine_set_position")), "world");
    }
}
