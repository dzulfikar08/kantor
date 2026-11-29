# Release notes

Every branch that changes the app adds one note here: a small Markdown file that says, in
English and Indonesian, what people can now do. At release time the pending notes become the
new version's entry in [`releases/releases.json`](../releases/releases.json). That file feeds:

- the app's **What's New** page (`Ctrl K` → What's New, or click the version in the status bar),
  embedded in the binary when it is built, so it works offline;
- the site's [/releases/](https://kantor.paparanai.id/releases/) and
  [/id/releases/](https://kantor.paparanai.id/id/releases/) pages;
- the `## [x.y.z]` section of [CHANGELOG.md](../CHANGELOG.md), which the release workflow uses as
  the GitHub Release notes.

CI (`python3 tools/release/notes.py check --base origin/main`) enforces the rules below.

## Add a note

```sh
python3 tools/release/notes.py new <app> <type>   # writes changes/<branch>.md to fill in
```

```md
---
app: sheets     # kantor | docs | sheets | slides | pdf | notes | paparan
type: feat      # breaking | feat | fix | internal
---

## en

Pivot tables can now group dates by week.

## id

PivotTable kini dapat mengelompokkan tanggal per minggu.
```

- **app**: the app people see the change in. `kantor` is everything shared: Home, tabs, the
  command palette, settings and themes, cloud accounts and syncing, updates, installers, Open
  With, `kantor convert`. `paparan` is Paparan AI: the assistant, the chat panel, AI providers,
  the MCP server.
- **type**: `breaking` when something people relied on now works differently or is gone, `feat`
  for new or better things, `fix` for bugs fixed. `internal` is for changes nobody notices
  (refactors, tests, CI, tooling): it needs no text and never shows up anywhere.
- Write for the people who use Kantor: what they can do now, or what works now. One to three
  sentences, plain text (no Markdown), no code names, crate names, file paths or customer names,
  no em dashes. English and Indonesian are both required; write the Indonesian as the app's
  Indonesian interface does (terms in [docs/i18n-glossary.md](../docs/i18n-glossary.md), "Anda",
  natural rather than word for word).
- A branch that changes several apps adds one note per app (`new` names the second one
  `<branch>-<app>.md`).
- Fix a typo by editing the note. After a release, fix it in `releases/releases.json`.

## What CI checks

1. A branch that changes code under `crates/` (tests, benches, examples and fixtures excluded)
   adds a note.
2. Every note has a valid `app` and `type`, and `## en` + `## id` text with no `TODO` and no
   em dash (`internal` notes may leave the text out).
3. `releases/releases.json` is well formed, newest release first, and its newest version is
   the workspace version in `Cargo.toml`. A Rust test (`kantor_core::releases`) checks the same
   for the copy built into the app.

## Release

```sh
python3 tools/release/notes.py release 0.31.0 2026-12-01   # date defaults to today
git commit -am "Release 0.31.0"
# open a PR, merge it, then on main:
git tag -a v0.31.0 -m "Kantor 0.31.0" && git push origin v0.31.0
```

`release` does all of the file work in one go:

- adds `{ version, date, notes }` at the top of `releases/releases.json`, the notes sorted by
  app and then breaking, new, fixed (`internal` notes are dropped);
- deletes the notes it used from `changes/`;
- writes the CHANGELOG.md `## [0.31.0] - 2026-12-01` section from the English text, with
  `### Changed (breaking)`, `### Added` and `### Fixed`. If someone wrote text by hand under
  `## [Unreleased]`, that text becomes the section instead, as before;
- sets `[workspace.package] version` in Cargo.toml and the workspace crates in Cargo.lock.

Read the new releases.json entry and the CHANGELOG section before committing: this is the
last easy moment to make the wording better. The tag push starts `.github/workflows/release.yml`.
After the release, deploy the site (`site/`) so /releases/ shows it.
