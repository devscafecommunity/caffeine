#!/usr/bin/env python3
"""Write the table of scripted functions from src/caffeine/script/api/*.json.

    python3 scripts/gen-script-api.py            # write the two generated files
    python3 scripts/gen-script-api.py --check    # fail when they are stale or the registry is wrong

The registry declares each function once: its names, typed parameters, result and the text of the
reference. A function belongs to the table when its namespace says `"table": true` (a function may
say otherwise with its own `"table"`). For those, this script writes

    src/caffeine/script/ScriptApiGenerated.hpp          the declarations to implement, one per function
    src/caffeine/script/ScriptApiGenerated.entries.inc  the rows Lua, Dryad and the node editor read

so a function of the table exists in both languages with the same arguments, or the build fails.
Functions outside the table still have hand-written bindings; they move in namespace by namespace.
"""
import json
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
API = ROOT / "src/caffeine/script/api"
HEADER = ROOT / "src/caffeine/script/ScriptApiGenerated.hpp"
ENTRIES = ROOT / "src/caffeine/script/ScriptApiGenerated.entries.inc"
MAX_PARAMS = 12  # Api::kMaxParams

# Registry type -> (Api::Type, C++ parameter, C++ result, how a Value is read, how one is made).
TYPES = {
    "number": ("Number", "f64", "f64", "asNumber", "fromNumber"),
    "integer": ("Integer", "i64", "i64", "asInteger", "fromInteger"),
    "boolean": ("Boolean", "bool", "bool", "asBoolean", "fromBoolean"),
    "string": ("Text", "const std::string&", "std::string", "asText", "fromText"),
    "entity": ("Entity", "u32", "u32", "asEntity", "fromEntity"),
    "numbers": ("Numbers", "const std::vector<f64>&", "std::vector<f64>", "asNumbers", "fromNumbers"),
    "strings": ("Texts", "const std::vector<std::string>&", "std::vector<std::string>", "asTexts", "fromTexts"),
    "entities": ("Entities", "const std::vector<u32>&", "std::vector<u32>", "asEntities", "fromEntities"),
}

# Dryad natives that scripts already call by a name the rule would not give. New functions follow the
# rule (`caffeine_<namespace>_<name>`, both in snake case); nothing is added here.
LEGACY_DRYAD = {
    "caffeine.time.time": "caffeine_time_total",
    "caffeine.time.timeScale": "caffeine_time_scale",
    "caffeine.time.setTimeScale": "caffeine_time_set_scale",
}

CPP_WORDS = {"default", "class", "new", "delete", "this", "template", "namespace", "operator", "int", "float",
             "double", "bool", "char", "void", "long", "short", "signed", "unsigned", "auto", "register", "union",
             "struct", "enum", "switch", "case", "break", "continue", "return", "if", "else", "for", "while", "do"}


def snake(name):
    return re.sub(r"([A-Z])", lambda m: "_" + m.group(1).lower(), name)


def cpp_name(name):
    return name + "_" if name in CPP_WORDS else name


def in_table(namespace, function):
    return bool(function.get("table", namespace.get("table", False)))


def acts(function):
    """Whether the function changes something. One with no result can do nothing else."""
    return bool(function.get("acts", function.get("returns") is None))


def load():
    """Returns (rows, errors, counts). A row is (namespace, function) for a function of the table."""
    rows, errors = [], []
    counts = dict(table=0, lua_only=0, dryad_only=0, both=0)
    for path in sorted(API.glob("*.json")):
        namespace = json.loads(path.read_text(encoding="utf-8"))
        ns = namespace["namespace"]
        for function in namespace["functions"]:
            name = function["name"]
            where = f"{path.name}: {name}"
            if not in_table(namespace, function):
                kind = "both" if function.get("lua") and function.get("dryad") else \
                    "lua_only" if function.get("lua") else "dryad_only"
                counts[kind] += 1
                continue
            counts["table"] += 1
            lua = f"caffeine.{ns}.{name}"
            dryad = LEGACY_DRYAD.get(lua, f"caffeine_{snake(ns)}_{snake(name)}")
            if function.get("lua") != lua:
                errors.append(f"{where}: lua must be {lua}")
            if function.get("dryad") != dryad:
                errors.append(f"{where}: dryad must be {dryad}")
            params = function.get("params") or []
            if len(params) > MAX_PARAMS:
                errors.append(f"{where}: more than {MAX_PARAMS} parameters")
            for param in params:
                if param.get("type") not in TYPES:
                    errors.append(f"{where}: parameter {param.get('name')} has type {param.get('type')!r}; "
                                  f"the table takes {', '.join(TYPES)}")
                if not re.fullmatch(r"[A-Za-z_][A-Za-z0-9_]*", param.get("name", "")):
                    errors.append(f"{where}: parameter name {param.get('name')!r} is not an identifier")
            result = function.get("returns")
            if result is not None and result.get("type") not in TYPES:
                errors.append(f"{where}: result has type {result.get('type')!r}; the table gives {', '.join(TYPES)}")
            if result is None and function.get("acts") is False:
                errors.append(f"{where}: a function with no result has to act")
            signature = f"{name}({', '.join(p.get('name', '?') for p in params)})"
            if result is not None:
                signature += f" -> {result.get('type')}"
            if function.get("signature") != signature:
                errors.append(f"{where}: signature must be {signature!r}")
            rows.append((namespace, function))
    return rows, errors, counts


GENERATED = "// GENERATED by scripts/gen-script-api.py from src/caffeine/script/api/*.json. Do not edit by hand.\n"


def render_header(rows):
    out = [GENERATED, "#pragma once\n\n", '#include "script/ScriptApi.hpp"\n\n',
           "// One function to implement for each function of the table: `<namespace>_<name>`.\n"
           "namespace Caffeine::Script::Api::Impl {\n"]
    current = None
    for namespace, function in rows:
        ns = namespace["namespace"]
        if ns != current:
            out.append(f"\n// {ns}\n")
            current = ns
        result = function.get("returns")
        returns = TYPES[result["type"]][2] if result else "void"
        params = "".join(f", {TYPES[p['type']][1]} {cpp_name(p['name'])}" for p in function.get("params") or [])
        out.append(f"{returns} {ns}_{function['name']}(Host& host{params});\n")
    out.append("\n}  // namespace Caffeine::Script::Api::Impl\n")
    return "".join(out)


def render_entries(rows):
    out = [GENERATED, "// One row per function: namespace, name, Lua name, Dryad native, result, acts, parameters, call.\n"]
    for namespace, function in rows:
        ns, name = namespace["namespace"], function["name"]
        params = function.get("params") or []
        result = function.get("returns")
        call = f"Impl::{ns}_{name}(host" + "".join(
            f", args.at({i}).{TYPES[p['type']][3]}()" for i, p in enumerate(params)) + ")"
        body = f"return Value::{TYPES[result['type']][4]}({call});" if result else f"{call}; return Value();"
        args = "const Args& args" if params else "const Args&"
        listed = ", ".join(f'{{"{p["name"]}", Type::{TYPES[p["type"]][0]}}}' for p in params)
        out.append(
            f'{{"{ns}", "{name}", "{function["lua"]}", "{function["dryad"]}", '
            f'Type::{TYPES[result["type"]][0] if result else "None"}, {"true" if acts(function) else "false"},\n'
            f" {{{listed}}},\n"
            f" [](Host& host, {args}) -> Value {{ {body} }}}},\n")
    return "".join(out)


def main():
    rows, errors, counts = load()
    if errors:
        print("\n".join(errors), file=sys.stderr)
        return 1
    wanted = {HEADER: render_header(rows), ENTRIES: render_entries(rows)}
    outside = counts["lua_only"] + counts["dryad_only"] + counts["both"]
    summary = (f"table: {counts['table']} functions; outside it: {outside} "
               f"(Lua only {counts['lua_only']}, Dryad only {counts['dryad_only']}, in both by hand {counts['both']})")
    if "--check" in sys.argv:
        stale = [p for p, text in wanted.items() if not p.exists() or p.read_text(encoding="utf-8") != text]
        for path in stale:
            print(f"{path.relative_to(ROOT)} is out of date: run python3 scripts/gen-script-api.py", file=sys.stderr)
        if not stale:
            print(f"ok: {summary}")
        return 1 if stale else 0
    for path, text in wanted.items():
        path.write_text(text, encoding="utf-8")
        print(f"wrote {path.relative_to(ROOT)}")
    print(summary)
    return 0


sys.exit(main())
