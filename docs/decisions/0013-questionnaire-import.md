# 0013: Questionnaire import detects, proposes and flags; the person confirms

- **Status:** accepted (2026-11-30).
- **Decides:** how Kantor turns a Google Forms or Microsoft Forms export (or a paper survey typed into a sheet) into the coded data the statistics of [0009](0009-statistics.md) and PLS-SEM ([0006](0006-pls-sem.md)) run on.

## Context

Indonesian thesis students collect questionnaire answers with Google Forms (sometimes Microsoft Forms, or paper typed into Excel). The export has one column per question with the whole question as its header, answers as words ("Sangat Setuju", "SS", "Strongly agree", "Selalu", "Sangat Puas"…), sometimes numbers 1–5 or 1–7, sometimes both; a Timestamp column; email and name; demographics; checkbox questions joined with ", " (Google) or ";" (Microsoft). Before SPSS they rename every column to X1.1, X1.2…, recode the words to numbers, reverse the negatively worded items, split the checkboxes, write the variable view, and look for people who sent the form twice. Kantor's Recode Likert Answers (phase 2 of 0009) covered the recoding only.

## Options

- **Map words only, leave the rest to the person**: what Recode Likert does; the renaming, the codebook and the checks stay manual.
- **Ask the person to describe the form first** (scales, sections): accurate but slow, and most students don't know what the tool would need.
- **Detect everything and apply it**: fast, but a wrong guess (an item reversed that wasn't, a duplicate deleted) silently changes the results a supervisor checks.
- **Detect, propose, flag; the person confirms** (chosen): every guess is shown in one dialog, editable in bulk, nothing is reversed or deleted without the person's say.

## Decision

**Engine** (`kantor_stats::survey`, pure, no file access, as the rest of the crate): the input is the answers as a grid of cells (header rows included), so duplicate question texts and a row of section headings above the questions survive.

- **Kinds** from the header first (timestamp, start and completion time, email, name, id, in Indonesian and English), then the answers: Likert item (≥ 90 % of answers are scale words or small whole numbers, at least half words), demographic (a short header naming one, or ≤ 12 distinct values), number, checkboxes (answers split on ", " or ";" whose parts recur), open text, left out (empty).
- **Scales**: each family (agreement, frequency, satisfaction, importance, quality) is a ladder of seven rungs with the Indonesian, English and abbreviated words of each (`kantor_stats::survey::scales`). The scale is the family's smallest known form holding every answer seen across all its items (so a five-point form where nobody chose "Sangat Tidak Setuju" still codes 1–5, and a four-point form without a middle answer codes 1–4), else exactly the rungs seen. "Kurang Setuju" is the middle of the agreement scale (as in Recode Likert); "Kurang Puas" sits below "Cukup Puas" (the Indonesian satisfaction form). Numbers already on a scale are kept (1–5, 1–7, 0–10); "5 - Sangat Setuju" reads as 5.
- **Names and constructs**: codes in front of the questions (`X1.1 …`, `[KP3] …`, `Y.2: …`) become the variable names and constructs; codes that only number the questions (P1, Q2) don't. Without codes, Google Forms grid titles (`Kualitas Pelayanan [Petugas ramah]`) or a section row become constructs named by their initials (KP.1, KP.2…). Otherwise items are named after their column (Q9, P9 in Indonesian) and the dialog asks the person to group them: select the rows, type the construct, Enter; items are numbered in column order.
- **Reverse coding is a hint, never automatic**: a negative word in the statement ("tidak", "kurang", "not", "never"…), or a negative corrected item–total correlation within its construct (three or more items, ten cases). The person ticks it; the codebook records it and the value labels follow it.
- **Flags, never deletions**: same email (else name) with the same answers (duplicate), same email with other answers (answered twice), identical answers to everything when there is no identifying column (eight or more columns), the same answer to every Likert item (five or more), blank items, and very fast completion (under a third of the median time) when the export has start and completion times (Microsoft Forms; Google Forms has only the submission time, and the import says so).
- **Output**: a data sheet (`No`, then the written columns; Likert items as codes, checkboxes as one 0/1 column per option plus `_other` for typed-in answers, demographics as their text so tables print "Perempuan" not "2"); a codebook (variable, question, construct, kind, scale, value labels, reversed, blanks, notes, then the constructs and notices); a checks sheet. Email and name are used for the checks but not written to the data sheet (the answers sheet keeps them). Codebook headings, sheet names and flag texts are in the chosen language (Indonesian or English).

**Front ends**

- Sheets: Analyze ▸ Import Questionnaire… (the sheet in view, a Forms export opened in Kantor) and … from File… (also in the PLS-SEM menu and the command palette). The dialog lists every column (kind, name, construct, scale, a mark for hints and off-scale answers) with a panel to change the selection's kind, construct, name, scale and reverse coding, and the flags below. Import adds the sheets in one undo step (and a copy of the answers when they came from a file). The constructs are kept with the statistics output (`OutputLog.survey`), so Validity and Reliability open with the first construct's items and offer each construct as one click, and Compute Total Score proposes one score per construct.
- CLI: `kantor stats import-survey answers.csv -o data.xlsx [--lang id|en] [--plan-out plan.json] [--plan plan.json]`; CSV files are read raw (encoding, byte order mark and delimiter detected by the Sheets reader, no number or date conversion of the answers). MCP: `stats_import_survey` returns the plan, writes the workbook with `output`, and takes an edited `plan`.

## Consequences

- Validated on synthetic exports (`tools/stats/survey_fixtures.py`: Google Forms in Indonesian with codes and a negatively worded item, in English with grid questions on a seven-point scale, Microsoft Forms with start and completion times, a semicolon CSV with mixed spellings and off-scale answers, a paper survey with a section row): the detected constructs, the flags planted, and Cronbach's alpha of the imported data against the alpha the generator computes from the answers it made.
- Known gaps: a checkbox option containing ", " splits into two options (Google joins with the same characters); a construct mixing scales of one family gets one scale (the person can change it per item); value labels of demographics aren't numeric codes (the analyses read text categories); Google Forms section headings aren't in its CSV export, so constructs come from codes or grid titles there; no Typeform or SurveyMonkey layouts (two header rows of a different kind).
