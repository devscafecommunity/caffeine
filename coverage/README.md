# Coverage map

The coverage map lists every part of the project, from the big branches (Caffeine, Doppio, caf-pack) down to specific items, and scores each one from 0 (red) to 100 (green). It is published as a heatmap at [caffeine.devscafe.org/docs/coverage](https://caffeine.devscafe.org/en/docs/coverage/).

It exists so topics do not get lost: CI fails when code, a test or a doc page has no home in the map.

## Layout

```
coverage/
  config.json                 source roots, test files, weights
  line-coverage.json          line coverage snapshot (written by `collect`)
  map/
    caffeine/branch.json      the branch: title, summary, area order
    caffeine/scripting.json   one file per area, with its items
    doppio/…
    cafpack/…
```

## An area file

```json
{
  "id": "scripting",
  "title": {"en": "Scripting", "pt": "Scripting"},
  "summary": {"en": "…", "pt": "…"},
  "items": [
    {
      "id": "lua-runtime",
      "title": {"en": "Lua runtime", "pt": "Runtime Lua"},
      "summary": {"en": "…", "pt": "…"},
      "status": "partial",
      "paths": ["src/caffeine/script/ScriptEngine.*"],
      "tests": ["tests/test_script.cpp", "tests/test_dryad_host.cpp#reload"],
      "docs": ["scripting/README.md"],
      "issues": [{"en": "onDestroy is never called.", "pt": "O onDestroy nunca é chamado."}]
    }
  ]
}
```

| Field | Rule |
|---|---|
| `id` | kebab-case; an area's id is its file name |
| `title`, `summary` | `en` and `pt`, both required |
| `status` | `planned` (no code yet), `started`, `partial` (works, with known gaps), `done` |
| `paths` | glob patterns (`*` inside a folder, `**` across folders) relative to the repository root. Every source file must match exactly one item; when several patterns match, the one with more literal characters wins, and a tie between two items is an error. Only `planned` items may have no paths |
| `tests` | test files, or globs; `file#tag` counts only the Catch2 test cases with that tag. Every test file must be claimed by some item. Inline Rust `#[test]` functions in owned files count automatically |
| `docs` | pages relative to `caffeine-website/content/en/docs` |
| `issues` | open problems, each in `en` and `pt`; each one lowers the score |

## Commands

```bash
python3 scripts/coverage_map.py check     # what CI runs
python3 scripts/coverage_map.py report    # scores in the terminal
python3 scripts/coverage_map.py site      # regenerate the docs pages (EN and PT)
python3 -m unittest discover -s tests/coverage_map   # tests of the tool itself
```

### Line coverage

Line coverage comes from a coverage build. It is a snapshot: refresh it when you want the colours to follow the tests.

```bash
cmake -S . -B build-cov -DCAFFEINE_COVERAGE=ON -DCMAKE_BUILD_TYPE=Debug
cmake --build build-cov --target CaffeineTest
(cd build-cov && ./tests/CaffeineTest "~[stress]")
cargo llvm-cov --manifest-path doppio/Cargo.toml --workspace --lcov --output-path build-cov/rust.lcov   # optional
python3 scripts/coverage_map.py collect --gcov-dir build-cov --lcov build-cov/rust.lcov
python3 scripts/coverage_map.py site
```

The `Coverage` workflow does the same on demand and uploads `line-coverage.json` as an artifact.

## Score

| Part | Weight | Value |
|---|---|---|
| Status | 0.35 | planned 0 · started 0.25 · partial 0.6 · done 1 |
| Tests | 0.25 | test cases ÷ target; target is one test per 300 lines, between 2 and 30 |
| Lines | 0.25 | covered lines ÷ instrumented lines of the owned files; left out (and the rest rescaled) when there is no data |
| Docs | 0.15 | 1 when at least one page documents the item |

Each open issue takes 5 points, at most 20. Areas and branches are the mean of their items weighted by lines of code. Colours: under 25 red, under 50 orange, under 75 yellow, then green.

## Adding something new

1. New code: add its paths to the item it belongs to, or create a new item (or area).
2. New idea that has no code yet: add a `planned` item so it shows up red on the map instead of living only in someone's head.
3. Run `check`, then `site`, and commit the map with the code.
