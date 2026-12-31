#!/usr/bin/env python3
"""Coverage map: every part of the project, scored and checked.

The map lives in coverage/map/<branch>/: branch.json plus one JSON file per area. A branch
(Caffeine, Doppio, caf-pack) has areas (scripting, physics, Photon GI…) and each area has items: the specific things a person
works on. Each item owns source files through glob patterns, names the tests and the doc pages
that cover it, and declares how finished it is.

    python3 scripts/coverage_map.py check            # fail when the map and the repository disagree
    python3 scripts/coverage_map.py report           # scores in the terminal
    python3 scripts/coverage_map.py site             # write the heatmap pages in caffeine-website
    python3 scripts/coverage_map.py collect --gcov-dir build-cov [--lcov rust.lcov]
                                                     # refresh coverage/line-coverage.json

`check` is what keeps topics from getting lost: every tracked source file must belong to exactly
one item, every test file must be claimed by an item, and every path, test and doc page the map
names must exist. A new module without a home in the map fails CI.

Score of an item (0–100), with the weights from coverage/config.json:
  status   planned 0 · started 0.25 · partial 0.6 · done 1
  tests    test cases found / target, target = clamp(lines / lines_per_test, min, max)
  lines    line coverage of the owned files (coverage/line-coverage.json); left out and the other
           weights rescaled when there is no data for the item
  docs     1 when at least one doc page exists, else 0
minus issue_penalty per open issue (capped at issue_penalty_cap). Areas and branches are the
line-weighted mean of their items.
"""
from __future__ import annotations

import argparse
import gzip
import html
import json
import math
import os
import re
import subprocess
import sys
from dataclasses import dataclass, field
from datetime import date
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
COVERAGE_DIR = ROOT / "coverage"
STATUSES = ("planned", "started", "partial", "done")
LANGS = ("en", "pt")


# --------------------------------------------------------------------------------------------
# Patterns
# --------------------------------------------------------------------------------------------

def glob_to_regex(pattern: str) -> re.Pattern[str]:
    """`**` matches any number of directories, `*` and `?` stay inside one path segment."""
    out = []
    i = 0
    while i < len(pattern):
        c = pattern[i]
        if pattern.startswith("**/", i):
            out.append("(?:.*/)?")
            i += 3
        elif pattern.startswith("**", i):
            out.append(".*")
            i += 2
        elif c == "*":
            out.append("[^/]*")
            i += 1
        elif c == "?":
            out.append("[^/]")
            i += 1
        else:
            out.append(re.escape(c))
            i += 1
    return re.compile("^" + "".join(out) + "$")


def specificity(pattern: str) -> int:
    """How precise a pattern is: its literal characters. The most precise owner wins."""
    return len(re.sub(r"\*\*?|\?", "", pattern))


# --------------------------------------------------------------------------------------------
# Model
# --------------------------------------------------------------------------------------------

@dataclass
class Item:
    branch: str
    area: str
    id: str
    title: dict
    summary: dict
    status: str
    paths: list[str] = field(default_factory=list)
    tests: list[str] = field(default_factory=list)
    docs: list[str] = field(default_factory=list)
    issues: list[dict] = field(default_factory=list)
    files: list[str] = field(default_factory=list)
    lines: int = 0
    test_cases: int = 0
    line_found: int = 0
    line_hit: int = 0
    docs_found: int = 0
    score: float = 0.0
    parts: dict = field(default_factory=dict)

    @property
    def key(self) -> str:
        return f"{self.branch}/{self.area}/{self.id}"


@dataclass
class Area:
    branch: str
    id: str
    title: dict
    summary: dict
    items: list[Item]
    score: float = 0.0
    lines: int = 0


@dataclass
class Branch:
    id: str
    title: dict
    summary: dict
    areas: list[Area]
    score: float = 0.0
    lines: int = 0


def _text(obj: dict, where: str, key: str, errors: list[str]) -> dict:
    value = obj.get(key)
    if not isinstance(value, dict) or not all(isinstance(value.get(l), str) and value[l].strip() for l in LANGS):
        errors.append(f"{where}: '{key}' needs non-empty en and pt")
        return {l: "" for l in LANGS}
    return value


def load_config(root: Path = ROOT) -> dict:
    return json.loads((root / "coverage/config.json").read_text(encoding="utf-8"))


def load_map(root: Path = ROOT) -> tuple[list[Branch], list[str]]:
    """coverage/map/<branch>/branch.json describes a branch; every other JSON file in that folder is
    one area, named after its id."""
    errors: list[str] = []
    config = load_config(root)
    branches: list[Branch] = []
    order = config.get("branch_order", [])
    dirs = sorted((d for d in (root / "coverage/map").iterdir() if d.is_dir()),
                  key=lambda d: (order.index(d.name) if d.name in order else 99, d.name))
    for d in dirs:
        bfile = d / "branch.json"
        if not bfile.is_file():
            errors.append(f"coverage/map/{d.name}: missing branch.json")
            continue
        try:
            data = json.loads(bfile.read_text(encoding="utf-8"))
        except json.JSONDecodeError as e:
            errors.append(f"coverage/map/{d.name}/branch.json: invalid JSON: {e}")
            continue
        bid = data.get("id", "")
        if bid != d.name:
            errors.append(f"coverage/map/{d.name}/branch.json: id '{bid}' must match the folder name")
        area_order = data.get("area_order", [])
        area_files = sorted((f for f in d.glob("*.json") if f.name != "branch.json"),
                            key=lambda f: (area_order.index(f.stem) if f.stem in area_order else 999, f.stem))
        for listed in area_order:
            if not (d / f"{listed}.json").is_file():
                errors.append(f"{bid}: area_order names '{listed}' but {listed}.json does not exist")
        areas: list[Area] = []
        for f in area_files:
            try:
                a = json.loads(f.read_text(encoding="utf-8"))
            except json.JSONDecodeError as e:
                errors.append(f"coverage/map/{bid}/{f.name}: invalid JSON: {e}")
                continue
            aid = a.get("id", "")
            where = f"{bid}/{aid}"
            if aid != f.stem:
                errors.append(f"coverage/map/{bid}/{f.name}: id '{aid}' must match the file name")
            if not re.fullmatch(r"[a-z0-9][a-z0-9-]*", aid or ""):
                errors.append(f"{where}: area id must be kebab-case")
            items: list[Item] = []
            seen_items: set[str] = set()
            for it in a.get("items", []):
                iid = it.get("id", "")
                iw = f"{where}/{iid}"
                if not re.fullmatch(r"[a-z0-9][a-z0-9-]*", iid or ""):
                    errors.append(f"{iw}: item id must be kebab-case")
                if iid in seen_items:
                    errors.append(f"{iw}: duplicate item")
                seen_items.add(iid)
                status = it.get("status")
                if status not in STATUSES:
                    errors.append(f"{iw}: status must be one of {', '.join(STATUSES)}")
                    status = "planned"
                issues = it.get("issues", [])
                for n, issue in enumerate(issues):
                    _text({"issue": issue}, f"{iw} issue {n + 1}", "issue", errors)
                unknown = set(it) - {"id", "title", "summary", "status", "paths", "tests", "docs", "issues"}
                if unknown:
                    errors.append(f"{iw}: unknown keys {sorted(unknown)}")
                item = Item(
                    branch=bid, area=aid, id=iid,
                    title=_text(it, iw, "title", errors), summary=_text(it, iw, "summary", errors),
                    status=status, paths=list(it.get("paths", [])), tests=list(it.get("tests", [])),
                    docs=list(it.get("docs", [])), issues=issues,
                )
                if status != "planned" and not item.paths:
                    errors.append(f"{iw}: only a 'planned' item may own no source files")
                items.append(item)
            if not items:
                errors.append(f"{where}: an area needs at least one item")
            areas.append(Area(bid, aid, _text(a, where, "title", errors), _text(a, where, "summary", errors), items))
        if not areas:
            errors.append(f"{bid}: a branch needs at least one area")
        branches.append(Branch(bid, _text(data, bid, "title", errors), _text(data, bid, "summary", errors), areas))
    return branches, errors


def items_of(branches: list[Branch]) -> list[Item]:
    return [i for b in branches for a in b.areas for i in a.items]


# --------------------------------------------------------------------------------------------
# Repository facts
# --------------------------------------------------------------------------------------------

def tracked_files(root: Path = ROOT) -> list[str]:
    out = subprocess.run(["git", "ls-files", "--recurse-submodules"], cwd=root, capture_output=True, text=True, check=True)
    return [line for line in out.stdout.splitlines() if (root / line).is_file()]


def source_files(config: dict, files: list[str]) -> list[str]:
    roots = config["source_roots"]
    exclude = [glob_to_regex(p) for p in config.get("exclude", [])]
    out = []
    for f in files:
        if any(rx.match(f) for rx in exclude):
            continue
        for r in roots:
            if f.startswith(r["path"].rstrip("/") + "/") and Path(f).suffix in r["ext"]:
                out.append(f)
                break
    return sorted(out)


def test_files(config: dict, files: list[str]) -> list[str]:
    rxs = [glob_to_regex(p) for p in config["test_files"]]
    return sorted(f for f in files if any(rx.match(f) for rx in rxs))


def count_lines(path: Path) -> int:
    try:
        return sum(1 for line in path.read_text(encoding="utf-8", errors="replace").splitlines() if line.strip())
    except OSError:
        return 0


CPP_TEST = re.compile(r'^\s*(?:TEST_CASE|TEST_CASE_METHOD|SCENARIO)\s*\((?:[^,"]*,\s*)?"[^"]*"\s*(?:,\s*"([^"]*)")?', re.M)
RUST_TEST = re.compile(r"#\[(?:tokio::)?test\b")
PY_TEST = re.compile(r"^\s*def test_\w+\s*\(", re.M)


def count_tests(path: Path, tag: str | None = None) -> int:
    try:
        text = path.read_text(encoding="utf-8", errors="replace")
    except OSError:
        return 0
    if path.suffix == ".rs":
        return len(RUST_TEST.findall(text))
    if path.suffix == ".py":
        return len(PY_TEST.findall(text))
    tags = CPP_TEST.findall(text)
    if tag is None:
        return len(tags)
    return sum(1 for t in tags if f"[{tag}]" in (t or ""))


def assign_owners(items: list[Item], sources: list[str]) -> tuple[dict[str, Item], list[str]]:
    """Every source file goes to the item with the most specific matching pattern."""
    compiled = [(item, p, glob_to_regex(p), specificity(p)) for item in items for p in item.paths]
    owners: dict[str, Item] = {}
    errors: list[str] = []
    used: set[tuple[str, str]] = set()
    for f in sources:
        best: list[tuple[Item, str, int]] = []
        for item, p, rx, spec in compiled:
            if rx.match(f):
                if not best or spec > best[0][2]:
                    best = [(item, p, spec)]
                elif spec == best[0][2]:
                    best.append((item, p, spec))
        if not best:
            errors.append(f"unmapped source file: {f} (add it to an item's paths in coverage/map)")
            continue
        owners_found = {b[0].key for b in best}
        if len(owners_found) > 1:
            errors.append(f"ambiguous owner for {f}: {', '.join(sorted(owners_found))} (make one pattern more specific)")
            continue
        owners[f] = best[0][0]
        used.add((best[0][0].key, best[0][1]))
    for item, p, _, _ in compiled:
        if (item.key, p) not in used:
            errors.append(f"{item.key}: pattern '{p}' owns no source file")
    return owners, errors


def load_line_coverage(root: Path = ROOT) -> dict:
    path = root / "coverage/line-coverage.json"
    if not path.is_file():
        return {"files": {}}
    return json.loads(path.read_text(encoding="utf-8"))


# --------------------------------------------------------------------------------------------
# Scoring
# --------------------------------------------------------------------------------------------

def item_score(item: Item, config: dict) -> tuple[float, dict]:
    w = config["weights"]
    s = config["scoring"]
    parts: dict[str, float | None] = {}
    parts["status"] = {"planned": 0.0, "started": 0.25, "partial": 0.6, "done": 1.0}[item.status]
    target = min(s["tests_max"], max(s["tests_min"], math.ceil(item.lines / s["lines_per_test"]))) if item.lines else s["tests_min"]
    parts["tests"] = min(1.0, item.test_cases / target)
    parts["lines"] = (item.line_hit / item.line_found) if item.line_found else None
    parts["docs"] = 1.0 if item.docs_found else 0.0
    total_w = sum(w[k] for k, v in parts.items() if v is not None)
    raw = sum(w[k] * v for k, v in parts.items() if v is not None) / total_w if total_w else 0.0
    penalty = min(s["issue_penalty_cap"], s["issue_penalty"] * len(item.issues)) / 100.0
    return max(0.0, raw - penalty) * 100.0, parts


def weighted(scores: list[tuple[float, int]], minimum: int) -> float:
    total = sum(max(minimum, n) for _, n in scores)
    return sum(v * max(minimum, n) for v, n in scores) / total if total else 0.0


def evaluate(root: Path = ROOT, files: list[str] | None = None) -> tuple[list[Branch], list[str], list[str]]:
    """Load the map, check it against the repository and score it. Returns (branches, errors, notes)."""
    config = load_config(root)
    branches, errors = load_map(root)
    notes: list[str] = []
    files = tracked_files(root) if files is None else files
    fileset = set(files)
    items = items_of(branches)
    sources = source_files(config, files)
    # A test file that sits under a source root (Rust crates/*/tests) is a test, not owned code.
    test_set = set(test_files(config, files))
    sources = [f for f in sources if f not in test_set]
    owners, own_errors = assign_owners(items, sources)
    # A submodule that is not checked out has no files: its patterns are not errors, just unverified.
    absent = [r["path"].rstrip("/") + "/" for r in config["source_roots"] if not any(f.startswith(r["path"].rstrip("/") + "/") for f in sources)]
    for e in own_errors:
        m = re.search(r"pattern '([^']+)' owns no source file", e)
        if m and any(m.group(1).startswith(a) for a in absent):
            continue
        errors.append(e)
    for a in absent:
        notes.append(f"{a} has no files here (submodule not checked out?): its items were not verified")
    for f, item in owners.items():
        item.files.append(f)
    coverage = load_line_coverage(root)
    cov_files = coverage.get("files", {})
    # A compiled file (.cpp, .rs) in a root the coverage run instrumented but with no data was never
    # built into the tests: it counts as 0% instead of disappearing. Headers without data are skipped.
    measured_roots = [r["path"].rstrip("/") + "/" for r in config["source_roots"]
                      if any(f.startswith(r["path"].rstrip("/") + "/") for f in cov_files)]
    for item in items:
        item.lines = sum(count_lines(root / f) for f in item.files)
        for f in item.files:
            if f in cov_files:
                found, hit = cov_files[f]
                item.line_found += found
                item.line_hit += hit
            elif f.endswith((".cpp", ".rs")) and any(f.startswith(m) for m in measured_roots):
                item.line_found += count_lines(root / f)
        # Inline Rust tests count for the item that owns the file.
        item.test_cases = sum(count_tests(root / f) for f in item.files if f.endswith(".rs"))
    # Tests named by the map.
    claimed: set[str] = set()
    all_tests = test_files(config, files)
    for item in items:
        for entry in item.tests:
            path, _, tag = entry.partition("#")
            rx = glob_to_regex(path)
            matched = [f for f in all_tests if rx.match(f)] if any(c in path for c in "*?") else ([path] if path in fileset else [])
            if not matched:
                errors.append(f"{item.key}: test '{entry}' matches no test file")
                continue
            n = 0
            for f in matched:
                claimed.add(f)
                n += count_tests(root / f, tag or None)
            if tag and n == 0:
                errors.append(f"{item.key}: test '{entry}' has no test case tagged [{tag}]")
            item.test_cases += n
    for f in all_tests:
        if f not in claimed:
            errors.append(f"unclaimed test file: {f} (name it in an item's tests)")
    # Docs.
    docs_root = root / config["docs_root"]
    docs_present = docs_root.is_dir()
    if not docs_present:
        notes.append(f"{config['docs_root']} is not checked out: doc pages were not verified")
    for item in items:
        for d in item.docs:
            if not docs_present:
                item.docs_found += 1
            elif (docs_root / d).is_file():
                item.docs_found += 1
            else:
                errors.append(f"{item.key}: doc page '{d}' does not exist in {config['docs_root']}")
    # Scores.
    minimum = config["scoring"]["planned_min_lines"]
    for item in items:
        item.score, item.parts = item_score(item, config)
    for b in branches:
        for a in b.areas:
            a.lines = sum(i.lines for i in a.items)
            a.score = weighted([(i.score, i.lines) for i in a.items], minimum)
        b.lines = sum(a.lines for a in b.areas)
        b.score = weighted([(a.score, a.lines) for a in b.areas], minimum)
    if not cov_files:
        notes.append("coverage/line-coverage.json has no data: line coverage was left out of every score")
    return branches, errors, notes


# --------------------------------------------------------------------------------------------
# Line coverage collection
# --------------------------------------------------------------------------------------------

def parse_lcov(text: str, root: Path = ROOT) -> dict[str, dict[int, int]]:
    out: dict[str, dict[int, int]] = {}
    current: dict[int, int] | None = None
    for line in text.splitlines():
        if line.startswith("SF:"):
            p = Path(line[3:].strip())
            try:
                rel = p.resolve().relative_to(root).as_posix() if p.is_absolute() else p.as_posix()
            except ValueError:
                rel = None
            current = out.setdefault(rel, {}) if rel else None
        elif line.startswith("DA:") and current is not None:
            num, count = line[3:].split(",")[:2]
            current[int(num)] = max(current.get(int(num), 0), int(count))
        elif line == "end_of_record":
            current = None
    return out


def parse_gcov_json(doc: dict, root: Path = ROOT) -> dict[str, dict[int, int]]:
    out: dict[str, dict[int, int]] = {}
    cwd = Path(doc.get("current_working_directory", str(root)))
    for f in doc.get("files", []):
        p = Path(f["file"])
        p = p if p.is_absolute() else (cwd / p)
        try:
            rel = p.resolve().relative_to(root).as_posix()
        except ValueError:
            continue
        lines = out.setdefault(rel, {})
        for ln in f.get("lines", []):
            n = ln["line_number"]
            lines[n] = max(lines.get(n, 0), max(0, int(ln.get("count", 0))))
    return out


def merge_hits(into: dict[str, dict[int, int]], more: dict[str, dict[int, int]]) -> None:
    for f, lines in more.items():
        target = into.setdefault(f, {})
        for n, c in lines.items():
            target[n] = max(target.get(n, 0), c)


def collect(gcov_dir: Path | None, lcov_files: list[Path], root: Path = ROOT) -> dict:
    hits: dict[str, dict[int, int]] = {}
    if gcov_dir:
        gcdas = sorted(gcov_dir.resolve().rglob("*.gcda"))
        for gcda in gcdas:
            res = subprocess.run([os.environ.get("GCOV", "gcov"), "--json-format", "--stdout", "--object-directory", str(gcda.parent), str(gcda)],
                                 cwd=gcda.parent, capture_output=True, text=True)
            for line in res.stdout.splitlines():
                line = line.strip()
                if line.startswith("{"):
                    merge_hits(hits, parse_gcov_json(json.loads(line), root))
    for lf in lcov_files:
        merge_hits(hits, parse_lcov(lf.read_text(encoding="utf-8"), root))
    commit = subprocess.run(["git", "rev-parse", "--short", "HEAD"], cwd=root, capture_output=True, text=True).stdout.strip()
    keep = set(source_files(load_config(root), list(hits)))
    files = {f: [len(lines), sum(1 for c in lines.values() if c > 0)] for f, lines in sorted(hits.items()) if lines and f in keep}
    return {"generated": date.today().isoformat(), "commit": commit, "files": files}


# --------------------------------------------------------------------------------------------
# Output
# --------------------------------------------------------------------------------------------

def color(score: float) -> str:
    """Red (0) → orange → yellow → green (100), as an HSL hue."""
    hue = max(0.0, min(120.0, score * 1.2))
    return f"hsl({hue:.0f} 70% 42%)"


def band(score: float) -> str:
    return "red" if score < 25 else "orange" if score < 50 else "yellow" if score < 75 else "green"


def report(branches: list[Branch]) -> str:
    out = []
    for b in branches:
        out.append(f"{b.title['en']:<40} {b.score:5.1f}  ({b.lines} lines)")
        for a in b.areas:
            out.append(f"  {a.title['en']:<38} {a.score:5.1f}")
            for i in a.items:
                lines = "—" if i.parts.get("lines") is None else f"{i.parts['lines'] * 100:.0f}%"
                out.append(f"    {i.title['en']:<36} {i.score:5.1f}  {i.status:<8} tests {i.test_cases:<4} lines {lines:<5} docs {i.docs_found}"
                           + (f"  issues {len(i.issues)}" if i.issues else ""))
    return "\n".join(out)


T = {
    "en": dict(title="Coverage map", lede="Every part of Caffeine, Doppio and caf-pack, scored from red to green. The colour of a block mixes how finished it is, how many tests it has, how many of its lines the tests run, and whether it is documented. A test fails when a source file, a test or a page has no home here, so nothing gets lost as the project grows.",
               legend="Legend", how="How the score is made", status="Status", tests="Tests", lines="Line coverage", docs="Docs", issues="Open issues",
               item="Item", score="Score", files="Files", nodata="no data", planned="planned", started="started", partial="partial", done="done",
               overall="Overall", generated="Generated", from_commit="line coverage from commit", nocov="No line coverage data yet: that part is left out and the other weights rescaled.",
               edit="Edit the map in `coverage/map/` in the engine repository and run `python3 scripts/coverage_map.py site`. Do not edit this page by hand.",
               weights="Weights", penalty="minus {p} points per open issue (at most {c})", target="tests found ÷ target, target = one test per {n} lines (between {mn} and {mx})",
               docs_rule="1 when at least one page documents it", status_rule="planned 0 · started 0.25 · partial 0.6 · done 1", lines_rule="lines run by the tests ÷ lines with code",
               areas="Areas", next="Open issues"),
    "pt": dict(title="Mapa de cobertura", lede="Todas as partes da Caffeine, do Doppio e do caf-pack, avaliadas de vermelho a verde. A cor de cada bloco junta o quão acabado está, quantos testes tem, quantas das suas linhas os testes correm e se está documentado. Um teste falha quando um ficheiro de código, um teste ou uma página não tem lugar aqui, por isso nada se perde à medida que o projeto cresce.",
               legend="Legenda", how="Como se calcula a nota", status="Estado", tests="Testes", lines="Cobertura de linhas", docs="Docs", issues="Problemas em aberto",
               item="Item", score="Nota", files="Ficheiros", nodata="sem dados", planned="planeado", started="começado", partial="parcial", done="feito",
               overall="Geral", generated="Gerado em", from_commit="cobertura de linhas do commit", nocov="Ainda não há dados de cobertura de linhas: essa parte fica de fora e os outros pesos são reescalados.",
               edit="Edite o mapa em `coverage/map/` no repositório do motor e corra `python3 scripts/coverage_map.py site`. Não editar esta página à mão.",
               weights="Pesos", penalty="menos {p} pontos por problema em aberto (no máximo {c})", target="testes encontrados ÷ alvo, alvo = um teste por cada {n} linhas (entre {mn} e {mx})",
               docs_rule="1 quando pelo menos uma página o documenta", status_rule="planeado 0 · começado 0,25 · parcial 0,6 · feito 1", lines_rule="linhas que os testes correm ÷ linhas com código",
               areas="Áreas", next="Problemas em aberto"),
}


def _esc(s: str) -> str:
    return html.escape(s, quote=True)


def _pct(v: float | None, t: dict) -> str:
    return t["nodata"] if v is None else f"{v * 100:.0f}%"


def tile_title(i: Item, lang: str) -> str:
    t = T[lang]
    p = i.parts
    rows = [f"{i.title[lang]} — {i.score:.0f}", f"{t['status']}: {t[i.status]}", f"{t['tests']}: {i.test_cases}",
            f"{t['lines']}: {_pct(p.get('lines'), t)}", f"{t['docs']}: {i.docs_found}"]
    if i.issues:
        rows.append(f"{t['issues']}: {len(i.issues)}")
    return "&#10;".join(_esc(r) for r in rows)


def site_page(branches: list[Branch], config: dict, coverage: dict, lang: str) -> str:
    t = T[lang]
    s = config["scoring"]
    w = config["weights"]
    minimum = s["planned_min_lines"]
    all_items = items_of(branches)
    overall = weighted([(b.score, b.lines) for b in branches], minimum)
    out = [f"# {t['title']}", "",
           '<div class="doc-meta">',
           '  <span class="doc-badge doc-badge--generated">Generated</span>',
           f'  <span>{t["generated"]}: <time datetime="{date.today().isoformat()}">{date.today().isoformat()}</time></span>']
    if coverage.get("commit"):
        out.append(f'  <span>{t["from_commit"]} <code>{_esc(coverage["commit"])}</code> ({_esc(coverage.get("generated", ""))})</span>')
    out += ["</div>", "", f'<p class="doc-lede">{_esc(t["lede"])}</p>', ""]
    # Legend.
    out += ['<div class="cov-legend" aria-label="' + _esc(t["legend"]) + '">',
            '  <span class="cov-legend__bar"></span>',
            '  <span class="cov-legend__ticks"><span>0</span><span>25</span><span>50</span><span>75</span><span>100</span></span>',
            f'  <span class="cov-legend__overall">{_esc(t["overall"])}: <strong style="color:{color(overall)}">{overall:.0f}</strong></span>',
            "</div>", ""]
    if not coverage.get("files"):
        out += [f"> {t['nocov']}", ""]
    # Heatmap: branch blocks → area blocks → item tiles, sized by lines of code.
    out.append('<div class="cov-map">')
    for b in branches:
        out.append(f'<section class="cov-branch" style="--grow:{max(minimum, b.lines)}">')
        out.append(f'  <header class="cov-branch__head" style="--c:{color(b.score)}"><a href="#{b.id}">{_esc(b.title[lang])}</a><span>{b.score:.0f}</span></header>')
        out.append('  <div class="cov-branch__areas">')
        for a in b.areas:
            out.append(f'    <div class="cov-area" style="--grow:{max(minimum, a.lines)}">')
            out.append(f'      <div class="cov-area__head" style="--c:{color(a.score)}"><a href="#{b.id}-{a.id}">{_esc(a.title[lang])}</a><span>{a.score:.0f}</span></div>')
            out.append('      <div class="cov-area__items">')
            for i in a.items:
                cls = "cov-tile" + (" cov-tile--planned" if i.status == "planned" else "")
                out.append(f'        <a class="{cls}" href="#{b.id}-{a.id}-{i.id}" style="--c:{color(i.score)};--grow:{max(minimum, i.lines)}" title="{tile_title(i, lang)}">'
                           f'<span class="cov-tile__name">{_esc(i.title[lang])}</span><span class="cov-tile__score">{i.score:.0f}</span></a>')
            out.append("      </div>")
            out.append("    </div>")
        out.append("  </div>")
        out.append("</section>")
    out += ["</div>", ""]
    # How it is scored.
    out += [f"## {t['how']}", "",
            f"| {t['item']} | {t['weights']} | |", "|---|---|---|",
            f"| {t['status']} | {w['status']:.2f} | {t['status_rule']} |",
            f"| {t['tests']} | {w['tests']:.2f} | {t['target'].format(n=s['lines_per_test'], mn=s['tests_min'], mx=s['tests_max'])} |",
            f"| {t['lines']} | {w['lines']:.2f} | {t['lines_rule']} |",
            f"| {t['docs']} | {w['docs']:.2f} | {t['docs_rule']} |",
            f"| {t['issues']} | | {t['penalty'].format(p=s['issue_penalty'], c=s['issue_penalty_cap'])} |", "",
            t["edit"], ""]
    # Detail per branch and area.
    for b in branches:
        out += [f'<h2 id="{b.id}">{_esc(b.title[lang])} <span class="cov-score" style="--c:{color(b.score)}">{b.score:.0f}</span></h2>', "",
                _esc(b.summary[lang]), ""]
        for a in b.areas:
            out += [f'<h3 id="{b.id}-{a.id}">{_esc(a.title[lang])} <span class="cov-score" style="--c:{color(a.score)}">{a.score:.0f}</span></h3>', "",
                    _esc(a.summary[lang]), "",
                    '<table class="cov-table">',
                    f"<thead><tr><th>{t['item']}</th><th>{t['score']}</th><th>{t['status']}</th><th>{t['tests']}</th><th>{t['lines']}</th><th>{t['docs']}</th><th>{t['files']}</th></tr></thead>",
                    "<tbody>"]
            for i in a.items:
                docs = ", ".join(f'<a href="../{_esc(d)}">{_esc(Path(d).stem if Path(d).stem.lower() not in ("readme", "index") else Path(d).parent.name)}</a>' for d in i.docs) or "—"
                out.append(f'<tr id="{b.id}-{a.id}-{i.id}"><td><strong>{_esc(i.title[lang])}</strong><br><span class="cov-muted">{_esc(i.summary[lang])}</span></td>'
                           f'<td><span class="cov-score" style="--c:{color(i.score)}">{i.score:.0f}</span></td>'
                           f"<td>{t[i.status]}</td><td>{i.test_cases}</td><td>{_pct(i.parts.get('lines'), t)}</td><td>{docs}</td><td>{len(i.files)}</td></tr>")
                if i.issues:
                    issues = "".join(f"<li>{_esc(x[lang])}</li>" for x in i.issues)
                    out.append(f'<tr class="cov-issues"><td colspan="7"><strong>{t["next"]}:</strong><ul>{issues}</ul></td></tr>')
            out += ["</tbody>", "</table>", ""]
    return "\n".join(out)


def write_site(branches: list[Branch], root: Path = ROOT) -> list[Path]:
    config = load_config(root)
    coverage = load_line_coverage(root)
    written = []
    for lang in LANGS:
        target = root / config["docs_root"].replace("/en/", f"/{lang}/") / config["site_page"]
        target.parent.mkdir(parents=True, exist_ok=True)
        target.write_text(site_page(branches, config, coverage, lang) + "\n", encoding="utf-8")
        written.append(target)
    return written


# --------------------------------------------------------------------------------------------
# CLI
# --------------------------------------------------------------------------------------------

def main(argv: list[str] | None = None) -> int:
    ap = argparse.ArgumentParser(description=__doc__.split("\n")[0])
    sub = ap.add_subparsers(dest="cmd", required=True)
    sub.add_parser("check", help="fail when the map and the repository disagree")
    sub.add_parser("report", help="print the scores")
    sub.add_parser("site", help="write the heatmap pages in caffeine-website")
    c = sub.add_parser("collect", help="refresh coverage/line-coverage.json")
    c.add_argument("--gcov-dir", type=Path, help="build directory compiled with CAFFEINE_COVERAGE=ON, after running the tests")
    c.add_argument("--lcov", type=Path, action="append", default=[], help="lcov file, e.g. from cargo llvm-cov --lcov")
    args = ap.parse_args(argv)

    if args.cmd == "collect":
        data = collect(args.gcov_dir, args.lcov)
        (COVERAGE_DIR / "line-coverage.json").write_text(json.dumps(data, indent=1, sort_keys=True) + "\n", encoding="utf-8")
        print(f"line coverage for {len(data['files'])} files → coverage/line-coverage.json")
        return 0

    branches, errors, notes = evaluate()
    for n in notes:
        print(f"note: {n}")
    if errors:
        for e in errors:
            print(f"error: {e}", file=sys.stderr)
        print(f"{len(errors)} problem(s) in the coverage map", file=sys.stderr)
        if args.cmd != "report":
            return 1
    if args.cmd == "check":
        items = items_of(branches)
        print(f"ok: {len(branches)} branches, {sum(len(b.areas) for b in branches)} areas, {len(items)} items, "
              f"{sum(len(i.files) for i in items)} source files")
    elif args.cmd == "report":
        print(report(branches))
    elif args.cmd == "site":
        for p in write_site(branches):
            print(f"wrote {p.relative_to(ROOT)}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
