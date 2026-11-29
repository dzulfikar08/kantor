#!/usr/bin/env python3
"""Release notes: one file per change under changes/, turned into releases.

    python3 tools/release/notes.py new [APP] [TYPE]    scaffold changes/<branch>.md
    python3 tools/release/notes.py check [--base REF]  validate notes; CI runs this
    python3 tools/release/notes.py release X.Y.Z [YYYY-MM-DD]

`release` moves every pending note into a new entry at the top of
releases/releases.json (what the app's What's New page and the site's
/releases/ pages show), deletes the notes, writes the CHANGELOG.md section the
release workflow uses as the GitHub Release notes, and sets the workspace
version in Cargo.toml and Cargo.lock. See changes/README.md for the rules.

Python 3.9+ standard library only.
"""

from __future__ import annotations

import argparse
import datetime as _dt
import json
import re
import subprocess
import sys
from dataclasses import dataclass
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
NOTES_DIR = "changes"
RELEASES_JSON = "releases/releases.json"

# Display order; the app's What's New page and the site use the same.
APPS = ["kantor", "docs", "sheets", "slides", "pdf", "notes", "paparan"]
APP_LABELS = {
    "kantor": "Kantor",
    "docs": "Docs",
    "sheets": "Sheets",
    "slides": "Slides",
    "pdf": "PDF",
    "notes": "Notes",
    "paparan": "Paparan AI",
}
TYPES = ["breaking", "feat", "fix", "internal"]
# Types shown to people, in display order. `internal` never leaves changes/.
SHOWN_TYPES = ["breaking", "feat", "fix"]
CHANGELOG_HEADINGS = {"breaking": "Changed (breaking)", "feat": "Added", "fix": "Fixed"}

PLACEHOLDER = re.compile(r"\bTODO\b")
VERSION = re.compile(r"^\d+\.\d+\.\d+$")
DATE = re.compile(r"^\d{4}-\d{2}-\d{2}$")


@dataclass
class Note:
    file: str
    app: str
    type: str
    en: str
    id: str

    def entry(self) -> dict:
        return {"app": self.app, "type": self.type, "en": self.en, "id": self.id}


# ── parsing ──────────────────────────────────────────────────────────────


def is_note_path(path: str) -> bool:
    """changes/<name>.md, not README.md and not in a subfolder."""
    if not path.startswith(NOTES_DIR + "/") or not path.endswith(".md"):
        return False
    rest = path[len(NOTES_DIR) + 1 :]
    return "/" not in rest and rest != "README.md"


def parse_note(file: str, source: str) -> tuple[Note | None, list[str]]:
    """A note, or the problems with it."""
    errors: list[str] = []
    m = re.match(r"^---\n(.*?)\n---\n?(.*)$", source.replace("\r\n", "\n"), re.S)
    if not m:
        return None, [f"{file}: must start with a --- frontmatter block ---"]
    head, body = m.group(1), m.group(2)

    fields: dict[str, str] = {}
    for line in head.split("\n"):
        if not line.strip() or line.strip().startswith("#"):
            continue
        kv = re.match(r"^([a-z]+):\s*(.*?)\s*(?:#.*)?$", line)
        if not kv:
            errors.append(f'{file}: cannot read frontmatter line "{line}"')
            continue
        fields[kv.group(1)] = kv.group(2).strip("\"'")
    for key in fields:
        if key not in ("app", "type"):
            errors.append(f'{file}: unknown field "{key}" (allowed: app, type)')

    app = fields.get("app", "")
    if app not in APPS:
        errors.append(f'{file}: app must be one of {", ".join(APPS)} (got "{app}")')
    kind = fields.get("type", "")
    if kind not in TYPES:
        errors.append(f'{file}: type must be one of {", ".join(TYPES)} (got "{kind}")')

    sections = split_sections(body)
    for name in sections:
        if name not in ("en", "id"):
            errors.append(f'{file}: unknown section "## {name}" (allowed: ## en, ## id)')
    en, id_ = sections.get("en", ""), sections.get("id", "")
    if kind in SHOWN_TYPES:
        if not en:
            errors.append(f'{file}: needs an "## en" section with the note in English')
        if not id_:
            errors.append(f'{file}: needs an "## id" section with the note in Indonesian')
    for lang, text in (("en", en), ("id", id_)):
        if PLACEHOLDER.search(text):
            errors.append(f"{file}: the ## {lang} text still contains TODO")
        if "—" in text:
            errors.append(f"{file}: the ## {lang} text has an em dash; use a comma, colon or full stop")
    if errors:
        return None, errors
    return Note(file, app, kind, en, id_), []


def split_sections(body: str) -> dict[str, str]:
    out: dict[str, str] = {}
    current: str | None = None
    lines: list[str] = []

    def flush() -> None:
        if current is not None:
            out[current] = "\n".join(lines).strip()
        lines.clear()

    for line in body.split("\n"):
        h = re.match(r"^##\s+(\S+)\s*$", line)
        if h:
            flush()
            current = h.group(1).lower()
        elif current is not None:
            lines.append(line)
    flush()
    return out


def note_files(root: Path) -> list[Path]:
    d = root / NOTES_DIR
    if not d.is_dir():
        return []
    return sorted(p for p in d.glob("*.md") if p.name != "README.md")


def load_notes(root: Path) -> tuple[list[Note], list[str]]:
    notes, errors = [], []
    for p in note_files(root):
        rel = p.relative_to(root).as_posix()
        note, errs = parse_note(rel, p.read_text(encoding="utf-8"))
        errors += errs
        if note:
            notes.append(note)
    return notes, errors


# ── versions and releases.json ───────────────────────────────────────────


def version_key(v: str) -> tuple[int, int, int]:
    a, b, c = (int(x) for x in v.split("."))
    return a, b, c


def check_releases(data: object) -> list[str]:
    """Problems with releases.json's shape (newest first, unique versions)."""
    errors: list[str] = []
    if not isinstance(data, dict) or not isinstance(data.get("releases"), list):
        return [f'{RELEASES_JSON}: must be an object with a "releases" list']
    prev = None
    seen = set()
    for i, r in enumerate(data["releases"]):
        where = f"{RELEASES_JSON}: release #{i + 1}"
        if not isinstance(r, dict):
            errors.append(f"{where}: must be an object")
            continue
        v, d = r.get("version", ""), r.get("date", "")
        where = f"{RELEASES_JSON}: {v or where}"
        if not isinstance(v, str) or not VERSION.match(v):
            errors.append(f"{where}: version must be X.Y.Z")
            continue
        if v in seen:
            errors.append(f"{where}: listed twice")
        seen.add(v)
        if prev and version_key(v) >= version_key(prev):
            errors.append(f"{where}: releases must be newest first ({v} after {prev})")
        prev = v
        if not isinstance(d, str) or not DATE.match(d):
            errors.append(f"{where}: date must be YYYY-MM-DD")
        notes = r.get("notes")
        if not isinstance(notes, list):
            errors.append(f'{where}: needs a "notes" list')
            continue
        for j, n in enumerate(notes):
            w = f"{where} note {j + 1}"
            if not isinstance(n, dict):
                errors.append(f"{w}: must be an object")
                continue
            if n.get("app") not in APPS:
                errors.append(f'{w}: app must be one of {", ".join(APPS)}')
            if n.get("type") not in SHOWN_TYPES:
                errors.append(f'{w}: type must be one of {", ".join(SHOWN_TYPES)}')
            for lang in ("en", "id"):
                text = n.get(lang)
                if not isinstance(text, str) or not text.strip():
                    errors.append(f"{w}: needs {lang} text")
                elif "—" in text:
                    errors.append(f"{w}: {lang} text has an em dash")
    return errors


def sort_notes(notes: list[dict]) -> list[dict]:
    """App display order, then breaking, feat, fix; stable within that."""
    return sorted(notes, key=lambda n: (APPS.index(n["app"]), SHOWN_TYPES.index(n["type"])))


def build_release(version: str, date: str, notes: list[Note]) -> dict:
    shown = [n.entry() for n in notes if n.type in SHOWN_TYPES]
    return {"version": version, "date": date, "notes": sort_notes(shown)}


def dump_releases(data: dict) -> str:
    return json.dumps(data, ensure_ascii=False, indent=2) + "\n"


# ── CHANGELOG.md ─────────────────────────────────────────────────────────


def changelog_section(release: dict) -> str:
    """The `## [x.y.z] - date` section written from the notes' English text."""
    out = [f"## [{release['version']}] - {release['date']}", ""]
    for kind in SHOWN_TYPES:
        notes = [n for n in release["notes"] if n["type"] == kind]
        if not notes:
            continue
        out += [f"### {CHANGELOG_HEADINGS[kind]}", ""]
        for n in notes:
            text = " ".join(n["en"].split())
            out.append(f"- **{APP_LABELS[n['app']]}:** {text}")
        out.append("")
    if len(out) == 2:
        out += ["Maintenance release: no user-facing changes.", ""]
    return "\n".join(out)


UNRELEASED = "## [Unreleased]"


def update_changelog(text: str, release: dict) -> tuple[str, bool]:
    """CHANGELOG.md with the release's section under [Unreleased].

    Text someone wrote by hand under [Unreleased] becomes the release's
    section as it is (the old way); otherwise the section is written from the
    notes. Returns the new text and whether the hand-written text was used."""
    heading = f"## [{release['version']}]"
    if heading in text:
        raise SystemExit(f"CHANGELOG.md already has a {heading} section")
    start = text.find(UNRELEASED)
    if start < 0:
        raise SystemExit(f"CHANGELOG.md has no {UNRELEASED} heading")
    body_start = start + len(UNRELEASED)
    m = re.compile(r"^## \[", re.M).search(text, body_start)
    body_end = m.start() if m else len(text)
    hand = text[body_start:body_end].strip()
    if hand:
        section = f"{heading} - {release['date']}\n\n{hand}\n"
    else:
        section = changelog_section(release)
    new = text[:body_start] + "\n\n" + section.rstrip("\n") + "\n\n" + text[body_end:]
    return compare_links(new, release["version"]), bool(hand)


LINK_UNRELEASED = re.compile(r"^\[Unreleased\]: (\S+)/compare/v(\S+)\.\.\.HEAD$", re.M)


def compare_links(text: str, version: str) -> str:
    """Point [Unreleased] at the new version and add the new version's link."""
    m = LINK_UNRELEASED.search(text)
    if not m or f"\n[{version}]: " in text:
        return text
    repo, prev = m.group(1), m.group(2)
    links = (f"[Unreleased]: {repo}/compare/v{version}...HEAD\n"
             f"[{version}]: {repo}/compare/v{prev}...v{version}")
    return text[:m.start()] + links + text[m.end():]


# ── Cargo version ────────────────────────────────────────────────────────


def workspace_version(cargo_toml: str) -> str:
    m = re.search(r'^\[workspace\.package\]\s*\n(?:[^\[].*\n)*?version\s*=\s*"([^"]+)"', cargo_toml, re.M)
    if not m:
        raise SystemExit("Cargo.toml: no version in [workspace.package]")
    return m.group(1)


def set_workspace_version(cargo_toml: str, version: str) -> str:
    return re.sub(
        r'(^\[workspace\.package\]\s*\n(?:[^\[].*\n)*?version\s*=\s*")[^"]+(")',
        lambda m: m.group(1) + version + m.group(2),
        cargo_toml,
        count=1,
        flags=re.M,
    )


def workspace_inheritors(root: Path) -> set[str]:
    """Names of packages that take their version from the workspace."""
    names = set()
    for manifest in list(root.glob("crates/*/Cargo.toml")) + list(root.glob("tools/*/Cargo.toml")):
        text = manifest.read_text(encoding="utf-8")
        if re.search(r"^version\.workspace\s*=\s*true", text, re.M):
            m = re.search(r'^name\s*=\s*"([^"]+)"', text, re.M)
            if m:
                names.add(m.group(1))
    return names


def bump_lock(lock: str, names: set[str], old: str, new: str) -> str:
    """Cargo.lock with the workspace packages at `new`: the change
    `cargo update --workspace` makes, without running cargo."""
    out = []
    for block in re.split(r"(?=^\[\[package\]\]$)", lock, flags=re.M):
        name = re.search(r'^name = "([^"]+)"$', block, re.M)
        if (
            name
            and name.group(1) in names
            and "\nsource = " not in block
            and f'\nversion = "{old}"\n' in block
        ):
            block = block.replace(f'\nversion = "{old}"\n', f'\nversion = "{new}"\n', 1)
        out.append(block)
    return "".join(out)


# ── git ──────────────────────────────────────────────────────────────────


def git(*args: str) -> str:
    return subprocess.run(
        ["git", *args], cwd=ROOT, check=True, capture_output=True, text=True
    ).stdout.strip()


def changed_files(base: str) -> list[tuple[str, str]]:
    """(status, path) of files changed since the merge base with `base`,
    committed or not."""
    merge_base = git("merge-base", "HEAD", base)
    out = git("diff", "--name-status", "--no-renames", merge_base)
    files = []
    for line in out.splitlines():
        parts = line.split("\t")
        if len(parts) >= 2:
            files.append((parts[0][0], parts[-1]))
    for path in git("ls-files", "--others", "--exclude-standard").splitlines():
        files.append(("A", path))
    return files


TEST_PATH = re.compile(
    r"(^|/)(tests?|benches|examples|fixtures|testdata)/|(^|/)tests?\.rs$|_tests?\.rs$"
)


def is_app_code(path: str) -> bool:
    """Code under crates/ that ships in the app (tests and examples don't)."""
    return path.startswith("crates/") and not TEST_PATH.search(path[len("crates/") :])


# ── commands ─────────────────────────────────────────────────────────────


def released_since(base: str, data: object) -> bool:
    """True when the branch made a release: releases.json has a newer
    version than on `base`. A release moves the branch's notes out of
    changes/, so they count as its notes."""
    try:
        newest = data["releases"][0]["version"]
    except (KeyError, IndexError, TypeError):
        return False
    try:
        old = json.loads(git("show", f"{base}:{RELEASES_JSON}"))
    except subprocess.CalledProcessError:
        return True  # releases.json is new on this branch
    try:
        return version_key(newest) > version_key(old["releases"][0]["version"])
    except (ValueError, KeyError, IndexError, TypeError):
        return False


def cmd_check(args: argparse.Namespace) -> int:
    notes, errors = load_notes(ROOT)
    path = ROOT / RELEASES_JSON
    try:
        data = json.loads(path.read_text(encoding="utf-8"))
    except (OSError, ValueError) as e:
        errors.append(f"{RELEASES_JSON}: {e}")
        data = None
    if data is not None:
        errors += check_releases(data)
        releases = data.get("releases") or [] if isinstance(data, dict) else []
        cargo = workspace_version((ROOT / "Cargo.toml").read_text(encoding="utf-8"))
        if releases and isinstance(releases[0], dict) and releases[0].get("version") != cargo:
            errors.append(
                f"{RELEASES_JSON}: newest release is {releases[0].get('version')}, but Cargo.toml says "
                f"{cargo}; release with `python3 tools/release/notes.py release {cargo}`"
            )

    if args.base:
        try:
            files = changed_files(args.base)
        except subprocess.CalledProcessError as e:
            errors.append(f"git: cannot compare with {args.base}: {e.stderr.strip()}")
            files = []
        code = [p for s, p in files if is_app_code(p)]
        added = [p for s, p in files if s == "A" and is_note_path(p)]
        if code and not added and not released_since(args.base, data):
            shown = "\n    ".join(code[:8]) + ("\n    …" if len(code) > 8 else "")
            errors.append(
                "this branch changes the app but adds no note in changes/:\n    "
                + shown
                + "\n  add one with `python3 tools/release/notes.py new <app> <type>` "
                "(type internal for changes nobody notices)"
            )

    for e in errors:
        print(e, file=sys.stderr)
    if errors:
        print(f"\n{len(errors)} problem(s). Rules: changes/README.md", file=sys.stderr)
        return 1
    print(f"ok: {len(notes)} pending note(s)")
    return 0


TEMPLATE = """---
app: {app}           # {apps}
type: {type}         # breaking | feat | fix | internal
---

## en

TODO: what people can do now, or what works now (one to three sentences).

## id

TODO: the same in Indonesian.
"""


def cmd_new(args: argparse.Namespace) -> int:
    branch = git("rev-parse", "--abbrev-ref", "HEAD")
    slug = re.sub(r"[^a-z0-9]+", "-", branch.split("/")[-1].lower()).strip("-") or "change"
    if args.app and args.app not in APPS:
        raise SystemExit(f"app must be one of {', '.join(APPS)}")
    if args.type and args.type not in TYPES:
        raise SystemExit(f"type must be one of {', '.join(TYPES)}")
    app = args.app or "kantor"
    path = ROOT / NOTES_DIR / f"{slug}.md"
    if path.exists():
        path = ROOT / NOTES_DIR / f"{slug}-{app}.md"
    if path.exists():
        raise SystemExit(f"{path.relative_to(ROOT)} already exists")
    path.write_text(
        TEMPLATE.format(app=app, type=args.type or "feat", apps=" | ".join(APPS)),
        encoding="utf-8",
    )
    print(path.relative_to(ROOT).as_posix())
    return 0


def cmd_release(args: argparse.Namespace) -> int:
    version = args.version.removeprefix("v")
    if not VERSION.match(version):
        raise SystemExit("version must be X.Y.Z")
    date = args.date or _dt.date.today().isoformat()
    if not DATE.match(date):
        raise SystemExit("date must be YYYY-MM-DD")

    notes, errors = load_notes(ROOT)
    if errors:
        print("\n".join(errors), file=sys.stderr)
        return 1
    path = ROOT / RELEASES_JSON
    data = json.loads(path.read_text(encoding="utf-8"))
    releases = data["releases"]
    if releases and version_key(version) <= version_key(releases[0]["version"]):
        raise SystemExit(f"{version} is not newer than {releases[0]['version']}")

    release = build_release(version, date, notes)
    changelog = ROOT / "CHANGELOG.md"
    text, hand = update_changelog(changelog.read_text(encoding="utf-8"), release)

    cargo_path, lock_path = ROOT / "Cargo.toml", ROOT / "Cargo.lock"
    cargo = cargo_path.read_text(encoding="utf-8")
    old = workspace_version(cargo)

    # Everything checked: write.
    data["releases"] = [release] + releases
    path.write_text(dump_releases(data), encoding="utf-8")
    changelog.write_text(text, encoding="utf-8")
    if old != version:
        cargo_path.write_text(set_workspace_version(cargo, version), encoding="utf-8")
        lock = lock_path.read_text(encoding="utf-8")
        lock_path.write_text(bump_lock(lock, workspace_inheritors(ROOT), old, version), encoding="utf-8")
    for n in notes:
        (ROOT / n.file).unlink()

    shown = len(release["notes"])
    print(f"Kantor {version} ({date}): {shown} note(s), {len(notes) - shown} internal")
    print(f"  {RELEASES_JSON}, CHANGELOG.md"
          + (" (hand-written [Unreleased] text kept)" if hand else " (written from the notes)")
          + (f", Cargo.toml/Cargo.lock {old} → {version}" if old != version else ""))
    print(f"  {len(notes)} note(s) removed from {NOTES_DIR}/")
    print(f'Next: git commit -am "Release {version}", then tag v{version} (see changes/README.md)')
    return 0


def main(argv: list[str] | None = None) -> int:
    p = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = p.add_subparsers(dest="cmd", required=True)
    n = sub.add_parser("new", help="scaffold a note for the current branch")
    n.add_argument("app", nargs="?", choices=APPS)
    n.add_argument("type", nargs="?", choices=TYPES)
    c = sub.add_parser("check", help="validate notes and releases.json")
    c.add_argument("--base", help="also require a note when the app's code changed since this ref (e.g. origin/main)")
    r = sub.add_parser("release", help="turn the pending notes into a release")
    r.add_argument("version")
    r.add_argument("date", nargs="?")
    args = p.parse_args(argv)
    return {"new": cmd_new, "check": cmd_check, "release": cmd_release}[args.cmd](args)


if __name__ == "__main__":
    sys.exit(main())
