# 0012: Defense slides from a thesis

- **Status:** accepted (2026-11-29). Built on `thesis-defense-slides`.
- **Decides:** how Kantor turns a skripsi, tesis or thesis `.docx` into a first-draft defense deck (*slide sidang*), and where that lives.

## Context

After the thesis format ([0011](0011-thesis-format.md)) the next step a student takes is the defense: a 10 to 15 minute presentation, usually 12 to 20 slides, in a structure every Indonesian campus shares: cover, latar belakang, rumusan masalah, tujuan, kajian teori or kerangka pemikiran, hipotesis, metode, hasil, pembahasan, kesimpulan, saran, terima kasih. Students build it by copying paragraphs from their thesis into PowerPoint, then cutting them down. Everything the deck needs is already in the document: the title page, the chapters and their numbered sections, the research questions as a numbered list, hypotheses typed as "H1: …", the method's population, sample and technique, the result tables (often Kantor's own statistics or PLS-SEM output), the figures, charts and equations with their captions, and the conclusions and suggestions.

## Options

- **Ask Paparan AI to write the deck**: good prose, but it costs credits, it isn't the same twice, it needs a connection, and it may change numbers. Students need the numbers exactly as in their thesis.
- **A Word-style "send outline to PowerPoint"** (every Heading 1/2 a slide with its paragraphs): a thesis has 30 to 60 headings and long paragraphs; the result is a 50-slide wall of text.
- **A deterministic reader that knows the thesis structure, and the existing deck builder** (chosen).

## Decision

**The outline** (`docs_engine::thesis::defense::extract`, serialisable as JSON) builds on `thesis::detect`: chapters ("BAB I", "CHAPTER 1", on one line or two, styled or typed) get a kind from their title (introduction, review, method, results, conclusion; by number in a five-chapter thesis otherwise), and each numbered section a topic from its title in Indonesian or English (background, problem, objectives, prior studies, theory, framework, hypotheses, design, population, variables, data collection, analysis, overview, results, discussion, conclusion, suggestions), adjusted by its chapter ("Pengujian Hipotesis" in Bab IV is a result). Level 3 subsections belong to their section (their titles name the theories), except a "Hipotesis" subsection, which is a section of its own. List items (Word numbering or typed "1.", "a.") are kept apart from paragraphs: research questions, objectives and conclusions are usually lists. The title page is read line by line (the Title style, "Disusun oleh", NIM/NPM, Program Studi, Fakultas, the university, the city and year); supervisors from "Pembimbing I: …" lines or the name under the label in a signature table. Template placeholders ("[NIM]") count as empty. Tables carry their rows and whether they read as PLS-SEM or other statistics output or report a hypothesis test; pictures their relationship id; charts their part; equations their LaTeX, number (Word's `#(3.1)` or typed) and the "dimana:" lines after them. Captions are paired by position (tables above, figures below, the other side as a fallback).

**Bullets** are made, not written: citations ("(Sugiyono, 2019)", "[3]") and lead-ins ("Berdasarkan latar belakang di atas, maka …") taken out, the first sentence (a splitter that knows "dkk.", initials and decimals), at most about 20 words, cut at a comma when one comes late enough, else with "…". The thesis's own paragraphs, whole, are the slide's speaker notes, so the student has the full text when presenting.

**The deck** (`kantor::agent::slides_thesis`) is JSON for `slides_author::build` in a preset look (editorial, swiss, mono), so it gets the same components, checks and byte-identical output as `kantor slides build`. Each possible slide has a priority (cover and thanks 100, conclusion 92, background 90, research questions 88, method 86, a hypothesis-test table 84, hypothesis results in words 82, objectives 80, hypotheses 78, the framework figure 75, …, section dividers 10); the deck takes the highest ones up to the requested count and puts them in thesis order. When research questions fit but objectives don't, they share one comparison slide; the same for conclusions and suggestions. Section dividers stay only before their chapter's slides. Pictures go to the builder in memory (`build_with`, keyed `thesis:rId…`; WMF/EMF/BMP converted to PNG), charts are made again as real charts from the chart part's cached data, tables are clean tables of up to 9 rows and 7 columns with the cut noted in the footer, equations are display LaTeX. Slide words (titles, labels) follow the chosen language; the content stays in the thesis's.

**Front ends**: Docs' Make Defense Slides… (palette, and a button in the Check Thesis Format panel) with language, look and length (about 10, 15 or 20 minutes); the workspace builds the deck in the background and opens it untitled in a Slides tab. `kantor slides from-thesis THESIS.docx -o OUT.pptx [--lang] [--look] [--slides] [--profile] [--outline] [--deck] [--check]`. The MCP `slides_build` tool takes `from_thesis` instead of `deck` (no new tool: the tool list has a size cap).

## Consequences

- Same thesis, same deck, byte for byte; nothing leaves the machine and nothing is paid for. Paparan AI can still be asked afterwards to rewrite a slide.
- Drawings that are groups of shapes, canvases or SmartArt (a framework drawn in Word) aren't carried: their slide falls back to the section's text with a pointer to the figure. Floating text boxes' text isn't read.
- Charts are made from the chart's cached values (what Word last showed), with the chart type, not its formatting.
- Topic and title-page recognition is keyword based (Indonesian and English); unusual section titles land in "other" and only reach the deck through their chapter's notes. `--outline` shows what was read.
- Not done: a slide per theory with its definition; tables wider than 7 columns split over slides; the results narrative per research question; speaker notes in the slide language when it differs from the thesis's.
