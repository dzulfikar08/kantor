# 0016: Qualitative coding in a project file beside the transcripts

- **Status:** accepted (2026-11-30). Built on `qualitative-coding`.
- **Decides:** where Kantor keeps qualitative coding (codes on transcripts), what the app shows, and what it writes for a thesis.

## Context

Indonesian students doing qualitative or mixed-methods theses (interviews, FGDs, observation notes, the open answers of a questionnaire) code their transcripts by hand in Word with highlights and comments, or pay for NVivo, ATLAS.ti or MAXQDA (Taguette is free but a web server). What they need is the same in every method book they cite (Braun & Clarke's thematic analysis, Miles & Huberman, Creswell): bring in transcripts, mark passages with codes, group the codes into categories and themes, write memos, see every passage of a code with who said it, count codes per participant, and write Bab 4 with each theme, its codes and quotes ("…" (Informan 2, baris 14)). Supervisors also ask for a codebook and, for team projects, intercoder agreement (Cohen's kappa).

This comes after the questionnaire import ([0013](0013-questionnaire-import.md)) on the thesis roadmap; the open-ended columns of a Google Forms export are the most common "transcripts" of a mixed-methods skripsi.

## Options

**Where the coding lives**

- **In each `.docx`**, as Kantor keeps a thesis profile or citation sources ([0011](0011-thesis-format.md), [0007](0007-citations.md)): a custom XML part with the segments, anchored by bookmarks. Word keeps both, but a codebook is shared by many transcripts (each file would need a copy, kept in step), `.txt` transcripts and questionnaire answers have nowhere to put it, the matrices need every transcript at once, two coders would each change the transcripts themselves, and the transcripts would no longer be byte-identical to what the student recorded (the brief: Word must open them unchanged).
- **A Notes vault** (one Markdown note per transcript, codes as tags or wiki links): free text search and backlinks come with it, but the tags would be written into the transcripts, a passage coded twice or overlapping another can't be marked in Markdown without HTML, and `.docx` transcripts would need converting first.
- **A project file beside the transcripts** (chosen), as NVivo (`.nvp`), ATLAS.ti, MAXQDA and the REFI-QDA standard do: the transcripts are read and copied into the project, the coding refers to the copy.

**The home in the app**

- Coding inside Docs (a Codes panel over the open document): the Docs canvas would need stripes, the matrices would still need a project of many documents, and a transcript shown editable invites edits that move the codes.
- **A Qualitative app** (chosen): its own tab type, like Notes and PDF, opening `.kqual` files, with the transcripts read-only.

## Decision

**Project** (`qual_engine`, no GPUI): a `.kqual` file is pretty-printed JSON (two coders' copies can be compared by eye; `format: 1`, newer files refused): the project's name, coders, and

- **sources**: name, kind (Word, OpenDocument, text, survey question), the text as imported (paragraphs joined by `\n`), the file it came from (relative to the project's folder when beside it), a fingerprint of the text, the case it belongs to, and **turns** (from an offset on, a case: an FGD's speakers, a survey question's respondents);
- **cases** with attributes (informant code, role, gender, age…) in the project's column order;
- **codes**: name, parent, colour, description (the codebook). A tree of any depth; the top level are the themes in the report, the levels below categories and codes (Braun & Clarke's themes and subthemes, Miles & Huberman's codes, categories and themes are the same tree read differently);
- **segments**: a byte range of a source, a code, a coder, a time. Overlapping segments of different codes are normal; one coder's overlapping or touching segments of one code are joined into one;
- **memos** on the project, a code, a segment, a transcript or a case.

The transcripts are never written: Word opens them byte for byte as they were (a test checks the bytes before and after an import). `.docx`, `.doc`, `.rtf` and `.odt` are read through the Docs engine: a paragraph is a line, a line break inside one starts a new line, a table row is one line with its cells joined by tabs (two-column transcripts: speaker, words), pictures and page breaks are left out. `.txt` is UTF-8, UTF-16 with a byte-order mark, or Windows-1252.

**Line numbers** are paragraph numbers of the imported text: Word's own line numbering counts lines on the page, which change with the font and margins, so a citation to a paragraph is the stable one (the report says "baris" for it, as Indonesian theses do for numbered transcript lines).

**Edited transcripts** (`anchor`): when a transcript's file has changed (its text's fingerprint differs) the project reads it again and maps every segment through a diff of the old and new text: equal lines first (common ends, then the longest common subsequence of the lines between), then, inside each changed block, words (the same on word tokens), then the block's common start and end characters. A segment's start inside replaced text goes to the replacement's start, its end to the replacement's end; text inserted exactly at a segment's edge stays outside it; a segment whose text was deleted is dropped and counted. Projects are read again on open and from a transcript's menu (*Read the File Again*).

**FGD speakers and questionnaires** (`import`): a line starting with a short label and a colon (`Informan 2:`, `P3:`, `[Moderator]:`) or a table row's first cell is a speaker; when labels repeat and cover at least 30 % of the lines, *Speakers as Cases* makes each label a case and its lines (until the next label) its turns; the interviewer's (Peneliti, Pewawancara, Moderator, P, Interviewer…) belong to no case. A questionnaire export goes through the questionnaire import's column detection ([0013](0013-questionnaire-import.md)): each open-text column becomes a source with a line per respondent who answered, each respondent a case (named by the ID column, else Responden 1, 2…), demographics and numbers its attributes; names and emails are not kept.

**Coding** (`model`): code, uncode (a range: segments inside go, across an edge are trimmed, around it split in two), recode, resize, rename, recolour, describe, move under another code (no loops; siblings keep an order), merge (segments, sub-codes, memos and the description go to the target, segments joined), split (chosen segments to a new sibling), delete (with sub-codes, segments and their memos). Each edit in the app is one undo step (a snapshot of the project; the transcripts' text is shared, so snapshots are small).

**Retrieval and tables** (`query`): every segment of a code (with its sub-codes or not) as a quote with transcript, case, lines and coder; the code × case and code × transcript matrices (a parent's row counts its subtree's segments, each once); co-occurrence (pairs of segments of two codes sharing characters in one transcript; the diagonal is each code's segments); word frequencies of a code's text (overlaps counted once) without Indonesian and English stop words and spoken fillers (eh, ya, gitu; negations such as *tidak*, *nggak*, *belum* are kept); coverage of a transcript.

**Two coders** (`agree`): *Merge a Coder's Copy* takes another `.kqual` or a `.qdpx`: transcripts with the same text are one, codes are matched by their path in the tree, cases by name, segments and memos come in under the other copy's coders (a coder with the same name on both sides is renamed after the copy's file). Agreement per code is counted over characters of the transcripts both coded, as NVivo's coding comparison does: both, first only, second only, neither; percentage agreement and Cohen's kappa ((p₀ − pₑ) / (1 − pₑ)); the app marks kappa under 0.60.

**Report and workbook** (`report`): build JSON for `kantor docs build` and `kantor sheets build` (the same writers as everything else, so the files are deterministic and open in Word and Excel): the report (`preset: report`, Indonesian or English) has the participants' table, a themes overview table, then per theme its description, counts and quotes on the theme itself, then each code below with its description, counts and up to three quotes — from different participants first, 40–400 characters before very short or very long ones, cut at a word past 600 — each as a quote block with its citation, `(Informan 2, baris 14)`, or `(Informan 2, Wawancara Guru, baris 14–16)` when the transcript isn't named after the case; and the code × participant matrix (when it fits a page). The workbook has the codebook, code × participant, code × transcript, co-occurrence, every segment, and the participants with attributes.

**REFI-QDA** (`qdpx`): the project exchange standard (qdasoftware.org) NVivo, ATLAS.ti, MAXQDA, QDA Miner and Taguette read and write: `project.qde` (users, the codebook with colours and descriptions, variables, cases with their values and sources, text sources with coded `PlainTextSelection`s, notes) and `sources/<guid>.txt`. Positions are converted between bytes and characters; GUIDs are derived from the project and the item, so exporting twice gives the same file. A `.qdpx` opens in Kantor as a new, unsaved project. Memos on cases go as project notes named after the case (REFI-QDA has no note reference on cases).

**The app** (`qual_ui`): transcripts and the code tree (drag a code onto another to group it, onto the heading to make it a theme; double-click to rename) on the left; the transcript in the middle, drawn with GPUI's text system (soft-wrapped paragraphs with their numbers in the gutter, coded text tinted, the segment or code in focus underlined), and **coding stripes** in the right margin as NVivo and MAXQDA draw them: a bar per segment, overlapping segments in lanes side by side, the code's name beside each bar's start in its colour. Select text and press `C` or Enter for the code picker (filter as you type, Up/Down, Enter; Enter on *Create code "…"* makes it), `1`–`9` apply the codes used last, `R` recodes and `M` writes a memo on the segment in focus, `Delete` uncodes. The right panel shows the segment (quote, citation, recode, uncode, memos), the code (name, colour, counts, codebook description, merge, move, delete, memos), the case (name, attributes) or the project. Tabs: Transcript, Segments (with sub-codes or not, filtered by case, tick segments to split them off), Cases, Matrix, Co-occurrence, Words (a word cloud without overlaps: words in a wrapped flow sized by frequency, and a ranked list), Agreement (with two or more coders). Interface text is English and Indonesian in place (`tr`), the report language is chosen at export.

**Command line and agents**: `kantor qual new|import|code|describe|list|segments|matrix|words|merge|agreement|export` and the MCP tool `qual_run` (one tool with an `action`: the tool list has a size cap) share `kantor::agent::qual`; `code` finds an exact quote in a transcript, so an agent can code by quoting.

## Consequences

- Transcripts stay the student's files; the project can be copied with them (relative paths) or alone (it holds the text).
- The text shown is the imported text: formatting of the transcript (bold speaker names, italics) isn't shown, and pictures and footnotes are left out.
- A transcript edited outside Kantor is followed by its words; a segment whose words were rewritten keeps the place of the edit, and the status bar says how many were dropped.
- After a merge each coder's segments have their own stripes (two bars for one passage coded by both), and the matrices and co-occurrence count both coders' segments; filtering the view and the tables by coder is not done yet.
- Not done yet: coding of PDFs, pictures, audio and video (REFI-QDA sources of those kinds are skipped on import and counted); hyperlinks between segments and REFI-QDA sets and graphs; a project-wide text search with "code all hits" (auto-coding); per-case attribute filters on the matrices (Segments filters by one case); Paparan AI suggesting codes (cheap to add as an agent skill over `qual_run`, but not wired into the app's chat panel); concept maps; inter-coder agreement by segment rather than character (Krippendorff's α); a transcript editor (transcripts are edited in Docs and read again).
