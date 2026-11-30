# Decision records

One file per decision: `NNNN-short-title.md` with **Context**, **Options**, **Decision**, **Consequences**.

- [0001 — Text engine for Docs](0001-text-engine.md): parley for layout, GPUI for painting.
- [0002 — Cloud storage](0002-cloud-storage.md): plain WebDAV client (`kantor_cloud`); Nextcloud as the default server, OpenCloud supported.
- [0003 — PDF renderer](0003-pdf-renderer.md): hayro (pure Rust) draws pages, extracts text and reads outlines and links for the PDF viewer.
- [0004 — e-meterai and certified signatures](0004-esign-providers.md): VIDA and Mekari Sign (e-meterai) and Xignature (hash signing) from their public API docs, others as stubs (`kantor_esign`).
- [0005 — Notes editor](0005-notes-editor.md): a drawn editor over the Markdown text (pulldown-cmark line model, GPUI-shaped lines, hidden markup except on the caret's lines), byte-exact saves.
- [0006 — PLS-SEM](0006-pls-sem.md): a pure Rust engine (`kantor_pls`) written from the published methods, checked against seminr, cSEM and SmartPLS 4; `kantor pls`, MCP `pls_run`, Paparan AI's `pls` tool.
- [0007 — Citations](0007-citations.md): no reference manager of Kantor's own; Zotero (local connector) for inserting, every manager's citations (Zotero, Mendeley, Word, EndNote) kept byte for byte, CSL formatting through hayagriva, imported `.bib`/RIS/CSL-JSON sources as CSL-JSON in a custom XML part.
- [0008 — Equations](0008-equations.md): an own OpenType MATH layout engine (`kantor_math`, STIX Two Math bundled) and LaTeX parser, OMML kept byte for byte; Typst measured at +31 MB and set aside.
- [0009 — Statistics](0009-statistics.md): SPSS-style statistics as a pure Rust engine (`kantor_stats`) following SPSS where it differs from R, checked against R and SPSS's printed output; `kantor stats`, MCP `stats_run`.
- [0010 — Version history](0010-version-history.md): a local, deduplicated history store (`<data dir>/history`), a lineage ID and version chain inside each file so copies that come back by email or WhatsApp are recognised, and compare for Docs (as tracked changes), Sheets (cells) and Slides; proposed.
- [0011 — Thesis format](0011-thesis-format.md): a format profile (JSON, kept in a custom XML part) with a checker and Apply Thesis Format in `docs_engine::thesis`; style edits patch `styles.xml` element by element; typed heading numbers; the template built by `kantor docs build`.
- [0012 — Defense slides from a thesis](0012-defense-slides.md): a deterministic outline read from the thesis (`docs_engine::thesis::defense`), made into a deck JSON for `kantor slides build` with a slide budget by priority; pictures in memory, charts made again from their data, equations as LaTeX; Make Defense Slides…, `kantor slides from-thesis`, MCP `slides_build` `from_thesis`.
- [0013 — Questionnaire import](0013-questionnaire-import.md): Google Forms and Microsoft Forms exports to coded data (`kantor_stats::survey`): kinds, scales from word ladders, constructs from item codes, grid titles or section rows, reverse coding and respondent checks proposed and flagged, never applied or deleted on their own; Import Questionnaire…, `kantor stats import-survey`, MCP `stats_import_survey`.
- [0014 — PLS-SEM round 2](0014-pls-round-2.md): interaction terms and higher-order constructs turned into ordinary models (stage one estimated again on every subsample), mediation types, PLSpredict, IPMA, multigroup analysis with MICOM; checked against seminr and cSEM.
