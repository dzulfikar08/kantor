"""Tests for notes.py: python3 -m unittest discover -s tools/release"""

import json
import unittest

import notes

GOOD = """---
app: sheets
type: feat
---

## en

Pivot tables group dates by week.

## id

PivotTable kini mengelompokkan tanggal per minggu.
"""


class ParseNote(unittest.TestCase):
    def test_good(self):
        note, errors = notes.parse_note("changes/a.md", GOOD)
        self.assertEqual(errors, [])
        self.assertEqual((note.app, note.type), ("sheets", "feat"))
        self.assertEqual(note.en, "Pivot tables group dates by week.")
        self.assertTrue(note.id.startswith("PivotTable"))

    def test_comments_and_crlf(self):
        src = GOOD.replace("app: sheets", "app: sheets   # a comment").replace("\n", "\r\n")
        note, errors = notes.parse_note("changes/a.md", src)
        self.assertEqual(errors, [])
        self.assertEqual(note.app, "sheets")

    def test_bad_fields(self):
        src = GOOD.replace("app: sheets", "app: excel").replace("type: feat", "type: new")
        note, errors = notes.parse_note("changes/a.md", src)
        self.assertIsNone(note)
        self.assertEqual(len(errors), 2)

    def test_missing_text_and_todo(self):
        src = "---\napp: docs\ntype: fix\n---\n\n## en\n\nTODO: write\n"
        _, errors = notes.parse_note("changes/a.md", src)
        self.assertTrue(any("TODO" in e for e in errors))
        self.assertTrue(any("## id" in e for e in errors))

    def test_internal_needs_no_text(self):
        note, errors = notes.parse_note("changes/a.md", "---\napp: kantor\ntype: internal\n---\n")
        self.assertEqual(errors, [])
        self.assertEqual(note.type, "internal")

    def test_em_dash(self):
        _, errors = notes.parse_note("changes/a.md", GOOD.replace("by week", "by week — fast"))
        self.assertTrue(any("em dash" in e for e in errors))

    def test_no_frontmatter(self):
        _, errors = notes.parse_note("changes/a.md", "## en\n\nhi\n")
        self.assertTrue(errors)


class Paths(unittest.TestCase):
    def test_note_paths(self):
        self.assertTrue(notes.is_note_path("changes/x.md"))
        self.assertFalse(notes.is_note_path("changes/README.md"))
        self.assertFalse(notes.is_note_path("changes/sub/x.md"))
        self.assertFalse(notes.is_note_path("docs/x.md"))

    def test_app_code(self):
        self.assertTrue(notes.is_app_code("crates/sheets_ui/src/grid.rs"))
        self.assertFalse(notes.is_app_code("crates/sheets_ui/tests/grid.rs"))
        self.assertFalse(notes.is_app_code("crates/kantor/src/workspace/tests.rs"))
        self.assertFalse(notes.is_app_code("crates/docs_engine/src/layout_tests.rs"))
        self.assertFalse(notes.is_app_code("crates/docs_engine/examples/open.rs"))
        self.assertFalse(notes.is_app_code("tools/release/notes.py"))


def release(version, notes_=()):
    return {"version": version, "date": "2026-11-29", "notes": list(notes_)}


class Releases(unittest.TestCase):
    def test_order_and_shape(self):
        self.assertEqual(notes.check_releases({"releases": [release("0.2.0"), release("0.1.0")]}), [])
        errors = notes.check_releases({"releases": [release("0.1.0"), release("0.2.0")]})
        self.assertTrue(any("newest first" in e for e in errors))
        errors = notes.check_releases({"releases": [release("0.1.0", [{"app": "x", "type": "internal"}])]})
        self.assertEqual(len(errors), 4)  # app, type, en, id

    def test_build_release_sorts_and_drops_internal(self):
        mk = lambda app, kind: notes.Note("f", app, kind, f"{app} {kind}", "id")
        r = notes.build_release(
            "0.2.0",
            "2026-11-30",
            [mk("sheets", "fix"), mk("kantor", "internal"), mk("sheets", "breaking"), mk("docs", "feat")],
        )
        self.assertEqual([n["en"] for n in r["notes"]], ["docs feat", "sheets breaking", "sheets fix"])

    def test_changelog_section(self):
        r = {
            "version": "0.2.0",
            "date": "2026-11-30",
            "notes": [
                {"app": "docs", "type": "feat", "en": "New thing.", "id": "x"},
                {"app": "paparan", "type": "fix", "en": "Fixed\nthing.", "id": "x"},
            ],
        }
        text = notes.changelog_section(r)
        self.assertIn("## [0.2.0] - 2026-11-30", text)
        self.assertIn("### Added\n\n- **Docs:** New thing.", text)
        self.assertIn("### Fixed\n\n- **Paparan AI:** Fixed thing.", text)
        self.assertNotIn("breaking", text)

    def test_update_changelog(self):
        base = "# Changelog\n\n## [Unreleased]\n\n## [0.1.0] - 2026-11-01\n\n- old\n"
        r = {"version": "0.2.0", "date": "2026-11-30", "notes": [{"app": "docs", "type": "fix", "en": "A.", "id": "B."}]}
        text, hand = notes.update_changelog(base, r)
        self.assertFalse(hand)
        self.assertIn("## [Unreleased]\n\n## [0.2.0] - 2026-11-30\n\n### Fixed\n\n- **Docs:** A.\n\n## [0.1.0]", text)
        hand_base = base.replace("## [Unreleased]\n", "## [Unreleased]\n\n### Added\n\n- by hand\n")
        text, hand = notes.update_changelog(hand_base, r)
        self.assertTrue(hand)
        self.assertIn("## [Unreleased]\n\n## [0.2.0] - 2026-11-30\n\n### Added\n\n- by hand\n\n## [0.1.0]", text)

    def test_versions(self):
        toml = '[workspace]\nmembers = []\n\n[workspace.package]\nedition = "2024"\nversion = "0.30.1"\n'
        self.assertEqual(notes.workspace_version(toml), "0.30.1")
        self.assertIn('version = "0.31.0"', notes.set_workspace_version(toml, "0.31.0"))
        lock = (
            '[[package]]\nname = "kantor"\nversion = "0.30.1"\n\n'
            '[[package]]\nname = "serde"\nversion = "0.30.1"\nsource = "registry+x"\n\n'
            '[[package]]\nname = "other"\nversion = "0.30.1"\n'
        )
        out = notes.bump_lock(lock, {"kantor", "serde"}, "0.30.1", "0.31.0")
        self.assertIn('name = "kantor"\nversion = "0.31.0"', out)
        self.assertIn('name = "serde"\nversion = "0.30.1"', out)
        self.assertIn('name = "other"\nversion = "0.30.1"', out)

    def test_repo_releases_json(self):
        data = json.loads((notes.ROOT / notes.RELEASES_JSON).read_text(encoding="utf-8"))
        self.assertEqual(notes.check_releases(data), [])


if __name__ == "__main__":
    unittest.main()


class CompareLinks(unittest.TestCase):
    def test_release_moves_unreleased_and_adds_link(self):
        text = ("# Changelog\n\n## [Unreleased]\n\n## [0.1.0] - 2026-01-01\n\nx\n\n"
                "[Unreleased]: https://github.com/o/r/compare/v0.1.0...HEAD\n"
                "[0.1.0]: https://github.com/o/r/releases/tag/v0.1.0\n")
        out = notes.compare_links(text, "0.2.0")
        self.assertIn("[Unreleased]: https://github.com/o/r/compare/v0.2.0...HEAD\n"
                      "[0.2.0]: https://github.com/o/r/compare/v0.1.0...v0.2.0\n"
                      "[0.1.0]: ", out)
        self.assertEqual(notes.compare_links(out, "0.2.0"), out)
