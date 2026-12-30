# Changelog

All notable changes to Kantor are listed here. The format follows
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow
[Semantic Versioning](https://semver.org/) (before 1.0, minor versions may break things).

The release workflow (`.github/workflows/release.yml`) uses the section for a tag as
that GitHub Release's notes, so every `v*` tag needs a `## [x.y.z]` heading here.

From 0.31.0 on, each change adds a short note in [`changes/`](changes/README.md), and
`python3 tools/release/notes.py release X.Y.Z` writes the version's section here from them.
The same notes, in English and Indonesian, are in [`releases/releases.json`](releases/releases.json):
the app's What's New page and <https://kantor.paparanai.id/releases/>.

## [Unreleased]

## [0.47.1] - 2026-12-30

### Fixed

- **Docs:** Grouped shapes and pictures that were rotated or flipped as a group now appear the right way round, on screen and in the PDF. Documents in Calibri keep Word's line heights and line breaks on computers without that font: Kantor now includes Carlito, a free font with the same measurements.

## [0.47.0] - 2026-12-30

### Added

- **Kantor:** Cloud Accounts can add a SharePoint document library that signs in with your browser's Microsoft 365 session, for organisations that don't let you allow apps to sign in. Open, save and autosave work there, and a file someone left open in Word saves once Word has let go of it. The new kantor sharepoint command lists, uploads, downloads, moves and removes files the same way.

## [0.46.0] - 2026-12-29

### Added

- **Kantor:** Drag a tab along the strip to change the order of your tabs. On Windows and Linux you can also drag a tab off the strip to give it a window of its own, or search for "Move Tab to New Window" in the command palette. Kantor asks you to save unsaved changes first, and the undo history doesn't move along. Opening a second window also no longer releases the cloud locks of files open in the first one.

### Fixed

- **Docs:** Documents built with kantor docs build now look the same in Microsoft Word as in Kantor: a page number on the right of a header or footer stays on the same line as the text on the left, and the cover's details (prepared for, date and so on) line up in a table without borders instead of tabs. The cover's accent shapes can be moved in Word, and a new banner option puts a picture across the top of the cover, edge to edge, fixed to the page.

## [0.45.0] - 2026-12-28

### Added

- **Kantor:** On Windows and Linux, a file you double-click while Kantor is open now gets a tab in the window you used last, instead of a new window. If you prefer separate windows, search for "Turn Opening Files in Tabs On or Off" in the command palette.
- **Docs:** Equations can have colours, on the letters you choose or on a whole fraction or root, and Word and PowerPoint equations show the colours they were saved with. LaTeX equations can also define their own commands with newcommand, def and DeclareMathOperator.
- **Docs:** Docs can open WordPerfect files (`.wpd` and `.wp`, WordPerfect 5 for DOS up to today's versions), with their fonts, tabs, tables, footnotes, headers, page numbers, text boxes and pictures. Save writes a `.docx` copy and never changes the original, and `kantor convert` turns WordPerfect files into Word or PDF documents. Files with a password, from WordPerfect 4.2 or older, or from WordPerfect for the Mac can't be opened, and Kantor says so.
- **Sheets:** Sheets can now make sparklines: small line, column or win/loss charts inside cells, one for each row or column you select. Change their type, colour, marked points and scale, or clear them, from the Insert tab or by right-clicking the cell. Sparklines also keep working when a sheet is renamed, and come along when it is copied.

## [0.44.1] - 2026-12-28

### Fixed

- **Kantor:** On Windows, updating now asks before it closes your other Kantor windows and names the documents with unsaved changes there. Closing one window no longer installs an update while others are open.
- **Slides:** Some GIF pictures came out as stripes in Publisher files and exported PDFs. They now look right. On Windows, text in Franklin Gothic Book, common in Publisher newsletters, no longer turns bold when that font isn't installed.

## [0.44.0] - 2026-12-27

### Added

- **Slides:** Slides can open Microsoft Publisher files (`.pub`, Publisher 2002 and later): each page becomes a slide, with its pictures, shapes, columns, linked text boxes, tables, border art, page numbers and text around pictures. Save writes a `.pptx` copy, and `kantor convert` makes a PDF. WordArt text is now drawn in its shape, and slide numbers on a layout show the slide's own number.

## [0.43.1] - 2026-12-26

### Fixed

- **Kantor:** On the Home page, the app cards now sit in two even rows of three, with the Create label lined up above them instead of at the edge of the window.
- **Kantor:** Chinese, Japanese and Korean characters no longer show as boxes when another installed font has them. This was common with simplified Chinese on Windows, in Docs, Slides and exported PDFs. The East Asian font and language set in a document are now used too.
- **Kantor:** After a restart of the computer, the tabs of every open Kantor window come back, not only those of the last window. The window title always names the document in front, new files are offered the Documents folder when you save them, and choosing Quit Kantor from the command palette asks about unsaved changes first. On Windows, uninstalling while Kantor is open now asks you to close it instead of leaving half of it behind.

## [0.43.0] - 2026-12-25

### Added

- **Kantor:** Docs, Sheets and Slides now have a ribbon like Microsoft Office: tabs such as Home, Insert and Review with labelled buttons, a Thesis tab in Docs, a Statistics tab in Sheets, and an extra tab while a table, chart or shape is selected. To go back to the small toolbar, use the arrow at the end of the tabs, or press Ctrl+F1 to show only the tabs. The open document's tab now joins the toolbar under it, so you can see at a glance which file you are in.
- **Docs:** Change the font, size, text colour, highlight and strikethrough of text, clear its formatting, or copy it with Format Painter. Strikethrough, highlight and text shading already in your documents now show on the page and in exported PDFs, and one large word no longer spreads out the other lines of its paragraph.
- **Sheets:** Choose a font and an exact font size for cells. AutoSum (Alt+=) adds up the numbers above or to the left, or totals a selection, with Average, Count Numbers, Max and Min. Insert Function finds a function by its name or by what it does, and Format Painter copies formatting to the next cells you select.
- **Slides:** Format Painter copies the formatting of text or a shape to the next one you select.

## [0.42.1] - 2026-12-24

### Fixed

- **Kantor:** On Windows, Kantor now starts on PCs without Microsoft's Visual C++ runtime, where it stopped with "VCRUNTIME140.dll was not found". A maximized window that you minimize and then close opens maximized again.

## [0.42.0] - 2026-12-24

### Added

- **Kantor:** Kantor now opens where you left it: the same window size, position, monitor and maximized state, also when you open a document from File Explorer or Finder. If that monitor is no longer connected, the window opens centred on the main one. On Linux the size and maximized state are kept, and the window manager still decides the position.
- **Slides:** Text formatting in Slides: a new row under the toolbar sets the font, size, colour, strikethrough, alignment and line spacing, and clears formatting. It works on selected text, on whole shapes, on several shapes at once and on a selected table. Shape fill and outline also take standard colours or any colour you type, and strikethrough now shows on slides and in PDFs.

### Fixed

- **Sheets:** Security update for JavaScript macros: the built-in JavaScript engine no longer has memory bugs that a malicious macro could have used to crash Kantor or worse, once you had allowed the workbook's macros to run.

## [0.41.0] - 2026-12-20

### Added

- **Kantor:** Custom themes can now give the toolbars, tab bar and status bar (chrome), panels and menus (surface) and the Sheets column and row headers (grid_header) their own colours, so a green sheet can sit under neutral grey toolbars. Themes that leave them out look as before.

### Fixed

- **Sheets:** Damaged or deliberately malformed .xls, .xlsb and .ods files can no longer use up all memory when opened; they now fail with an error. Formulas that point to a cell on another sheet in .xlsb files and older .xls files come in exactly as written, and more filled-down formulas in these files stay live.

## [0.40.2] - 2026-12-13

### Fixed

- **Kantor:** On Windows, Kantor now uses the system proxy (Settings › Network › Proxy, as set by proxy apps), and SOCKS proxies work in HTTPS_PROXY/ALL_PROXY, so Google Drive sign-in, cloud files, Paparan AI and updates work where those services are only reachable through a proxy. Local model servers such as Ollama are still reached directly. WebDAV addresses of services other than Nextcloud, such as Jianguoyun's https://dav.jianguoyun.com/dav or 123pan's …/webdav, are now used as typed instead of getting the Nextcloud path added.

## [0.40.1] - 2026-12-11

### Fixed

- **Kantor:** On Windows, the kantor command now runs kantor docs, slides, sheets, stats, qual and the other command-line tools in the terminal and waits for them. Before, it opened them as the app in the background, printed nothing and reported success at once.

## [0.40.0] - 2026-12-11

### Added

- **Slides:** Paparan AI and the kantor slides command can now move a slide, duplicate one (charts and SmartArt included) and add a new slide at any position, and slide sections now follow slides that are added, moved or deleted instead of being removed. The slide check warns when a page number typed on a slide no longer matches its place.

## [0.39.0] - 2026-12-01

### Added

- **Kantor:** Qualitative coding gains links, sets and concept maps: link codes, passages, cases and memos with a relation such as "contradicts" and a note, group transcripts or cases into sets that filter every table and the report, and lay codes, cases and memos out on a concept map exported as PNG or SVG and placed in the report. Code suggestions from Paparan AI can be accepted or rejected in the chat panel too, scanned PDFs open for coding areas of their pages, and a transcript's timestamps open its recording at that time.
- **Sheets:** CB-SEM: with MLR, MLM or WLSMV, invariance steps and nested models are compared by scaled chi-square differences, and a calculation is tested against the previous one when the models differ. Second-order factors, latent interactions by product indicators, Likert items mixed with continuous ones and compared across groups (WLSMV), and modification indices and a bootstrap with FIML are there too, each checked against lavaan.
- **Sheets:** PLS-SEM goes further: quadratic effects, moderated mediation with its index and conditional indirect effects, and CVPAT beside PLSpredict. PLSpredict and IPMA now also work on models with moderators or higher-order constructs. Multigroup analysis compares loadings, weights, R², indirect and total effects as well as paths, and FIMIX-PLS looks for hidden segments in the data.
- **Sheets:** Analyze now runs binary logistic regression, factor analysis (KMO and Bartlett, scree plot, varimax, promax or oblimin), two-way and repeated-measures ANOVA, and mediation and moderation in the style of PROCESS (bootstrap intervals, Johnson-Neyman). Durbin-Watson is judged against the dL and dU bounds with an exact p value, and a copied output table pastes into Word as a real table.

### Fixed

- **Sheets:** CB-SEM: Means and intercepts now shows On, locked, when FIML or a group column is used, since those analyses always estimate means.

## [0.38.0] - 2026-12-01

### Added

- **Kantor:** Qualitative coding fills its gaps: filter the transcript, segments, tables and report by coder and by case attributes (gender = P, semester >= 8); search every transcript and code all hits as the words, their sentence or paragraph in one step; see the transcript's bold, italic and headings; code PDFs (cited by page) and areas of PDF pages and pictures; review code suggestions from Paparan AI before they are applied; and compare coders with Krippendorff's alpha and segment-level agreement next to Cohen's kappa. Timestamps such as [00:12:30] in transcripts become clickable and appear in citations.
- **Sheets:** CB-SEM handles missing answers by full information maximum likelihood (FIML), estimates means and intercepts, and tests scalar and strict invariance across groups with construct mean differences. Parameter labels hold parameters equal or fix them, an indicator can load on two constructs, and robust MLR and ordinal WLSMV (polychoric correlations for Likert answers) estimators join ML.

## [0.37.0] - 2026-11-30

### Added

- **Kantor:** Qualitative coding for interview, FGD and open questionnaire answers: import transcripts, select text and apply codes with coloured coding stripes, group codes into categories and themes, write memos, and export the codebook, code by participant and co-occurrence matrices, and a thematic analysis report with quotes for Chapter 4. Projects exchange with NVivo, ATLAS.ti and MAXQDA as REFI-QDA files, and two coders' work can be merged and compared with Cohen's kappa.
- **Sheets:** CB-SEM, the analysis AMOS and LISREL do, now runs in Sheets next to PLS-SEM: draw a confirmatory factor analysis or a structural model with error terms and two-headed arrows, estimate it by maximum likelihood and get AMOS's tables (estimates with C.R. and P, fit indices from chi-square to RMSEA and CFI, construct reliability, AVE, HTMT, normality, Mahalanobis outliers and modification indices). A modification index can be drawn as a correlated error with one click, a bootstrap tests indirect effects with bias-corrected intervals, and the results export as a report in English or Indonesian.

## [0.36.0] - 2026-11-30

### Added

- **Sheets:** PLS-SEM models can now have moderation (interaction terms with simple slopes), higher-order constructs (repeated indicators or two-stage), and report each mediation as full, partial or none. New analyses: PLSpredict, the importance-performance map (IPMA) and multigroup analysis with MICOM.
- **Sheets:** Import Questionnaire (Analyze menu) turns a Google Forms or Microsoft Forms export into analysis-ready data in one step: it recognises timestamps, emails, names, demographics, checkbox questions and Likert items on Indonesian and English scales, names the items by construct (X1.1, X1.2, Y.1), suggests reverse-coded items and flags duplicate submissions, identical answers to every item and very fast respondents without deleting anything. The coded data and a codebook are added as new sheets, and Validity, Reliability and Compute Total Score offer the constructs with one click.

## [0.35.0] - 2026-11-30

### Added

- **Docs:** Make Defense Slides turns a skripsi, tesis or thesis into a first draft of its defense deck, opened in Slides: cover, background, research questions, objectives, theory and hypotheses, method, results with the thesis's own tables, figures, charts and equations, conclusion and recommendations. Choose the language, the look and about how many slides; the thesis's paragraphs go to the speaker notes.

## [0.34.0] - 2026-11-29

### Added

- **Docs:** Thesis format for skripsi, tesis and theses: start a new thesis from a template with the front matter, five chapters, contents, lists of tables and figures and a bibliography, apply a campus's format to an existing document in one step, and check it against the guide (margins, fonts, spacing, headings typed as plain text, chapters on new pages, captions, references, citations and page numbers) with fixes. Applying a format keeps your own headers and footers (only the page number is placed), keeps the title page, the approval page and tables single spaced, fits tables and pictures wider than the new margins, and moves captions to the right side of their tables and figures. The checker also looks at equation numbers, appendix numbers and the bibliography's order. Formats can be edited, saved and shared as files.

## [0.33.0] - 2026-11-29

### Added

- **Kantor:** Version history for .docx, .xlsx and .pptx files: every save keeps a version, and the Versions tab beside Details lets you open, compare, restore and name earlier versions. Compare shows what changed between two versions (Docs as tracked changes, Sheets as coloured cells with a list of changes, Slides with a summary slide), also against any other copy with Compare with File. When an older copy, a newer copy or a copy edited in another program is opened, a bar says so. Import Versions from Folder turns a pile of copies like FINAL, revisi and (1) into one history.
- **Paparan AI:** Paparan AI and MCP clients can read a document's version history and compare two versions, to answer questions like what changed since the version sent on Monday. They only read the history; restoring stays your choice.

### Fixed

- **Kantor:** The password box for protected files now has the cursor in it when it opens, so you can type the password right away.
- **Docs:** Editing a numbered equation now shows its number in a field of its own and keeps it numbered as Word does, and the equation window opens next to the equation instead of covering the top of the page. Symbols with a subscript inside brackets, such as var(ε_i), no longer come back with an empty base, and the sum, slash and caret spacing around equations is tidier. Reports without a Heading 1 no longer print an error in the header.
- **Sheets:** A macro's AutoFit now gives columns the same widths as double-clicking a column edge, so totals and other bold numbers no longer turn into #### after a macro fits the columns.
- **Sheets:** Pictures turned or flipped in .xls and .ods workbooks, and turned groups in .xls workbooks, now appear turned as they do in Excel. Shapes in .xls workbooks turned exactly 45° keep their proper size.
- **Sheets:** Shapes in .xls workbooks saved by LibreOffice now appear: cylinders and other shapes LibreOffice writes as drawn paths were left out before. Turned shapes and pictures in those workbooks, and groups turned as a whole in .xls workbooks, now sit and turn as they should.

## [0.32.0] - 2026-11-29

### Added

- **Kantor:** What's New shows what changed in each release, grouped by app, in English or Indonesian. Open it from Ctrl K → What's New or by clicking the version in the status bar. A dot on the version marks a release you haven't read yet, and after an update Kantor opens What's New once by itself.

## [0.31.0] - 2026-11-29

### Added

- **SPSS-style statistics** for theses and surveys, without SPSS: `kantor stats run` and the MCP tool `stats_run` run
  descriptives and frequencies, item validity (item-total r against the r table), reliability (Cronbach's alpha with
  Item-Total Statistics), Pearson and Spearman correlations, normality tests (Kolmogorov-Smirnov with the Lilliefors
  correction and SPSS 26's one-sample Asymp. Sig., Shapiro-Wilk), multiple linear regression with the classical
  assumption tests (Durbin-Watson, tolerance and VIF, normality of residuals, Glejser, Breusch-Pagan), one-sample,
  independent (with Levene) and paired t-tests, one-way ANOVA with Tukey HSD, chi-square crosstabs with Fisher's exact
  test and Cramer's V, Mann-Whitney, Wilcoxon and Kruskal-Wallis, on a workbook, CSV file or inline data. Results use
  SPSS's tables and names, and follow SPSS where it differs from R (docs/stats-json.md, decision 0009).
  - Likert answers are recoded on the way in: "Sangat Setuju" ... "Sangat Tidak Setuju", SS/S/N/TS/STS, frequency and
    satisfaction scales, English answers or a custom map, with reverse-coded items; `scores` adds the totals.
  - Checked against R to 10^-6 and against SPSS's own printed output for the UCLA hsb2 examples.
  - **Sheets: Analyze** (toolbar, command palette) runs them from SPSS-like dialogs: the data's columns on the left,
    Dependent, Independent(s), Grouping Variable, Items and the other boxes on the right (arrow buttons, double click
    or drag), the analysis' options below, the last choices kept per workbook. Menus follow SPSS (Descriptive
    Statistics, Scale, Correlate, Regression, Compare Means, Nonparametric Tests, Crosstabs), regression has check
    boxes for the assumption tests, and **Uji Asumsi Klasik** runs normality of residuals, VIF, Glejser and
    Durbin-Watson in one go.
  - **Output tab** in the sheet tab bar, like SPSS's Output Viewer: the runs in order with an outline, SPSS-style
    tables (Sig. printed as `.000`, footnotes such as "a. Dependent Variable: Y"), values past the usual thresholds
    marked (invalid items, alpha below 0.60, VIF of 10 or more), and an interpretation line per test in English or
    Indonesian ("Data berdistribusi normal karena Sig. 0,200 > 0,05"). Numbers use the workbook locale's decimal
    mark. The output is saved in the workbook with the data each analysis ran on, so it reopens unchanged.
  - **Recode Likert Answers** finds the scale of the text answers, writes numbers (with reverse-coded items) to a new
    sheet or new columns; **Compute Total Score** proposes one total per construct (X1_1, X1_2 ... → X1) as formulas.
    Both are one undo step.
  - Tables can be copied, inserted as a new sheet or exported as a workbook; **Export ▸ Report** writes an APA-style
    .docx in Indonesian or English in the order of a thesis' results chapter (validity, reliability, respondents,
    descriptives, classical assumptions, regression with t, F and R², other tests, hypotheses accepted or rejected).
    **Explain results** hands the analyses and their data to Paparan AI.

### Changed

- **Notes:** on wide panes the margins beside the text column take the desk colour, so a note reads as a page.
- **Notes:** the Files pane builds only the rows in view, so big vaults scroll smoothly.
- **Title bar:** the split right and split down buttons show two columns and two rows (from the Lucide set), not panel
  icons.

### Known gaps

- Statistics: Copy pastes a table as plain text (tab-separated), so it lands in Word as text; use Insert as new sheet
  or the .docx report. Durbin-Watson is read with the 1.5–2.5 rule of thumb (no dL/dU table yet). Not there yet:
  logistic regression, factor analysis (KMO, Bartlett), repeated-measures and factorial ANOVA, mediation and
  moderation (PROCESS), Tukey's homogeneous subsets.

## [0.30.2] - 2026-11-29

### Fixed

- **Sheets: shapes and groups turned by 90° are drawn upright again** ([#3](https://github.com/dzulfikar08/kantor/issues/3)).
  Excel saves an object turned by more than 45° and less than 135° (or 225° to 315°) in its box turned a quarter;
  Kantor turned it a second time, so a shape turned 90° lay flat, squeezed into the wrong box. Shapes, text boxes and
  groups now look as they do in Excel, on screen and in print.
- **Sheets: turned and flipped pictures** are drawn turned and flipped (they were always drawn upright), on screen, in
  print, and in sheets copied with Move or Copy.
- **Sheets: turned shapes from .ods files** are placed the way Excel places them, so they also look right in Excel
  after saving as .xlsx.

## [0.30.1] - 2026-11-29

### Added

- **Save to Cloud works on a new document** (Docs, Sheets, Slides) that was never saved on this computer: it goes
  straight to the cloud, and its tab is replaced by the cloud copy's.
- **Sign in again from the status bar.** When a OneDrive, Google Drive or single sign-on account's sign-in ends, the
  document's chip reads "Sign-in ended · Sign in again" and starts that account's sign-in. Afterwards its documents
  upload their waiting edits by themselves, with no Retry needed. Cloud Accounts marks an account whose sign-in ended.
- **Notes: spell check.** Misspelled words in a note get the same red wavy underline as in Docs, with suggestions, Ignore
  All and Add to Dictionary on right-click, and the same dictionaries and language setting. Code, links and web
  addresses, wiki-link targets, front matter and tags aren't checked. "Kantor" is never flagged.
- **Notes: tags.** `#tag` and `#nested/tag` in a note (not in code, not a heading's `#`, not `#123`) and `tags:` in its
  front matter are drawn as pills and listed in the vault's new Tags tab with how many notes have each; clicking a tag
  lists its notes. Search the vault for `tag:#name`. Front matter `aliases:` work as other names for a note in links
  and in `[[` completion.
  - Typing `#` and a letter lists the vault's tags, best match first, as `[[` lists notes (not in code, not a
    heading's `#`, not `#123`).
  - The Tags tab shows nested tags as a tree under their parents, which fold; a parent's count includes the notes
    with any tag under it, and clicking it lists them all.
- **Notes: changes made outside Kantor show up by themselves.** A vault watches its folder: notes created, changed,
  deleted or renamed by another app (a sync client, `git pull`, another editor) update the file list, links, tags and
  search. An open note with no unsaved edits reloads quietly; one with unsaved edits shows a bar, Changed on disk, to
  reload or keep yours.

### Changed

- Cloud Accounts asks before removing an account, and says where its password or sign-in was actually deleted from:
  the system keychain, or `cloud-keys.toml` when there is no keychain.
- With no cloud account yet, Open from Cloud names the providers this copy of Kantor can sign in to (Google Drive,
  OneDrive) as well as Nextcloud, OpenCloud and WebDAV.

### Fixed

- Docs: the ruler sat about 250 px left of the page in a tab opened by Save to Cloud or by "Reload the server's
  version", until you switched tabs. The page area's first size change asked for a redraw while the frame was still
  being drawn, and GPUI dropped that request. The same fix covers Slides, Notes and the Sheets toolbar width.
- A failed sync keeps its reason in the status bar while the document is still not synced; a later "Autosaved"
  status no longer hides it.
- A failed save names the document instead of its temporary file (`.tmpXXXX`).
- After "Reload the server's version" (or saving yours as a copy) in a cloud conflict, autosave no longer refuses the
  next edits with "changed on disk since it was opened": the reloaded file is what it compares against.
- Notes: after a note changed outside Kantor was reloaded (quietly, or with Reload on the Changed-on-disk bar), autosave
  no longer refuses it as "changed on disk since it was opened".

## [0.30.0] - 2026-11-28

### Added

- **Sheets: PLS-SEM, for survey research and theses.** Select the survey data and choose PLS-SEM… on the toolbar.
  - A model tab with a path diagram: tick or drag indicators to make constructs (reflective or formative), Shift+drag
    between constructs to draw paths. Indicators can be moved and put on any side; fit to view, zoom, auto layout,
    undo.
  - PLS and consistent PLS (PLSc) with path, centroid or factorial weighting; bootstrap (5,000 subsamples by default)
    in the background with a Stop button, percentile and BCa intervals, one- or two-tailed tests.
  - Results on the diagram (paths with p values, R², loadings) and in tables: reliability (alpha, rho_A, rho_C), AVE,
    Fornell–Larcker, HTMT, cross-loadings, VIF, R², f², indirect and total effects, SRMR and NFI. Values past the usual
    thresholds are flagged.
  - Export an APA-style report (.docx, English or Indonesian) or all results (.xlsx), insert the results as a sheet,
    or let Paparan explain them. The model is saved inside the workbook.
  - Checked against seminr and cSEM (to 6 decimals) and SmartPLS 4 (14 textbook models, to the 3 decimals it prints).
  - `kantor pls run|check|schema`, MCP `pls_run` and a `pls` tool for Paparan AI.
- **Docs: citations from Zotero.** Insert Citation picks from Zotero (Better BibTeX's picker, or a search of the
  library), Insert Bibliography, Refresh Citations and Citation Style (APA, IEEE, Harvard, Chicago, Vancouver, MLA;
  Indonesian or English). Citations are written the way Zotero's Word plug-in writes them. Without Zotero, sources can
  be imported from .bib, RIS or CSL-JSON into the document.
  - Citations from Zotero, Mendeley Desktop, Mendeley Cite, Word and EndNote are shown and kept unchanged on save.
  - `kantor docs citations list|refresh|style|import`; docs JSON takes `{cite:key@page}`, cite runs and a
    bibliography block.
- **Equations in Docs and Slides.** Word equations are typeset (fractions, scripts, roots, sums and integrals,
  matrices, cases, aligned rows, accents, braces, boxes), on screen and in PDF. Insert Equation (Alt+= in Docs) takes
  LaTeX or `a/b`-style input with a live preview and a symbol palette; double-click an equation to edit it. Equations
  are saved as Word equations, so they stay editable in Word; unedited ones are saved unchanged. Docs and slides JSON
  take `$…$`. Kantor's own math layout with the STIX Two Math font (about 2 MB).

### Fixed

- PDF export drew text with a vertical glyph offset (now: equations) upside down.
- Slides draws tab leaders.

### Known gaps

- Citations have only been checked against Zotero itself and LibreOffice, not yet in Microsoft Word with Zotero's
  plug-in. Please report anything odd.
- PLS-SEM: no higher-order constructs, multigroup analysis, IPMA or PLSpredict yet.
- Equations: no `\newcommand`, colours or line breaks inside long inline equations; always drawn with STIX Two Math.

## [0.29.0] - 2026-11-28

### Added

- **Notes: a folder of notes as a vault.** Open a folder from the palette (Open Folder as Vault…) or with the Files
  button on a note: the folder's notes are listed beside the note as a tree, and a folder with Obsidian's settings
  opens as a vault by itself.
  - `[[Wiki links]]`: `[[Note]]`, `[[Note|shown text]]`, `[[Note#Heading]]`. A click follows a link (Ctrl+click while
    its line is being edited); a link to a note that doesn't exist yet is drawn faded and makes the note when
    followed. Typing `[[` lists the vault's notes (and `Note#` its headings) to choose from.
  - Backlinks: the notes that link to this one, with the lines they do it on, and the notes that name it without a
    link.
  - Renaming a note updates every link to it in the vault, changing only the link text in each file; the dialog says
    how many notes change first, and Undo Rename puts it all back.
  - Search in the vault (Ctrl+Shift+F) and a graph view (Ctrl+G): every note and link as a moving graph, drawn by
    Kantor itself. Pan, zoom, drag notes, click one to open it, or show only the current note's neighbourhood.

### Changed

- Docs: floating pictures, pictures in headers, footers and text boxes are decoded in the background at the
  size they're shown, like other pictures, and pictures far from the screen are let go even after scrolling stops.
  Scrolling the whole 1,100-page thesis now settles at about 720 MB, down from 1.1 GB. Printing and PDF export still
  use the full pictures.

### Fixed

- Notes: the caret blinks; italic text shows slanted when the interface font has no italic of its own.
- Save as Word document keeps strikethrough in checked tasks, quotes and table cells, and formatting in quotes and
  table cells. Make Slides puts the note's pictures and tables on slides.

## [0.28.1] - 2026-11-28

### Changed

- **Long documents in Docs are fast.** Measured on three generated 1,100-page documents (a contract with sections
  and cross-references, a thesis with 540 pictures and 1,251 footnotes, a reviewed file with about 2,700 tracked
  changes and 964 comments):
  - Typing: a key shows in 7–47 ms, down from 0.4–5 s. Only the paragraph being edited is laid out again.
  - Enter, joining paragraphs, paste and undo: 35–60 ms, down from 0.25–6 s. Pages before the edit are reused, and
    laying out stops as soon as the pages match the old ones again. Paragraphs with footnotes, floating objects,
    tracked table rows or text a `STYLEREF` header shows take the same quick path.
  - Opening: the first page shows in under 1.2 s (the thesis took up to 13 s). The rest is laid out in the background
    on several threads; meanwhile the status bar says "of N, counting…", the pages you scroll to are laid out first,
    and pages not ready yet show as outlines.
  - Scrolling: 8–23 ms of work per frame, down from 210–490 ms. Pictures are decoded in the background at the size
    they're shown, ahead of scrolling.
  - Find searches long documents in the background: 15–25 ms per key typed, with results filling in after.
  - Save writes in the background, and a long reviewed document no longer takes ~45 s (a pass in the .docx writer
    went from quadratic to linear). Recovery copies are written in the background too.
  - Word counts, spelling, review marks, comments and highlights are kept between keystrokes or limited to the
    visible pages instead of being worked out for the whole document on every key or frame.
- Privacy policy: a section on Google Drive and OneDrive (what Kantor can reach, the sign-in token, removing access),
  also at <https://kantor.paparanai.id/privacy/>.

### Fixed

- Docs: pressing Enter in the Find bar no longer also splits the paragraph at the selected match.

## [0.28.0] - 2026-11-28

### Added

- **Notes**, a Markdown editor and viewer (`.md`, `.markdown`): *New Note* (start screen, palette), Open, *Open with*
  Kantor, drops, recent files, autosave and recovery copies like the other apps. Live preview as Obsidian's: each line
  is drawn formatted (headings, bold, italic, strikethrough, inline code, links, bullets and numbers, task check boxes
  you can click, quotes, rules, code blocks, tables as grids, pictures from relative paths) with its Markdown hidden,
  and the lines the caret is on show as typed. *Source Mode* shows every line as typed, *Reading View* (`Ctrl E`)
  formats every line and isn't editable. The file is the document: an unedited note saves byte for byte (line endings,
  byte-order mark and last line break kept), and edits change only what was typed. `Ctrl B` / `Ctrl I` / `Ctrl K` (with a selection; else it
  is the palette) wrap the selection, Enter continues lists, quotes and task lists (and ends an empty item), Tab and Shift+Tab indent
  list items, a pasted or dropped picture is saved in `attachments/` next to the note and linked, Find & Replace,
  undo, input methods. *Save as Word Document…*, *Save Note as PDF…* and *Make Slides from Note…* (a slide per
  heading) build through Kantor's own document and deck builders; `kantor convert note.md note.docx|pdf|pptx` does
  the same without a window, and the MCP server reads and edits open notes (`notes_read`, `notes_write`,
  `notes_replace`).
- **Macro Editor** in Sheets (Alt+F11, *Macro Editor* in the palette, *Edit* in the Macros dialog): the workbook's
  modules on the left (ThisWorkbook, sheets, modules, class modules, UserForm code, JavaScript), code with colours,
  line numbers, undo and Find on the right. Insert, rename and remove modules; **F5** runs the Sub the cursor is in;
  code that doesn't compile is listed with its line and doesn't run. Saving a `.xlsx` with new VBA offers `.xlsm` as
  Excel does. Code you type yourself runs without Enable Content; a file that arrived with macros still asks first.
- VBA **events**: `Workbook_Open`, `BeforeSave`, `BeforeClose`, `Worksheet_Change`, `SelectionChange`,
  `BeforeDoubleClick`, `BeforeRightClick`, `Activate`/`Deactivate` and more, `WithEvents`/`RaiseEvent`,
  `Application.OnTime` and `Application.Run`. Module variables keep their values between runs, as in Excel.
- **UserForms**: forms saved by Excel show as real dialogs (text boxes, combo and list boxes, check boxes, option
  buttons, frames, buttons, labels) with their event code, modal or modeless.
- More of Excel's objects for macros: charts, shapes and pictures, pivot tables, tables (`ListObjects`), comments,
  hyperlinks, data validation, conditional formats, page setup and page breaks, `ExportAsFixedFormat` to PDF,
  `Workbooks.Open`/`Add`/`SaveAs`/`Close`, `AutoFit` measured with the cells' fonts, single border edges with
  `xlNone`. A macro that reads or writes a file outside the workbook's folder asks first.
- **JavaScript macros** on the same objects (`ActiveSheet.range("A1").value = 5`), kept inside the workbook (also in
  a plain `.xlsx`), listed and run like VBA macros, with the same Enable Content, Stop and one-step undo.
  `kantor sheets macros add FILE report.js` adds one. (Python scripts are kept and listed, but don't run yet.)

### Fixed

- A macro writing one formula over several cells (`Range("B14:D14").Formula = "=SUM(B2:B13)"`) moves its relative
  references per cell, as Excel does.

## [0.27.0] - 2026-11-27

### Added

- Sheets runs VBA macros. A workbook with macros opens with them off and a bar says so; **Enable Content**
  turns them on for that window. **Macros** (View ▸ Macros…, Alt+F8) lists them with their code, and **Run**
  runs one: `Range`, `Cells`, `Worksheets`, `Offset`, `End(xlUp)`, copy and paste, Find/Replace, Sort,
  AutoFilter, formatting and `WorksheetFunction` work, a whole run undoes with one Undo, MsgBox and InputBox are
  real dialogs, a long run can be stopped, and an error shows Excel's "Run-time error" message with the line.
  Buttons and shapes with a macro assigned run it on click, and VBA functions used in cells (`=MyTax(A2)`)
  calculate while macros are on (`#NAME?` while off, as in Excel). Not yet: events such as `Workbook_Open`,
  UserForms, other workbooks.
- `kantor sheets macros FILE` lists a workbook's macros and prints their code; `kantor sheets macros run FILE
  --macro NAME --out OUT.xlsm` runs one. The MCP `sheets_macros` and Paparan AI `macros` tools read macros
  but never run them.
- Cloud: OneDrive and Google Drive accounts, Save to Cloud, and cloud autosave.

### Fixed

- REGEXTEST, REGEXEXTRACT and REGEXREPLACE take Excel's optional arguments (`case_sensitivity`,
  `return_mode`, `occurrence`), accept lookahead, lookbehind and backreferences, and work over ranges, so
  `FILTER(A:A, REGEXTEST(A:A, "^INV-"))` works. REGEXEXTRACT's default mode gives the whole match, as Excel does.
- Formulas calling a function Kantor doesn't know keep the name's case (`=MyTax` no longer becomes `=mytax`).

## [0.26.2] - 2026-11-27

### Fixed

- Accept All and Reject All (Review, and `accept_changes`/`reject_changes` in `kantor docs edit`) now also resolve
  tracked changes inside text boxes; before, they stayed. `kantor docs list` (`tracked_change_count`),
  `kantor docs check` and the Review count include them, and `accept_changes` reports changes left anywhere.

## [0.26.1] - 2026-11-27

### Fixed

- `find_replace` and `format` in `kantor docs edit` (and the MCP `docs_find_replace`) also go through text boxes
  (in the body and in headers and footers) and footnotes and endnotes, tracked with `--track`; `"in": "notes"`
  picks the notes only, and `body`/`headers` now include their text boxes.

## [0.26.0] - 2026-11-27

### Fixed

- `kantor docs edit --track AUTHOR` (and the MCP docs tools with Track Changes on) now tracks `replace_paragraph`,
  `insert_paragraphs` and `delete_paragraphs`: before, only `find_replace`, blocks and style changes were tracked
  and these three went in as plain edits. Rejecting gives the original paragraphs back; inserted list items still
  continue the list before them.
- `find_replace` and `format` in `kantor docs edit` (and the MCP `docs_find_replace`) now go through the headers
  and footers too, as Word's Replace All does, tracked with `--track`; `"in": "body"` or `"headers"` limits them.
  A line break in the replacement is a line break in the same paragraph, so one placeholder can hold a two-line
  letterhead.
- Sheets: AutoFit Column Width measures each cell in the font it's drawn in, so bold from a PivotTable's grand
  total, a table style or conditional formatting is counted (the bold total row was cut off before).
- Sheets: a number too wide for its column no longer shows cut off with an ellipsis (`3...`). As in Excel, a
  General number first loses decimals or turns scientific, otherwise the cell fills with `#`; the grid and
  `kantor sheets check` decide it the same way.
- Sheets in Indonesian: the formula bar no longer shows English month names for dates, and new sheets (Add Sheet,
  a PivotTable on a new sheet) are named "Lembar1", "Lembar2"… instead of "Sheet1".

### Added

- `kantor docs list` gives `tracked_change_count`, counting the changes in headers, footers and notes too (the
  `tracked_changes` list is the body's and stops at 500); `kantor docs check` counts those as well.
- Sheets: dates typed with month names become dates, as in Excel: "15 Des 2026", "Dec 15, 2026", "15-des-26",
  "Dec 2026" (Indonesian names with the Indonesian interface, English ones always). Text such as "Mei Ling" or
  "Mar 2026 report" stays text. A date cell with a month-name format shows that way in the formula bar
  ("15 Desember 2026"); other date cells show the short date ("15/12/2026"), and Enter keeps the date and format.
- `kantor sheets check` notes General numbers shown rounded in a narrow column (`number_rounded`, info): the cell,
  its stored value, the text shown and the column width that shows it in full.

## [0.25.2] - 2026-11-26

### Changed

- Paparan AI no longer mistakes the page numbers Kantor draws under each page of a contact sheet for text in the
  document.
- Paparan AI jobs cost less. The model's reasoning from one step goes back with it to the next, so it carries on
  from its plan instead of working it out again (reasoning is paid as output). A whole JSON file the model wrote
  stays in the conversation in a job of normal size: with a placeholder in its place, the model took the write for
  a failed one and wrote the file again. The agent is asked to read what it needs in one step, write and build in
  the next, and fix with small patches, and the prompt cache is kept on the last step.
- When a build fails, Paparan AI gets every problem in the JSON at once (wrong keys, wrong types, missing keys,
  with where they are), instead of one error per build.
- `kantor sheets build` takes a sheet's rows from a CSV file next to the JSON (`"csv": "data.csv"`), numbers and
  dates typed as `kantor convert` reads them, so Paparan AI copies your data into a workbook without retyping it.

### Fixed

- Paparan AI's reasoning was recorded twice when a server sent it under both of its usual names.

## [0.25.1] - 2026-11-26

Paparan AI jobs finish, cost less and answer in your language.

### Changed

- Paparan AI jobs finish. A job no longer stops empty-handed at its step or credit limit: it hands over the files it
  made that pass their check, and says it reached the limit. Check warnings no longer hold a job up: `finish` needs 0
  errors, and the warnings left are listed at the end of the summary. Near the limits the agent is told to wrap up
  with what it has, and its last step can only finish.
- Paparan AI jobs cost less: the model reasons more briefly (about half the hidden reasoning, which is paid as
  output), jobs get 24 steps instead of 40, the skills ask for one round of fixes and one look, and old results are
  trimmed less often so more of each step is read from the cache.
- Spending limits stop inside a step: when little budget is left, the next reply is capped to what remains instead
  of running a whole large step over the limit. In Paparan AI Chat a request may spend up to 500 credits (a
  follow-up gets its own 500), and the usage line shows credits instead of dollars.
- `kantor agent run --provider paparan` counts its budget in credits (`--max-credits N`), and takes `--reasoning
  low|medium|high|none` (low by default with Paparan AI).
- Paparan AI answers in your language: an Indonesian request gets Indonesian notes and summary, even though the
  skills are written in English, and an English request gets English documents even when the data is Indonesian.
- Charts made by `kantor sheets build`, the Sheets editing tools and Insert Chart have a white chart area with a
  light border, as in Excel, so their text stays readable on Kantor's dark grid.
- With your own key or Ollama and no local skill folder, Paparan AI Chat says that decks, documents and workbooks need
  Paparan AI and offers Sign in, instead of an unknown-skill error. Local skill folders (`~/.claude/skills`,
  `ai.skills_dir`) keep working.

### Fixed

- `kantor sheets check` reported a correct row total (`=SUM(B5:I5)`) as missing a number when the row's label was a
  date (months in the first column): a date beside amounts now counts as the row's label.

## [0.25.0] - 2026-11-26

Paparan AI Chat: describe a deck, document or workbook, attach your files, and an agent builds it in Kantor, checks it and hands back the file.

### Added

- Paparan AI Chat, a panel on the right (the sparkle button in the tab strip, or *Paparan AI Chat* in the command
  palette). Type a request and attach source files (paper clip, or drop them on the panel); the job kind (deck,
  document, workbook) is guessed from the words and files, or picked. An agent builds or fixes a native .pptx, .docx or
  .xlsx with Kantor's own tools, runs the check commands, looks at rendered pages, and finishes with the output files
  (Open in a tab, Reveal). Each step shows in the list: the model's text, tool calls (click for the result), the
  pictures it looked at, credits or tokens used. Follow-ups continue the same job and folder; Stop ends it after the
  current step. Every job gets its own work folder, and attached files are copies that are never overwritten.
- With Paparan AI as the provider, jobs use Paparan AI's own deck, document and workbook skills and its
  `paparan-agent` model, paid with credits; signed out, out of credits or offline, the panel says so and offers Sign in,
  Top up or Try again. With your own OpenAI-compatible key or Ollama, jobs run on that model and read the skills
  from local folders (`~/.claude/skills/paparan-deck|doc|sheet`, or `ai.skills_dir` in settings.toml).
- `kantor agent run` runs the same agent from a terminal (`--provider paparan --skill deck|doc|sheet`, or any
  OpenAI-compatible API with `--base-url`/`--model`, `--json` events, spending limits). See `docs/paparan-agent.md`.
- `kantor sheets check` (and the `sheets_check` tool) finds text that doesn't fit where it prints, measured with the
  fonts the PDF and PNG use (`text_cut_off`: wider than its merged cells, blocked by a full neighbour, cut at the page's
  edge, taller than its row), numbers shown as `####` (`number_hashes`), content outside the print area
  (`outside_print_area`), charts and pictures split by page breaks (`split_by_page`), and bar or column charts of
  categories not sorted by value (`unsorted_bars`, info).

### Fixed

- Paparan AI deck jobs: the deck skill sent by Paparan AI was cut off at 64 KB and failed to load ("can't fetch the
  paparan-deck skill").
- Paparan AI sign-in: the account's device list and the Connect page show the computer's name instead of
  "Kantor on Kantor on …".

## [0.24.0] - 2026-11-25

A real slide show with presenter view, light mode, Paparan AI, and command-line tools that let AI agents build and check decks, Word documents and workbooks.

### Added

- Slides: a real slide show. `F5` / `Shift F5` open a borderless fullscreen window with only the slides
  (letterboxed on black); with two or more displays it goes on the one that isn't the editor's, and a presenter view
  fills the editor's display: the current slide, the next one, speaker notes (scrollable, larger or smaller text), an
  elapsed timer with pause and reset, the clock, "Slide X of Y", a strip of every slide to jump to, black and white
  screen, pointer tools, *Swap displays* and *End show*. With one display, `Alt F5` starts in the presenter view and
  switches between it and the slides during the show. PowerPoint's keys work (next / previous, `Home` / `End`, a slide
  number then `Enter`, `B` / `W`, `G` for all slides, `Esc`), hidden slides are skipped, and a black "End of slide
  show" screen follows the last slide. Pointer tools: laser pointer (`Ctrl L`, or hold `Ctrl` and drag), pen
  (`Ctrl P`, six colours), highlighter (`Ctrl I`), eraser (`Ctrl E`, removes whole strokes) and `E` to erase the
  slide's ink; ink drawn in either window shows in both and stays on its slide until the show ends. A toolbar appears
  at the bottom left of the slides when the mouse moves; it and the pointer hide after two seconds without moving.
- Slides: the slide show plays transitions and builds. Transitions: fade, push, wipe, split, cover, uncover, box and
  through black (PowerPoint 2010+ transitions are read too; the ones Kantor can't draw fade). Builds: per-click
  entrances and exits (appear, fade, fly, wipe, split, zoom, float), by shape or by paragraph, with *With Previous* /
  *After Previous*, delays and the slide's "advance after" time. A click during an animation ends it, going back shows
  the previous step without animating, and jumping to a slide (number, grid, strip) goes there without a transition.
  The presenter view shows the current slide as built so far and, under *Next*, what the next click shows (the next
  build step or the next slide). `.odp` slide transitions are kept when opened (as PowerPoint's closest transition).
- **Light mode** (Fixes #1): Kantor Light and Kantor Dark themes, and *Follow System*, which picks one of them from the system's light or dark setting and switches when the system does (Windows, macOS, Linux through the desktop portal). New palette commands *Theme: Light*, *Theme: Dark* and *Theme: Follow System*; the theme picker lists them first.
- Paparan AI, a hosted AI provider: sign in with a Paparan account (a code confirmed in the browser), see the plan and
  credits left in *AI Settings*, and use every AI feature without an API key; *Top up* opens the payment page when
  credits run out or low. Your own API key and Ollama stay free with every feature.
- `kantor slides build` makes designed decks from JSON: looks (`editorial`, `swiss`, `mono`) with the brand colour and
  fonts as overrides, text styles, header and footer, ready-made components (stat cards, cards, steps, timeline,
  callout, numbered list, comparison, table), Lucide icons, transitions, and real charts from data with an embedded
  workbook. `kantor slides check` finds layout problems (text that doesn't fit, overlaps, off-slide shapes, low
  contrast) and `build --check` runs it right away. MCP: `slides_check`, `slides_add_chart`.
- `kantor docs build|list|edit|check|schema`: Word documents from JSON with the `report`, `proposal` and `letter`
  presets (cover, contents, numbered headings, real Word styles, headers and footers, light markdown, footnotes,
  cross-references, tables with totals, charts, landscape sections); `edit` changes an existing `.docx` (optionally
  as tracked changes) and `check` finds layout and content problems. MCP: `docs_build`, `docs_edit`, `docs_check`.
- `kantor sheets build|list|edit|check|schema`: workbooks from JSON (cells and formulas, formats, tables, charts,
  conditional formats, validations, pivots, defined names, page setup, `show_gridlines`); `edit` applies a list of
  operations to an existing `.xlsx` (write ranges, convert text to numbers or dates, trim, remove duplicates, add
  sheets, tables, charts and pivots, among 40 tools); `check` audits a workbook (formula errors, typed totals, totals
  that miss rows, numbers stored as text, inconsistent formulas and more). MCP: `sheets_list`, `sheets_check`,
  `sheets_edit`, `sheets_build`.
- `kantor convert --to png` renders `.pptx`, `.docx` and `.xlsx` to PNG pages (`--slide`, `--page`, `--width`), and
  `--contact-sheet` puts every page on one image, so an AI agent can look at what it made.
- Docs: headings keep with the paragraph after them; inline charts are drawn and table cell shading shows in PDF and
  PNG output.

### Changed

- The default theme is *Follow System* everywhere except Linux with Omarchy, which keeps following the Omarchy theme. A saved *Follow Omarchy* on a machine without Omarchy now follows the system, and *Follow Omarchy* is only offered where Omarchy is installed. On macOS the title bar matches the theme's light or dark look.
- Status colours (warnings, unsaved dots, sync and signature states) are darkened where a light theme's colour would be hard to read.

### Fixed

- Charts made from data show the values' number format on the value axis and in data labels (`5,200,000` instead of
  `5200000`), in Kantor and in Excel.
- Slides: the *Speaker notes* button had no icon.

## [0.23.0] - 2026-11-23

Password-protected Office and OpenDocument files open, and stay protected when saved.

### Added

- Password-protected Office and OpenDocument files open: Kantor asks for the password of an encrypted `.docx`,
  `.xlsx`, `.pptx` (Office's Agile and Standard encryption) or `.odt`, `.ods`, `.odp` (LibreOffice's AES and
  Argon2id encryption, and OpenOffice's Blowfish), and saves the document protected with the same password
  (Office 2013+ encryption, which Office and LibreOffice open). The password is kept only in memory; protected
  documents get no recovery copies (autosave still works). `kantor convert --password` (or
  `KANTOR_OFFICE_PASSWORD`) converts them, with `--keep-password` to keep the output protected, and the MCP
  server's `open_document` takes a `password`. Old `.doc`/`.xls`/`.ppt` encryption isn't supported yet.

### Security

- The `url` dependency is updated to 2.5.9 (RUSTSEC-2026-0592, a stack overflow on nested `blob:` URLs).

## [0.22.0] - 2026-11-23

Kantor opens OpenDocument text and presentations from LibreOffice, OpenOffice and Google Docs/Slides, and can be
built for the Mac App Store (not on the store yet).

### Added

- Docs opens OpenDocument text (`.odt`, `.ott`, `.fodt`) and Slides opens OpenDocument
  presentations (`.odp`, `.otp`), as unsaved copies that save as `.docx` / `.pptx`, the way
  `.doc` and `.ppt` open. Text, styles, lists, tables, sections, headers and footers, pictures,
  footnotes, comments and tracked changes come over from `.odt`; masters, placeholders, text,
  shapes, fills, pictures, tables, groups, speaker notes and hidden slides from `.odp`. What is
  left out shows in the status bar. `kantor convert` takes them too (to `.docx`/`.pptx` or
  `.pdf`), and the installers register Open With for them.
- A Mac App Store build of Kantor (`scripts/build-mas.sh`, cargo feature `app-store`; see
  docs/app-store.md). It runs in Apple's App Sandbox: it remembers the files and folders you
  choose so your last session, Recent files, Batch folders, mail-merge data sources and
  certificate files open again later, and asks with "Grant File Access" when it needs a file
  it can't use yet. It is updated by the App Store, signs with smart cards through the
  keychain instead of token modules, and leaves out the command-line file tools (`kantor mcp`
  works). The download from kantor.paparanai.id is unchanged.

## [0.21.1] - 2026-11-21

Mail merge now matches Word's own output for Address Block formats with a country switch (the name gets its own
line, as in Word 365) and writes Word's "Уважаемый(ая)" in Russian greetings without a courtesy title.

### Fixed

- Docs mail merge: an Address Block whose format has no line break after the name now starts a new line there when it
  has a country rule, as Word does, and a Russian Greeting Line for a recipient with no title says
  "Уважаемый(ая) …" like Word instead of "Уважаемый …".

## [0.21.0] - 2026-11-21

Provider features work on password-protected PDFs: *Sign with Provider…* (and its Batch step) signs them by hash and
the signed copy keeps the password, and *Add e-Meterai…* can stamp an unprotected copy with the owner password,
refusing before anything is sent when a file can't be stamped, so no e-Meterai is spent on a request that would fail.

### Added

- PDF: Sign with Provider… and Batch's Sign with Provider step sign password-protected PDFs with the password the
  file was opened with (or the batch's password), and the signed copy stays protected. As with your own
  certificate, the open password works only when the file's owner allowed commenting or filling in forms; the owner
  password always works.
- PDF: Add e-Meterai… can stamp a password-protected PDF as an unprotected copy (*Stamp an unprotected copy*, with
  the owner password); the original stays protected. The copy can't get its password back without breaking the
  e-meterai, and signed protected files are refused. Batch's Add e-Meterai step has the same option, and
  `kantor pdf emeterai --unprotected-copy --password`. Everything is checked before the document is sent, so no
  e-meterai is spent on a file that would be refused.

## [0.20.0] - 2026-11-21

Kantor signs password-protected PDFs too, keeping their passwords and encryption, in the app, the command line and
Batch. Mail merge fills Word's Address Block and Greeting Line, with each country's address layout and Match Fields
that recognise Indonesian column names. And PDFs can get an e-Meterai or a certified signature through a licensed
provider's API (VIDA or Mekari Sign for e-Meterai, Xignature for signing) once you have an account with them; this
has been tested against the providers' documented APIs, not yet their live services.

### Added

- PDF: password-protected PDFs can be signed with your certificate (Sign with Certificate…, `kantor pdf sign
  --password`, and Batch), as Acrobat does. The file stays protected with the same password: the signature, the
  validation data (B-LT) and the document time stamp (B-LTA) are encrypted with the file's own protection (RC4,
  AES-128 or AES-256), and earlier signatures stay valid. With only the open password, the file's owner must allow
  commenting or filling in fields; the owner password always works.
- PDF Batch: a password for protected files (one for all, in the dialog or `--password`), or each file's own from a
  `Password` column of the fill step's table or `kantor pdf batch --passwords TABLE`; never saved. Steps the owner's
  restrictions don't allow with the open password are skipped and say so.
- PDF: the signature checker and `kantor pdf verify --password` check password-protected PDFs.
- Docs mail merge: *Address Block…* and *Greeting Line…* on the Mailings bar insert Word's `ADDRESSBLOCK` and `GREETINGLINE` fields, with a preview of each recipient as in Word's dialogs, and merging fills them in as Word does: the name format, company, country only when it isn't your own, and addresses laid out by the destination country (United States, United Kingdom, Indonesia, Germany, France, Japan, Australia and more). Greeting lines fall back to "Dear Sir or Madam," (or your choice) when a recipient has no name. Templates made in Word with these fields now merge completely, in the app and with `kantor docs merge`.
- Docs mail merge: *Match Fields…* says which columns of your list are the title, first and last name, company, address, city, postal code and country. Kantor guesses them from the column names, in English and Indonesian too (Nama, Alamat, Kota, Kode Pos, Provinsi, Negara), and saves your choice in the document as Word does.
- PDF: *Add e-Meterai…* stamps an Indonesian e-meterai (Rp 10.000) through your account at a provider: choose the document type, click where the meterai goes, and the stamped copy comes back from the provider and is saved as a new file. Works with VIDA's e-Meterai API and Mekari Sign.
- PDF: *Sign with Provider…* makes a certified electronic signature from your account at a licensed provider (Xignature): Kantor builds the signature and sends only the document's hash, so the document stays on your computer.
- PDF: *e-Sign Providers…* sets up those accounts. Credentials are kept in the system keychain, and nothing is sent to a provider until you allow it for that provider. Kantor checks every stamped or signed file before saving it: signatures already in the document must stay valid, or you're asked first.
- Batch: *Add e-Meterai* and *Sign with Provider* steps; `kantor pdf emeterai`, `kantor pdf sign --provider` and `kantor pdf providers` do the same from the command line.

### Fixed

- PDF signature checker: a visible signature added on a page that a named destination points to was reported as
  "Other change (Names)" and the earlier signature as invalid (seen on the ISO 32000 PDF).
- Docs mail merge: templates made in Word in another language (Dutch, Chinese, Russian…) kept their Match Fields
  only for columns whose name happened to be English; Word saves the matching by position with the field names
  translated, and Kantor now reads it that way (and writes it in Word's order).
- Docs mail merge: line breaks inside an Address Block's format (one line for the company, one for the name…) were
  lost, so the whole address came out on one line.
- Docs mail merge: a value on several lines (Alt+Enter in Excel, a quoted CSV field) lost its line breaks; values
  from a CSV file that start with `+` or `=` (phone numbers such as `+62 22 555 0101`) came out as a formula's result
  instead of as written.
- Docs mail merge: merging into one document gave pictures and shapes repeated ids (the Open XML SDK reported them;
  Word may repair the file).
- PDF: *Add e-Meterai…* and `kantor pdf emeterai` sent a password-protected PDF or one certified with no changes
  allowed to the provider before finding out it couldn't be stamped (which could use up an e-meterai); they now say
  so first. `kantor pdf sign --provider` takes `--password` for protected files (hash signing keeps them protected).

## [0.19.0] - 2026-11-20

Kantor signs PDFs with your own certificate (a .p12/.pfx file, a USB token or the system's store), as Acrobat does:
with a time stamp and long-term validation data, visible or invisible, keeping earlier signatures valid; Indonesian
government signatures (BSrE) now chain to a bundled root. Tools ▸ Batch… stamps, fills, numbers and signs a whole
folder of PDFs, also from the command line. Docs gets Word's mail merge (recipients from a spreadsheet, merge
fields, preview, one document or one PDF per person), and Slides and Sheets fill `{{Field}}` templates per row.

### Added

- PDF: *Sign with Certificate…* signs a PDF digitally with your own certificate, as Acrobat's "Use a certificate" does: a `.p12`/`.pfx` file, a USB token or smart card (PKCS #11), or the macOS keychain / Windows certificate store. The signature can be visible (in a box you draw or an empty signature field, with your name, date, reason, location and optionally your signature picture) or invisible, can certify the document, and can carry a time stamp and long-term validation data (PAdES B-T, B-LT). The signed copy is saved as a new file and earlier signatures stay valid. Your password or PIN is never saved.
- `kantor pdf sign` signs one or many PDFs from the command line (PAdES B-B to B-LTA, `--certify`, `--field` or `--page`/`--rect`, `--image`, `--tsa`, `--lt`, `--lta`).
- The signature checker now also trusts BSrE's OSD LU Kelas 2 root, so the certificate chain of Indonesian government documents signed through BSrE (the Ministry of Finance's regulations, for example) ends at a trusted root. Older ones can still show "Validity unknown": that root and its time-stamp authority expired in August 2026 and the files carry no long-term validation data.
- PDF: *Tools ▸ Batch…* runs the same steps on many PDFs at once: place a company stamp or a signature picture
  (on all, the first, the last or chosen pages; at a corner, the centre or the same spot as a stamp in the open
  document), fill in form fields from a CSV, Excel or JSON table with a row per file, add page numbers or a
  watermark, flatten annotations. Results go next to the originals with a suffix or into a folder, never over the
  originals; progress, Cancel and a result for every file (done, skipped and why, failed and why). Digitally
  signed files stay valid: their changes are added as an incremental update, and steps that would break the
  signature or that the certification doesn't allow are skipped. Password-protected files stay protected. A batch
  can be saved and opened again as a JSON file. Its last step can sign every file with your certificate (*Sign with
  Certificate*, the same choices as the dialog: visible on the first, last or a chosen page, in an empty signature
  field, or invisible; time stamp and LTV; certify): the password or PIN is asked for once when the batch starts and
  is never saved, and each file says whether it was signed or why not (a certified file that allows no more
  signatures, for example).
- `kantor pdf stamp` places a picture on many PDFs, `kantor pdf fill` fills their forms from a table (and
  `--list` shows a form's fields), and `kantor pdf batch steps.json` runs a saved batch on files and folders.
- Mail merge in Docs, as Word's Mailings tab: the toolbar's envelope button shows a Mailings bar. *Select
  Recipients* takes a workbook or CSV file (`.xlsx`, `.xls`, `.xlsb`, `.ods`, `.csv`); *Edit Recipient List* picks
  the sheet and header row, filters and sorts the rows and ticks who gets one; *Insert Merge Field*, *Highlight Merge
  Fields* and *Preview Results* (with the record arrows) work as in Word. *Finish & Merge* makes one new document
  with a section per recipient, one `.docx` or PDF per recipient named from a field (`{Name} - Offer`), or prints
  them all. Word's merge fields work: `MERGEFIELD` with its text and format switches, `IF` on merge fields, `NEXT`,
  `NEXTIF`, `SKIPIF`, `MERGEREC` and `MERGESEQ`, formulas and `COMPARE` on merge fields, `SET`, `ASK` and `FILLIN`
  (with their default answers) and `REF`s to them, in headers, footers and text boxes too, and blank lines from empty
  fields are left out. The data source, filter and sort are saved in the document as Word saves them, so the
  template opens in Word with its recipients.
- `kantor docs merge offer.docx staff.xlsx -o out/ --pdf --name "{Name} - Offer"` merges without a window (or
  `--single all.docx` for one document; without the data file the template's own data source is used), with
  `--sheet`, `--header-row`, `--where "Dept=Sales"` and `--sort`. `kantor slides merge` fills `{{Field}}` in a
  presentation (certificates, name cards) and `kantor sheets merge` in a workbook's cells (a cell holding just a
  number field keeps the number), one file per row, `.pptx`/`.xlsx` and/or PDF. The MCP server's `mail_merge` tool
  does the same for AI agents.
  `--list` shows a form's fields), and `kantor pdf batch steps.json` runs a saved batch on files and folders, signing
  steps too (`--password-file` or `--pin-file`, like `kantor pdf sign`).

### Fixed

- Docs: a number format's `#` places with no digit now show as spaces, as in Word (`{ = 9 + 6 \# $### }` is
  `$ 15`, and `\# "$#,##0.00"` gives `$ 150.00`).
- PDF: saving comments, a filled form or a signature onto a damaged PDF whose cross-reference table had to be
  rebuilt wrote an update that other readers (pyHanko, qpdf) could not follow back to the original. The update now
  lists every object, and signatures added after it chain to it.
- PDF: numbers in a page Kantor rewrites when saving onto a signed PDF keep all their digits (`595.32001` became
  `595.32`, which signature checkers such as pyHanko count as a suspicious change to the earlier signature).

## [0.18.0] - 2026-11-20

The PDF app gets comments, forms, Fill & Sign and image stamps such as a company stamp with a transparent
background, and digitally signed PDFs (an e-meterai, for example) stay valid when you add them. A new signature
checker shows who signed, whether the document changed since and whether the certificate is trusted, with
Indonesia's root built in (also `kantor pdf verify`). Agents can build whole decks: `kantor slides build deck.json`
and new MCP tools add shapes, pictures, tables and backgrounds. Bold and italic now work with fonts installed only
as variable fonts (Plus Jakarta Sans, Inter) on screen and in PDFs.

### Added

- Slides from JSON, for AI agents and scripts. `kantor slides build deck.json -o deck.pptx` writes a presentation
  without a window: slide size, theme fonts and colours, and per slide its layout, title, bullets, background
  (colour, gradient or picture), speaker notes and elements: shapes (any of PowerPoint's preset shapes, rounded
  corners by radius, solid or gradient fills, outlines with dashes), text boxes, lines with arrowheads, pictures
  (cropped, fitted, cut to a shape) and tables (header and banded rows, fills, borders, merged cells), with text in
  runs of their own font, size, bold, italic and colour, alignment, vertical position, line spacing, margins and
  autofit. The same deck always gives the same file. `kantor slides list` prints a file's shapes as JSON and
  `kantor slides edit` adds, moves, deletes and restacks them. The MCP server does the same on the open presentation
  (`slides_add_shape`, `slides_add_picture`, `slides_add_table`, `slides_add_elements`, `slides_set_background`,
  `slides_update_shape`, `slides_delete_shape`, `slides_order_shape`, `slides_group_shapes`), and `slides_build`
  writes a whole deck; `slides_list` now gives each shape's position, size and geometry. See docs/slides-json.md.
- Slides: a new presentation has the *Title Only* and *Blank* layouts too, as PowerPoint's new presentations do.
- PDF annotations, forms and Fill & Sign. *Comment* on the toolbar: highlight, underline or strike out selected
  text, sticky notes, text boxes (Helvetica or Courier, size, colour, border, background), the pen, rectangles,
  ellipses, lines, arrows and polygons; select an annotation to move, resize, recolour, change its width or
  opacity, edit its text (double-click) or delete it; all undoable. The Comments panel lists every comment with its
  author (Settings, else your account name), date, text and replies; reply, mark completed (Acrobat's review
  state) and jump to it. Comments from Acrobat and other programs show in the list and can be moved and edited;
  other annotations are kept as they are. Everything is saved as standard PDF annotations with their own
  appearance, so Acrobat, Preview, browsers and poppler show them the same; printing keeps them.
- PDF forms: fill text fields, check boxes, radio buttons, drop-downs and list boxes (Tab goes to the next field),
  Reset Form; the values are saved with their appearance, so every viewer shows them. XFA-only forms say Kantor
  can't fill them.
- *Fill & Sign*: add text, today's date, check and cross marks, and a signature drawn with the mouse or trackpad,
  typed in a script font, or from a picture. Signatures are pictures on the page, not certificate-based digital
  signatures (the dialog says so). *Add Image / Stamp…* (toolbar, palette, right-click on a page, or drop a PNG or
  JPEG on a page) places a picture such as a company stamp, keeping PNG transparency; resize it (aspect kept,
  Shift for free), rotate it in quarter turns, set its opacity, and *Place on Pages…* copies it to every page or
  the pages you type. Signatures and stamps you add are remembered in *My Signatures & Stamps*
  (`~/.config/kantor/stamps`, never uploaded). Save As offers to flatten stamps and signatures into the pages.
- Digitally signed PDFs (such as one with an e-meterai) stay valid: comments, stamps and form entries are saved as
  an incremental update after the signed bytes, which are kept exactly; a certification's DocMDP permissions are
  respected (no changes, form filling only, or annotations too). Flattening, and page changes (rotate, delete,
  reorder, insert, watermark, page numbers, smaller file), would invalidate the signature: Kantor warns and saves
  those as a copy instead.

### Fixed

- Bold (and other weights) in fonts installed only as variable fonts, such as Inter or Plus Jakarta Sans, showed
  as regular. Docs, Slides and Sheets now draw the font's real bold on screen, and PDFs (export, print and
  `kantor convert`) embed the bold instance as its own font (listed as `PlusJakartaSans-Bold`), as Word,
  PowerPoint and Excel do. Line breaks already used the bold widths.
- Docs and Slides find fonts named after one style of a family, as Windows lists the styles of a variable font
  (`Plus Jakarta Sans ExtraBold`, `Inter SemiBold Italic`), and use that weight of the family instead of another
  font.
- PDF: saving a PDF whose page content has no stream length (as some generators write it) kept the page but lost
  everything drawn on it; the content is now read up to its end as other PDF readers do.

## [0.17.0] - 2026-11-19

Kantor gets a fourth app, a PDF viewer with page tools. PDFs open from the system, File ▸ Open or the command line;
pages can be searched, copied, zoomed and printed, and reordered, rotated, deleted, inserted, combined, split,
numbered and watermarked, with Undo and safe saves. Arabic and Hebrew text is found and copied in reading order.

### Added

- PDF viewer, Kantor's fourth app: `.pdf` files open from File ▸ Open, the start screen, recent files, the command
  line (`kantor file.pdf`), the system's Open With (also on macOS) and dragging onto the window. Pages scroll in one column; zoom with Ctrl+mouse wheel,
  Ctrl+= / Ctrl+-, Fit Width (Ctrl+2), Fit Page (Ctrl+0) or Actual Size (Ctrl+1); type a page number to go there;
  F4 shows page thumbnails or the document's bookmarks; Ctrl+F finds text in the whole document and highlights
  every hit; drag to select text (double-click a word, triple-click a line) and Ctrl+C copies it; links jump to
  their page, or ask before opening a web address; Rotate View (Ctrl+] / Ctrl+[) turns the pages on screen;
  Ctrl+P prints through your PDF viewer. Password-protected PDFs ask for the password, and a damaged file says
  so. Long documents stay light: page images are kept in a cache of fixed size.
- PDF page tools in the window: select pages in the thumbnails or the new Organize Pages grid (Ctrl+Shift+O),
  drag them to reorder (or onto another open PDF), delete, rotate (saved in the file), duplicate, copy and paste
  between PDFs, extract to a new PDF, insert pages from other PDFs, pictures or a blank page (right-click, or drop
  files on the thumbnails). The Tools menu has Combine Files…, Split Document… (every N pages, at bookmarks or by
  page ranges), Add Page Numbers…, Watermark… and Reduce File Size…. Undo/Redo for every change, Save (Ctrl+S)
  writes the PDF in place safely and Save As to a new file; a password-protected PDF stays protected; bookmarks
  and links to deleted pages are dropped; closing asks about unsaved changes, which also get recovery copies.
- `kantor pdf delete` and the other page tools drop bookmarks and links that pointed at removed pages.
- PDF digital signatures are checked when a signed PDF opens, like Acrobat's signature panel: a bar above the pages
  says "Signed and all signatures are valid" or "At least one signature has problems", and the new Signatures panel
  (sidebar, or *Signatures* in the command palette) lists each signature with its signer, organisation, time
  (trusted time stamp or the signer's clock), reason, location, type (PKCS #7, CAdES/PAdES, RFC 3161 document time
  stamp), certification level and what changed after signing ("Stamp added on page 1", form filling, long-term
  validation data, page content changed). Each signature is Valid, Valid with allowed changes, Validity unknown
  (untrusted root, revocation not checked) or Invalid (altered bytes, wrong key, revoked certificate, changes the
  signer didn't allow). *Certificate…* shows the chain with validity dates, key usage, fingerprints and revocation;
  *View Signed Version* opens exactly what was signed, read-only. Certificates are trusted through the system's
  roots and a small list bundled with Kantor, starting with Root CA Indonesia DS G1 (Indonesian e-meterai and
  certified e-signatures); revocation comes from what the file holds (DSS, OCSP, CRL). *Check Online* fetches
  missing certificates and revocation status only when you click it (turn it off for good with *Let Signature
  Checks Use the Internet*).
- `kantor pdf verify file.pdf` prints the same signature report for scripts (exit status 0 when all signatures are
  valid); `--online` checks online, `--trust` adds roots.
- PDF: Arabic and Hebrew text that the file stores left to right (as Word and most other programs write it) is
  searched and copied in reading order, with the letters' joined shapes as plain letters, and a search ignores the
  kashida (ـ) that stretches a word. Text drawn twice for a bold effect is found and copied once, not as "第第二二".
- PDF: when pages are deleted, moved or added, an XFA form (Adobe LiveCycle Designer forms, such as IRS forms) is
  saved without its XFA part, as Acrobat does, so readers use the form fields on the pages; `kantor pdf delete`,
  `extract`, `reorder` and `merge` do the same.

## [0.16.0] - 2026-11-19

Kantor now opens files from the system: Open With, double-click, the Dock icon and dragging files onto a window.
Sheets keeps a workbook's own theme when saving (fonts, line and fill styles used to be replaced), draws picture-style
borders and keeps the cell part of names on a deleted sheet. Docs SmartArt and pictures in the text can be made
floating and dragged, and Square, Tight and Through objects move to the next page when they don't fit, as in Word 2013+.

### Changed

- Docs: a picture or shape with Square, Tight or Through wrapping that moves with the text and
  doesn't fit at the bottom of a page now goes to the next page (or column) with its paragraph, as
  Word 2013 and later lay it out (in documents saved in that mode, which includes new ones). It
  used to hang into the bottom margin. Objects placed relative to the page or margins stay where
  they are, and documents in an older Word compatibility mode keep the old layout.

### Added

- Kantor opens files from the system: Finder's **Open With**, double-clicks and dropping files on
  the Dock icon on macOS (the app now declares its file types the way current macOS expects, so it
  is offered for Excel, Word, PowerPoint, OpenDocument, CSV and RTF files without becoming the
  default app), whether Kantor was running or not. On Linux the app menu entries open several
  selected files at once and are offered for every type Kantor reads (.xlsb, .ods, .tsv, .doc and
  .dot too); the Windows installer adds .xlsb and .tsv to Open With.
- Drag files onto a Kantor window to open them: the window is highlighted while you drag, each
  file opens in a tab, a PNG or JPEG dropped on a Docs document or a presentation is inserted as a
  picture, and a file Kantor can't open gets Excel's "file format or file extension is not valid"
  message (also for such a file given on the command line, which was ignored before).
- Docs: SmartArt in line with the text gets Layout Options as in Word: choose Square, Tight, Through, Top and Bottom,
  Behind Text or In Front of Text to make it floating where it stands, or In Line with Text to put floating SmartArt
  back in its line; the file is saved as Word saves it, and Undo puts it back.
- Docs: drag SmartArt or a picture that sits in line with the text to move it to another spot in the text, as in
  Word (a dashed caret shows where it will go; one undo step; with Track Changes on the move is recorded).

### Fixed

- Sheets: a picture whose border comes from its picture style (the theme's line styles) now shows that border, on
  screen and in PDF, as Excel draws it; a border that sets only its width takes its colour from the style.
- Sheets: deleting a sheet keeps the cell part of names that pointed at it, as Excel saves them (`#REF!$B$3:$B$6`
  rather than `#REF!`), so they are easier to repair.
- Sheets: saving a workbook keeps its own theme. Kantor used to write a theme of its own with only the file's colours,
  so after a save Excel showed cells in the body and heading fonts as Aptos instead of the theme's fonts (Calibri,
  for one), and borders, fills and effects of pictures, shapes and charts that come from the theme's styles changed
  (a picture style's border could get wider, for one). New workbooks still get Kantor's theme.

## [0.15.0] - 2026-11-19

Docs now draws pictures inside SmartArt picture layouts, cuts pictures in the text to their shape with their border, and
draws SmartArt placed in line with the text; a Top and Bottom picture that doesn't fit moves to the next page as in Word.
Sheets pictures draw their outline along their shape and keep it through Move or Copy, pattern fills have no seams at
any zoom, formulas pointing at a deleted sheet show #REF! as in Excel, and on Linux the first mouse-wheel notch scrolls.

### Added

- Docs draws the pictures in SmartArt picture layouts (Horizontal Picture List, Bending Picture
  Accent List, Circular Picture Callout and the others) inside their shapes, on screen and in the
  PDF, as Slides does; they used to be left empty.
- Docs cuts pictures in the text to their shape (an oval, a rounded rectangle, a star…) and draws
  their border along it, on screen and in the PDF, also in headers, footers and text boxes; a
  turned picture in the text is drawn turned. They used to show as plain rectangles without a
  border.
- Docs draws SmartArt that sits in line with the text (as Word inserts it) in its line, on screen
  and in the PDF, sized as the file says; click it to select it, edit its text and change its layout
  as with floating SmartArt, and drag a handle to resize it. It used to show as an empty box.

### Fixed

- Docs: a floating picture, shape or SmartArt with Top and Bottom wrapping that doesn't fit at the
  bottom of a page moves to the next page with its paragraph, as in Word; it used to run off the
  bottom of the page.
- Docs: pictures in the text with a blurred shadow (Word's framed picture styles) no longer slow
  down PDF export and scrolling; their shadow was worked out and thrown away each time.
- Docs PDF export: SmartArt text shapes with no fill and no outline (the captions of Circular
  Picture Callout) no longer print as black boxes.
- Sheets: formulas that use a name pointing at a deleted sheet (Excel shows its formula as `#REF!$A$1:$C$1`), or that
  point at a deleted sheet themselves, now open as formulas showing #REF!, as in Excel, and are saved that way; before,
  `.xls` files kept only their values and such names gave #NAME?. Deleting a sheet a name points at now gives #REF! too.
- Linux (X11 and XWayland): the first mouse-wheel notch after the pointer enters the Kantor window now scrolls; it was
  dropped.
- Sheets: a picture with an outline (Picture Border, or a picture style's frame) draws it, on
  screen and in the PDF, along the picture's shape: round an oval picture, a rounded rectangle or
  a star, as Excel does. The outline used to be left out.
- Sheets: a sheet copied with Move or Copy keeps its pictures' shapes and outlines (an oval picture
  stayed an oval only on the original; the copy was a plain rectangle), also after saving, and its
  pictures show on screen right away (they showed as grey boxes until the workbook was reopened).
- Pattern fills no longer show faint seams and uneven bands at zooms and display scales where a
  pattern's cell isn't a whole number of screen pixels (125 %, 150 %…): each cell now covers whole
  screen pixels, in Slides, in Sheets' shapes and charts and in Docs. The PDF is unchanged.

## [0.14.0] - 2026-11-18

Sheets now uses Excel's cell sizes (64 px columns, 20 px rows), so shapes, pictures and charts keep their proportions and
cover the same cells as in Excel; scrolling stays as fast as before, sparklines are drawn, Ctrl+mouse wheel zooms, chart
sheets zoom, and dialog cards close with Escape. Docs columns get ruler markers you can drag, footnotes at their column's
width and Word's spacing at column tops; exact line spacing holds pictures as Word does. Pictures are cut to their shapes
in every app, SmartArt gets Circular Picture Callout, menus no longer leave a highlight beside them, `.xlsb` files bring
Excel 2010 conditional formatting and average rules, more `.xls` and `.ods` formulas import as formulas, and pattern
fills stay upright on turned shapes.

### Changed

- Sheets draws columns and rows in Excel's proportions: a column's width in pixels follows
  Excel's rule for the workbook's default font (64 px for Excel's default column with Calibri
  11) and a row is 4/3 px per point (20 px for the default 15 pt), at 100 % zoom. Shapes,
  pictures and charts no longer look about a quarter taller than wide, a 2 cm square is square,
  and objects cover the same cells as in Excel. Default rows are lower than before, and rows
  fitted to wrapped text or larger fonts get Excel's line heights, so a fitted height saved to the
  file shows the same lines in Excel. Column widths set by dragging or autofit are saved in whole
  pixels, as Excel saves them.
- Sheets' dialog cards (Manage Rules, Zoom, Move or Copy, Tab Color, Unhide, Delete sheet and the
  others) take the keyboard focus when they open, as Excel's dialogs do, so Escape closes them even
  when no field in them is focused.

### Added

- Sheets draws sparklines (Excel's line, column and win/loss charts in a cell) on screen and in
  the PDF: their colours, markers, high, low, first, last and negative points, the horizontal axis,
  how empty cells show (gaps, zero or a joined line), hidden data, date axes and each group's
  vertical axis scaling (each sparkline, the whole group or fixed values).
- Chart sheets zoom, as in Excel: the zoom slider, Ctrl+mouse wheel, Ctrl+= / Ctrl+- and the Zoom
  dialog show the chart at its own size times the zoom (scrolling when it is larger than the
  window), and Zoom to Selection makes it follow the window's size. The zoom is saved with the
  chart sheet (`zoomScale`, `zoomToFit`).
- Conditional formatting's average rules cover all of Excel's choices: "equal to or above / below
  average" and 1, 2 or 3 standard deviations above or below. Rules like these from `.xlsx`, `.xls`,
  `.xlsb` and `.ods` files are kept and drawn as they are instead of as plain above/below average
  rules (or being left out), and the rule editor offers them.
- `.xlsb` imports read Excel 2010's conditional formatting: data bars keep their lengths, border,
  negative bar colours, axis and direction, and icon sets with icons picked one by one (or "No Cell
  Icon") come in. They are drawn and saved into the new `.xlsx`.
- Docs: in a section with columns the ruler shows the spaces between the columns, and the caret's
  column holds the indent markers and tab stops (measured from its edge, as in Word). Drag either
  edge of a space to change the columns' widths and spacing (equal columns stay equal); one undo
  step.
- SmartArt: Circular Picture Callout (a big round picture with smaller ones beside it, each joined
  by a line, up to seven items) is laid out again when resized, takes items added and removed, and
  can be chosen with Change Layout, in Slides and Docs. A Circular Picture Callout set to Right to
  Left (the big picture on the right, the callouts and their text to its left) is laid out mirrored,
  as PowerPoint does.

### Fixed

- Sheets scrolls as smoothly as before its cells took Excel's proportions (which put about twice
  as many cells on screen): ordinary cells are drawn without building a layout tree each, which
  cuts a frame's work by about a third (a scrolled frame of a 20-column sheet no longer misses the
  screen's refresh twice in a row).
- Editing in a cell writes in the cell's font, size, bold and italic, at the sheet's zoom, as Excel
  does, instead of the grid's default size.
- Pictures cut to a shape (an oval or star picture, a shape filled with a picture, the round
  pictures of SmartArt picture layouts) show only inside their shape on screen in Slides, Sheets and
  Docs, with a smooth edge and their outline round the shape, as they already did in the PDF; they
  used to fill their whole box. Docs draws pictures filling shapes, too.
- Docs: a line with exact line spacing ("Exactly", `w:lineRule="exact"`) keeps its height when it
  holds an inline picture taller than the line, as in Word: the picture sits on the baseline and its
  top is cut off at the line's top (a 54 pt picture in a 54 pt line used to make the line 77 pt).
  Text in exact lines sits as in Word and LibreOffice, its baseline four fifths of the way down.
- Docs: the spaces between columns on the ruler are a stronger tone than the margins, so they stand
  out from them as in Word, in light and dark themes.

- Grid rows, cells and buttons no longer light up beside an open right-click menu or drop-down
  menu; a click outside the menu just closes it, as for Kantor's other menus.
- A pattern fill in a rotated or flipped shape stays upright, as in Office, on screen and in the
  PDF in Sheets and Slides (it used to turn with the shape).
- More formulas from `.ods` and `.xls` files come in as formulas instead of values: LibreOffice
  array formulas (`TRANSPOSE` over several cells and what depends on them), names that `.xls` files
  reach through their own external-name table, and old names that are cell references in today's
  grid (`On2` becomes `_On2`, as Excel renames it; a name whose cells were deleted keeps `#REF!`).
- Docs columns: footnotes in columns of different widths are laid out at their own column's
  width; the space before a paragraph is dropped at the top of the second and later columns, also
  when the columns start part way down a page; a paragraph with a page or column break inside it
  is broken again at the next column's width; dragging a floating object placed relative to its
  column keeps it relative to the column it's in.
- A column formatted as a whole (a fill or a number format on column C) keeps the default width in
  Excel after saving: it used to open 75 px wide instead of 64 px.
- Ctrl+mouse wheel zooms Sheets: the grid took the wheel first and scrolled instead. A
  wheel notch is one 10 % step on Linux and Windows (it was three).
- SmartArt Organization Charts: the Layout menu in Slides and the layout buttons in Docs mark the
  current layout also when a shape still has the initial one, and the Change Layout menus scroll
  instead of running off a small window.

## [0.13.0] - 2026-11-18

Sheets gets zoom (10–400 %, saved with each sheet; Page Break Preview opens at 60 % as in Excel), and Docs lays
out section columns, with a Columns menu, a More Columns dialog, column breaks and indexes in columns. Pattern fills
are drawn and can be chosen in shapes, and charts inside grouped shapes are drawn and kept in all three apps.
SmartArt Organization Charts place assistants and hanging layouts as PowerPoint does, and six more picture layouts
are laid out again. Imports bring `.xlsb` conditional formatting, `.xls` formulas with 3-D references, and `.ods`
arcs and custom shapes. Smaller fixes: no stale hover highlight beside menus and dialog cards, icon set and data bar
previews in Manage Rules, and clearer checkboxes in dark mode.

### Added

- Pattern fills (Office's "Pattern fill": 5 %, diagonal stripes, checks, bricks… in two colours)
  are drawn as patterns in shapes, text boxes and chart bars and areas on screen and in the PDF in
  Sheets, Docs and Slides, instead of a plain colour. Sheets' Format Shape and the Slides Fill
  menu offer the 48 patterns with their foreground and background colours.
- Charts inside groups are drawn in place in Sheets and Docs (Slides already drew them), move and
  resize with their group, are kept on save, and come along when a worksheet is copied with Move
  or Copy. `.xls` and `.ods` imports bring charts inside groups instead of leaving them out, and
  patterned shapes from `.xls` (Excel's patterns) and hatched ones from `.ods` come in as patterns.

- Sheets: `.xlsb` imports bring their conditional formatting (cell value, formula, text, date, blank,
  error, duplicate, above/below average and top/bottom rules, colour scales, data bars and icon
  sets, with their formats), saved into the new `.xlsx`.
- Sheets: `.ods` imports draw custom shapes from their own geometry (curves, arcs and their
  formulas) instead of leaving them out, and arcs in freehand shapes are drawn as arcs, not straight
  lines.
- Sheets: zoom, as in Excel. Each sheet has its own zoom from 10 % to 400 %, set with the slider
  by the sheet tabs (its − and + buttons step by 10 %, the percentage opens the Zoom dialog),
  Ctrl+mouse wheel, Ctrl+= and Ctrl+-, or the command palette (Zoom In, Zoom Out, Zoom to 100%,
  Zoom to Selection, Zoom…). Cells, text, column letters and row numbers, charts, pictures,
  shapes, notes, slicers and Page Break Preview all zoom, and the cell editor matches. The zoom is
  saved in the file and a sheet opens at its saved zoom; Page Break Preview keeps a zoom of its own
  and starts at 60 %, as in Excel. Printing and PDFs don't change with the zoom.
- Docs lays out section columns as Word does: text runs down one column and on into the next,
  columns can have their own widths and a line between them, a column break (`Ctrl Shift Enter`,
  or *Insert Column Break*) moves on to the next column, and a continuous section break balances
  the columns above it. Footnotes sit under their column, and floating objects placed relative to
  their column follow it. Files with columns now have about as many pages as in Word.
- Docs: the toolbar's Columns button sets One, Two, Three, Left or Right columns, and *More
  Columns…* sets the number of columns, each one's width and spacing, Line between, and whether
  they apply to the whole document, this section, this point forward or the selected text
  (adding continuous section breaks as Word does). Saving writes the columns back, and files keep
  their own column settings.
- Docs: an index with `\c` (`INDEX \c "2"`) lays out in that many columns, in a section of its
  own as Word makes it.
- `.doc` and `.rtf` imports keep their sections' columns: unequal widths and the line between
  (`.doc`), the number and spacing of columns (`.rtf`), and column breaks.
- Slides and Docs: Organization Chart SmartArt is laid out as PowerPoint does. Boxes are twice as
  wide as tall, with PowerPoint's spacing. Assistants sit beside the line down from their manager.
  A manager whose people have no one under them hangs them in a column on the right, as PowerPoint
  starts an org chart. Right-click an Org Chart shape for *Layout* (*Standard*, *Both*, *Left
  Hanging*, *Right Hanging*) and *Add Assistant*; in Docs they're in the SmartArt text popover.
  Layouts set in PowerPoint are read from the file and kept.
- Slides and Docs: six more picture SmartArt layouts are laid out again when resized, take new
  items (with an empty picture placeholder) and deleted ones, and are in Change Layout: Picture
  Accent List, Bending Picture Accent List, Vertical Picture List, Picture Caption List, Titled
  Picture Blocks and Picture Grid. Pictures already in them are kept.

### Fixed

- Menus, popovers and dialog cards no longer leave the row or button under the pointer highlighted,
  and what lies beneath them doesn't light up as the pointer moves: they now block the pointer
  like Excel's and Word's. A click outside a menu or popover only closes it, and the Sheets
  dialogs (Conditional Formatting, Data Validation, Page Setup, Zoom, Format as Table…) are modal.
- Unchecked checkboxes (the filter menu's values, for one) are easy to see in dark themes: checkbox
  and radio boxes and input fields are outlined at 3:1 contrast or more in every theme (WCAG).
- Sheets: Manage Rules shows what icon set, rating, data bar and colour scale rules draw (the
  rule's icons in order, its bar in its colour and fill, the scale's gradient) instead of "AaBb".
- Sheets: on a zoomed sheet, the note and shape text editors type at the sheet's zoom, and the
  drop-down button of a validation list and the red note mark zoom with the cells, as in Excel.
- Sheets: shapes in an `.ods` file that sets no column widths or row heights keep their size and
  shape (a 2 cm square printed taller than wide).
- Sheets: `.xls` formulas with 3-D references (`SUM(Jan:Mar!B2)`) come in as formulas instead of
  values.

## [0.12.0] - 2026-11-17

A release that closes most of Kantor's known gaps. Sheets gets 3-D references (`SUM(Jan:Mar!B2)`),
macros kept in `.xlsm` files, filtering and sorting by colour, icon, top 10, dates and custom lists,
the full conditional formatting editor (icon sets, data bars, number formats, borders), Page Break
Preview, combo and 3-D charts made in the Chart panel, picture fills, shadows and cell-linked
shape text. Docs computes formula and other fields, edits text boxes with pictures and tables,
lets text into wrap polygons, blurs shadows and imports `.doc` revisions, nested tables and groups.
SmartArt layouts can be changed, with more layouts laid out again, and 3-D charts are drawn in 3-D
in every app. WMF/EMF pictures are drawn everywhere and exported to PDF as vectors, `.xls`, `.ods`
and `.xlsb` imports bring much more, and the Linux builds now run on glibc 2.34 (Ubuntu 22.04,
Debian 12, RHEL 9).

### Added

- 3-D charts show their data labels, and cylinder, cone and pyramid columns and bars are drawn in
  their shape instead of as boxes (Slides, Sheets and Docs, on screen and in PDFs).
- Sheets: Page Break Preview is saved in the file for each sheet and the sheet opens in it again,
  as in Excel; the zoom a sheet was saved with is kept.
- Sheets: an icon set's threshold can show "No Cell Icon" (Edit Formatting Rule), and files that
  use it show no icon there instead of a grey circle.
- Sheets: pivot calculated items that name items by position (`Region[2]`) count them in the order
  they show in when the field is sorted by value, as Excel does.
- Slides and Docs: Horizontal Picture List SmartArt is laid out again when resized and takes new
  items, each with an empty picture placeholder; deleting an item takes its picture with it.
- Docs: `STYLEREF` in a header or footer shows each page's own heading (the first on the page, else
  the last before it), as Word does.
- Docs: an index (`INDEX`) has letter headings (`\h`), cross-references (`XE \t "See …"`) and its
  own page number separator (`\l`).
- Docs: the text beside a "Resize shape to fit text" box wraps around it as the box grows while you
  type in it, not only when you leave the box.
- Windows metafile pictures (WMF, EMF and EMF+), Mac PICT pictures and BMPs are drawn in Docs,
  Slides and Sheets, on screen and in PDFs, instead of an empty box: from `.docx`, `.pptx` and
  `.xlsx` files and from `.doc`, `.ppt`, `.xls`, `.ods` and `.rtf` imports (which used to leave
  them out). The file keeps the original picture.
- `.ods` imports bring GIF and SVG pictures too.
- `.xls` imports bring shapes, lines and text boxes with their text, fill and outline (LibreOffice's
  freeform shapes too).
- `.xls` imports bring radar, surface, bubble, pie-of-pie and bar-of-pie charts, and chart points
  with their own colours; `.ods` imports bring radar, bubble and stock charts.
- `.xlsb` imports bring cell formatting (number formats, fonts, fills, borders, alignment), merged
  cells, column widths and row heights, not just values and formulas.
- `.xls` imports bring grouped shapes as groups, data label and axis number formats, date axes
  with their own bounds and units, and combination charts with scatter or pie plots or a
  secondary axis (they used to be left out).
- Excel 5/95 `.xls` files keep their cell formatting (fonts, number formats, fills, borders,
  alignment), column widths, row heights and page setup, not just their values.
- Cells with a patterned fill (stripes, dots, grids) are drawn with their pattern on the grid, not
  as one mixed colour; `.xls` and `.xlsb` imports keep their patterns too (PDFs already printed
  them from `.xlsx`).
- `.ods` imports bring freehand shapes (paths, polygons, polylines, regular polygons and stars),
  groups as groups, callouts, shapes inside links, form controls (drawn as Excel draws its form
  controls; they aren't run) and the picture of an embedded object that isn't a chart.
- `.xlsb` imports bring charts and pictures, defined names and data validation.
- Charts on a date axis leave out the points outside the axis's own minimum and maximum, as
  Excel does, and a pie in a combination chart is drawn over the other plots instead of alone.
- `.doc` imports bring grouped shapes as groups, and LibreOffice's rounded rectangles, ellipses and
  other shapes with arcs keep their curves instead of becoming rectangles.
- Slides and Docs: Change Layout for SmartArt (right-click in Slides, the SmartArt button beside a
  selected SmartArt in Docs): lists, processes, cycles, hierarchies, Venn, matrix and pyramid, the
  items, their text and formatting kept.
- Slides and Docs: more SmartArt layouts are laid out again when resized and take new items:
  Horizontal Bullet List, Continuous Block Process, Step Up Process, Radial Cycle, Basic Venn, Basic
  Matrix and Basic Pyramid.
- Sheets, Docs and Slides: 3-D charts are drawn in 3-D, on screen and in PDFs: columns and bars as
  boxes (side by side, stacked or one series behind another), lines as ribbons, areas as slabs,
  pies tilted with their edge, surfaces as a mesh, with floor, walls and gridlines, turned and in
  perspective as the chart says.
- Sheets, Docs and Slides: date axes space their categories by date (days, months or years, as the
  axis says or as Excel picks), leaving room for missing dates, with labels at each major unit.
- Sheets: Page Break Preview (View menu, or the buttons by the sheet tabs) shows the pages a sheet
  prints on with "Page 1", "Page 2"… over them, greys what doesn't print and draws the automatic
  (dashed) and manual (solid) page breaks in blue. Drag a break to move it (an automatic one becomes
  manual; drag one off the pages to remove it) or drag the outline to set the print area.
- Sheets: notes printed "As displayed on sheet" keep their formatting (the bold author line, and the
  file's bold, italic, coloured and sized text).
- Sheets: Edit Formatting Rule sets an icon set's thresholds (Number, Percent, Formula or Percentile,
  `>=` or `>`) and each icon (from any icon set), and a data bar's minimum and maximum, shortest and
  longest bar, solid or gradient fill, border, negative bar fill and border, axis position and
  colour, direction and Show bar only. They are saved as Excel 2010 saves them.
- Sheets: Custom Lists… (Commands, or Custom List… in the Sort panel's order) makes your own lists,
  typed or imported from cells, kept in Kantor's settings. The Sort panel sorts by them and the fill
  handle continues them (`Low` → `Medium` → `High`), as it now continues Excel's day and month lists
  (`Mon` → `Tue`, `Jan, Apr` → `Jul`).
- Sheets: a table's own formats from the file (its header, data and total rows' and its columns')
  are drawn over its table style and under the cells' own formatting, as in Excel.
- Sheets: pivot calculated items can name items by position: `Region[2]` (the second item),
  `Region[-1]` and `Region[+1]` (the items before and after it).
- Sheets: PivotTable Options' "Allow multiple filters per field": a field can have a label or date
  filter and a value or Top 10 filter at once (Filter 1 and Filter 2 in Field Settings).
- Docs: text boxes holding pictures and tables are edited where they're drawn, like any other text
  box, and pictures and tables can be inserted into a text box.
- Docs: text boxes set to "Resize shape to fit text" are as tall as their text, and grow or shrink
  as you type in them.
- Docs: formula fields (`= expression`, with bookmarks, table cells such as `B2*C2` and
  `SUM(ABOVE)`, and `\#` number formats), `IF`, `COMPARE`, `STYLEREF`, `LISTNUM`, `SET` and a simple
  `INDEX` are worked out by F9; fields nested in a field's code are worked out first.
- Docs: a table of contents limited to a bookmark (`\b`) and one built from `TC` entries (`\f`).
- Docs: Ctrl+F9 puts a new field's braces in the text and you type its code there, as in Word;
  Insert Field lists more fields (formulas, IF, SEQ, STYLEREF, TOC, INDEX and others) with a code
  to start from.
- Docs: Through wrapping lets text into the hollows of the wrap polygon.
- Docs: Word 97-2003 `.doc` files bring in floating objects in headers and footers, comment dates,
  nested tables and tracked changes (as revisions you can accept or reject), and freeform shapes
  drawn with guide formulas.
- Sheets: 3-D references such as `=SUM(Jan:Mar!B2)` or `=AVERAGE('Week 1:Week 4'!B2:D9)` are
  worked out, as in Excel: SUM, AVERAGE, COUNT, COUNTA, MAX, MIN, PRODUCT, STDEV and VAR (and
  their A, .P and .S forms) read the same cells on every sheet from the first named sheet to the
  last. A sheet inserted or moved between them is counted, renaming either end renames it in the
  formula, and deleting an end sheet moves the reference to the next sheet in. They are saved as
  Excel writes them.
- Sheets: the filter menu filters by colour and icon (Filter by Color: cell colours, font colours and
  conditional formatting icons the column shows), by top or bottom N items or percent, above or below
  average, and by Excel's dynamic dates (today, this week, last month, a quarter, a month...), and
  these filters from files can now be changed. Custom Sort sorts by cell colour, font colour or icon
  (on top or on bottom) and by Excel's custom lists of days and months, and Reapply sorts by them
  again, as Excel does.
- Sheets: conditional formatting rules can set a number format and an outline border, rules with
  number formats or borders from a file can be edited (the borders are kept), and "Text that is
  equal to" joins the specific-text rules (saved as the formula Excel uses for it, and still a
  "Text that is equal to" rule when the file is opened again).
- Sheets: Data Validation keeps and sets Excel's IME mode (Hiragana, Off (English mode)...), which
  Excel uses to switch the input method for the cells.
- Sheets: workbooks with macros (`.xlsm`) keep their macros when saved, as `.xlsm`. Kantor doesn't
  run them and says so when the workbook opens. Save As `.xlsx` warns, as Excel does, that a
  macro-free workbook can't hold them, and offers to save as `.xlsm` instead. A workbook saved as
  `.xlsm` is always a macro-enabled one, so Excel opens it.
- Sheets Chart panel: combo charts. Pick Combo as the type and give each series its own type
  (clustered or stacked column, line, area) and, with Secondary Axis, its own value axis on the
  right, as in Excel's Change Chart Type ▸ Combo. Combo charts from a file change the same way.
- Sheets Chart panel: the 3-D forms of column, bar, line, area and pie charts (the 3-D box), for
  charts made in Kantor and charts from a file; 3-D charts from a file can now change type and data.
- Sheets Chart panel: data label text (size, bold, italic, colour), an axis' minor unit, and a
  category axis' type (automatic, text or date) with a date axis' base, major and minor time units.
- Sheets Chart panel: waterfall, funnel, treemap, sunburst, histogram, Pareto and box & whisker
  charts change their title, legend and type (among these types), and take their series from rows.
- Slides chart data: box & whisker charts get series added, removed and moved up or down.
- Sheets: Move Chart keeps a chart's link to its data workbook and its user shapes (text boxes and
  pictures drawn on the chart); a sheet copied with Move or Copy keeps them on its charts too, and
  brings pictures inside groups.
- Sheets shapes: picture fills, outer shadows and 3-D effects (bevel and extrusion, drawn
  approximately) are drawn on screen and in the PDF; Format Shape sets a picture fill
  (*Picture fill…*) and Excel's outer shadow presets (Effects ▸ Shadow).
- Sheets shapes: text linked to a cell (`=A1` typed into a shape in Excel) shows the cell's value
  as it is now and follows the cell when rows or columns move; fields are kept, and equations show
  as their linear text (`x=(−b±√(b^2−4ac))/(2a)`). Kantor doesn't edit such text and says so.

### Changed

- Docs: shadows are drawn blurred, and 3-D extrusions and bevels are approximated.
- The Linux AppImages and tarballs run on older systems: they need glibc 2.34 (Ubuntu 22.04,
  Debian 12, RHEL 9, Fedora 35 or later) instead of 2.39 (Ubuntu 24.04).
- WMF, EMF and PICT pictures go into PDFs (Docs, Slides and Sheets) as vector graphics, so their
  lines and text stay sharp at any zoom, instead of as bitmaps.
- WMF, EMF and PICT pictures are drawn in the background: opening a document with one no longer
  holds up the window while the fonts its text needs are loaded (a placeholder shows for a moment).

## [0.11.0] - 2026-11-17

Docs text boxes are edited in place with their formatting, undo and Track Changes, as in Word.
SmartArt text shrinks to fit when Kantor lays a SmartArt out again, and Labeled Hierarchy joins the
layouts that relayout with Add Shape and Delete. Sheets gets Insert Timeline and Timeline Settings,
a draggable timeline scroll bar and a live range while you drag. The data of waterfall, funnel,
treemap, sunburst, histogram, Pareto and box & whisker charts is edited in Slides, and in Sheets
those charts are moved, resized, deleted and given a new data range.

### Added

- Docs: text boxes are edited in place, as in Word. Double-click a text box (or click the text of
  a selected one) to type in it with the normal editor: fonts, colours, bold and italic,
  alignment, lists, styles, undo and Track Changes all work there. Click outside it or press Esc
  to go back; the whole edit is one undo step. The text of a group's shapes works the same way.
  Boxes with pictures or tables stay read-only, and turned text is still edited in the text popover.
- Docs and Slides: SmartArt text shrinks to fit its shapes when Kantor lays the SmartArt out again
  (after a resize, or after adding or deleting a shape), as Office's autofit does, and grows back
  when the SmartArt gets bigger.
- Docs and Slides: Labeled Hierarchy SmartArt is laid out again when resized, with *Add Shape* and
  Delete for the tree's shapes and for the level labels.

- Sheets: Insert Timeline, as in Excel. From the PivotTable menu, a PivotTable cell's right-click
  menu or the command palette, pick the PivotTable's date fields and get one timeline each, placed
  beside the PivotTable and spanning the field's years by months. Timeline Settings (right-click a
  timeline) changes the caption, whether the header, selection label, scroll bar and time level
  show, and the style. New timelines are saved in Excel's format, and deleting a timeline removes
  its parts too.
- Sheets: a timeline's scroll bar thumb can be dragged, and dragging across periods shows the
  dates it will select as you go (the PivotTable filters when you let go).
- Slides: the data of waterfall, funnel, treemap, sunburst, histogram, Pareto and box & whisker
  charts is edited in the chart data panel like other charts' (values, category labels, series
  names, categories added and deleted): the chart is redrawn and its embedded workbook gets the
  same values, also when the chart reads its cells through Office's hidden `_xlchart` names.
  Treemap and sunburst categories show their levels as one path (`Europe / North / Alpha`). Their
  series can't be added, removed or reordered.
- Sheets: charts of those types are selected, moved, resized and deleted like other charts, and
  the Chart panel shows and changes their data range (series names in its first row, then the
  category columns, then one column of values per series). Their type and other options stay as
  the file has them.

### Fixed

- Docs: a list started in a header, footer, note or text box now saves its list definition, so Word
  shows its bullets or numbers.
- Sheets: the references of waterfall, treemap and the other newer chart types now follow rows
  and columns inserted or deleted before a save.

## [0.10.0] - 2026-11-17

Map charts are drawn in Sheets, Docs and Slides from the map data saved with them (a list of values
when that data can't be read), and SmartArt hierarchies such as Organization Chart are laid out
again when resized, with Add Shape and Delete. Sheets gets Insert Slicer and Slicer Settings,
timelines that filter their PivotTables, and slicers and timelines in print and PDF. Docs tracks
merging cells across columns, splitting cells and field code edits, inserts and deletes columns in
tables with merged cells, adds and removes SmartArt items, draws gradient fills, glows and soft
edges, and lets you select objects in headers and footers.

### Added

- Map charts (Excel's filled region maps) are drawn in Sheets, Docs and Slides, on screen and in
  PDF: each region filled by its value on the chart's 2- or 3-colour scale (with a colour bar
  legend) or by its category (with a legend), region labels where they fit, in the chart's
  projection (Mercator, Miller, Robinson or Albers). The region outlines come from the map data
  Office saves with the chart. When that data is missing, or saved in a form Kantor can't read (the
  binary form isn't documented), the chart lists its values and says why instead of showing an
  empty box.
- Slides: SmartArt hierarchies (Organization Chart, Hierarchy, Horizontal Hierarchy) are laid out
  again when resized, and *Add Shape After / Before / Above / Below* and Delete work in them, as in
  PowerPoint (a deleted item's subordinates move up). The data model and the drawing are both
  saved, so PowerPoint shows the same items.
- Sheets: Insert Slicer, as in Excel. From the PivotTable menu, the Table menu, Table Design or a
  cell's right-click menu, pick fields in a list of check boxes and get one slicer each, placed
  beside the PivotTable or table. Slicers can be deleted, moved and resized, and Slicer Settings
  (right-click a slicer) changes the caption, the header, the sorting, how items with no data
  show, the style, the columns and the button height. They are saved in Excel's format.
- Sheets: timelines filter their PivotTables. Click a period, drag across periods or Shift+click
  to select dates, pick Years, Quarters, Months or Days from the time level, page through the
  periods with the scroll bar and use Clear Filter; the selection is saved as Excel saves it.
- Sheets: slicers and timelines print and export to PDF as they show on screen.
- Docs: with Track Changes on, merging cells across columns and splitting cells are tracked and
  can be accepted or rejected (the merged cells shaded, as Word shows merges down a column).
  Changing a field's code is tracked too, as Word records it: the old code deleted, the new one
  inserted.
- Docs: Insert Column Left/Right and Delete Column work in tables with merged cells, as in Word: a
  merged cell across the new column's place takes it in, and one across a deleted column narrows.
  Older files' horizontally merged cells (`w:hMerge`) are drawn merged.
- Docs: SmartArt items can be added and removed (*Add Shape Before*, *Add Shape After* and *Delete
  Shape* in the SmartArt text popover), and the SmartArt is laid out again when resized, in Basic
  Block List, Vertical Bullet List, Basic Process, Basic Cycle and the hierarchies, as in Slides.
- Docs: shapes' gradient fills are drawn as gradients on screen and in the PDF (path gradients as
  radial ones), and glows and soft edges are approximated.
- Docs: pictures, shapes and text boxes in headers and footers can be selected, moved and resized
  while the header or footer is being edited.

### Fixed

- Cloud storage: quitting Kantor releases the locks on every cloud file it has open, however it
  quits: Quit (Ctrl+Q), closing the window, the system quitting it (logout or shutdown; macOS Dock
  Quit, Windows end of session) and, on Linux and macOS, `SIGTERM`, `SIGINT` (Ctrl+C in a
  terminal) and `SIGHUP`. Before, a signal ended Kantor with the locks still held, so others saw
  the file locked until the lock timed out. Releases run all at once and wait 4 seconds at most, so
  a dead network never holds up quitting; a lock that can't be released is taken back or released
  at the next start, as after a crash. After a signal, unsaved documents keep their recovery
  copies and unsynced cloud saves stay in the working copy (as *Keep Local Copy*); a second signal
  ends Kantor at once.
- Cloud storage: *Sign in again* (or adding a single sign-on account that's already there) now
  ends the replaced sign-in's session at the identity provider, so its refresh token no longer
  works. When the browser was still signed in and the new sign-in shares the old one's session,
  the old token is left alone (revoking it would end the new sign-in too); Keycloak then shows one
  Kantor session either way. OpenCloud's built-in sign-in server can't revoke tokens.
- Cloud storage: a system keychain that doesn't answer no longer stalls signing in or opening
  files. Connecting to it waits 5 seconds at most (a Secret Service that D-Bus can't start made
  each attempt wait 25 seconds) and each read or write 60 seconds (time to answer a keyring
  password prompt); after that the sign-in or password goes to `cloud-keys.toml` for the rest of
  the run. Signing in now says what it's doing after the browser part ("Opening your drive… The
  first time can take a minute", which is Nextcloud setting up a new account; "Saving the sign-in
  in the system keychain…") instead of still showing "Waiting for you to sign in in the browser".
  `RUST_LOG=kantor_cloud=debug,kantor_ai=debug` logs how long each WebDAV request, token refresh,
  sign-in step and keychain call took.
- Cloud storage: choosing *Save* when closing a cloud document with unsaved changes (closing its
  tab, the window, or quitting) no longer shows the *Not synced* warning while the save is still
  being uploaded. Kantor now shows the upload's progress and closes once it's on the server; the
  warning (with *Keep Local Copy* and *Sync Now*) appears only when the upload fails (server
  down) or makes no progress for 45 seconds, and in any case after 5 minutes. *Don't Close* stops
  waiting and keeps the document open while the upload carries on. The same wait applies to
  uploads still running from an earlier save, after *Don't Save*.

## [0.9.0] - 2026-11-16

Sheets formulas reach the internet: `IMAGE` shows pictures in cells and `WEBSERVICE` fetches data,
behind an Allow / Block bar like Excel's. Sheets also gets custom table and PivotTable styles, pivot
calculated items, slicers you can click, text that overflows into empty cells, numbers in your
regional format, and Excel 2007 conditional formats from `.xls` files. Docs draws and edits SmartArt
and text in grouped shapes, merges and splits table cells, aligns tables as Word does, tracks table
column and merge changes, and lets you type field codes in the text. All three apps draw waterfall,
funnel, treemap, sunburst, histogram, Pareto, box & whisker, surface and pie-of-pie charts, and
Slides lays SmartArt out again when it's resized. Cloud drives can sign in with your organisation's
single sign-on.

### Added

- Sheets: calculated items in pivot tables, as in Excel. *Insert Calculated Item…* (the menu of a
  row or column field in the PivotTable Fields panel) adds an item worked out from other items of
  the same field (`=East+West`, `='North East'*2`, `=Region[North]*1.1`); each cell shows the
  formula over the same row or column, and totals include it, as Excel's do. Calculated items can
  be changed or deleted from the same card, are saved as Excel saves them, and pivot tables from a
  file with calculated items can now be refreshed and rearranged (before, Kantor refused).
- Sheets: custom PivotTable styles, as in Excel. *New PivotTable Style…* (the PivotTable Style
  gallery or the palette) names a style and formats each part of a pivot table (whole table,
  report filter labels and values, stripes, first column, header row, subtotal rows and columns,
  subheadings, blank rows, grand totals); right-click a style in the gallery to modify, duplicate
  (built-in ones too), delete or set it as the default for new pivot tables. Styles are saved as
  Excel saves them, and pivot tables follow a renamed style.
- Sheets: slicers, as in Excel. Slicers in a file (for pivot tables and for tables) are drawn over
  the sheet with their buttons, selected, not selected and greyed for items without data; click
  an item to filter by it, Ctrl+click or the Multi-Select button to pick several, and Clear
  Filter to show everything. A pivot table slicer filters every pivot table it is connected to
  (also on a field that isn't in the layout), a table slicer filters its table's column, and the
  slicer's state is saved back as Excel saves it. Timelines are drawn with their periods and the
  dates the file selected (they can't be changed in Kantor yet).
- Cloud storage: **Sign in with your organisation** (single sign-on) instead of an app password.
  In *Cloud Accounts…*, choose *Organisation sign-in (SSO)*: Kantor opens your browser on your
  organisation's sign-in page (OpenID Connect, Authorization Code with PKCE and a one-time
  listener on 127.0.0.1), or shows a code to enter on another device when this computer has no
  browser (*Use a code instead*, the device grant). OpenCloud says where to sign in by itself;
  for Nextcloud with `user_oidc`, enter the sign-in server (issuer) too. The refresh token is kept
  in the system keychain (same file fallback as passwords), access tokens are refreshed as needed
  and sent as `Authorization: Bearer`, and a token the drive refuses is refreshed once and the
  request sent again. When the sign-in ends (session revoked, password changed), uploads stop with
  a message, your edits stay in the working copy, and *Sign in again* on the account resumes them
  with *Sync Now*. App passwords still work as before.
- Cloud storage trusts the system's certificate store as well as the public CAs, so a drive or
  sign-in server with an organisation's own CA works once that CA is installed on the computer
  (Linux: the system bundle or `SSL_CERT_FILE`/`SSL_CERT_DIR`; macOS: the keychains' trusted
  roots; Windows: the certificate store, including Group Policy CAs). Verification can't be
  turned off.
- Sheets: text overflows into empty neighbouring cells as in Excel and LibreOffice. A long title in
  A1 now reads in full across B1, C1… instead of showing "R…": left-aligned text spills right,
  right-aligned left, centred both ways; it stops at the first cell that shows something, at a
  merged cell and at frozen panes, and the gridlines under it are left out. Wrapped text, numbers
  (which still show `###`), merged cells and fill formats don't spill; filling in a neighbour cuts
  the text there at once.
- Sheets: numbers follow the regional format, as Excel follows the system's. With the Indonesian
  interface a `#,##0` cell shows `109.600.000` and decimals use a comma (`1.234,50`, `12,5%`,
  General `1234,5`, Indonesian month names in untagged dates); typing `1.234,5` stores 1234.5, and
  the formula bar shows `1234,5`. `number_format = "en"` or `"id"` in `settings.toml` sets it apart
  from the interface language. Files, CSV exports, `TEXT()` results and agent (MCP) results keep
  Excel's invariant format codes and en-US numbers; a format's own locale tag (`[$-409]`,
  `[$€-407]`) still wins.

### Changed

- Sheets: a picture an `IMAGE` formula downloaded in Kantor is saved into the file as Excel saves
  one, so Excel shows it without downloading and the file shows it offline. Pictures Excel saved
  for `IMAGE` cells (and pictures placed in cells) now follow their cells when rows or columns are
  inserted, deleted or moved (before, they stopped showing), also through undo and saves.
- Sheets: a picture, chart or slicer set to move but not size with its cells keeps its size when
  rows or columns under it are hidden (by a filter, for instance), as in Excel.
- Sheets: a pivot table copied with its sheet keeps its name (`PivotTable1`), as in Excel, since
  pivot table names only need to be unique on their sheet.
- Sheets: inner items of a compact pivot table are indented under their outer item, as Excel
  draws them. Cells with an indent from their alignment (Format Cells) are now drawn indented in
  the grid too, as in Excel (they already were in the PDF).

- Sheets: custom table styles, as in Excel. *New Table Style…* (Table Design, the Table menu or
  the palette) names a style and formats each table element (whole table, first and second
  column and row stripes, first and last column, header and total rows, first and last header and
  total cells) with font, borders and fill, sets stripe sizes, and can make it the default style
  for new tables in the workbook. Right-click a style in the gallery to modify, duplicate, delete
  or set it as the default; built-in styles can be duplicated as a starting point. Tables in these
  styles are drawn with them on screen and in the PDF, each change is one undo step, and the
  styles are saved in the workbook as Excel saves them. Custom table styles that come with a file
  are now kept when it is saved (before, they were dropped), unchanged when nobody touched them.
- Sheets: Excel 97-2003 (`.xls`) files bring Excel 2007's conditional formats: colour scales, data
  bars, icon sets (also reversed or without values, and ratings), top/bottom N, and the rules made
  from Excel's templates (text that contains, begins or ends with, dates, blanks, errors,
  duplicate and unique values, above and below average), in their priority order and with *Stop
  If True*. They are saved into the new `.xlsx` as Excel 2007 rules.
- Sheets: `IMAGE` and `WEBSERVICE` formulas download from the internet, as in Excel. Cells show
  `#BUSY!` while they wait and update (with the cells that use them) when the answer arrives;
  downloads are kept until Kantor quits, and `F9` fetches `WEBSERVICE` again. `IMAGE` takes
  `https` addresses only and doesn't follow redirects; `WEBSERVICE` gives `#VALUE!` when it
  can't get an answer, as Excel does.
- Sheets: `IMAGE` pictures are drawn in their cells (fit, fill, original size, or a size you
  give), and pictures Excel saved in a workbook, including "Place in Cell" pictures, show
  without a connection and are kept when you save.
- Sheets: a workbook opened from a file whose formulas download asks first with a bar above
  the grid ("This workbook downloads pictures or data from the internet": *Allow* / *Block*),
  once per file until Kantor quits, like Excel's security warning. *Let Formulas Download from
  the Internet* in the command palette (or `[sheets] web_formulas = false` in `settings.toml`)
  turns downloading off; the formulas then show `#BLOCKED!`. `kantor convert` never downloads.
- Docs: text in grouped shapes (and in shapes on a drawing canvas) is shown, wrapped inside its
  shape and turned with it, on screen and in the PDF. Double-click a shape in the group to edit its
  text, as with a text box.
- Docs: SmartArt is drawn, on screen and in the PDF, from the shapes Word saved for it (with
  Slides' SmartArt code). Double-click a SmartArt shape to edit its text; it's saved to both the
  drawing and the SmartArt's data, so Word shows the edit too. Items can't be added or removed.
- Docs: radar, bubble, stock and 3-D charts (drawn flat) are drawn too, as in Slides.
- Docs: with Track Changes on, inserting and deleting table columns is tracked as Word does it
  (each cell marked inserted or deleted, the column widths it changed kept as a formatting change),
  and tracked rows and cells are shaded as in Word (inserted light blue, deleted pink). Table, row
  and cell property changes in files from Word open (they used to force Save As), show as a
  "Formatted Table" balloon, and can be accepted or rejected.
- Docs: a field's code (Alt+F9, Shift+F9 and the code box) shows the codes of the fields nested in
  it in braces, as Word does (`IF { MERGEFIELD Amount } > 100 …`); typing braces in the code box
  nests fields.
- Slides, Sheets and Docs: charts that were shown as a placeholder are drawn, on screen and in the
  PDF: surface charts (as PowerPoint's 2-D contour view, filled bands or a wireframe, with the
  value bands in the legend), pie of pie and bar of pie (the last points, or the ones chosen,
  taken out of the pie into a smaller pie or a stacked bar, joined by series lines), and the
  Office 2016 types: waterfall (with its totals and connector lines), funnel, treemap, sunburst,
  histogram (Excel's automatic bins, a bin width or count, overflow and underflow bins), Pareto
  and box & whisker (quartiles, whiskers, mean markers and outliers). Sheets draws them from the
  live cells. They are kept as they were when saved; the newer types can be moved and resized in
  Slides but their data isn't edited in Kantor yet. Map charts still show a placeholder.
- Slides: SmartArt in the common layouts (Basic Block List, Vertical Bullet List, Basic Process,
  Basic Cycle) is laid out again when its frame is resized, instead of being stretched, and items
  can be added and removed: right-click a shape for *Add Shape After* or *Add Shape Before* (also
  in the palette; the SmartArt frame alone adds after the last item), type into the new shape, or
  press Delete on a shape to remove its item with its sub-items. The arrows of processes and
  cycles follow, and the data model and drawing are saved so PowerPoint shows the same items. Other
  layouts (hierarchies and the rest) keep PowerPoint's drawing, are scaled when resized, and say
  so when you try to add or remove items.
- Slides: East Asian vertical text uses the font's vertical glyph forms (the `vert` / `vrt2`
  OpenType features): brackets, parentheses, the long vowel mark ー and the ideographic comma and
  full stop are drawn in their vertical shapes, upright, on screen and in the PDF (fonts without
  them keep the turned glyphs). `mongolianVert` text stacks its lines left to right, as
  PowerPoint does.
- Slides: SmartArt shapes can be turned with their turn handle, as in PowerPoint; the text turns
  with the shape, the angle is saved on the SmartArt's item so PowerPoint keeps it, and a
  SmartArt laid out again keeps the turned shapes turned. (Deleting a SmartArt shape removes its
  item, in the layouts Kantor lays out.)
- Docs: tables centred or right-aligned in Word are placed that way, on screen and in the PDF
  (before, every table started at the left margin plus its indent). *Table Properties…* (table
  toolbar or palette) sets a table's alignment and its indent from left, as Word's Table tab; each
  change is one undo step, tracked with Track Changes on, and saved as Word saves it.
- Docs: *Merge Cells* and *Split Cells…* (table toolbar or palette), as in Word. Merging joins the
  selected cells (growing the selection over merged cells it cuts through) and keeps the text of
  each one; splitting divides a cell into any number of columns and rows, adding grid columns and
  rows where needed with the cells around them spanning them, and spreads its paragraphs over the
  new cells. Both are one undo step and saved as Word saves them (`w:gridSpan`, `w:vMerge`). With
  Track Changes on, merging down a column is tracked as Word tracks it ("Merged Cells", shaded light
  yellow, the moved text as an insertion and a deletion); merging across columns and splitting say
  "This action will not be marked as a change", as Word does. Cell merges tracked in Word open
  (they used to force Save As) and can be accepted or rejected.
- Docs: field codes are typed in the text, as in Word. With codes shown (Alt+F9 or Shift+F9),
  clicking a code or moving into it with the arrow keys puts the caret between its braces; the
  arrows, Home and End move through it, typing, Backspace and Delete edit it (each edit one undo
  step), and the field keeps its result until F9 updates it. This replaces the small code box that
  opened on a double click (Ctrl+F9 still asks for a new field's code in it).

### Fixed

- Docs: the popover that edits a floating object's text is titled after what it edits: "SmartArt
  text", "Shape text" (a shape or a group's shape) or "Text box", in the same style as Kantor's other
  popovers, with a matching hint and status message (it said "Text box" for everything).
- Cloud storage: a cloud file that was open when Kantor was killed or crashed opens editable again
  on the next start instead of "Read-only: locked by" yourself; Kantor takes back its own lock
  with the token it recorded.
- Sheets: an icon set in reverse order (*Reverse Icon Order*) brought in from an `.ods` or `.xls`
  file, or on a sheet whose rules were changed in Kantor, keeps that order when saved.
- Docs: text wraps around a turned picture or shape's turned bounds, as in Word, instead of its
  unturned box (text could run under a turned picture's corners).
- Docs: rejecting a table of contents line added by a tracked update removes its page reference
  too (an empty `PAGEREF` field was left behind), and rejecting a removed line brings its fields
  back.
- Sheets: a workbook with its own table styles saved by Excel no longer needs repairing in Excel
  after Kantor saves it (the styles' revision ids were written without their namespace being
  declared ignorable).

## [0.8.0] - 2026-11-16

Kantor now edits the parts of Office files it used to only show. In Docs: headers, footers and
footnotes on the page, Word fields (tables of contents, cross-references, F9), floating pictures
and shapes with text wrapping around them, threaded comments, and Track Changes for formatting,
tables and fields. In Slides: groups, SmartArt text, tables typed into on the slide, and more chart
types. In Sheets: shapes and text boxes, chart data labels and Move Chart, pivot grouping,
calculated fields and Show Values As, and `FORECAST.ETS` with Excel's exact results. Strict Open
XML files open too, and 418 of 424 public real-world files open, save and print without a problem.

### Added

- Docs: more floating objects are drawn, on screen and in the PDF: groups of shapes and pictures
  (moved and sized as one) and drawing canvases; charts (column, bar, line, area, pie, doughnut and
  scatter, from the values saved in the file, with Slides' chart drawing); outer shadows of shapes
  and pictures; and turned pictures and text boxes, drawn turned (the text box's text turns with
  it). Text set to wrap Tight or Through follows the object's wrap polygon instead of its box.
- Docs: *Next change* and *Previous change* also go through the headers, footers, footnotes and
  endnotes, as in Word: after the last change in the text, the next one in a header (or note) is
  opened for editing and selected, and back again.
- Docs: a tab stop set past the right margin is honoured as in Word 2013 and later: the line runs
  into the margin up to it (a right-aligned page number or a form line that ends there), instead of
  the stop acting as if it were at the margin.
- Docs: *Format Page Numbers…* (palette, and a button on the Header & Footer bar) sets a section's
  page number format (1, 2, 3 / a, b, c / A, B, C / i, ii, iii / I, II, III), whether page numbers
  include the chapter number (from numbered headings of a chosen level, with Word's separators,
  e.g. "2-5") and whether numbering continues from the previous section or starts at a number,
  saved as Word's `w:pgNumType`.
- Docs: comments can be replied to, resolved and reopened, as in Word: each comment card shows
  its thread (the replies under the first comment), a Reply box, and Resolve / Reopen; a
  resolved thread is dimmed and folded to its first comment. Deleting the first comment deletes
  the whole thread. Threads are saved the way Word 365 saves them (`commentsExtended`,
  `commentsIds`, `commentsExtensible` and `people` parts), so replies and resolved comments from
  Word open as threads and come back to Word unchanged.
- Docs: with Track Changes on, formatting changes are tracked as in Word (bold, italic,
  underline, fonts, sizes, colours, styles, alignment, indents, spacing, lists and tab stops):
  each shows as a balloon beside the page ("Formatted: Font: Bold", with its author and date) and
  is accepted (the formatting stays) or rejected (the old formatting comes back) on its own, from
  the balloon, the Review menu or the palette. Formatting changes in files from Word are no longer
  resolved only by Accept All / Reject All.
- Docs: with Track Changes on, *Replace All* strikes each match through and inserts the
  replacement after it; inserting a table row marks it inserted and deleting a row (or the
  whole table) marks it deleted with its text struck through until the change is accepted, as
  Word does; deleting a floating picture or shape marks it deleted, and text box edits are
  tracked. Inserted and deleted rows in files from Word open (they used to send Save to Save
  As) and are accepted or rejected like any change. Lines with tracked changes get Word's
  change bar in the left margin.
- Docs: Track Changes now covers headers, footers, footnotes and endnotes: edits made in them
  are recorded and shown (deletions struck through, on screen and in the PDF), the change at
  the caret is accepted or rejected while editing them, and Accept All / Reject All resolve the
  changes in them too. Spell check works in a header, footer or note being edited.
- Docs: with Track Changes on, updating fields (`F9`, *Update Table*) and inserting a field are
  tracked as Word does: the old result is struck through and the new one inserted, so a table
  of contents or a cross-reference that changed can be reviewed and rejected. Saved files with
  tracked fields pass the Open XML validator (a deleted field's code is written as Word's
  `w:delInstrText`, and tracked simple fields as complex ones).
- Sheets: Data Validation… has Excel's *Apply these changes to all other cells with the same
  settings*: it extends the change to every cell with the active cell's rule.
- Sheets: conditional formatting draws rules' borders (on screen and in the PDF), data bars
  follow their minimum and maximum lengths, borders, negative bar colours and axis setting from
  the file (Excel 2007 bars run from 10 % to 90 % of the cell, as in Excel), and "between" date
  rules highlight. Changing one rule on a sheet no longer drops the file's Excel 2010 extras of
  the others (custom icon sets, data bar borders, lengths, negative colours and axis) on save.
- Sheets printing: *Insert Page Break*, *Remove Page Break* and *Reset All Page Breaks* (the
  toolbar's printer menu or the palette) work as in Excel, show as dashed lines in the sheet and
  are saved in the file. Page Setup edits a different first page and different odd and even
  pages' headers and footers, and prints notes (Sheet ▸ Comments: at the end of the sheet or as
  displayed on the sheet). Patterned cell fills print as their patterns, and header and footer
  pictures (`&G`) and theme colours in headers print as in Excel.
- Sheets: a sort under a filter or in a table is remembered as in Excel: the filter button
  shows an arrow on the sorted column, *Reapply* sorts again after edits, and the sort is saved
  in the file (and read from Excel's files).
- Sheets: a typed time (`9:30`, `9:30 PM`, `14:05:30`, `27:15`) or date and time
  (`11/16/2026 9:30`) is a time, as in Excel: it shows with an `h:mm`-style format, adds and
  subtracts, and meets time validation rules; the formula bar shows it as Excel does
  (`9:30:00 AM`). On Indonesian systems dates are typed day first (`16/11/2026 9:30`) and
  Indonesian month names work (`16-Agu-2026`).
- Docs: Word 97-2003 (`.doc`) files open with their floating pictures (PNG, JPEG), shapes and
  text boxes, placed, wrapped and drawn as in Word and saved into the new `.docx`. Floating
  objects in headers and footers, grouped shapes and freeform shapes drawn with formulas are
  still left out, and the status bar says so.
- Docs: comments in Word 97-2003 (`.doc`) files come in with their authors, initials and the text
  they cover (without their dates).

- Sheets: OpenDocument spreadsheets (`.ods`) open with their pictures (PNG, JPEG), charts
  (column, bar, line, area, pie, doughnut and scatter, with titles, legend, axis titles, series
  colours and data labels), shapes, lines and text boxes, defined names (so formulas using them
  stay live) and page setup (paper, orientation, margins, scaling, header and footer, print area
  and print titles), all saved into the new `.xlsx`. Radar, bubble and stock charts, other picture
  formats, freehand shapes and form controls are left out with an import note.

- Sheets: pivot tables close their remaining gaps with Excel. **Group** a date field by seconds,
  minutes, hours, days (or a number of days), months, quarters and years (Years and Quarters
  become fields of their own, as in Excel), a number field by Starting at / Ending at / By, and
  **Group Selection** makes Group1, Group2… of the items you pick; **Ungroup** undoes either.
  **Insert Calculated Field** adds a field worked out from the others (`=Revenue/Units`).
  **Value Field Settings** has Show Values As (% of Grand Total, Column or Row Total, % Of, % of
  Parent Row / Column / Parent Total, Difference From, % Difference From, Running Total In,
  % Running Total In, ranks and Index) with its base field and item. **Field Settings** gives each
  row or column field its own subtotals (Automatic, None or any of the eleven functions), form,
  Repeat Item Labels, a blank line after each item, sorting (A to Z, Z to A or by a value) and a
  label, value (Top 10 too) or date filter. **PivotTable Styles…** picks any of the 84 built-in
  styles with Row / Column Headers and Banded Rows / Columns. Everything is one undo step, kept
  by Refresh and saved as Excel saves it; files with these settings now refresh and rearrange
  instead of being refused.
- Sheets: `FORECAST.ETS`, `FORECAST.ETS.CONFINT`, `FORECAST.ETS.SEASONALITY` and
  `FORECAST.ETS.STAT` calculate, with Excel's exponential triple smoothing. Results match
  Excel's to the last digit, including seasonality detection, missing points (filled in or
  zero) and repeated dates (averaged, or any of the seven aggregations).
- Sheets: `GROUPBY` and `PIVOTBY` take several functions at once: `HSTACK(SUM,AVERAGE)` puts
  each in its own columns under the function names, `VSTACK(SUM,AVERAGE)` gives each group one
  row per function, and `VSTACK(HSTACK(SUM,AVERAGE),{"Total","Mean"})` names them yourself.
- Sheets: `EUROCONVERT` converts between the euro and the currencies it replaced, with
  Excel's rates and rounding, and `FILTERXML` picks values out of XML with an XPath
  expression (several matches spill down the column).
- Sheets: `IMAGE` and `WEBSERVICE` are recognised. They show `#BLOCKED!` for now, because
  Kantor doesn't download from formulas yet. `CUBEVALUE` and the other cube functions, `RTD`,
  `STOCKHISTORY`, `TRANSLATE`, `DETECTLANGUAGE`, `COPILOT` and `PY` keep the results Excel
  saved in the file instead of showing `#NAME?`. Typed in Kantor, they give the error Excel
  gives without a connection.
- Sheets: a new pivot table on the same data as another shares its cache, as Excel does, and
  Move or Copy brings a sheet's pivot tables to the copy.
- Strict Open XML files (Office's "Strict Open XML" Save As type, ISO/IEC 29500 Strict) open in
  Sheets, Docs and Slides instead of being refused, date cells included. Save writes them under
  the same name as standard Open XML (Transitional), the format Excel, Word and PowerPoint save by
  default and every Office version and LibreOffice opens.
- Docs: fields from Word show their results, on the page and in the PDF, instead of grey
  placeholders: a table of contents, cross-references, caption numbers, dates, document
  properties and links. F9 (Update Field) updates the fields in the selection or at the caret as
  Word does: page references get Kantor's own page numbers, cross-references the bookmark's
  text, captions their numbers, dates and times their format, and a mail merge field shows
  «Name». Update Table rebuilds a table of contents from the headings, keeping its TOC styles and
  linking each line to its heading. Each update is one undo step.
- Docs: Ctrl+click follows a hyperlink. A link to a place in the document jumps there; web and
  e-mail addresses open in your browser, and other kinds of address ask first.
- Slides: tables, charts and SmartArt can be selected, dragged, nudged with the arrow keys,
  resized with their handles, deleted, copied and pasted as in PowerPoint. Resizing a table
  scales its columns and rows; a chart is drawn again at its new size. A pasted chart or SmartArt
  gets its own copy of its data (and the chart's workbook), so editing it leaves the original
  alone. Charts and SmartArt can be grouped with other shapes; tables can't (as in PowerPoint).
  Saving changes only the object's position and size in the file.
- Slides: table cells are typed into on the slide: click a cell for the caret, double-click for a
  word. Tab and Shift+Tab go to the next and previous cell (its text selected), and Tab in the
  last cell adds a row. Drag a border between two columns to make one wider and the other
  narrower. The edit panel stays for fills and for whole rows and columns.
- Slides: rows and columns can be added to and removed from tables with merged cells. A row or
  column added inside a merged cell widens it, and removing the first row or column of a merged
  cell hands its text to the cell that takes its place, as PowerPoint does.
- Slides: text in a turned shape is drawn turned on screen, as in the PDF and PowerPoint, and so
  is vertical text (reading down, reading up, East Asian vertical), in the editor, the
  thumbnails and the slide show.
- Slides: groups can be edited as in PowerPoint. Click a group to select it, click again (or
  double-click) to select a shape inside it, Esc goes back to the group. Moving, resizing or
  turning a group moves its shapes with it; a shape inside can be moved, resized, turned,
  recoloured, given new text or deleted (a group left with one shape is ungrouped). Group
  (`Ctrl G`), Ungroup (`Ctrl Shift G`) and Regroup are in the right-click menu and the command
  palette; Shift or Ctrl click selects several shapes, which then move, nudge, copy and delete
  together. Groups inside groups work too, groups can be copied, and every step can be undone.
- Slides: the text of SmartArt can be edited in place: click the SmartArt, then the shape, and
  type. The fill and outline of its shapes can be changed too. Saving updates both PowerPoint's
  drawing and the SmartArt's data, so PowerPoint shows the edit. Adding or removing SmartArt items
  and changing its layout need PowerPoint's layout engine and aren't possible; *Convert to Shapes*
  (right-click menu, palette, or Ungroup) turns SmartArt into a group of ordinary shapes.
- Sheets: Format Shape for shapes, text boxes and lines (right-click one, the Shapes menu or the
  command palette), as in Excel: no fill, a solid colour with transparency or a gradient; no line,
  a line colour, width and dash type, and arrowheads at either end of a line; and where the text
  sits (top, middle, bottom). Each change is one undo step, and a save rewrites only the shapes you
  changed.
- Sheets: a shape's text keeps its mixed formatting when you edit it, and the editor has a
  toolbar to make the selected text (or all of it) bold, italic or underlined and to set its font,
  size, colour and alignment. The shape shows the formatted text as you type.
- Sheets: in a dark theme, the dark default text of shapes with no fill is drawn in the theme's
  text colour, as cells' Automatic text already is; text with a colour of its own keeps it.
- Sheets: notes are drawn in their own box from the file, where Excel puts it, with a line and
  arrowhead to the cell's corner. A shown note's box is moved and resized by dragging it or its
  handles, as in Excel (one undo step, saved to the file); double-click it to edit, Delete removes
  the note.
- Sheets: notes keep their formatted text (bold, italic, underline, font, size, colour) on screen
  and when edited, and the note editor has a toolbar to format the selected text. The editor sits
  on the note's box and follows it when the sheet scrolls. Notes you don't touch are saved exactly
  as they were.
- Sheets: frozen rows taller than the window no longer stop the sheet from scrolling. As in
  Excel, the frozen rows keep most of the window (their bottom is cut off) and the rows below
  them still scroll in the strip that's left.
- Sheets: Move Chart (Chart panel, command palette), as Excel's dialog: "New sheet" puts a chart on a chart sheet of its own, "Object in" puts it on a worksheet (a chart sheet's chart too). One undo step, saved as a real chart sheet.
- Sheets: Shift+F11 inserts a worksheet, as in Excel.
- Sheets: Move or Copy with "Create a copy" brings a worksheet's charts, pictures and tables (a table gets a new name as in Excel: `Sales` becomes `Sales2`); the copy's charts read the copy's cells.
- Sheets: chart sheets can be copied (Move or Copy) and get a tab colour (Tab Color…).
- Sheets: the Chart panel sets data labels (value, category name, series name, percentage on pies; label position and number format, for all series or one) and axis options (minimum, maximum, major unit, logarithmic scale, reverse order, number format, display units), drawn on screen and in PDFs. Charts from `.xlsx` and `.xls` files keep theirs, and a chart you don't change is saved exactly as it was.
- Docs: floating pictures, shapes and text boxes from Word are laid out and drawn, on the page and
  in the PDF, instead of grey placeholders: placed from the page, the margins, the column, the
  paragraph, the line or the character as Word does, with the text wrapping around them (Square,
  Tight, Through, Top and Bottom) or with them behind or in front of the text, in their stacking
  order. Pictures keep their cropping; shapes their outline (every Word shape), colours, dashes
  and arrowheads. Click one to select it, drag it to move it or a handle to resize it, press
  Delete to remove it, and choose Layout Options (In Line with Text, Square, Tight, Through, Top
  and Bottom, Behind Text, In Front of Text) from the button beside it, as in Word. Double-click
  a text box to edit its text. Each change is one undo step, and objects you didn't touch are
  saved exactly as they were.
- Docs: a footnote too long for its page continues at the bottom of the next one, under Word's
  continuation separator (with the document's "continued" notice, if it has one), and endnotes
  go at the end of each section when the document says so (Word's "End of section").
- Docs: headers and footers are edited on the page, as in Word. Double-click the top or bottom
  margin and type there with the same editor as the body text (formatting, styles, alignment, tab
  stops, pictures, tables and fields); the body text dims, and a double click on it or Esc goes
  back. A Header & Footer bar sets Different First Page, Different Odd & Even Pages, Link to
  Previous (per section), the header's distance from the top edge and the footer's from the
  bottom, inserts the page number or page count, and goes to the footer (header). The changes are
  one undo step, and Save writes only that header or footer part (a new one gets its own part).
- Docs: footnotes and endnotes are edited where they are, with the normal editor (formatting,
  pictures, tables). Insert Footnote (Ctrl+Alt+F) and Insert Endnote (Ctrl+Alt+D) put the caret in
  the new note; a double click on a note's number goes to the note, and on the note's own number
  back to the text (Esc too).
- Docs: field codes, as in Word. Alt+F9 shows every field's code (`{ PAGEREF _Toc123 \h }`)
  instead of its result and back, Shift+F9 the field at the caret; double-click a code to edit it,
  and Enter or F9 updates the field and shows its result. Ctrl+F9 starts a new field from its
  code. Insert Field… (palette) lists common fields: the date and time with a format, page number
  and page count (1, 2, 3 or i, ii, iii…), author, title, file name, and a bookmark's text or page,
  showing the code it inserts. Insert Bookmark… adds, goes to and deletes bookmarks, and Insert
  Cross-reference… points to a heading, bookmark, footnote, endnote or caption (its text, page
  number, number or "above/below", as a link). F9 also works in headers, footers and notes, and
  F9 with the whole document selected updates their fields too. Printing and PDF always show the
  results.

- Sheets: shapes, text boxes, lines and arrows, groups and form-control buttons on a sheet are
  drawn as in Excel instead of grey boxes: their geometry (all of Excel's preset shapes and
  freeforms), solid and gradient fills, outlines with dashes and arrowheads, turns and flips, and
  their text with its alignment, margins and fonts. They print with the sheet and in the PDF.
  Double-click a shape or text box to edit its text (one undo step; the rest of the file is saved
  as it was). The toolbar's Shapes menu inserts a text box, rectangle, rounded rectangle, oval,
  line, arrow, right arrow or speech bubble at the active cell, and Move or Copy brings a sheet's
  shapes and text boxes with it.
- Slides: drag a table's row border to set that row's height, as in PowerPoint (rows still grow
  to fit their text); the height is saved in the file. Table cells take bullets and numbering
  from the toolbar's list buttons, like text boxes; Alt+Shift+Right and Alt+Shift+Left move list
  items a level deeper or up (Tab still moves to the next cell). Dragging a table's resize handle
  shows the table scaled live, not only its outline.
- Slides: chart data can be restructured anywhere, as in PowerPoint's *Edit Data*: insert a
  category above or below the current one, delete any category, insert a series left or right of
  the current one and move a series earlier or later in the plot order. The embedded workbook
  follows (cells move with their series, and emptied cells no longer keep old values).
- Slides (and Sheets): radar (with markers or filled), bubble and stock charts (high-low lines,
  up/down bars) are drawn on screen and in the PDF instead of a placeholder; 3-D column, bar,
  line, area and pie charts are drawn flat.
- Slides: SmartArt shapes can be moved and resized one by one (select the SmartArt, then click
  a shape in it), their text box going with them. Saving writes the new place into PowerPoint's
  drawing and the custom position and size (`custLinFactNeighbor`, `custScale`) into the
  SmartArt's data, as PowerPoint does. SmartArt inside a group is now shown from its drawing and
  its text can be edited there too. A resized SmartArt is still scaled, not laid out again.
- Slides: East Asian vertical text (`eaVert`, also `mongolianVert`) is drawn as PowerPoint draws
  it, on screen and in the PDF: Chinese, Japanese and Korean characters stand upright down the
  line while Latin text and numbers are turned, and the ideographic comma and full stop sit at the
  top right. Stacked WordArt text (`wordArtVert`, `wordArtVertRtl`) stands every character
  upright.

### Changed
- Docs: files with a table of contents or cross-references are saved in place like any other
  file (they used to need a new name). Their fields are written back as they were.
- Docs: `SECTIONPAGES` in a header or footer shows the number of pages in its section.

### Fixed
- Sheets: renaming a table that came from a file keeps its calculated column formulas in the
  saved file, so Excel still fills new rows with the formula.
- Docs: a `.docx` whose XML parts start with a byte order mark (files written with Microsoft's
  Open XML SDK) was saved damaged, and Kantor couldn't open the saved file again.
- Docs: a page break at the very end of a paragraph no longer leaves an empty page after it.
- Sheets: deleting a chart sheet no longer warns that formulas will show #REF! (no formula can refer to a chart sheet).
- Sheets: a spelling check started partway down the sheet asks "Do you want to continue checking
  at the beginning of the sheet?" when it reaches the end, as Excel does, instead of going on from
  the top by itself.
- Sheets: in Manage Rules showing the rules of the current selection, Move Up and Move Down move a
  rule past the next rule shown (as Excel does) instead of swapping it with a rule the list hides.
- Sheets: in a sheet copied with Move or Copy, formulas naming the original sheet's tables now
  name the copy's tables (`Sales` → `Sales2`), as in Excel.
- Sheets: workbooks whose parts aren't where Excel puts them open now ("specified file not found"
  before): the workbook part under another name or at the package's root, and part names written
  with backslashes or in another case, as some non-Microsoft tools write them.
- Sheets: `.ods` files whose XML is indented (spaces and line breaks between cells) open now.
- Sheets: cells pointing at a cell format the file doesn't have get the default format, as Excel
  repairs them, instead of being saved pointing nowhere (Excel offered to repair the saved file).

- Docs: after closing the Header & Footer bar, the lines from comments and formatting balloons
  to their text were drawn too low until the next keystroke or click.
## [0.7.0] - 2026-11-15

Sheets tabs work like Excel's: insert, delete, rename, move or copy, colour and hide sheets, and
edit chart sheets in place. Notes move with their cells when you sort, paste or fill. Docs lays
out and edits tab stops, so a table of contents from Word shows its dotted leaders. And after
opening 424 public real-world files, the crashes, hangs and most refusals they turned up are
fixed.

### Added
- Docs: tab stops work as in Word. Left, center, right, decimal and bar tabs from a file (and from
  its paragraph styles, including stops a paragraph clears) are laid out, and leaders (dots,
  hyphens, underscores, heavy and middle dots) are drawn on the page and in the PDF, so a table
  of contents from Word shows its dotted lines and page numbers lined up at the right margin.
  Decimal tabs line up on the document's decimal symbol (a comma in Indonesian Word). Tabs…
  (command palette) sets, clears and clears all stops of the selected paragraphs with a position
  in cm, an alignment and a leader, and changes the default tab stop interval. On the ruler, the
  caret paragraph's stops are shown; click the ruler to set one of the kind picked in the
  selector at its left, drag a stop to move it or off the ruler to remove it, and double-click
  one to open Tabs…. Each change is one undo step and is saved as Word saves it.
- Sheets: chart sheets can be edited as in Excel. Showing one selects its chart, and the Chart
  panel (the Chart button over it) changes its type, title, legend, axis titles, series colours
  and data range, saved back into the chart's part. A chart sheet's tab has Excel's right-click
  menu: Rename, Delete, Move Left, Move Right, Hide and Unhide; worksheet tabs offer Unhide for
  hidden chart sheets. Each change is one undo step, and a chart sheet deleted, saved and then
  brought back with Undo is saved again.
- Sheets: worksheet tabs have Excel's commands, in one right-click menu shared with chart sheets
  (and in the command palette): Insert, Delete (it asks first when the sheet has something on
  it), Rename (or double-click the tab; Excel's name rules), Move or Copy… (a "Before sheet"
  list and "Create a copy"), Move Left and Move Right, Tab Color… (the workbook's theme
  colours with their tints, Excel's standard colours, No Color; the colour shows under the
  tab), Hide and Unhide… (hidden chart sheets too; the last visible worksheet can't be hidden
  or deleted). A + button after the last tab adds a sheet. Renaming a sheet rewrites the
  formulas, names and charts that refer to it; deleting one turns references to it into
  `#REF!`, as Excel does; a copy (`Sheet1 (2)`) brings the cells, formats, merged cells,
  column widths, conditional formatting, data validation, notes, print settings and the sheet's
  own names. Each command is one undo step, and the order, hidden sheets and tab colours are
  saved.
- Sheets: notes follow their cells as in Excel. Sorting moves them with their rows, Paste brings
  the notes of cells copied in Kantor (and replaces those of the cells pasted over), Cut and
  Paste moves them, and the fill handle copies them along with the cells. Each is still one undo
  step.

### Fixed
- Docs: in a table of contents from Word, the first line (where the TOC field starts) was blank
  and lost on save; its text is now shown and kept.
- Sheets: workbooks from other programs that Kantor refused or crashed on now open (found
  by opening 424 public real-world files, see `docs/realworld-sweep.md`): ones without a
  styles part, with parts of it missing or pointing at fonts that aren't there, and with
  rows or cells that have no cell reference.
- Sheets: a file the reader can't cope with says it can't be opened instead of closing
  Kantor.
- Sheets: `.ods` files from LibreOffice with whole-row or whole-column formatting open in
  seconds instead of minutes.
- Sheets: `.ods` files with a sheet name Excel doesn't allow (a sheet linked from another
  file) open, with that sheet renamed and an import note.
- Docs: saving a document whose section settings were empty (`<w:sectPr/>`) no longer
  writes a file Word reports as damaged.
- Slides: `.ppt` decks with groups drawn at a very large internal scale are saved as
  `.pptx` PowerPoint opens without repairs.
- Strict Open XML workbooks and documents, and Word 6/95 documents, are named as such
  when refused, instead of a parser error or "not a Word document".

## [0.6.0] - 2026-11-14

Kantor works with a shared cloud drive and speaks Indonesian. Open from Cloud and Save work
with Nextcloud, OpenCloud or any WebDAV server: conflicts are caught instead of overwriting a
colleague's work, files someone else has open are read-only with their name, and you keep
working offline until the server is back. The whole interface is available in Indonesian. Sheets
also gets notes you can edit, spell check, chart sheets, and pictures and charts from `.xls`
files.

### Added
- Sheets: Excel 97-2003 files (`.xls`, `.xlt`) bring their pictures (PNG, JPEG) and charts
  (column, bar, line and area, also stacked, pie, doughnut and scatter, with their titles, axis
  titles, legend and series colours), placed over the same cells as in Excel, and chart sheets
  open in their own tab. They follow their cells, can be moved, resized and deleted like an
  `.xlsx`'s, and saving as `.xlsx` keeps them. Other chart types (radar, surface, bubble, bar of
  pie, combination), EMF/WMF pictures and shapes are left out with a note; 3-D charts are shown
  flat.
- **Cloud storage** over WebDAV (Nextcloud, OpenCloud/ownCloud, any WebDAV server), in Sheets,
  Docs and Slides. *File* → *Cloud Accounts…* adds an account with an app password, which is kept
  in the system keychain; *File* → *Open from Cloud…* browses its folders and remembers the last
  one. `Ctrl S` uploads in the background with progress in the status bar. The upload checks that
  the server's copy is still the one you opened (`If-Match`). If someone else saved in the
  meantime, a dialog offers to save your version as a copy next to theirs
  (`Laporan (konflik Budi 2026-11-14).xlsx`), reload theirs, or overwrite theirs. Opening a file
  locks it; if someone else has it open, it opens read-only with their name. Locks are refreshed,
  released on close and quit, and cleaned up after a crash. If the server can't be reached, you
  keep working and the status bar says *Not synced* until you choose *Sync now*. These screens are
  in English or Indonesian, following the system language or `language` in settings.toml.
  Uploads have no fixed time limit, so big files on slow links finish, but a link that died is
  noticed within about 30 seconds (no data moving, or the server not answering checks while a
  reply is awaited); saves that waited upload by themselves when the server answers again, with
  backoff after a failure; giving up on an upload closes its connection, so it can't come back
  to life and compete with the retry. Reopening a cloud file after a restart needs no download to confirm
  it's unchanged: Kantor records the ETag after its own unlock and compares the server's SHA1
  (`oc:checksums`, sent with `OC-Checksum` on upload) when only the ETag moved. Files of 8 MB or more go up in parts (Nextcloud chunked upload v2,
  TUS on OpenCloud), so an upload cut off half-way continues where it stopped, also after a
  restart. A file locked by someone else opens truly read-only, with a bar naming them (their
  display name from the server) and *Edit now* once they close it. Closing or quitting with
  changes that aren't on the server yet asks whether to sync now, keep the local copy for later,
  or cancel. Working copies live in Kantor's data folder (moved from the cache folder on the first
  start); synced ones unused for 30 days are deleted, unsynced ones never.
- **Indonesian interface** for the whole app: menus, toolbars, dialogs, palette commands, status
  bar, settings and messages in Sheets, Docs, Slides and the start screen (about 1,500 strings).
  It follows the system language, or `language` in settings.toml, or `KANTOR_LANG`. The command
  palette matches commands in both languages. The widgets' own text (input menus, date picker,
  dialog buttons) is translated too, and text Kantor writes into new content (PivotTable
  captions, blank table headers) follows the interface language like Office; existing text in a
  file is never rewritten. Tool results for AI agents (MCP) stay in English. Terms:
  docs/i18n-glossary.md.
- Sheets: PivotTables made in Kantor while the interface is Indonesian keep their Indonesian
  labels after saving, reopening and refreshing, in Kantor, Excel and LibreOffice: the row and
  column header captions, the Values caption and Total Keseluruhan are written as the pivot's
  caption attributes, and blank items get the "(kosong)" caption. Labels the file format has no
  place for (each item's subtotal, "(All)", "(Multiple Items)") follow Excel's English after a
  reopen, as in Excel. PivotTables from other files are never given captions.
- **Read-only documents** in Sheets, Docs and Slides: *Make Read-Only* / *Allow Editing* in the
  command palette. Typing, pasting, formatting, structural changes, dragging and edits from the AI
  assistant or MCP clients are refused; selection, copy, find, zoom, print and export work.
- Sheets: Excel 97-2003 files (`.xls`, `.xlt`) bring their comments (notes), data validation
  (drop-down lists, number, date and text length rules, custom formulas, input and error
  messages) and conditional formatting (cell value and formula rules with their font, fill and
  border formats), and saving as `.xlsx` keeps them. Excel 2007 data bars, colour scales and icon
  sets in `.xls` files, and rules whose formula Kantor can't read, are left out with a note.
- Sheets: OpenDocument spreadsheets (`.ods`) open with their formatting: fonts, fills, borders,
  number formats, alignment, wrap, merged cells, column widths, row heights, hidden rows, columns
  and sheets, tab colours and frozen panes.
- Sheets: OpenDocument spreadsheets (`.ods`) also bring their comments (notes), data validation
  (drop-down lists, whole number, decimal, date, time and text length rules, custom formulas,
  input and error messages) and conditional formatting (cell value, formula, text, top/bottom,
  above/below average, duplicate, error and date rules with their formats, colour scales, data
  bars, icon sets and ratings), and saving as `.xlsx` keeps them. A rule whose condition has no
  Excel counterpart is left out with a note.
- Sheets: Review > Spelling (F7, or the toolbar's spelling button) checks the text cells as
  Excel does, from the active cell or in the selection (formulas and numbers are skipped):
  Ignore Once, Ignore All, Add to Dictionary, Change and Change All (each one undo step), and a
  dictionary language picker.
- Sheets: chart sheets from Excel files (a tab that is one whole chart) are shown in their place
  among the sheet tabs, the chart filling the window and following the cells it reads. Commands
  that work on cells say so instead of changing a sheet out of sight. PDF export, printing and
  `kantor convert` print each chart sheet on its own landscape page. Saving keeps them, in the
  same order.
- Sheets: notes (comments) in `.xlsx` and `.xls` files are shown as in Excel: a small red
  triangle in the cell's top-right corner, and the note with its author in a box beside the
  cell while the pointer is over it. They move with inserted and deleted rows and columns.
- Sheets: notes can be added, edited and deleted as in Excel: *New Note* / *Edit Note*
  (Shift+F2, a cell's right-click menu or the toolbar's Notes menu) opens a box beside the
  cell that starts with your name (Settings' author, else your account name). Clicking
  elsewhere or pressing Escape ends the edit and keeps the text, as in Excel. The same menus
  have *Delete Note* (the selected cells' notes), *Show/Hide Note*, *Show All Notes* and
  *Previous/Next Note*; the palette has them too. Each change is one undo step, and saving
  writes the notes so Excel shows them (notes you didn't change keep their formatting and box
  size; a note shown all the time stays shown in Excel). Right-clicking a cell now opens a menu
  (Cut, Copy, Paste and the note commands); right-clicking outside the selection selects the cell.

### Fixed
- Slides: after Apply in the table or chart data editor, the chart (or table) stays selected
  instead of the slide title. Tab and Shift+Tab now move between the editor's cells, Escape
  closes it, and Backspace in an empty cell no longer deletes the chart.
- Sheets: after a save, inserting or deleting rows and columns could put a file's notes on the
  wrong cells until the workbook was opened again.
- Sheets: workbooks with notes made by openpyxl (and other tools that write absolute part
  paths) open; they failed with "specified file not found in archive". Note authors are read
  too.
- Charts in Sheets, Slides and PDF export: axis labels go on the side of the plot where the axis
  is. A bar chart with its categories in reverse order (first at the top) drew its value labels
  inside the plot, over the first bars; they now sit above the plot, as in Excel, or below it
  when the axis crosses at the maximum category.
- Docs: Up and Down no longer get stuck on a line when the line above (or below) is shorter and
  wraps, and clicking right of a wrapped line puts the caret at that line's end instead of the
  start of the next line. End on a line that wraps inside a long word stays on that line.

### Changed
- Indonesian spell check flags far more typos: 904 archaic and regional spellings in the
  bundled dictionary that sit one keystroke from everyday words (such as "tingi" for "tinggi",
  "todak" for "tidak", "masarakat" for "masyarakat") are no longer accepted.
- Spelling suggestions put the fix for swapped letters or a missing or extra double letter
  first ("tingi" suggests "tinggi", "recomend" suggests "recommend").
- Sheets: Fill Down, Fill Right and dragging the fill handle are much faster on big workbooks
  when they copy formulas (nine formulas down 10 000 rows of a 90 000-row workbook: 2.3 s →
  0.5 s; 1 000 rows: 0.37 s → 0.18 s), and SUMIF, COUNTIF, SUMIFS and the other criteria
  functions with text criteria recalculate about a third faster.
- Sheets: filling formulas down a big range is about a third faster again (10 000 rows of the
  90 000-row workbook: 0.40 s → 0.28 s), and redoing such a fill is faster too.
- Sheets: writing the recovery copy of a big workbook no longer pauses typing (90 000 rows:
  about 60 ms → 5 ms on the UI thread); Save and autosave start quicker the same way.

### Fixed
- Sheets: conditional formatting rules from `.xls` files are applied and listed in Manage Rules
  in the file's priority order (the first rule first, as in Excel). They were reversed.

## [0.5.0] - 2026-11-13

Kantor opens old Office files: Word 97-2003 `.doc`/`.dot`, `.rtf`, PowerPoint 97-2003
`.ppt`/`.pps`/`.pot`, and Excel 97-2003 `.xls`/`.xlt` now with their formatting. Each opens as an
unsaved copy and saves as `.docx`, `.pptx` or `.xlsx`. Docs and Slides check spelling offline in
English and Indonesian. Docs gets Track Changes for your own typing, footnotes and endnotes, and
table rows that break across pages; Sheets gets print preview, Freeze Panes that works on a
scrolled sheet, and much faster open, sort, fill and editing on big workbooks; charts from files
can be restyled and Slides charts gain and lose series. Every saved file is now checked in CI
against Microsoft's Open XML validator, which found and fixed element-order errors that could
make Excel and Word offer to repair a file. Files changed with the new features still haven't
been opened in Excel, Word or PowerPoint themselves.

### Added
- Docs opens Word 97-2003 documents and templates (`.doc`, `.dot`), as Sheets opens `.xls`: the
  file opens as an imported document and Save asks for a name for a new `.docx`, leaving the
  original untouched. Text, character and paragraph formatting, styles and headings, lists,
  tables (merged cells, borders, shading), page size, margins and sections, headers and footers,
  hyperlinks and inline PNG/JPEG pictures come over; the status bar lists what didn't
  (text boxes, floating shapes, comments, WMF/EMF pictures). Password-protected files and files
  from Word 6/95 are refused with a message. `kantor convert` takes `.doc` too (to `.docx` or
  `.pdf`), and the Windows installer and macOS app offer Kantor for `.doc` and `.dot`.
- Docs opens `.rtf` files (from WordPad, TextEdit, Word or LibreOffice) as an unsaved copy: text
  in any code page, formatting, styles and headings, lists, tables with merged cells, page setup
  and sections, headers and footers, PNG and JPEG pictures and links come in. Save writes a
  `.docx` and never overwrites the `.rtf`; footnotes, comments, text boxes and WMF/EMF pictures
  are left out, and the status bar says so. `kantor convert` turns `.rtf` into `.docx` or `.pdf`,
  and Kantor shows in "Open with" for `.rtf` files.
- Sheets: Excel 97-2003 files (`.xls`) open looking as they do in Excel, not just their values:
  fonts, fill colours, borders, number formats, alignment (wrap, indent, rotation), merged cells,
  column widths, row heights, frozen panes, gridlines, hidden rows, columns and sheets, tab
  colours, the sheet that was open, hyperlinks, named ranges and page setup (paper, orientation,
  margins, fit to page, print area and titles, headers and footers, page breaks). Workbooks in
  the 1904 date system show the right dates. Excel 97-2003 templates (`.xlt`) open too. Saving
  still writes a new `.xlsx`. Comments, data validation, conditional formatting, charts and
  pictures in `.xls` files aren't imported yet.
- Slides opens PowerPoint 97-2003 presentations (`.ppt`, and `.pps` shows and `.pot` templates):
  slides, masters, text with its formatting, bullets and fonts, shapes, pictures, tables,
  backgrounds, speaker notes and hidden slides. Like `.xls` in Sheets, the file opens unsaved
  and Save writes a new `.pptx`; the `.ppt` is never changed. Transitions and animations are left
  out; EMF/WMF pictures show as a grey box in Kantor (PowerPoint shows them in the saved
  `.pptx`). Password-protected files and PowerPoint 95 files can't be opened. `kantor convert`
  turns `.ppt` into `.pptx` or `.pdf`.
- Spell check in Docs and Slides, offline, for English and Indonesian: misspelled words get a red
  wavy underline as you type. Right-click one for up to five suggestions, Ignore All or Add to
  Dictionary (your words are kept in `dictionary.txt` next to settings.toml). Text marked with a
  language in a Word file is checked in that language; everything else uses
  `[spelling] language` (`en_US` or `id_ID`, by default your system's language). Turn it off with
  "Check Spelling as You Type" in the Review menu or the command palette. URLs, e-mail addresses,
  words with digits and ALL-CAPS words aren't flagged. The dictionaries add about 1 MB to Kantor.
- Right-clicking the page in Docs, or the slide in Slides, opens a menu with Cut, Copy and Paste.
- Sheets: **print preview**. Page Setup and Print (`Ctrl P`) show the sheet's pages beside the
  settings exactly as Export as PDF writes them, with Page n of m, zoom (Fit, 50 to 300 %), and
  every change to the settings shown as you make it. Only the page on screen is drawn, in the
  background, so a long sheet opens its preview at once. Print's button prints the pages shown.
- Sheets: the Chart panel now changes charts that came with the file too: chart type, title,
  legend position, axis titles, series colours and data range. Kantor changes only those parts
  of the chart; everything else in it (layouts, formatting, Excel's extensions) is saved as it
  was. Combo, 3-D and other chart types Kantor can't make keep their type and data range.
- Sheets: the Chart panel has axis titles and a colour for each series, for charts made in
  Kantor as well.
- Slides: the chart data panel adds a series after the last one and removes the series of the
  current cell. The chart's embedded workbook gets the same change (later series move into the
  removed one's cells), and a table there that covered the chart's data grows or shrinks with
  it, so PowerPoint's *Edit Data* still matches.
- Docs: **Track Changes** (`Ctrl Shift E`, Review menu, palette). While it's on, what you type is
  recorded as an insertion and what you delete stays, struck through in your colour, as a deletion,
  both under your name (Settings → author, else your account's name) and the time. Deleting text
  you inserted yourself just removes it, as in Word. Enter and joining paragraphs are tracked too.
  Accept or reject each change, or all of them; undo works as usual. The switch is saved in the
  file, so Word keeps tracking. Formatting changes aren't tracked.
- Docs: **footnotes and endnotes**. Notes from Word files show with their numbers: footnotes at the
  bottom of the page that refers to them, under a short line, endnotes after the text; numbering
  follows the file (format, start, restart per section or per page). *Insert Footnote*
  (`Ctrl Alt F`) and *Insert Endnote* (`Ctrl Alt D`) add one at the caret; double-click a note
  (or its number) to edit or delete it. Notes you don't touch are saved byte for byte. The PDF
  shows them the same way.

- Continuous check of saved files (CI): every test file, and files using tables, charts,
  conditional formatting, data validation, pivot tables, page setup, comments, tracked changes,
  headers and footers, slide tables, chart data and notes, is opened, edited and saved through
  Kantor, then validated with the Open XML SDK and opened in LibreOffice. Errors the original file
  doesn't have fail the build (`tools/fidelity/office_check.py`).

### Changed
- **Big workbooks are faster to work with.** Measured on the generated 90 000-row workbook
  (810 000 formulas, `scripts/corpus/gen_big_xlsx.py --table`, `cargo run --release -p
  sheets_engine --example big_timing`), best of three, before → after:
  - **Opening** is about 2.5× faster (9.3 s → 3.5 s on a quiet machine): each filled-down
    formula is parsed once, not once per row.
  - **Sorting** the 90 000 rows takes ~40 ms instead of ~0.4 s, and undoing it ~10 ms instead
    of ~0.3 s: rows move whole.
  - **Fill** (fill handle, Ctrl+D) of 9 formulas down 1000 rows takes ~0.26 s instead of 1–2 s,
    in manual and automatic calculation: only the new cells and the formulas that read them
    are recalculated, not the whole workbook.
  - **Editing a cell** in automatic calculation recalculates only what depends on it (~0.15 s
    instead of ~1 s here, most of it the summary's SUMIFS over whole columns). Workbooks with
    dynamic arrays, circular references, or changes to sheets, rows, columns, names or tables
    are still recalculated in full; F9 always recalculates everything.
- Sheets: **Freeze Panes** works from what is on screen, as in Excel: on a scrolled sheet the rows
  above and columns left of the top-left cell on screen go out of sight until Unfreeze, and with
  A1 (or the top-left cell on screen) active the panes split at the middle of the screen. Freeze
  Top Row and Freeze First Column freeze the top row and left column on screen. Saved to `.xlsx`
  as Excel saves it and read back on open.
- Docs: a table row taller than what's left of the page now breaks across pages at a line, as in
  Word, unless the row is set to stay on one page; header rows ("Repeat as header row") repeat at
  the top of every page the table continues on. On screen and in the PDF.
- Docs: accepting or rejecting a tracked paragraph mark (an inserted or deleted paragraph break) now
  works on its own, not only with Accept All / Reject All.

### Fixed
- Files Kantor saves now pass Microsoft's Open XML SDK validator (Microsoft 365 file format), so
  Excel and Word shouldn't ask to repair them:
  - **Sheets:** font settings in `styles.xml` (bold, italic, underline, strikethrough) were written
    in an order Excel doesn't expect, in every saved workbook with formatted text; conditional
    formatting styles had the same problem with number formats, borders and alignment.
  - **Sheets:** workbooks with pivot tables and slicers listed the pivot caches after the slicer
    list in `workbook.xml`.
  - **Docs:** new documents had their style definitions out of order, the Normal style twice, and
    the zoom setting in the wrong place in `settings.xml`.
- Sheets: Ctrl+arrow (and Ctrl+Shift+arrow), Ctrl+Home, Home, Enter and Tab after typing, and the
  arrow keys while pointing at cells for a formula skip hidden rows and columns and rows a filter
  hides, as in Excel.
- Sheets: a quick click on a chart or picture could leave it stuck to the pointer (it moved with
  the mouse until the next click).
- Slides: in text boxes that don't wrap text (python-pptx's default text box, and many imported
  .ppt slides), centred and right-aligned lines were drawn far off the slide, so only the
  left-aligned lines showed, on screen and in PDFs. Each line now sits in the box as PowerPoint
  puts it, and a line wider than the box spills over its edges.

## [0.4.0] - 2026-11-12

Kantor comes to Windows (10 and 11, x64 and Arm; installer and portable zip, unsigned for now), and
your work survives crashes: recovery copies, a Recover Unsaved Work prompt and opt-in autosave.
Sheets pins frozen rows, hides and unhides rows and columns, and can now create what it used to
only show: Page Setup, Format as Table, conditional formatting rules, data validation and charts.
Docs gets Print, headers and footers, page numbers, sections, comments and tracked changes; Slides
gets Print with handouts and editing of tables and chart data. Save no longer freezes the window on
big workbooks. Files made or changed with the new features haven't been opened in Excel, Word or
PowerPoint yet.

### Added

#### Windows (new platform, x64 and Arm)
- Kantor builds and runs on **Windows 10 and 11**. The GUI uses GPUI's DirectX backend, Segoe UI
  is the default interface font (Cascadia Mono or Consolas for monospace), and keyboard shortcuts
  use Ctrl as on Linux.
- **Installer** `Kantor-Setup-x64.exe` / `Kantor-Setup-arm64.exe` (Inno Setup): installs per user
  without an administrator prompt and adds a Start menu entry, an uninstall entry, **Open with**
  entries for .xlsx/.xlsm/.xls/.ods/.csv/.docx/.pptx (your default apps stay as they are) and an
  optional PATH entry. A **portable zip** `Kantor-x64.zip` / `Kantor-arm64.zip` is also built.
  Both are unsigned for now (SmartScreen asks once); signing turns on when a certificate secret
  is configured, see docs/windows-signing.md.
- **Updates on Windows:** the in-app updater downloads the new installer, checks it against the
  signed manifest and runs it silently once Kantor quits, then reopens Kantor after *Restart to
  update*. Portable copies replace their own files. The update manifests gain the
  `windows-{x86_64,aarch64}-{setup,portable}` assets.
- **Command line on Windows:** `kantor.com`, a console front shipped next to the windowed
  `kantor.exe`, so `kantor convert`, `kantor pdf`, `kantor mcp` and `kantor --version` print
  to the terminal.
- **MCP on Windows:** the app listens on 127.0.0.1 behind a per-run token kept in the user's
  profile, with the same protocol as the Unix socket. AI keys go to Windows Credential Manager.
  Settings live in `%APPDATA%\Kantor`, the session and update state in `%LOCALAPPDATA%\Kantor`.
- CI runs clippy and every test on windows-latest, and the nightly build makes Windows x64 and
  arm64 installers and smoke-tests them on the runner (silent install, `--version`, convert,
  MCP against the running app, silent uninstall).

#### All apps
- **Recovery copies:** every document with unsaved changes gets a copy in your data folder
  (`~/.local/share/kantor/recovery` on Linux, `~/Library/Application Support/Kantor/recovery` on
  macOS, `%LOCALAPPDATA%\Kantor\recovery` on Windows) two minutes after its first unsaved change
  (at a pause in typing) and whenever the window loses focus. The window only takes a snapshot
  (≈50–150 ms for a 90,000-row workbook); the copy is built and written in the background,
  atomically. Copies are removed when you save, close with *Don't Save*, or quit normally.
- **Recover unsaved work:** after a crash, power cut or killed process, the next Kantor lists the
  documents it kept, with when they were last copied. *Restore* opens a copy as the original
  document with its unsaved changes; *Save* writes to the original file, asking first if that file
  changed on disk since. Nothing is written to the original until you save. *Discard* deletes the
  copy. *Ctrl K → Recover Unsaved Work…* shows the list again after *Not Now*.
- **Autosave** (off by default): `Ctrl K → Turn Autosave On or Off`, the *Autosave* switch in the
  status bar, or `[autosave] enabled = true` in `settings.toml` (`idle_seconds`, default 30). It
  saves `.xlsx`, `.docx` and `.pptx` files that already have a name, after you stop typing;
  workbooks are written in the background. Imported files (`.csv`, `.ods`, `.xls`, `.xlsb`), files
  with content Kantor can't keep, and files changed on disk by someone else are never autosaved;
  they still get recovery copies.
- **Print… in Docs and Slides** (`Ctrl P` in every app, the toolbar's printer menu, *Ctrl K →
  Print…*): the pages go to a temporary PDF that opens in your PDF viewer to print, as Sheets
  already did. Slides prints full-page slides, **notes pages** (the slide above its speaker notes)
  or **handouts** with 1, 2, 3 (with lines for writing), 4, 6 or 9 slides per A4 page; `Ctrl P`
  repeats the layout chosen last. `kantor convert --notes deck.pptx notes.pdf` and
  `--handouts N` do the same without a window.

#### Docs
- **Headers and footers** are shown on every page and printed: the file's own parts, with Word's
  rules for "different first page", "different odd and even pages" and "Link to Previous"
  between sections; a header or footer taller than its margin pushes the text in. Pictures in
  them (letterhead logos) are drawn too. Edit them with the toolbar's header button, *Ctrl K →
  Header and Footer…* or a double-click in a page's top or bottom margin: the text of each
  header/footer the section uses, alignment, page number and page count buttons, and the two
  options. Kantor writes back only the parts you changed (plus `settings.xml` for odd and even
  pages), so other headers stay byte for byte.
- **Page numbers:** `PAGE` and `NUMPAGES` fields show each page's number (in the section's
  format: 1, i, I, a, A, restarting where the file says) on screen and in the PDF. *Add Page
  Numbers* puts "Page 1 of 9" centred in the footer; *Insert Page Number Field* adds one at the
  caret.
- **Comments** from Word show as cards beside the pages, next to the text they're on (which is
  highlighted); *New comment* (`Ctrl Alt M`, the toolbar's Review menu, the palette) comments on
  the selection, and each card can be edited or deleted. Untouched comments are saved byte for
  byte; Kantor creates `comments.xml` for a document's first comment.
- **Tracked changes** show in the author's colour: insertions underlined, deletions struck through
  (also in the PDF). Accept or reject the change at the caret (then go to the next), or all of
  them, from the Review menu or the palette; Accept All / Reject All also resolve paragraph-mark
  and formatting changes. Files with comments or tracked changes no longer have to be saved
  under a new name; a file with track changes switched on opens normally, with a note that
  Kantor's own edits aren't tracked.
- **Sections:** each section keeps its own paper size, orientation and margins (a landscape
  appendix in a portrait report); next-page, continuous, odd and even section starts are laid
  out. *Insert Section Break (Next Page)* starts a new section at the caret, and Page setup (and
  the ruler's margins) change the caret's section. The PDF has each page at its own size.

- **Tab stops:** tabs line text up at the paragraph's (and its style's) left, centre, right and
  decimal stops, and at the document's default stops after them, on screen and in the PDF; they
  used to show as one space. Leaders aren't drawn yet.

#### Slides
- **Edit tables:** double-click a table (or the toolbar's edit button, *Ctrl K → Edit Table or
  Chart Data…*) for a panel with its cells: type into them, add rows above or below and columns
  left or right of the current cell, delete them, and fill a cell with a theme colour or none.
  New rows and columns copy their neighbour's formatting, the frame grows or shrinks with them,
  and the rest of the table's XML is kept byte for byte. One undo step per Apply.
- **Edit chart data:** the same panel for charts: category labels, series names and values, and a
  category added at the end or the last one removed. The chart redraws at once (and in the PDF);
  the chart part's cached values and ranges and the embedded workbook's cells are updated, other
  parts and cells untouched. Series can't be added or removed yet.

#### Sheets
- **Page Setup…** (print menu in the toolbar, palette) for the active sheet, with Excel's four
  tabs: paper (A4, Letter, Legal, F4/Folio, A3, A5, B5, Executive, Tabloid), orientation, scale or
  fit to N pages wide × M tall, first page number, page order; margins in centimetres with
  Normal/Wide/Narrow presets, centre horizontally/vertically; header and footer presets or your
  own left/centre/right text with Excel's codes (`&P`, `&N`, `&D`, `&T`, `&F`, `&A`); print area
  (from the selection or typed, several ranges allowed), rows and columns to repeat, gridlines,
  row and column headings, black and white. **Set Print Area** / **Clear Print Area** work on the
  selection directly. One undo step each; saved as `pageSetup` (other attributes such as the
  printer settings link are kept), `pageMargins`, `printOptions`, `headerFooter`, `fitToPage` and
  the `_xlnm.Print_Area` / `_xlnm.Print_Titles` names; the print area and titles follow inserted
  and deleted rows and columns. Export as PDF and Print use the new settings. Sheets you didn't
  change keep the file's own markup byte for byte.
- **Insert Chart** (chart menu in the toolbar, palette): Column, Stacked Column, Bar, Stacked
  Bar, Line, Stacked Line, Pie, Area, Stacked Area or Scatter from the selection or the data around
  the active cell (labels in the first row and column become series names and categories; series
  in columns unless there are more columns than rows), placed beside the data and drawn by the same
  renderer as a file's charts, following the cells as they change. A **Chart** panel beside the
  grid changes its type, title, legend position, series from rows or columns and data range; move,
  resize and delete work as for other charts. One undo step each; the chart and its data follow
  inserted and deleted rows and columns. Saved as a chart part (`c:chartSpace` with `c:f`
  references and cached values) in the sheet's drawing, a new drawing part when the sheet had
  none; a later save in the same session updates or removes it there.
- **Data Validation…** (toolbar, palette) for the selection, with Excel's three tabs: Settings
  (allow any value, whole number, decimal, list, date, time, text length or a custom formula;
  between, greater than… with minimum/maximum as values, dates such as 2026-01-31 or 31/01/2026,
  times such as 9:30, or `=formulas`; a list from typed items or `=cells`, also on another sheet;
  ignore blank; in-cell dropdown; the cells it applies to), Input Message and Error Alert (Stop,
  Warning, Information with title and message). OK puts the rule on those cells, taking them out
  of any rule they had, as Excel does; **Clear All** removes validation from them. One undo step
  each; rules follow inserted and deleted rows and columns. A sheet whose validation you changed
  is saved with its rules as `<dataValidations>` (lists on other sheets included, the file's
  Excel 2010 copy of them dropped); other sheets keep the file's markup byte for byte.
- **Conditional Formatting** menu in the toolbar (and the palette): Highlight Cells Rules
  (greater than, less than, between, equal to, text that contains, a date occurring, duplicate
  values), Top/Bottom Rules (top/bottom N items or %, above/below average), Data Bars (gradient or
  solid, six colours), Color Scales (Excel's twelve) and Icon Sets (arrows, triangles, traffic
  lights, signs, symbols, flags, ratings) for the selection; **New Rule…** with every rule type
  including "use a formula", a format from Excel's presets or a custom fill, font colour, bold,
  italic, underline and strikethrough, and stop if true; **Manage Rules…** lists the rules of the
  selection or the sheet in priority order to edit, delete, move up/down and set stop if true;
  **Clear Rules** from the selection or the sheet. One undo step each. A sheet whose rules you
  changed is saved with its rules written from the model and the new formats appended to the
  file's `<dxfs>`; other sheets keep the file's markup byte for byte.
- **Format as Table** (Ctrl+T or Ctrl+L, Table menu in the toolbar, palette): the selection or
  the data around the active cell, "My table has headers" (without, a header row with Column1,
  Column2… goes in the empty row above, else a new row), and a gallery of the built-in Light,
  Medium and Dark styles drawn as the grid draws them. Blank or repeated header names are made
  unique as in Excel; overlapping a table, a PivotTable, merged cells or the sheet's filter is
  refused. The filter buttons are on.
- **Table Design** panel beside the grid for the table at the active cell: rename (structured
  references in formulas follow), style, Header Row, Total Row (uses the empty row below or
  inserts one; "Total" label and a SUM, or COUNT for text, in the last column), Banded
  Rows/Columns, First/Last Column, Filter Button, a total row function per column (None, Sum,
  Average, Count, Count Numbers, Max, Min, StdDev, Var, written as `SUBTOTAL(109,Table1[Col])`
  etc. as Excel does), and **Convert to Range** (structured references become A1 references).
  Each change is one undo step. New tables are saved as table parts with their relationship,
  `<tableParts>` entry and content type; tables changed in Kantor are rewritten from the model,
  keeping their id and their columns' calculated column formulas; other tables stay byte for
  byte.
- **Frozen rows stay put** while the sheet scrolls, like frozen columns already did: the frozen rows
  (and the top-left corner when rows and columns are both frozen) are pinned under the column
  letters. Everything drawn on the grid follows: the selection and fill handle, the in-cell editor
  (clipped to its pane), formula reference outlines, merged cells crossing the split (each pane shows
  its part), data bars and icons, filter buttons, drop-down lists, and charts and pictures, which
  are drawn in up to four panes and clipped to each. Arrow keys, Ctrl+arrows, Page Up/Down and
  Find scroll the cell into view below the frozen rows; the wheel scrolls the rest even over the
  frozen rows.
- **Hide Rows / Unhide Rows / Hide Columns / Unhide Columns** in the row and column header menus,
  a new View (snowflake) menu in the toolbar with Excel's freeze choices, and the palette;
  Ctrl+9 / Ctrl+Shift+9 / Ctrl+0 / Ctrl+Shift+0 as in Excel. One undo step each, saved as hidden
  rows and columns; unhidden rows and columns come back at their old height and width. Headers
  show Excel's double line where rows or columns are hidden; double-click it (or drag it) to show
  them again. As in Excel, Unhide Rows leaves rows that a filter hides alone (it says how many);
  clear or change the filter to show them.

### Changed
- Sheets' `.xlsx` writer is shared by Save, autosave and recovery copies (no change to the files
  written).

#### Sheets: no more pauses on big workbooks
Measured on the generated 90 000-row workbook (`scripts/corpus/gen_big_xlsx.py`), release builds,
same machine, 3 runs each, load average 1.4–2.4 unless noted:
- **Save and Save As write in the background.** The window was frozen for the whole save
  (5.3 s here; ~12 s under load); now it pauses ~55 ms to copy the workbook, and the file is
  built and written in the background while you keep working. The status bar shows
  "Saving…"; edits made meanwhile keep the workbook unsaved; Save pressed again during a save
  saves the latest state when it's done. A failed save (disk full, no permission, read-only
  file, folder gone) replaces nothing, keeps your changes and says so in a notice. The file
  is written to a temporary file and renamed over the old one, keeping its permissions.
  Recovery copies are removed only once the save is on disk. Closing or quitting while a
  save is being written waits for it ("Saving “…”…", then closes), and "Don't Save" also
  waits rather than cut a write short.
- **Conditional formatting is kept across edits.** Each edit made every rule work out its
  range again (min/max, sorted values, duplicates: ~105 ms per edit on the `--cf` sample).
  Now an edit outside a rule's range costs ~0.5 ms, one inside a rule's range ~15 ms (only
  that rule is redone); undo and redo likewise. Rules over formula results are redone after
  a recalculation.
- **Typing in a cell** of the big workbook: what an edit asks of the engine went from ~42 ms
  to ~4.4 ms (the used range was found by visiting every cell; now one step per row).
- **Opening** the 90 000-row file got ~1 s slower in 0.3.x (7.98 s → 9.03 s): data validation
  and print settings each read the whole 200 MB sheet XML again. They now share one read, on a
  second thread while the cells load: 8.28 s.

#### Sheets
- Freeze Panes, Freeze Top Row, Freeze First Column and Unfreeze are no longer undo steps, as in
  Excel; they still mark the workbook as changed.

### Fixed

#### All apps
- Saving a Docs or Slides file made it readable by its owner only (0600); it now keeps the
  permissions it had.
- Vendored IronCalc kept a second copy of every edit's undo data for the whole session (a
  queue meant for syncing a remote copy, never sent); it is now emptied as edits are
  processed.

#### Slides
- Saving a presentation with an edited slide no longer rewrites `[Content_Types].xml` with its
  entries reordered.

#### Sheets
- Total row labels and functions of tables (`totalsRowLabel`, `totalsRowFunction`) were not read
  from files, and a column's data format id was read from its header's (vendored IronCalc).
- Print titles made of both rows and columns (`$A:$A,$1:$2`) lost their second part when Kantor
  saved the file (IronCalc keeps one part of a union); the whole name is written again.
- Hidden columns from a file were drawn 24 px wide; they now take no room, and arrow keys step
  over hidden rows and columns.

## [0.3.1] - 2026-11-11

Pivot tables can now be made in Kantor: Insert PivotTable…, a PivotTable Fields panel (also for
pivots that came in a file) and Delete PivotTable. Pivots made in Kantor have not yet been opened
in Excel; they are saved with `refreshOnLoad` so Excel rebuilds them from their source.

### Added

#### Sheets
- **Insert PivotTable…** (toolbar PivotTable menu, command palette): the source is the Excel table
  the active cell is in, else the selection, else the data around the active cell, shown as an
  editable reference (`Sheet1!$A$1:$D$13` or a table name) and checked as you type (a name in every
  header cell, each one different, rows under it). The pivot goes on a new sheet (`Sheet2`…, at
  `A3`, as in Excel) or at a cell you type. It works in any workbook: one with no pivots yet, a
  new one, or a `.csv`/`.ods`/`.xls` import.
- **PivotTable Fields** panel beside the grid, for new pivots and those from files: check a field
  (text goes to Rows, numbers to Values as Sum, as in Excel), drag fields from the list or between
  Filters / Columns / Rows / Values (each chip also has a menu to move it up, down or to another
  area), Value Field Settings (Sum, Count, Average, Max, Min, Product, Count Numbers, StdDev,
  StdDevp, Var, Varp; a custom name; the source's or another number format), an item picker for
  report filters and row/column fields, Compact / Outline / Tabular layout, subtotals off / at the
  top / at the bottom, and grand total row and column. Every change lays the pivot out again from
  its source and is one undo step. Open it from the menu, the palette or the status bar's
  PivotTable chip; it follows the active cell into another pivot.
- **Delete PivotTable** removes the pivot at the active cell (one undo step); its parts, and its
  cache once no pivot uses it, are left out of the next save.
- New pivots are saved with their own parts (definition, cache with `refreshOnLoad`, records,
  relationships, the workbook's `<pivotCaches>`, content types; `PivotStyleLight16` and Excel's
  captions), so Kantor reads them back as it wrote them and they refresh, move with inserted rows
  and columns and answer GETPIVOTDATA like pivots from Excel.

### Fixed

#### Sheets
- Pivot tables: the grand total row and column were swapped when only one of them was on
  (`colGrandTotals` is the row at the bottom), and an item above a nested Σ Values field showed the
  first value field's total on its own row.

## [0.3.0] - 2026-11-11

Sheets catches up with how Excel files really look and work: conditional formatting, per-row
heights, Excel tables with sort and AutoFilter, data validation drop-downs, charts and pictures on
sheets, pivot tables that survive saving and refresh, AGGREGATE/GROUPBY/PIVOTBY/GETPIVOTDATA, and
printing / PDF export (also `kantor convert book.xlsx book.pdf`). Kantor can now update itself:
this is the first release the in-app updater offers.

### Added

#### Packaging
- Every download (dmg, AppImage, tarballs) ships `THIRD_PARTY_LICENSES.txt`: the licence texts of
  all ~610 crates linked into Kantor, generated at packaging time by
  `scripts/third-party-licenses.py`. On macOS it is inside `Kantor.app/Contents/Resources`.

#### Sheets
- Printing and PDF export (and `kantor convert book.xlsx book.pdf`) draw the charts and pictures
  on worksheets where they sit over the printed cells. An object across a page break is split,
  each page showing its part; print areas clip objects, fit to page and scale shrink them, hidden
  rows and columns shrink objects anchored over them, and objects in repeated title rows aren't
  repeated (as in Excel). Without a print area, objects beside the data widen the printed range,
  as Excel's does. Charts use their live cell values and keep vector, searchable text; pictures are
  embedded at their own resolution (JPEGs as they are). Hidden objects and those set not to print
  (`fPrintsWithSheet="0"`) are left out; shapes and text boxes aren't printed yet.
- **Pivot tables** are kept when a workbook is saved (they used to be dropped): the pivot table
  definitions, their caches and records, the workbook's `<pivotCaches>` list, relationships and
  content types are carried, and a pivot's location and its cache's source range follow inserted
  and deleted rows and columns. Pivot tables are drawn with their style (the built-in
  `PivotStyleLight/Medium/Dark 1–28`, coloured by the workbook theme: header, row subheadings,
  subtotals, grand totals, report filters), and the status bar shows **PivotTable · name** when
  the active cell is in one. **Refresh PivotTable** (Alt+F5) and **Refresh All PivotTables**
  (Ctrl+Alt+F5) recompute them from their source (a range, a table or a defined name): row and
  column fields in compact, outline or tabular form, the definition's item order with new items
  after, hidden and collapsed items, report filters, subtotals at the top or bottom, grand totals,
  several data fields with sum, count, average, max, min, product, count numbers, StdDev(p) and
  Var(p), and the data fields' number formats. A refresh is one undo step and rewrites the pivot's
  definition, cache and records for the next save. Inserting or deleting rows or columns through
  a pivot table is refused, as in Excel, and so is a refresh that would overwrite other cells.
  `GETPIVOTDATA` works against the pivot tables' cells (data field by caption or source field
  name, field/item pairs in any order) and follows refreshes and moved pivots.
  Slicers and timelines are kept too (their caches, parts, drawing anchors and the workbook and
  sheet extensions listing them), though Kantor doesn't show them yet.
- Charts and pictures on worksheets are shown over the grid, as in Excel: column, bar, line,
  area, pie, doughnut, scatter and combination charts (the Slides chart renderer, with the
  workbook theme's colours and fonts), and pictures with their cropping. They sit where their
  anchors put them and move with scrolling, frozen columns, row and column resizing and inserted
  or deleted rows and columns. Charts read their cells live: an edit or a recalculation redraws
  them, and axis and label number formats come from the cells. Click one to select it, drag to
  move it, drag a handle to resize it, Delete removes it; each is one undo step and is saved
  into the drawing's anchor (untouched drawings are saved byte for byte). Shapes, text boxes and
  unsupported chart types show as a placeholder box.
- **Export as PDF…** and **Print…** (toolbar printer menu, palette) and `kantor convert book.xlsx
  book.pdf` print a workbook the way Excel does (new crate `sheets_pdf`): each sheet's paper (A4,
  Letter, Legal, F4/Folio and Excel's other `paperSize` codes or a custom size), orientation,
  scale and *fit to pages wide/tall*, margins, horizontal/vertical centring, print area (several
  areas print on their own pages), print titles repeated after their page, manual row and column
  breaks, page order, printed gridlines and headings, headers and footers with `&P` `&N` `&D` `&T`
  `&F` `&Z` `&A`, sections, fonts, sizes and colours, first-page and odd/even variants. Without a
  print area the used range prints (cells with a value, fill or border). Hidden rows, columns and
  sheets are left out; rows without a stored height grow to fit wrapped or turned text. Cells keep
  number formats, fonts, fills, all 13 border styles, indent, rotation and stacked text, shrink to
  fit, centre across selection, justify, fill alignment, merged cells, overflow into empty
  neighbours, `####` for numbers too wide, conditional formats with data bars and icons, and table
  styles. Fonts are embedded subset with ToUnicode (text can be searched and copied). *Print…*
  writes a temporary PDF and opens it in the system's PDF viewer. Pages are read between frames
  and written by a background thread as they come: the 90,000-order sample (6,183 pages) exports
  in about 10–17 s after opening, peak memory 215 MB.
- `kantor convert` turns `.xlsx`, `.xlsm`, `.xls`, `.xlsb`, `.ods` and `.csv` into PDF: all visible
  sheets or `--sheet NAME`, with `--fit-width`, `--fit-page`, `--scale N`, `--landscape`,
  `--portrait`, `--paper a4|letter|legal|f4|…|WxHmm` and `--no-print-area` overriding the file.
- The engine reads the print settings IronCalc doesn't model (`Workbook::print_settings`), prints
  column widths as Excel does (`print_columns`) and keeps all 13 border styles apart (the grid
  draws the broken ones dashed, as before). Icon-set shapes are shared by the grid and the PDF.
- Excel tables are shown with their table style: header and total rows, banded rows and columns,
  first / last column, from the built-in Light, Medium and Dark styles (coloured from the
  workbook's theme, as Excel does) and the workbook's own table styles. Typing under a table
  without a total row extends it (calculated columns follow); rows and columns inserted inside
  one grow it (new columns get a `ColumnN` header); editing a header renames the column and the
  formulas that use it. All undoable, and saved into the table's part.
- Structured references work: `Sales[Units]`, `Sales[@Units]`, `Sales[[#Totals],[Units]]`,
  `Sales[#All]`, `Sales[[#Headers],[#Data]]`, column ranges and `[@Units]` inside a table. They
  follow the table as it grows and are saved as written (`[#This Row]` in the file, `@` on
  screen); before, they turned into fixed ranges on save.
- Sort: **Sort A to Z / Z to A** by the active cell's column (a table's rows, the selection, or
  the data around the active cell, with a header row guessed as Excel does) and **Custom Sort…**
  by several columns. Excel's order: numbers and dates, text (any case), FALSE/TRUE, errors,
  blanks last; stable; formulas move with their rows (relative references follow the row,
  absolute ones stay). Rows hidden by a filter stay put. One undo step. In the column header menu,
  the palette and each filter button.
- AutoFilter: **Filter** (`Ctrl Shift L`) puts filter buttons on a table or a data range; a button
  opens a menu to sort, filter by a text, number or date condition (equals, contains, begins
  with, greater than, between, before…) or by ticking values in a searchable list, or clear the
  column's filter. A filtered column's button shows a funnel. **Clear Filters** and **Reapply
  Filters** are in the palette. Filtered rows are hidden rows; SUBTOTAL and AGGREGATE skip them,
  and the filter is saved as Excel writes it (`<autoFilter>`, hidden rows) and read back from
  Excel's files, including filters Kantor keeps but can't edit (top 10, colours, dynamic dates).
  A 90 000-row table sorts in about 0.4 s and filters in under 0.1 s (release build).
- Rows have their own heights, as in Excel: custom heights from the file (relative to the sheet's
  default row height), hidden rows, and rows that grow to fit wrapped text and larger fonts
  (measured for the rows on screen, so big workbooks open and scroll as fast as before). Drag a
  row number's bottom edge to resize (all selected whole rows together), double-click it to fit,
  or use **Row Height…** / **Autofit Row Height** from the row header menu or the command
  palette. Each is one undo step and is saved to `.xlsx` as a custom height. Merged cells,
  selection, the cell editor, formula references and conditional formatting follow the heights,
  with no seams at 125 %. Arrow keys skip hidden rows, and Page Up / Page Down move by the
  visible height.
- **Ctrl+Home** goes to A1 and **Ctrl+End** to the last cell of the used range.
- Data validation from Excel files: list rules show a drop-down button beside the active cell
  (none when the file hides it); the button or **Alt+Down** opens the list, with arrows, Enter,
  Escape and type-to-filter, and picking an item is an ordinary undoable edit. Lists can be
  inline (`"a,b,c"`), a range, a range on another sheet (Excel 2010 form), a defined name or a
  formula such as `INDIRECT` or `OFFSET`, and are evaluated when opened, so they follow the cells
  they read. Input messages show under the selected cell. A typed value that breaks its rule
  (whole number, decimal, date, time, text length, list or custom formula, with every operator
  and *Ignore blank*) brings up the rule's error alert: Stop (Retry / Cancel), Warning
  (Yes / No / Cancel) or Information (OK / Cancel), with the file's title and text or Excel's
  default message; Retry and Cancel take the value back without leaving a redo. Pasting and
  filling aren't checked, as in Excel. **Circle Invalid Data** / **Clear Validation Circles** in
  the command palette ring cells that break their rule. Rules follow inserted and deleted rows
  and columns on screen as they do on save, and an unedited sheet's `<dataValidations>` is
  saved byte for byte.
- Conditional formatting is shown as Excel shows it: cell-value rules (every operator, operands
  with relative references), formula rules (relative to the top-left of the range), text rules,
  time periods, duplicate / unique values, top / bottom N and N %, above / below average, blanks
  and errors, 2- and 3-colour scales (min, max, number, percent, percentile, formula), data bars
  (gradient or solid, negative values around an axis) and icon sets drawn as vector shapes
  (arrows, traffic lights, flags, symbols, stars, quarters, ratings; reversed order and "icon
  only"). Priority and *Stop If True* are respected; formats of several true rules combine (fill,
  text colour, bold, italic, underline, strikethrough, number format). Only the cells on screen
  are evaluated, and what a rule needs from its whole range (min/max, percentiles, average,
  top N, duplicates) is worked out once per workbook state, so edits and recalculation update it.
  Saving writes the file's rules, Excel 2010 extensions and differential formats unchanged; their
  ranges and formulas follow inserted and deleted rows and columns.
- Formatted workbooks look as they do in Excel: cell fills (theme colours with tints and indexed
  colours resolved), text colour, font size and family (Calibri → Carlito, Arial → Liberation
  Sans when the original isn't installed), vertical alignment, wrapped text, borders (thin, medium,
  thick, double, dotted, medium dashed; shared edges resolved like Excel), merged cells (drawn as
  one cell; clicking or arrowing into one selects it as a whole) and gridlines off per sheet.
- Toolbar and command palette: fill and text colour, larger / smaller font, all / outside / no
  borders, wrap text, merge & center / unmerge, and vertical alignment (palette). Each is one
  undo step.
- MCP `sheets_format` also sets fill, text colour, font size, wrap, vertical alignment, borders
  and merging.
- Number formats show values as Excel does (`crates/kantor_numfmt`, adapted from GridCraft):
  fractions (`# ?/?`), elapsed time (`[h]:mm:ss`), conditions (`[>=1000]#,##0,"K";0`),
  colours (`[Red]` draws the value red), text sections (`"Name: "@`), fill (`* ` spreads
  accounting formats across the cell), spacing (`_)`), engineering notation, built-in format 14
  as `m/d/yyyy`, and halves rounded away from zero (`0` shows 1234.5 as `1235`).
- Locale-tagged formats work: `[$Rp-421]#,##0` shows `Rp1.500.000` (Indonesian separators from
  the tag) and `[$-421]d mmmm yyyy` shows `17 Agustus 2025`. They showed `#VALUE!` before.
- New functions: `AGGREGATE` (all 19 functions and options 0–7: skipping hidden or filtered rows,
  error values, and nested `SUBTOTAL`/`AGGREGATE` cells), `GROUPBY` and `PIVOTBY` (spilled
  summaries with headers, subtotals, grand totals, sorting by keys or values, a filter, and
  `relative_to` for `PERCENTOF`), `BAHTTEXT`, `USDOLLAR`, `DBCS`/`JIS` and `PHONETIC`. They
  showed `#NAME?` before, and they keep Excel's names in saved files (`_xlfn.GROUPBY`).
- A function can be passed by name where a LAMBDA is expected, as in Excel:
  `GROUPBY(A2:A99,B2:B99,SUM)`, `BYROW(A1:C9,MAX)`, `MAP(A1:A9,ABS)` (saved as `_xleta.SUM`).
- Formula autocomplete lists every function the engine has (it missed some before).

#### Updates
- In-app updates for the DMG, AppImage and install-script installs: a check at most once a day
  (and *Check for Updates…* in the palette) fetches a signed manifest, sending only Kantor's
  version and OS. The new version downloads in the background, is verified (Ed25519 manifest
  signature, SHA-256, and on macOS codesign / Gatekeeper) and installs on *Restart to update* or
  at quit, all or nothing. Package and source installs only get a notice. Turn it off with
  `[update] enabled = false` in `settings.toml` (README "Updates").
- `kantor --version` names the nightly build (`kantor 0.2.0 (nightly 2026-11-10 14:30)`).

### Changed
- Chart number formats (Slides and Sheets) go through the same formatter as Sheets cells
  (`kantor_numfmt`): locale tags such as `[$Rp-421]` use that locale's separators.
- Sheets: big workbooks use about a third less memory (a 180k-row, 32 MB `.xlsx`: 410 → 323 MB
  with the app open, 467 → 377 MB after F9), and closing one gives its memory back to the system
  (it stayed allocated before).
- Linux: the automatic UI font skips variable fonts (such as a single-file Inter or Adwaita Sans)
  when a family with static bold faces is installed, since GPUI draws only a variable font's
  default weight there and bold text looked regular. macOS is unchanged.

### Fixed
- Sheets: `COUNT` counts the numbers in an array (`COUNT(FILTER(...))` was always 0);
  `SUBTOTAL(110/111, ...)` skip hidden rows like the other 100-codes; `SUBTOTAL` skips any cell
  whose formula contains `SUBTOTAL` or `AGGREGATE`, not only those that start with it.
- Sheets: styled empty cells stored as `<c s=".." t="n"/>` (openpyxl and others) open blank
  with their style, as in Excel, instead of showing 0.
- Sheets: no more 1-pixel seams inside merged and filled cells at fractional scaling (125 %);
  merged text no longer looks doubled where it crosses a row or column edge, and a merge across
  frozen columns shows its part in each pane, lined up.
- Sheets: formula references get six distinct, readable colours in every theme (in Catppuccin
  and all Ghostty themes the first two were the same blue), and the coloured formula text is
  drawn once instead of over the plain text (it looked ghosted at 125 % on X11).

### Performance
- Sheets resolves each cell style once per workbook state instead of cloning it for every
  visible cell on every frame.

## [0.2.0] - 2026-11-10

Docs and Slides join Sheets: all three apps open, edit and save their Office formats, and Docs and
Slides export PDF. New: macOS builds (a notarised `Kantor.dmg`), Linux AppImages, `kantor convert`
and `kantor pdf` on the command line, opt-in AI features, and an MCP server for AI agents.

### Added

#### Docs
- **Docs** (first slice): open, edit and save `.docx` on A4 pages laid out with parley — typing,
  selection, Bold/Italic/Underline, headings (Ctrl+Alt+0–3), alignment, undo/redo, zoom, plain-text
  clipboard, IME input. New Document is Ctrl+Shift+N. Saving an opened `.docx` rewrites only the
  body and copies every other part unchanged.
- **Docs: lists, tables and pictures.** Bulleted and numbered lists (Ctrl+Shift+8 / Ctrl+Shift+7,
  toolbar; Enter continues, Enter on an empty item ends the list, Tab / Shift+Tab change level,
  Backspace at the start removes the number) with markers drawn in the hanging indent. Tables with
  merged cells and borders, laid out row by row across pages; Tab moves to the next cell (and adds a
  row at the end), toolbar grid to insert a table, insert/delete rows and columns, delete table.
  Inline PNG/JPEG pictures, shown at their size, selectable and deletable like a character; insert a
  picture from a file. All of it is undoable and saves in place.
- **Docs: keeps what it can't show yet.** Floating pictures, shapes and text boxes, content
  controls, page-number and date fields, equations, footnote references, bookmarks, nested tables,
  headers/footers and unmodelled formatting are carried byte for byte and shown as placeholders, so
  ordinary Word files now open as fully supported and save in place. Only tracked changes, comments
  and fields that depend on the document (tables of contents, cross-references) still make Save go
  to a new file. Page breaks and hyperlinks (editable text) are supported too.
- **Docs: Export as PDF…** (command palette) writes the document with the same layout as the
  screen: fonts subset and embedded (text stays selectable and searchable), pictures, colours,
  underline, tables and list markers. Headers and footers are not in the PDF yet.
- **Docs: page setup and ruler.** Paper size (A4, Letter, Legal, A5, F4), orientation and margins
  from the toolbar's Page control or the palette; a centimetre ruler with the margins shaded and
  indent markers you can drag. Saving changes only those settings in the file.
- **Docs: word and character count** in the status bar, for the selection when there is one
  ("12 of 1,234 words · 60 characters").
- **Docs: Rewrite / Translate selection.** Fix grammar, More formal, Shorter, or translate between
  Indonesian and English. Only the selected paragraphs' text is sent; the result is shown first and
  *Replace* applies it as one undo step, keeping paragraph styles (formatting inside a paragraph
  becomes that of its first word).

#### Slides
- **Slides** (first slice): new presentation (Ctrl+Alt+N, Home, sidebar, palette) and open/save
  `.pptx`. Slides look like the file: placeholder positions and text formatting come from the
  layout, master and theme, and master/layout decorations, backgrounds and pictures are drawn.
  Thumbnail strip (drag to reorder, Ctrl+Up/Down), new/duplicate/delete slide (Ctrl+M / Ctrl+D),
  select, move (drag or arrows) and resize shapes, edit text in text boxes and placeholders
  (Bold/Italic/Underline, IME), insert text box, rectangle, ellipse or PNG/JPEG picture, undo/redo,
  and a simple presenter mode (F5 / Shift+F5; arrows, space, Esc). Saving copies every part it
  doesn't rewrite byte for byte, keeps unchanged shapes verbatim and, for edited ones, replaces
  only the position or the paragraphs; tables, charts, groups and SmartArt are written back
  untouched. When slides are added, removed or reordered in a file with slide sections or
  custom shows, those can't be kept, so Save goes to a new file and the original is never
  overwritten.
- **Slides: lists, rotation, notes, fill and outline, copy/paste.** Bullets and numbering (from the
  master and layout, or the toolbar's list buttons), indent levels (Tab / Shift+Tab) and paragraph
  spacing are shown and edited; unmodelled paragraph settings are kept. Rotated and flipped shapes,
  pictures and text are drawn as in the file, with a rotate handle (Shift snaps to 15°). A
  resizable speaker-notes pane under the slide (notes are created with their part, relationships
  and notes master when needed) and notes under the slide while presenting (S hides them). Fill and
  outline popovers with the theme's colours, no fill / no outline and outline widths. Copy, cut and
  paste shapes within and between presentations (pictures take their image along) and Ctrl+D to
  duplicate the selected shape. All undoable.
- **Slides: canvas.** The slide fits the pane and stays centred; zoom with Ctrl+= / Ctrl+- /
  Ctrl+wheel and back to fit with Ctrl+0. Empty placeholders show a dashed outline and a grey
  prompt in the editor only. Resize, move and text cursors over shapes.
- **Slides: shapes keep their real outlines.** All 187 PowerPoint preset shapes (arrows, chevrons,
  stars, callouts, flowchart symbols, brackets, clouds, hearts, connectors…), their adjustments
  (handle positions such as an arrow's head size) and custom freeform shapes are drawn with their
  own outline instead of a box; 3D-style faces (cans, cubes, bevels) get their lighter and darker
  shades. Connectors are now shapes: they can be selected, moved and recoloured. Geometry XML is
  still written back unchanged. The evaluator (`slides_engine::geom`, no GPUI) follows ECMA-376
  shape guides and paths.
- **Slides: slides look like PowerPoint's.** Gradient and picture fills, transparency, dashed
  lines, line caps and arrowheads, and slide, layout and master backgrounds are drawn. Groups,
  tables (merged cells, borders, PowerPoint's table styles and banding) and SmartArt (from the
  drawing PowerPoint saves with it) are drawn instead of grey boxes. Charts are drawn from the
  values saved in the file: column and bar (clustered, stacked, 100 %), line, area, pie,
  doughnut, scatter and combinations, with titles, legends, axes, gridlines and data labels;
  other chart types still show a placeholder. All of this is display only: the XML of these
  objects is written back unchanged.
- **Slides: Export as PDF…** (command palette), one page per slide at the slide's size, hidden
  slides left out: real gradients, dashes, rotated text and pictures, embedded fonts. Exporting
  runs in the background.

#### Sheets
- **Sheets: big workbooks stay responsive.** Spreadsheets open in the background: the pane appears
  at once with the file name, size, elapsed time and a Cancel button. `.xlsx` files show the values
  Excel saved instead of recalculating everything on open. Workbooks with more than 50,000 formulas
  switch to **manual calculation** (status bar: "Manual calculation"): edits don't recalculate the
  workbook, F9 (or Shift+F9, or the palette's "Calculate Now") does, in the background with a
  "Calculating…" pane. Palette: "Automatic Calculation" / "Manual Calculation". A workbook saved
  with out-of-date values asks Excel to recalculate when opened. Status-bar sums and the used range
  are no longer recomputed over every cell on each frame.
- **Sheets: faster recalculation of lookup-heavy workbooks.** Kantor now carries a patched copy of
  IronCalc that caches lookups during a recalculation: a real 767,000-formula workbook went from
  more than 10 minutes to about 3 seconds.
- **Sheets: gridlines and headers.** Gridlines, a 2 px outline around the active cell and
  highlighted headers for the selected rows and columns.
- **Sheets: formula point mode.** While typing a formula with the caret after `=`, `(`, `,` or an
  operator, clicking a cell inserts its reference (drag or Shift+click for a range; clicking again
  replaces it), and arrows / Shift+arrows point too; a click elsewhere in the text still commits as
  before. Clicking another sheet's tab keeps the edit in the formula bar and inserts `'Sheet2'!A1`.
  References are coloured in the editor and outlined in the same colour on the grid; F4 cycles
  `A1 → $A$1 → A$1 → $A1`; typing a function name lists matching IronCalc functions (Tab/Enter
  inserts `SUM(`).
- **Sheets: grid manipulation.** Click a column letter or row number to select it (Shift+click or
  drag across headers for several), the corner or Ctrl+A for everything; Ctrl+arrows jump to the
  edge of the data and Ctrl+Shift+arrows extend to it. Drag the fill handle to fill down, up, left
  or right (series such as 1, 2 → 3, 4 and dates continue, other values repeat, relative references
  in formulas shift), or use Ctrl+D / Ctrl+R; each fill is one undo step. Double-click a column
  border to fit it to its content. Right-click a header to insert or delete rows and columns,
  autofit or reset widths, or freeze panes; the palette has the same commands plus Freeze Top Row /
  First Column / Panes and Unfreeze (saved in the `.xlsx`; frozen columns stay in view, frozen rows
  are marked with a line but still scroll). Backspace clears a selected range. The status bar shows
  Average, Count and Sum for a selected range.
- **Sheets: Ask AI for a formula.** Describe what you want in English or Indonesian ("jumlah penjualan
  untuk region Jakarta"); Kantor sends only the column headers, up to 20 sample rows near the
  selection and the active cell's address, checks the suggested formula with IronCalc (it must parse
  and calculate) and shows it with a one-line explanation; *Insert* puts it in the active cell as one
  undo step. *Explain This Formula* explains the active cell's formula. Sparkle button in the
  toolbar while AI is on.

#### All apps
- **Find & Replace in Docs, Sheets and Slides.** Ctrl+F opens a small find bar at the top right
  (match count "3 of 12", Enter / Shift+Enter or F3 / Shift+F3 for next / previous, Match case and
  Whole word toggles, Esc closes); Ctrl+H adds the replace row, and Replace All is one undo step.
  Docs highlights every match on the page and selects the current one; Sheets searches the active
  sheet's displayed values (or formulas, with "Look in formulas") and selects the cell; Slides
  searches every slide's text and jumps to it. Also in the palette (Find, Replace).
- **Untitled documents and tooltips.** New documents are named Untitled.xlsx, Untitled 2.xlsx …
  per app, and every toolbar button has a tooltip with its shortcut ("Bold · Ctrl+B").
- **AI features, opt-in.** *AI Settings* (command palette) has a master switch (off by default),
  a provider picker (Anthropic, OpenAI, OpenRouter, Groq, DeepSeek, Google Gemini, Ollama running
  locally, or any OpenAI-compatible server), the API key (stored in the system keychain, never in the
  settings file), base URL, model and *Test connection*. Requests go only to the provider you chose;
  Kantor runs no AI service of its own.
- **AI agents can edit open documents (`kantor mcp`).** An MCP server on stdio for Claude Code,
  Claude Desktop, Cursor and other agents (`claude mcp add kantor -- kantor mcp`; JSON setup via
  `kantor mcp --print-config` or the palette's *Copy MCP Setup for Claude Code*). It talks to the
  running Kantor over a private Unix socket (started on demand) and offers 26 tools: list, open,
  create, save and show documents; read and write cell ranges, select, format, insert and delete
  rows/columns in Sheets; read, insert, replace and delete paragraphs and find & replace in Docs;
  list slides, add a slide with title and bullets, set a shape's text or the speaker notes, delete
  and show slides in Slides. Each change is one undo step, selects what changed and shows
  "Agent: …" in the status bar. Speaks MCP 2026-07-28 (stateless) and the 2025-11-25 … 2024-11-05
  handshake revisions.

#### Command line
- **`kantor convert`** converts documents without opening a window (no display needed):
  `.docx` → `.pdf`, `.pptx` → `.pdf`, and spreadsheets (`.xlsx`, `.xlsm`, `.xls`, `.xlsb`, `.ods`,
  `.csv`, `.tsv`) → `.xlsx`, `.csv` or `.tsv` (`--sheet` picks the sheet). `kantor convert IN OUT`,
  or `-o DIR --to FORMAT FILES…` for many. It never overwrites without `-f` and never writes over
  its input. Spreadsheet → PDF is not supported yet.
- **`kantor pdf`** tools for PDF files: `merge` (with page ranges per file), `split`, `extract`,
  `delete`, `reorder`, `rotate`, `info`, `images` (JPEG/PNG to PDF), `watermark`, `page-numbers`
  and lossless `compress`. Password-protected PDFs open with `--password`. Outputs are never
  overwritten without `-f`.

#### Downloads and install
- **macOS.** Kantor runs on macOS: `Kantor.dmg` is a universal app (Apple Silicon and Intel,
  macOS 11 or later), signed with a Developer ID and notarised by Apple, so it opens with a
  double-click. Shortcuts use ⌘ instead of Ctrl (Ctrl+Tab stays), and shortcut labels show ⌘⇧⌥.
- **Linux AppImages** for x86_64 and aarch64 (`Kantor-x86_64.AppImage`,
  `Kantor-aarch64.AppImage`): download, make executable, run. They need glibc 2.39 or newer
  (Ubuntu 24.04, Debian 13, Fedora 40 or later), like the tarballs.
- **Stable download links.** Every release has `Kantor.dmg`, `Kantor-x86_64.AppImage` and
  `Kantor-aarch64.AppImage` under the same names (plus versioned copies), so
  `https://github.com/dzulfikar08/kantor/releases/latest/download/<name>` always points at the
  newest release.
- **Install script:** `--uninstall` removes what it installed (binary or link, Kantor.app,
  launchers, icons; settings are kept); when `~/.local/bin` is not on `PATH` it prints the line to
  add for zsh, bash or fish; macOS installs from tagged releases (v0.2.0 on), with a clear message
  for releases that have no macOS build.

### Changed
- Release builds use fat LTO and one codegen unit: the Linux binary shrank from 60.3 MB to
  51.0 MB.
- The command palette reacts faster: typing redraws only the palette, and the list of system fonts
  is read once (on macOS each letter took about 190 ms before).

### Fixed
- Sheets: approximate lookups (`VLOOKUP`/`HLOOKUP`/`LOOKUP` with sorted data, `MATCH` with match
  type 1 or -1) stop at the last non-empty cell, as Excel does. Before, a lookup over whole
  columns could land on a blank row and return 0.
- Docs: the ruler is drawn in the theme's chrome colours instead of paper white.
- Release notes and README no longer claim a `kantor-bin` AUR package: it was prepared
  (`packaging/aur/`) but never published.

### Known limitations
- Not yet checked against a large set of real-world files; expect layout differences from Word
  and PowerPoint.
- Docs: headers and footers, footnotes, fields and floating objects are kept in the file but shown
  only as placeholders, and are not in the PDF; tracked changes, comments and tables of contents make Save go to a new file.
- Slides: charts other than the types above show a placeholder; the content of charts, tables,
  groups and SmartArt can't be edited yet. On screen, rotated text stays upright (the PDF turns it).
- Sheets: no sort, filter, charts, cell colours/borders editing, printing or autosave yet; `.ods`,
  `.xls` and `.xlsb` are import-only.
- `kantor convert` can't turn spreadsheets into PDF yet.
- The Linux builds need glibc 2.39 or newer.

## [0.1.0] - 2026-11-07

First tagged release: the **Sheets MVP**. Docs and Slides are not started yet.
Prebuilt for x86_64 and aarch64 Linux (built on Ubuntu 24.04, glibc 2.39; runs on Arch
and on Asahi's 16K-page kernel).

### Added

#### Suite shell
- One binary for the whole suite: `kantor` opens the Home screen (Docs · Sheets · Slides),
  `kantor file.xlsx` or `kantor --sheets` goes straight to Sheets.
- Document tabs in the titlebar, split panes (`Ctrl \` / `Ctrl Alt \`) with draggable
  dividers, a resizable sidebar (open, recent, create) and inspector (cell and workbook
  details), and a status bar.
- Command palette (`Ctrl K` / `Ctrl Shift P`) with fuzzy search.
- Themes: follows the Omarchy theme by default and live-reloads on `omarchy theme set`;
  the theme picker also offers the Omarchy themes and 907 Ghostty themes with live preview.
- UI font picker (SF Pro when installed, never bundled; else Inter / Adwaita Sans).
- Open tabs, splits, panel sizes and recent files are restored on the next launch
  (`~/.local/state/kantor/workspace.json`; settings in `~/.config/kantor/settings.toml`).
- Asks to Save / Don't Save / Cancel before closing a pane or tab, quitting (`Ctrl Q`) or
  closing the window with unsaved changes.
- Renderer memory patch (vendored `gpui-pre-wgpu`): path textures are allocated only when
  used and path MSAA is off by default, which fixes wgpu *Out of Memory* crashes on 8 GB
  machines with a browser open.

#### Sheets
- Open, edit and save `.xlsx` through IronCalc 0.9.1: formulas recalculate, multiple
  sheets, atomic save.
- CSV/TSV open and save: delimiter detection, UTF-8 BOM / UTF-16 / Windows-1252 input; one
  sheet of displayed values; a leading `=` stays text.
- Read-only import of `.ods`, `.xls` and `.xlsb` (values, dates, formulas). Formulas that
  don't reproduce the file's cached result are kept as values. Saving an imported file
  goes to Save As `name.xlsx`.
- Undo/redo (`Ctrl Z`, `Ctrl Shift Z` / `Ctrl Y`); the unsaved marker follows the undo
  history, so undoing back to the saved state makes the document clean again.
- Range selection (Shift+arrows, Shift+click, drag) and copy/cut/paste of ranges as TSV
  (`Ctrl C`/`X`/`V`), to and from other apps; each paste or clear is one undo step.
- Excel-style editing: type to replace, `Enter`/`F2`/double-click to edit, `Esc` to
  cancel, `Delete` to clear; name box and formula bar.
- In-cell editor over the active cell, synced live with the formula bar (IME input goes
  through GPUI); Enter/Tab and their Shift variants commit and move.
- Formatting: bold, italic, underline, strikethrough (`Ctrl B`/`I`/`U`), horizontal
  alignment, number formats (General, Number, Percent, Rupiah, Dollar, Date) and column
  widths, all saved to `.xlsx`. A toolbar above the formula bar collapses into a "…" menu
  when the window is narrow.

#### Project
- Install script: `curl -fsSL https://raw.githubusercontent.com/dzulfikar08/kantor/main/scripts/install.sh | sh`
  (nightly), or `KANTOR_VERSION=v0.1.0` for this release.
- A PKGBUILD for an AUR package `kantor-bin` (`packaging/aur/`; not published).
- xlsx fidelity corpus (12 generated files) with a round-trip test and a Fidelity CI job.
- Round-trip safety for `.xlsx`: comments, custom properties, drawings/charts/images, data
  validation, print setup and other parts IronCalc doesn't model are carried over from the
  original file on save.

### Known limitations
- **Docs and Slides** are placeholders ("coming soon"). A text-layout prototype
  (`docs_layout`, parley) exists but has no UI yet.
- **Row heights** are read and saved but not drawn: every row has the same height.
- Cell colours, borders and merged cells are kept in the file but can't be edited yet.
  No sort, filter, find and replace, fill handle, frozen panes, printing or autosave.
- Pasted formulas are not reference-shifted (`=A1` stays `=A1`).
- The in-cell editor has no Alt+Enter line breaks and hides if the cell is scrolled away.
- Splitting a pane opens a new blank sheet; the same workbook can't be shown in two panes.
- `.ods`, `.xls` and `.xlsb` are import-only; Kantor never writes them.
- IronCalc 0.9.1 file-fidelity gaps (full list in `tests/corpus/xlsx/known-gaps.tsv`):
  - 3-D references (`SUM(Jan:Mar!B2:B4)`) evaluate to `#ERROR!` in Kantor; the file is saved
    with the formula and no cached value, so Excel/LibreOffice recalculate it on open.
  - Parts Kantor doesn't carry over on save (each reported, never silently): tables, pivot
    tables, external links, VBA macros, chart sheets, embedded objects/form controls, slicers.
  - Defined names holding a constant (`Ten = 10`) give `#NAME?`.
  - Dashed and hair borders become thin borders.
  - Number formats: locale-tagged currency (`[$Rp-421]#,##0`) shows `#VALUE!`; fraction
    formats are unsupported; built-in date format 14 shows as `mm-dd-yy`; times can lose a
    minute to rounding; `0` rounds halves to even (1234.5 → 1234; Excel gives 1235).
  - `LEN` counts Unicode scalar values, not UTF-16 code units as Excel does (emoji differ).
  - `INDEX(...)` formulas display as `@INDEX(...)`; quotes around non-ASCII sheet names are
    dropped from formula text; shared strings lose leading/trailing spaces in strict readers.
- Not yet verified on the M1 Air: fractional scale 1.6, fcitx5 composition, memory use
  with a 10k-cell sheet, Hyprland's close-window path for the unsaved-changes prompt.

[Unreleased]: https://github.com/dzulfikar08/kantor/compare/v0.47.1...HEAD
[0.47.1]: https://github.com/dzulfikar08/kantor/compare/v0.47.0...v0.47.1
[0.47.0]: https://github.com/dzulfikar08/kantor/compare/v0.46.0...v0.47.0
[0.46.0]: https://github.com/dzulfikar08/kantor/compare/v0.45.0...v0.46.0
[0.45.0]: https://github.com/dzulfikar08/kantor/compare/v0.44.1...v0.45.0
[0.44.1]: https://github.com/dzulfikar08/kantor/compare/v0.44.0...v0.44.1
[0.44.0]: https://github.com/dzulfikar08/kantor/compare/v0.43.1...v0.44.0
[0.43.1]: https://github.com/dzulfikar08/kantor/compare/v0.43.0...v0.43.1
[0.43.0]: https://github.com/dzulfikar08/kantor/compare/v0.42.1...v0.43.0
[0.42.1]: https://github.com/dzulfikar08/kantor/compare/v0.42.0...v0.42.1
[0.42.0]: https://github.com/dzulfikar08/kantor/compare/v0.41.0...v0.42.0
[0.41.0]: https://github.com/dzulfikar08/kantor/compare/v0.40.2...v0.41.0
[0.40.2]: https://github.com/dzulfikar08/kantor/compare/v0.40.1...v0.40.2
[0.40.1]: https://github.com/dzulfikar08/kantor/compare/v0.40.0...v0.40.1
[0.40.0]: https://github.com/dzulfikar08/kantor/compare/v0.39.0...v0.40.0
[0.39.0]: https://github.com/dzulfikar08/kantor/compare/v0.38.0...v0.39.0
[0.38.0]: https://github.com/dzulfikar08/kantor/compare/v0.37.0...v0.38.0
[0.37.0]: https://github.com/dzulfikar08/kantor/compare/v0.36.0...v0.37.0
[0.36.0]: https://github.com/dzulfikar08/kantor/compare/v0.35.0...v0.36.0
[0.35.0]: https://github.com/dzulfikar08/kantor/compare/v0.34.0...v0.35.0
[0.34.0]: https://github.com/dzulfikar08/kantor/compare/v0.33.0...v0.34.0
[0.33.0]: https://github.com/dzulfikar08/kantor/compare/v0.32.0...v0.33.0
[0.32.0]: https://github.com/dzulfikar08/kantor/compare/v0.31.0...v0.32.0
[0.31.0]: https://github.com/dzulfikar08/kantor/compare/v0.30.2...v0.31.0
[0.30.2]: https://github.com/dzulfikar08/kantor/compare/v0.30.1...v0.30.2
[0.30.1]: https://github.com/dzulfikar08/kantor/compare/v0.30.0...v0.30.1
[0.30.0]: https://github.com/dzulfikar08/kantor/compare/v0.29.0...v0.30.0
[0.29.0]: https://github.com/dzulfikar08/kantor/compare/v0.28.1...v0.29.0
[0.28.1]: https://github.com/dzulfikar08/kantor/compare/v0.28.0...v0.28.1
[0.28.0]: https://github.com/dzulfikar08/kantor/compare/v0.27.0...v0.28.0
[0.27.0]: https://github.com/dzulfikar08/kantor/compare/v0.26.2...v0.27.0
[0.26.2]: https://github.com/dzulfikar08/kantor/compare/v0.26.1...v0.26.2
[0.26.1]: https://github.com/dzulfikar08/kantor/compare/v0.26.0...v0.26.1
[0.26.0]: https://github.com/dzulfikar08/kantor/compare/v0.25.2...v0.26.0
[0.25.2]: https://github.com/dzulfikar08/kantor/compare/v0.25.1...v0.25.2
[0.25.1]: https://github.com/dzulfikar08/kantor/compare/v0.25.0...v0.25.1
[0.25.0]: https://github.com/dzulfikar08/kantor/compare/v0.24.0...v0.25.0
[0.24.0]: https://github.com/dzulfikar08/kantor/compare/v0.23.0...v0.24.0
[0.23.0]: https://github.com/dzulfikar08/kantor/compare/v0.22.0...v0.23.0
[0.22.0]: https://github.com/dzulfikar08/kantor/compare/v0.21.1...v0.22.0
[0.21.1]: https://github.com/dzulfikar08/kantor/compare/v0.21.0...v0.21.1
[0.21.0]: https://github.com/dzulfikar08/kantor/compare/v0.20.0...v0.21.0
[0.20.0]: https://github.com/dzulfikar08/kantor/compare/v0.19.0...v0.20.0
[0.19.0]: https://github.com/dzulfikar08/kantor/compare/v0.18.0...v0.19.0
[0.18.0]: https://github.com/dzulfikar08/kantor/compare/v0.17.0...v0.18.0
[0.17.0]: https://github.com/dzulfikar08/kantor/compare/v0.16.0...v0.17.0
[0.16.0]: https://github.com/dzulfikar08/kantor/compare/v0.15.0...v0.16.0
[0.15.0]: https://github.com/dzulfikar08/kantor/compare/v0.14.0...v0.15.0
[0.14.0]: https://github.com/dzulfikar08/kantor/compare/v0.13.0...v0.14.0
[0.13.0]: https://github.com/dzulfikar08/kantor/compare/v0.12.0...v0.13.0
[0.12.0]: https://github.com/dzulfikar08/kantor/compare/v0.11.0...v0.12.0
[0.11.0]: https://github.com/dzulfikar08/kantor/compare/v0.10.0...v0.11.0
[0.10.0]: https://github.com/dzulfikar08/kantor/compare/v0.9.0...v0.10.0
[0.9.0]: https://github.com/dzulfikar08/kantor/compare/v0.8.0...v0.9.0
[0.8.0]: https://github.com/dzulfikar08/kantor/compare/v0.7.0...v0.8.0
[0.7.0]: https://github.com/dzulfikar08/kantor/compare/v0.6.0...v0.7.0
[0.6.0]: https://github.com/dzulfikar08/kantor/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/dzulfikar08/kantor/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/dzulfikar08/kantor/compare/v0.3.1...v0.4.0
[0.3.1]: https://github.com/dzulfikar08/kantor/compare/v0.3.0...v0.3.1
[0.3.0]: https://github.com/dzulfikar08/kantor/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/dzulfikar08/kantor/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/dzulfikar08/kantor/releases/tag/v0.1.0
