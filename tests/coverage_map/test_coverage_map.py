"""Tests for scripts/coverage_map.py: pattern matching, ownership, scoring and the checks that keep
the coverage map in step with the repository.

    python3 -m unittest discover -s tests/coverage_map
"""
from __future__ import annotations

import json
import sys
import tempfile
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[2] / "scripts"))
import coverage_map as cm  # noqa: E402

CONFIG = {
    "branch_order": ["engine"],
    "source_roots": [{"path": "src", "ext": [".cpp", ".hpp"]}, {"path": "ui", "ext": [".rs"]}],
    "exclude": ["**/build/**"],
    "test_files": ["tests/test_*.cpp"],
    "docs_root": "site/en/docs",
    "site_page": "coverage/README.md",
    "weights": {"status": 0.35, "tests": 0.25, "lines": 0.25, "docs": 0.15},
    "scoring": {"lines_per_test": 300, "tests_min": 2, "tests_max": 30,
                "issue_penalty": 5, "issue_penalty_cap": 20, "planned_min_lines": 150},
}


def text(s: str) -> dict:
    return {"en": s, "pt": s}


def item(iid: str, status: str = "done", paths=(), tests=(), docs=(), issues=()) -> dict:
    return {"id": iid, "title": text(iid), "summary": text(iid), "status": status,
            "paths": list(paths), "tests": list(tests), "docs": list(docs), "issues": [text(i) for i in issues]}


class Repo:
    """A throwaway repository layout; `files` stands in for `git ls-files`."""

    def __init__(self, areas: dict[str, list[dict]], files: dict[str, str], docs=(), coverage=None):
        self.tmp = tempfile.TemporaryDirectory()
        self.root = Path(self.tmp.name)
        (self.root / "coverage/map/engine").mkdir(parents=True)
        (self.root / "coverage/config.json").write_text(json.dumps(CONFIG))
        (self.root / "coverage/map/engine/branch.json").write_text(json.dumps(
            {"id": "engine", "title": text("Engine"), "summary": text("Engine"), "area_order": list(areas)}))
        for aid, items in areas.items():
            (self.root / f"coverage/map/engine/{aid}.json").write_text(json.dumps(
                {"id": aid, "title": text(aid), "summary": text(aid), "items": items}))
        for path, content in files.items():
            p = self.root / path
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_text(content)
        for d in docs:
            p = self.root / "site/en/docs" / d
            p.parent.mkdir(parents=True, exist_ok=True)
            p.write_text("# doc")
        if coverage is not None:
            (self.root / "coverage/line-coverage.json").write_text(json.dumps({"files": coverage}))
        self.files = list(files)

    def evaluate(self):
        return cm.evaluate(self.root, self.files)

    def close(self):
        self.tmp.cleanup()


class GlobTests(unittest.TestCase):
    def test_single_star_stays_in_one_folder(self):
        rx = cm.glob_to_regex("src/render/*.cpp")
        self.assertTrue(rx.match("src/render/Mesh.cpp"))
        self.assertFalse(rx.match("src/render/photon/Bake.cpp"))

    def test_double_star_crosses_folders(self):
        rx = cm.glob_to_regex("src/render/**")
        self.assertTrue(rx.match("src/render/photon/Bake.cpp"))
        rx = cm.glob_to_regex("src/**/Bake.*")
        self.assertTrue(rx.match("src/Bake.cpp"))
        self.assertTrue(rx.match("src/render/photon/Bake.hpp"))

    def test_specificity_counts_literal_characters(self):
        self.assertGreater(cm.specificity("src/render/photon/**"), cm.specificity("src/render/**"))
        self.assertEqual(cm.specificity("src/*.cpp"), len("src/.cpp"))


class OwnershipTests(unittest.TestCase):
    def test_most_specific_pattern_wins(self):
        repo = Repo({"render": [item("core", paths=["src/render/**"]), item("photon", paths=["src/render/photon/**"])]},
                    {"src/render/Mesh.cpp": "a\n", "src/render/photon/Bake.cpp": "b\n"})
        try:
            branches, errors, _ = repo.evaluate()
            self.assertEqual(errors, [])
            items = {i.id: i for i in cm.items_of(branches)}
            self.assertEqual(items["core"].files, ["src/render/Mesh.cpp"])
            self.assertEqual(items["photon"].files, ["src/render/photon/Bake.cpp"])
        finally:
            repo.close()

    def test_unmapped_file_is_an_error(self):
        repo = Repo({"render": [item("core", paths=["src/render/**"])]},
                    {"src/render/Mesh.cpp": "a\n", "src/audio/Mixer.cpp": "b\n"})
        try:
            _, errors, _ = repo.evaluate()
            self.assertTrue(any("unmapped source file: src/audio/Mixer.cpp" in e for e in errors))
        finally:
            repo.close()

    def test_tie_between_items_is_an_error(self):
        repo = Repo({"a": [item("one", paths=["src/*.cpp"])], "b": [item("two", paths=["src/*.cpp"])]},
                    {"src/x.cpp": "a\n"})
        try:
            _, errors, _ = repo.evaluate()
            self.assertTrue(any("ambiguous owner for src/x.cpp" in e for e in errors))
        finally:
            repo.close()

    def test_pattern_that_owns_nothing_is_an_error(self):
        repo = Repo({"a": [item("one", paths=["src/*.cpp", "src/gone/**"])]}, {"src/x.cpp": "a\n"})
        try:
            _, errors, _ = repo.evaluate()
            self.assertTrue(any("pattern 'src/gone/**' owns no source file" in e for e in errors))
        finally:
            repo.close()

    def test_files_outside_roots_and_excluded_files_are_ignored(self):
        repo = Repo({"a": [item("one", paths=["src/*.cpp"])]},
                    {"src/x.cpp": "a\n", "docs/notes.cpp": "x\n", "src/build/gen.cpp": "x\n", "src/readme.md": "x\n"})
        try:
            _, errors, _ = repo.evaluate()
            self.assertEqual(errors, [])
        finally:
            repo.close()


class SubmoduleTests(unittest.TestCase):
    def test_patterns_in_a_missing_root_are_not_errors(self):
        repo = Repo({"a": [item("x", paths=["src/*.cpp"]), item("ui", paths=["ui/**"])]}, {"src/x.cpp": "a\n"})
        try:
            _, errors, notes = repo.evaluate()
            self.assertEqual(errors, [])
            self.assertTrue(any(n.startswith("ui/ has no files here") for n in notes))
        finally:
            repo.close()


class ValidationTests(unittest.TestCase):
    def test_only_planned_items_may_own_nothing(self):
        repo = Repo({"a": [item("real", paths=["src/*.cpp"]), item("idea", status="planned"), item("broken", status="partial")]},
                    {"src/x.cpp": "a\n"})
        try:
            _, errors, _ = repo.evaluate()
            self.assertTrue(any("engine/a/broken: only a 'planned' item" in e for e in errors))
            self.assertFalse(any("engine/a/idea" in e for e in errors))
        finally:
            repo.close()

    def test_missing_translation_and_bad_status(self):
        bad = item("x", status="finished", paths=["src/*.cpp"])
        bad["title"] = {"en": "X"}
        repo = Repo({"a": [bad]}, {"src/x.cpp": "a\n"})
        try:
            _, errors, _ = repo.evaluate()
            self.assertTrue(any("'title' needs non-empty en and pt" in e for e in errors))
            self.assertTrue(any("status must be one of" in e for e in errors))
        finally:
            repo.close()

    def test_unknown_keys_and_duplicate_ids(self):
        extra = item("x", paths=["src/*.cpp"])
        extra["owner"] = "me"
        repo = Repo({"a": [extra, item("x", status="planned")]}, {"src/x.cpp": "a\n"})
        try:
            _, errors, _ = repo.evaluate()
            self.assertTrue(any("unknown keys ['owner']" in e for e in errors))
            self.assertTrue(any("duplicate item" in e for e in errors))
        finally:
            repo.close()

    def test_unclaimed_test_file_is_an_error(self):
        repo = Repo({"a": [item("x", paths=["src/*.cpp"], tests=["tests/test_x.cpp"])]},
                    {"src/x.cpp": "a\n", "tests/test_x.cpp": 'TEST_CASE("a", "[x]") {}\n', "tests/test_y.cpp": 'TEST_CASE("b") {}\n'})
        try:
            _, errors, _ = repo.evaluate()
            self.assertTrue(any("unclaimed test file: tests/test_y.cpp" in e for e in errors))
        finally:
            repo.close()

    def test_missing_test_file_and_empty_tag(self):
        repo = Repo({"a": [item("x", paths=["src/*.cpp"], tests=["tests/test_gone.cpp", "tests/test_x.cpp#audio"])]},
                    {"src/x.cpp": "a\n", "tests/test_x.cpp": 'TEST_CASE("a", "[x]") {}\n'})
        try:
            _, errors, _ = repo.evaluate()
            self.assertTrue(any("'tests/test_gone.cpp' matches no test file" in e for e in errors))
            self.assertTrue(any("no test case tagged [audio]" in e for e in errors))
        finally:
            repo.close()

    def test_missing_doc_page_is_an_error(self):
        repo = Repo({"a": [item("x", paths=["src/*.cpp"], docs=["render/mesh.md", "render/gone.md"])]},
                    {"src/x.cpp": "a\n"}, docs=["render/mesh.md"])
        try:
            _, errors, _ = repo.evaluate()
            self.assertEqual([e for e in errors if "doc page" in e], ["engine/a/x: doc page 'render/gone.md' does not exist in site/en/docs"])
        finally:
            repo.close()

    def test_docs_are_not_checked_without_the_site(self):
        repo = Repo({"a": [item("x", paths=["src/*.cpp"], docs=["anything.md"])]}, {"src/x.cpp": "a\n"})
        try:
            branches, errors, notes = repo.evaluate()
            self.assertEqual(errors, [])
            self.assertTrue(any("not checked out" in n for n in notes))
            self.assertEqual(cm.items_of(branches)[0].docs_found, 1)
        finally:
            repo.close()


class CountingTests(unittest.TestCase):
    def test_catch2_tags_filter_test_cases(self):
        body = ('TEST_CASE("one", "[script][lua]") {}\n'
                'TEST_CASE("two", "[script][dryad]") {}\n'
                'TEST_CASE_METHOD(Fixture, "three", "[dryad]") {}\n'
                'SCENARIO("four") {}\n')
        repo = Repo({"a": [item("lua", paths=["src/a.cpp"], tests=["tests/test_s.cpp#lua"]),
                           item("dryad", paths=["src/b.cpp"], tests=["tests/test_s.cpp#dryad"]),
                           item("all", paths=["src/c.cpp"], tests=["tests/test_s.cpp"])]},
                    {"src/a.cpp": "x\n", "src/b.cpp": "x\n", "src/c.cpp": "x\n", "tests/test_s.cpp": body})
        try:
            branches, errors, _ = repo.evaluate()
            self.assertEqual(errors, [])
            counts = {i.id: i.test_cases for i in cm.items_of(branches)}
            self.assertEqual(counts, {"lua": 1, "dryad": 2, "all": 4})
        finally:
            repo.close()

    def test_inline_rust_tests_count_for_the_owner(self):
        rs = "fn a() {}\n#[test]\nfn t1() {}\n#[tokio::test]\nasync fn t2() {}\n"
        repo = Repo({"a": [item("panel", paths=["ui/*.rs"])]}, {"ui/panel.rs": rs})
        try:
            branches, errors, _ = repo.evaluate()
            self.assertEqual(errors, [])
            self.assertEqual(cm.items_of(branches)[0].test_cases, 2)
        finally:
            repo.close()

    def test_line_count_skips_blank_lines(self):
        repo = Repo({"a": [item("x", paths=["src/*.cpp"])]}, {"src/x.cpp": "a\n\n  \nb\n"})
        try:
            branches, _, _ = repo.evaluate()
            self.assertEqual(cm.items_of(branches)[0].lines, 2)
        finally:
            repo.close()


class ScoreTests(unittest.TestCase):
    def make(self, **kw) -> cm.Item:
        base = dict(branch="b", area="a", id="i", title=text("i"), summary=text("i"), status="done")
        base.update(kw)
        return cm.Item(**base)

    def test_perfect_item_scores_100(self):
        it = self.make(lines=600, test_cases=2, line_found=10, line_hit=10, docs_found=1)
        score, _ = cm.item_score(it, CONFIG)
        self.assertAlmostEqual(score, 100.0)

    def test_planned_item_with_nothing_scores_0(self):
        score, parts = cm.item_score(self.make(status="planned"), CONFIG)
        self.assertEqual(score, 0.0)
        self.assertIsNone(parts["lines"])

    def test_missing_line_data_rescales_the_other_weights(self):
        it = self.make(lines=300, test_cases=2, docs_found=1)
        score, parts = cm.item_score(it, CONFIG)
        self.assertIsNone(parts["lines"])
        self.assertAlmostEqual(score, 100.0)

    def test_status_weights(self):
        partial, _ = cm.item_score(self.make(status="partial", line_found=1), CONFIG)
        self.assertAlmostEqual(partial, 0.35 * 0.6 * 100)

    def test_test_target_grows_with_size_and_is_capped(self):
        small, p1 = cm.item_score(self.make(lines=100, test_cases=1), CONFIG)
        self.assertAlmostEqual(p1["tests"], 0.5)          # target is the minimum, 2
        _, p2 = cm.item_score(self.make(lines=3000, test_cases=5), CONFIG)
        self.assertAlmostEqual(p2["tests"], 0.5)          # 3000 / 300 = 10
        _, p3 = cm.item_score(self.make(lines=100000, test_cases=30), CONFIG)
        self.assertAlmostEqual(p3["tests"], 1.0)          # capped at 30

    def test_issues_lower_the_score_up_to_the_cap(self):
        perfect = dict(lines=300, test_cases=2, line_found=1, line_hit=1, docs_found=1)
        one, _ = cm.item_score(self.make(issues=[text("a")], **perfect), CONFIG)
        many, _ = cm.item_score(self.make(issues=[text(str(n)) for n in range(9)], **perfect), CONFIG)
        self.assertAlmostEqual(one, 95.0)
        self.assertAlmostEqual(many, 80.0)

    def test_areas_weight_items_by_lines(self):
        self.assertAlmostEqual(cm.weighted([(100, 900), (0, 100)], 150), (100 * 900) / (900 + 150))

    def test_colour_runs_red_to_green(self):
        self.assertEqual(cm.color(0), "hsl(0 70% 42%)")
        self.assertEqual(cm.color(50), "hsl(60 70% 42%)")
        self.assertEqual(cm.color(100), "hsl(120 70% 42%)")
        self.assertEqual([cm.band(s) for s in (10, 30, 60, 90)], ["red", "orange", "yellow", "green"])


class LineCoverageTests(unittest.TestCase):
    def test_lcov_merges_records_by_max_hit(self):
        root = Path("/repo")
        text_ = "SF:/repo/ui/a.rs\nDA:1,0\nDA:2,3\nend_of_record\nSF:/repo/ui/a.rs\nDA:1,2\nend_of_record\nSF:/elsewhere/x.rs\nDA:1,1\nend_of_record\n"
        hits = cm.parse_lcov(text_, root)
        self.assertEqual(hits, {"ui/a.rs": {1: 2, 2: 3}})

    def test_gcov_json_resolves_relative_paths(self):
        doc = {"current_working_directory": "/repo/build-cov/src",
               "files": [{"file": "../../src/x.cpp", "lines": [{"line_number": 1, "count": 0}, {"line_number": 2, "count": 5}]},
                         {"file": "/usr/include/c++/vector", "lines": [{"line_number": 1, "count": 1}]}]}
        self.assertEqual(cm.parse_gcov_json(doc, Path("/repo")), {"src/x.cpp": {1: 0, 2: 5}})

    def test_unbuilt_compiled_file_counts_as_zero(self):
        repo = Repo({"a": [item("x", paths=["src/*"])]},
                    {"src/x.cpp": "a\nb\n", "src/never.cpp": "a\nb\nc\nd\n", "src/decl.hpp": "a\n"},
                    coverage={"src/x.cpp": [2, 2]})
        try:
            branches, errors, _ = repo.evaluate()
            self.assertEqual(errors, [])
            it = cm.items_of(branches)[0]
            self.assertEqual((it.line_found, it.line_hit), (6, 2))   # never.cpp adds 4 uncovered, decl.hpp nothing
        finally:
            repo.close()

    def test_snapshot_feeds_the_item(self):
        repo = Repo({"a": [item("x", paths=["src/*.cpp"])]}, {"src/x.cpp": "a\n", "src/y.cpp": "b\n"},
                    coverage={"src/x.cpp": [10, 5], "src/y.cpp": [10, 10]})
        try:
            branches, errors, notes = repo.evaluate()
            self.assertEqual(errors, [])
            it = cm.items_of(branches)[0]
            self.assertEqual((it.line_found, it.line_hit), (20, 15))
            self.assertAlmostEqual(it.parts["lines"], 0.75)
            self.assertFalse(any("no data" in n for n in notes))
        finally:
            repo.close()


class SiteTests(unittest.TestCase):
    def test_page_has_every_block_in_both_languages(self):
        repo = Repo({"render": [item("core", paths=["src/*.cpp"], issues=["Leaks"]), item("idea", status="planned")]},
                    {"src/x.cpp": "a\n"})
        try:
            branches, errors, _ = repo.evaluate()
            self.assertEqual(errors, [])
            for lang in cm.LANGS:
                page = cm.site_page(branches, CONFIG, {"files": {}}, lang)
                self.assertIn('class="cov-map"', page)
                self.assertIn('id="engine-render-core"', page)
                self.assertIn("cov-tile--planned", page)
                self.assertIn("Leaks", page)
                self.assertIn(cm.T[lang]["nocov"], page)
            self.assertTrue(cm.site_page(branches, CONFIG, {}, "pt").startswith("# Mapa de cobertura"))
        finally:
            repo.close()


if __name__ == "__main__":
    unittest.main()
