# 0010: Version history, document lineage and compare

- **Status:** proposed (2026-11-29); phases 1 and 2 built on branch `t3/version-history` (see Implementation notes). Phases 1 and 2 below are the scope of this record; phases 3–5 are listed so the data model leaves room for them, and get their own records.
- **Decides:** how Kantor keeps earlier versions of a document, recognises copies of the same document that come back by email or WhatsApp, and shows what changed between two versions (Docs, Sheets, Slides; Notes and PDF partly, see below).

## Context

People keep versions as file names: `Laporan Q3 FINAL.docx`, `Laporan Q3 FINAL_2.docx`, `Laporan Q3 FINAL_2_revisi pak Budi (1).docx`. Two causes:

1. **No history people trust.** Word's AutoRecover isn't a history; OneDrive and Google Drive keep revisions only for files stored there, and nobody can find them.
2. **Files travel.** In Indonesian offices, documents go out and come back over email and WhatsApp. A copy that comes back is a new file with a new name, cut off from any history kept beside the original or on a server.

Git and GitHub solve this for code, but their model (branches, commits, push, pull requests) doesn't fit office users, and Git sees `.docx`/`.xlsx`/`.pptx` as zipped binaries, so its diffs say nothing. Kantor reads and writes these formats itself, so it can compare them by paragraph, cell and slide, and it already shows edits as Track Changes. That is the part nobody else does well: Word's Compare is weak on tables and floats, Excel has no compare outside Spreadsheet Compare (Office Professional Plus only), PowerPoint's compare is a merge wizard.

Kantor already has what this builds on:

- `kantor_core::recovery`: an atomic, locked, checksummed per-document store in `<data dir>/recovery`. The history store follows the same rules.
- The workspace sees every save (`workspace/recovery.rs` notices when a view turns clean), which is where a snapshot is taken.
- Raw zip entry copying (`raw_copy_file`) in every engine, so parts are carried byte for byte.
- Custom XML parts with Kantor's own namespace (`sheets_engine::scripts`, `docs_engine::citations`).
- Cloud backends with their own revision APIs: Google Drive `files.revisions`, Microsoft Graph `driveItem/versions`.
- Docs Track Changes (insertions, deletions, formatting, table rows and cells, moves), which can draw a comparison.

## Options

**Where the history lives**

- **Git (a repository per folder, or libgit2).** Rejected as the store: users would see repository folders and conflicts in Git's terms, zipped files deduplicate badly as blobs, and libgit2 adds C code and size. Git stays an *interop* target (phase 4).
- **Only in the cloud (Drive/Graph revisions).** Doesn't cover local files, and nothing survives a trip through WhatsApp.
- **The whole history inside the file.** Survives travel, but files grow with every version, and earlier drafts would go out to clients (a privacy leak).
- **A local store, plus a small identity inside the file** (chosen). History stays on the user's machine (and the cloud's revisions are shown beside it); the file carries only enough to be recognised when it comes back.

**How a document is recognised**

- **Name and path.** Breaks on the first rename (`(1)`, `revisi`).
- **Content similarity alone.** Useful as a fallback, too slow and too uncertain as the main key.
- **An ID Kantor writes into the file** (chosen), with heuristics (below) for files that have never passed through Kantor.

## Decision

### 1. Document identity, written into the file

Every Docs, Sheets and Slides file Kantor saves carries:

- **A lineage ID**: a random 128-bit ID, made when Kantor first saves a document that has none.
- **The head version ID**: random, new on every Kantor save.
- **The parent version ID**: the version this one was saved from.

They are written in two places:

- **A custom document property** (`docProps/custom.xml`: `KantorDocumentId`, `KantorVersion`, `KantorParentVersion`; in ODF files `meta:user-defined`). Custom properties are the metadata Word, Excel, PowerPoint and LibreOffice most reliably keep across their own saves, so the ID usually survives a colleague editing the file in Word.
- **A custom XML part** (`customXml/itemN.xml`, namespace `https://kantor.paparanai.id/2026/history`) holding the short chain of version IDs and parent IDs, up to 50 entries, so Kantor can tell "older copy", "newer copy" and "edited elsewhere since version X". Slides gets custom XML part support for this (Docs and Sheets have it).

**What the file never carries:** version labels, author names, comments on versions, earlier content. Labels like "Draft for internal review" stay in the local store, so sending a file never leaks them. A version entry in the file is two IDs and a time rounded to the day.

**When nothing is written:** files with an OOXML digital signature (writing a part would break it), PDFs (signatures, and Kantor doesn't rewrite PDFs it only views), Notes (the Markdown stays the user's own bytes; ADR 0005), and documents where the user turned it off (per document: File › Info › "Keep a history ID in this file"; globally in Settings). Document Inspector gets "Remove history ID".

**Copies made on purpose:** "Save a Copy…" keeps the lineage ID (a copy is a branch of the same document); "New from Template" and a template's first save get a fresh one. Mail merge outputs and comparison files are new documents too: each gets a fresh one and no version is kept of it (`kantor_core::save_hook::derived`). A history can be split later ("This isn't the same document").

**Files that never passed through Kantor:** candidate heuristics, to be checked on the real-world corpus before they are trusted: `w:rsidRoot` and `w15:docId` in `.docx` settings, `xr:revisionPtr/@documentId` in `.xlsx`, and the title and text similarity of the first pages (shingle overlap) for everything. They only ever *suggest* a match; the user confirms.

### 2. The local history store

`<data dir>/history/` (the same data directory as `recovery/`), one directory per lineage:

```text
history/
  blobs/ab/cdef…            raw zip entries, content-addressed (SHA-256 via ring)
  docs/<lineage id>/
    lock                     OS file lock while a Kantor process writes this history
    manifest.json            versions: id, parent, time, author (local user name),
                             label, kind (auto / named / imported / cloud),
                             file paths it was seen at, recipe name, length, checksum
    recipes/<version id>     how to rebuild the file: the zip's entry order,
                             local headers, central directory and a blob per entry
```

- **Byte-exact, deduplicated.** A version is stored as its zip entries *still compressed*, each keyed by the hash of its raw bytes, plus a recipe that puts them back. Rebuilding gives the saved file byte for byte. Pictures and media parts that didn't change cost nothing per version, and since every engine copies untouched parts raw, a 20 MB report with photos adds only its changed XML per save. Files that aren't zips (password-protected OOXML is a CFB container, `.xls`, `.doc`, `.md`) are stored as one blob.
- **Encrypted documents stay encrypted:** the store keeps the bytes that were saved, so a password-protected file's versions are as protected as the file. No decrypted copies, the same rule as recovery copies.
- **Writes follow `recovery`:** blobs first, then the recipe, then the manifest by temp-file-and-rename (the commit point). A crash leaves at most unreferenced blobs, which cleanup removes.
- **When a version is taken:** on every save (in the background, after the save succeeds), on "Save Version…" with a label, and when a file of a known lineage is opened and its bytes aren't in the history yet (edited elsewhere: kind *imported*).
- **Retention:** named and imported versions are kept until deleted. Automatic ones are thinned: all from the last 24 hours, one a day for 30 days, one a week after that. A per-document and a total size cap (Settings, defaults 500 MB and 5 GB) drop the oldest automatic versions first. Unreferenced blobs are collected afterwards.

### 3. Cloud files

For files opened from Google Drive and OneDrive, the timeline also shows the provider's revisions, listed when the panel opens (Drive `files.revisions.list`, Graph `driveItem/versions`) and downloaded only when opened or compared. A named version on Drive also sets `keepForever` on that revision, so Drive doesn't purge it. Graph has no labels, so the label stays in the local store. Local snapshots are still taken for cloud files, because providers thin revisions on their own schedule. Nextcloud's versions are listed too: its versions folder (`remote.php/dav/versions/{user}/versions/{fileid}`) is read with the same plain `PROPFIND` and `GET` ADR 0002 allows, and a server without it answers 404, which Kantor takes as "keeps no versions". Other WebDAV servers get local history only.

### 4. Recognising copies that come back

On open, Kantor reads the lineage ID and version chain and compares them with the store:

| the opened file is | Kantor shows |
|---|---|
| a version already in the history, and the newest | nothing |
| an older version than the newest in the history | a bar: "A newer version of this document exists (saved 28 Nov, 14:20)", with Open newer and Compare |
| a version whose parent is in the history, made elsewhere (another machine, a colleague's Kantor) | "This is a newer copy of *Laporan Q3*", with Add to history and Compare with my version |
| the same lineage ID, but bytes not in the history and no new Kantor version (edited in Word) | "Edited outside Kantor since version 4", with Add to history and Compare |
| two newer copies from the same parent (two reviewers) | both are added as branches of one version; merging them is phase 3 |

Nothing is added to a history without the user's choice on that bar, except files opened from the document's own path.

**Tidying an existing mess:** "Import versions from folder…" (and `kantor history import <folder>`) groups files by lineage ID, then by the heuristics above, orders each group by its version chain where there is one and by modified time where there isn't, shows the proposed timeline (`FINAL.docx` → `FINAL_2.docx` → `FINAL_2_revisi.docx`), and on confirmation writes one history and offers to keep only the newest file. Built (2026-11-29) in `kantor_history::import`, which documents the name rules: version words, copy markers, `(1)` and full dates are noise in English and Indonesian; a year alone or a month with a year is part of the name (`Budget 2025` and `Budget 2026` stay apart); files with different lineage IDs are never grouped. Files are only read; an imported file without an ID continues its history on its first save in Kantor (the save hook finds its bytes in the store). Offering to delete the older files is left out for now.

### 5. Compare

One engine call per app returns a list of changes; the UI draws it; the CLI and MCP print it.

- **Docs** (`docs_engine::compare`): body blocks matched by an LCS over paragraph text and table structure, then a word-level diff inside changed paragraphs, run properties compared for formatting changes, pictures and floats matched by blob hash, headers, footers and notes compared as their own parts. The result is a read-only document in which the differences are tracked changes (insertions, deletions, formatting changes, moved paragraphs, table rows), drawn by the existing Track Changes code, with the balloons and the reviewing pane.
- **Sheets** (`sheets_engine::compare`): sheets matched by sheet ID, then name; inserted and deleted rows and columns found by an LCS over row and column signatures; then value, formula, number format and style per cell; also defined names, tables, charts (by drawing anchor and series), conditional formats and data validation by range. Shown as the newer workbook with changed cells marked (added, removed, changed, formula changed), a list of changes per sheet, and the old value in the cell's hover card.
- **Slides** (`slides_engine::compare`): slides matched by slide ID, then by title and content similarity (reordered, added, removed); shapes by shape ID, then by name and position; text by the Docs paragraph diff; pictures by hash. Shown as two thumbnail columns, each changed slide side by side with its changes listed.
- **Notes:** a line diff of the Markdown, drawn in the Notes editor.
- **PDF:** not compared in this record (only text extraction would be possible; later).

Entry points: the version panel (select two versions › Compare), File › Compare › "Compare with File…", the bars in section 4, and the CLI.

### 6. UI words

The UI says *version*, *save version*, *compare*, *restore*, *copy for review*, *merge back*. It never says commit, branch, push, pull or repository. The version panel is a side panel (File › Version History, and a clock button in the title bar): a timeline grouped by day, labels editable, each version with Open (read-only), Compare with current, Restore (which saves the old content as a *new* version, so nothing is lost) and Save as copy.

### 7. CLI and MCP

- `kantor history list|show|save|restore|import|forget <file>`, JSON output with `--json`.
- `kantor diff <old> <new>`: the changes as text (default) or JSON. With `--git`, it works as a Git `textconv` and `diff` driver (phase 4).
- MCP `history_list`, `history_compare`: Paparan AI answers "what changed since the version I sent on Monday?" and drafts version labels. Paparan only reads history; restoring stays a user action.

## Phases

1. **Identity and history:** lineage IDs in all three formats (Slides gains custom XML parts), the history store, snapshots on save, Save Version, the version panel with Open/Restore/Save as copy, cloud revisions in the timeline, the recognition bars, `kantor history`.
2. **Compare:** Sheets first (cell diffs are the simplest and the gap in Excel is the biggest), then Docs (through Track Changes), then Slides; Compare with File; `kantor diff`; MCP; Import versions from folder.
3. **Copies for review and merging (own record):** "Send copy for review" marks a version as the base; when a copy comes back, a three-way merge against that base. Docs writes the reviewer's changes as tracked changes with their author, and conflicts as both sides tracked; Sheets merges per cell with a conflict list; Slides per slide and shape. Accept/Reject is the review step.
4. **Git interop (own record):** `kantor diff --git` as a textconv and diff driver, `kantor merge` as a merge driver, and the version panel showing `git log` for files inside a repository. GitHub pull request screens only if users ask for them.
5. **Shared history on a server (own record):** histories, review copies and comments shared through a Kantor service. Belongs with the commercialization plan, not in this record.

## Consequences

- **Disk:** history costs local disk; deduplicated raw entries keep that to the changed XML per save for most documents, and retention and caps bound it. `history/` must be in the btrfs scratch-cleanup notes and excluded from `KANTOR_DATA_DIR` test fixtures' byte comparisons.
- **Files change slightly:** every Kantor save adds or updates three custom properties and one custom XML part. Byte-compare tests of two saves must skip these (like `docProps/core.xml` today), and round-trip tests must accept them. Corpus files with digital signatures must come out untouched.
- **Still unverified by our own test:** whether Word, Excel and PowerPoint keep the custom XML part and these custom properties on their own save. Public sources (2026-11-29) say Office keeps custom XML data parts (`customXml/itemN.xml`) and custom properties through a save; what Word strips since the i4i ruling is inline custom XML *markup*, which Kantor doesn't write. The Document Inspector removes both on request, and one low-reliability source says Word may drop unreferenced custom XML parts when saving to SharePoint/OneDrive. A check with real Word or a tester is still wanted. If the XML part is dropped, recognition falls back to the properties; if both are dropped, to the heuristics. Google Docs/Sheets/Slides exports drop both.
- **Privacy:** the file carries only random IDs and day-rounded times. The store holds full earlier content on the user's machine; "Forget history" deletes a document's history and its unreferenced blobs, and uninstall instructions name the directory.
- **Merging (phase 3) is the hard part,** above all for Docs with floats, fields and tables. Phases 1 and 2 are useful without it, so a weak merge never blocks them.
- **Hooks:** snapshots are taken where `workspace/recovery.rs` sees a view turn clean after a save, off the UI thread; big documents (90k-row workbooks, 1,000-page docs) must not pause saving: the snapshot reads the saved file from disk in the background.

## Implementation notes (2026-11-29)

- **Crates:** `kantor_history` (stamp, zip split, store, retention, recognition, save hook, folder import), `kantor_core::save_hook` (engines call `before_write`/`after_write`; only the desktop app installs the hook, so tests and CLI saves stay byte-identical), compare engines in `docs_engine::compare`, `sheets_engine::compare`, `slides_engine::compare`, and `crates/kantor/src/compare.rs` on top.
- **App:** `workspace/history.rs` (Versions tab, Save Version, Open/Compare/Restore/Name, returned-copy bar, on/off), `workspace/history/import.rs` (Import Versions from Folder), `workspace/history/cloud_revisions.rs` (OneDrive, Google Drive and Nextcloud revisions in the timeline, via `kantor_cloud` `revisions`/`revision_content`).
- **Settings:** `[history] enabled` (on by default; palette "Turn Version History On or Off", or the Versions panel). Off, saves are written without the stamp and keep no version; kept versions stay. `KANTOR_NO_HISTORY` turns it off for a process.
- **Templates:** a stamp written into a template (.dotx, .xltx, .potx and macro forms) carries `template="1"` on the history part. A save whose template-ness differs from its prior stamp's starts a new lineage, so documents made from a template don't share its history (and a template saved from a document doesn't share the document's).
- **Password-protected files:** versions are kept as written (encrypted). Restore opens the version with the document's current password, stamps it and protects it again with that password; a version with another password is refused (open it, then Save As). Compare opens both copies with the password and protects the comparison file with it.
- **Cloud documents:** Restore writes the working copy, then the usual upload runs. A read-only document (someone else's lock) can't be restored over.
- **Sheets pairing in compare:** by name first, then by `sheetId` only when the two sheets share at least a third of the smaller one's contents (unrelated workbooks both number their first sheet 1).
- **Imported files:** an unstamped file whose bytes are already a version in the store continues that history on its first save.
- **MCP / Paparan:** `history_list` and `history_compare` (read-only); the in-app assistant gets `history` and `compare` tools limited to its work folder. The MCP tool-list size cap went from 80 KB to 84 KB to fit them.
- **Not done:** three-way merge (phase 3), Git drivers (phase 4), the server (phase 5); Paparan drafting version labels; Google Drive `keepForever` for named versions; the cloud list refreshing by itself after an upload.
