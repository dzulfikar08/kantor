// All page text, per language. Values may contain inline HTML (links, <code>).
// Keep both languages in step: every key in `en` must exist in `id`.

const GH = "https://github.com/dzulfikar08/kantor";

export const en = {
  lang: "en",
  path: "/",
  locale: "en_US",
  title: "Kantor: Sheets, Docs and Slides for Mac and Linux",
  description:
    "A small, fast office suite that opens and saves Word, Excel and PowerPoint files. Opens Microsoft Publisher files too. Works offline, no account. Pay once.",
  ogAlt: "Kantor icon next to a sales report open in Kantor Sheets",
  skip: "Skip to content",
  navLabel: "Main",
  navDownload: "Buy",
  navLimits: "What's missing",
  navSource: "GitHub",
  switchLang: "Bahasa Indonesia",
  switchLangShort: "ID",
  switchLangLabel: "Baca dalam Bahasa Indonesia",

  h1: "Sheets, Docs and Slides that open your Office files",
  lede:
    "Kantor is a small, fast office app for Mac and Linux. Open a Word document, an Excel sheet or a PowerPoint deck, edit it, and save it back in the same format. It works offline and needs no account.",
  facts: ["$29.99 once, no subscription", "About 65 MB", "Mac and Linux"],
  buyCta: "Buy Kantor, $29.99",
  buyMeta: "One payment. For Windows, Mac and Linux.",
  buyOther: "What you get",
  preview:
    'Early preview: Kantor is new and some things are still missing. <a href="#limits">Read the list</a> before you rely on it for important work.',


  shotsLabel: "Screenshots of Kantor",
  shots: {
    sheets: {
      tab: "Sheets",
      alt: "Kantor Sheets with a coffee chain's sales by city for 2026, in rupiah millions. The quarters are shaded by a green colour scale, cities below target are highlighted in red, best sellers have data bars, and a bar chart beside the table compares the first and fourth quarters. The year's totals are selected and the status bar shows their sum, average and count.",
      caption: "Sales by city in Sheets, with conditional formatting, data bars and a chart that follows the cells. Select cells and their sum, average and count appear at the bottom.",
    },
    docs: {
      tab: "Docs",
      alt: "Kantor Docs showing a quarterly review on an A4 page: a heading, a table of sales by city, and a paragraph with tracked changes, the inserted words underlined and the deleted ones struck through in the reviewer's colour. A comment card sits beside the page, a misspelt word has a red wavy underline, and two footnotes are at the bottom of the page.",
      caption: "A report in Docs with a table, tracked changes, a comment, spell check and footnotes, as Word lays them out.",
    },
    slides: {
      tab: "Slides",
      alt: "Kantor Slides with a four-slide deck. The thumbnails are on the left, and the open slide has a title, three key figures in rounded boxes and a clustered column chart of sales per city for four quarters, with speaker notes below.",
      caption: "A presentation in Slides with key figures and a chart, as PowerPoint draws them.",
    },
  },
  shotsNote: "Real screenshots of Kantor on Linux. It follows your system's light or dark look.",

  whatH2: "Made for the files you already have",
  apps: {
    sheets: {
      name: "Sheets",
      formats: [".xlsx", ".csv", ".ods", ".xls"],
      text: "Spreadsheets with formulas, several sheets, number formats, Excel tables, charts, pivot tables, conditional formatting, data validation, notes, sort and filter. Opens .csv, .ods and .xls files too (with their formatting, comments, data validation, conditional formatting, charts and pictures), and saves as .xlsx.",
    },
    docs: {
      name: "Docs",
      formats: [".docx", ".doc", ".rtf", ".odt", ".wpd"],
      text: "Letters and reports with headings, lists, tables, pictures, headers and footers with page numbers, and page sizes such as A4, Letter and F4, landscape pages too. Comments and tracked changes, find and replace, a word count, equations typed in LaTeX and citations from Zotero. Opens .doc, .rtf, .odt and WordPerfect .wpd files too, and saves them as .docx.",
    },
    slides: {
      name: "Slides",
      formats: [".pptx", ".ppt", ".odp", ".pub"],
      text: "Presentations with text, shapes and pictures you can move and resize, tables and chart data you can edit, equations typed in LaTeX, speaker notes, and a full-screen slide show. Opens .ppt, .odp and Microsoft Publisher .pub files too, and saves as .pptx.",
    },
  },
  keepH3: "Saving doesn't throw away what Kantor can't show yet",
  keepText:
    "If a file holds something Kantor doesn't understand yet, such as an Excel form control, Kantor leaves it as it was and writes it back when you save. When it can't do that safely, it saves to a new file or tells you what will be left out.",
  more: [
    ["Microsoft Publisher files", "Publisher is gone, your .pub files aren't. Kantor opens files made with Publisher 2002 and later: each page becomes a slide, with its pictures, tables, border art, columns, linked text boxes and WordArt. Save it as PowerPoint or PDF; the .pub file is never changed. Kantor doesn't write .pub files, files from Publisher 98 and 2000 can't be opened, and fonts you don't have are replaced with similar ones."],
    ["WordPerfect files", "Letters, theses and contracts from the WordPerfect years still open. Kantor reads .wpd and .wp files from WordPerfect 5 for DOS up to today's versions, with their fonts, tabs, tables, footnotes, headers, page numbers, text boxes and pictures. Save them as Word or PDF; the original is never changed. Everything happens on your computer, so nothing is uploaded. Kantor doesn't write .wpd files, and files with a password, from WordPerfect 4.2 or older, or from WordPerfect for the Mac can't be opened."],
    ["Print and export to PDF", "Docs and Slides save a PDF that looks like what you see on screen, and print it through your PDF viewer; Slides also prints notes pages and handouts. Sheets prints pages the way Excel does: paper size including F4, fit to width, print titles, headers and footers."],
    ["Read and organize PDFs", "Open .pdf files in Kantor: scroll, zoom, find and copy text, follow links and print. Drag thumbnails to reorder pages, rotate or delete them, insert pages from other PDFs or pictures, combine and split files, add page numbers or a watermark, and save. Highlight and comment, fill in forms, add a company stamp or your signature, or sign digitally with your own certificate (.p12/.pfx file, USB token or smart card). With your provider account, add an e-meterai (VIDA, Mekari Sign) or a certified electronic signature (Xignature). Do it to a whole folder at once with Batch: stamp, fill forms from a spreadsheet, number pages, then sign every file digitally with one password. Password-protected PDFs stay protected, and digitally signed ones stay valid."],
    ["Offline, no account", "Your files stay on your computer. There is nothing to sign up for."],
    ["In English or Indonesian", "The whole app, menus to messages, is available in Indonesian. It follows your system language, and the command palette finds commands in both languages."],
    ["Your team's cloud drive", "Open and save files on Nextcloud, OpenCloud or any WebDAV server. If a colleague saved first, Kantor asks before anything is overwritten; a file someone else has open opens read-only with their name. Without internet you keep working, and it syncs when the server is back."],
    ["Spell check in English and Indonesian", "Docs and Slides underline misspelled words as you type and suggest corrections; Sheets checks your text cells with F7, as Excel does. No internet needed. Add your own words to a personal dictionary."],
    ["Equations in LaTeX", "Type <code>\\frac{a}{b}</code> or <code>\\sum_{i=1}^{n} x_i</code> in Docs or Slides and get a properly typeset equation, saved so Word and PowerPoint can still edit it. Equations that came with a file show and print the same way. <a href=\"#thesis\">More for your thesis</a>."],
    ["Citations with Zotero, instead of Mendeley", "Insert citations and a bibliography from your Zotero library in APA, IEEE, Harvard and about 85 other styles. A thesis written with Mendeley, Zotero, Word or EndNote keeps its citations, and your Word plug-in still works on the file. <a href=\"#thesis\">More for your thesis</a>."],
    ["Statistics like SPSS", "Validity and reliability, the classical assumption tests, regression, t-tests, ANOVA, chi-square and rank tests on your questionnaire data in Sheets, in tables that look like SPSS's, with what each result means written underneath. <a href=\"#thesis\">More for your thesis</a>."],
    ["Thesis format and defense slides", "Start a skripsi or thesis from a template, apply your campus's format to a draft and check it against the guide, then make the defense deck from the finished thesis. <a href=\"#thesis\">More for your thesis</a>."],
    [
      "Your work is safe",
      'While a document has unsaved changes, Kantor keeps a copy of it on your computer. After a crash or a power cut it offers to restore your changes, and nothing is written over your file until you save. Autosave can be <a href="' + GH + '#your-work-is-safe">turned on</a> too.',
    ],
    [
      "Updates",
      'Kantor checks for updates at most once a day, sending only its version and operating system, and installs a new version when you restart it. You can <a href="' + GH + '#updates">turn this off</a>.',
    ],
    [
      "AI only if you want it",
      'Off until you turn it on. Use <a href="#paparan">Paparan AI</a> with an account and credits, your own key from a provider such as Anthropic, OpenAI or Google, or a model on your own computer with Ollama.',
    ],
    [
      "AI assistants can edit open files",
      'Assistants such as Claude can read and change the documents you have open, while you watch. Each change is one step you can undo. They can also build whole presentations, with shapes, pictures, tables and backgrounds, from a description (also on the command line: <code>kantor slides build</code>). This uses <a href="https://modelcontextprotocol.io">MCP</a>; the setup is in the <a href="' + GH + '#ai-agents-mcp">README</a>.',
    ],
  ],

  buyH2: "Buy Kantor",
  buyIntro: "Pay once and it's yours. No subscription and no account.",
  buyPrice: "$29.99",
  buyPriceNote: "One payment per person. Tax is added at checkout where it applies.",
  buyList: [
    "The Windows, Mac and Linux apps, on all your own computers",
    "Updates included: Kantor offers each new version by itself",
    "At home and at work",
    "Help by email from the person who makes Kantor",
  ],
  buyButton: "Buy Kantor",
  buyAfter: "Pay by card on Polar, our payment partner. You get the downloads right after paying, and a receipt by email.",
  thanks: {
    title: "Download Kantor",
    h1: "Thank you for buying Kantor",
    text: "Download it below. Keep this page's address for your other computers; it's in your receipt email too.",
    help: 'Something doesn\'t work? Write to <a href="mailto:hi@paparanai.id?subject=Kantor">hi@paparanai.id</a>.',
  },
  dlH2: "Download Kantor",
  licH3: "Good to know",
  lic: [
    ["Open source", "Kantor's source code and its builds are on <a href=\"" + GH + "\">GitHub</a>, under the AGPL-3.0 licence. Buying here gets you the app ready to install, with help, and pays for the work on it."],
    ["Paid apart", "<a href=\"#paparan\">Paparan AI</a>, only if you want it: credits for decks, documents and workbooks made with AI. Nothing else costs extra."],
    ["Business licence", "For organisations whose policy doesn't allow AGPL software, or that want to change Kantor and give it to others without publishing their changes. It comes with an invoice and a written agreement. Write to <a href=\"mailto:hi@paparanai.id?subject=Kantor%20business%20licence\">hi@paparanai.id</a>."],
  ],
  verLoading: "Checking the latest version…",
  verOk: "Latest version: {tag}, released {date}.",
  verNotes: "What's new",
  verError: "Couldn't check the latest version just now. The download buttons still get the newest release.",
  verNone: "No release is published yet, so the download buttons won't work. Check back soon.",
  assetMissing:
    'The newest release ({tag}) doesn\'t have this download yet. <a href="{url}">See the files it does have</a>.',
  yourComputer: "Looks like your computer",
  mac: {
    name: "Mac",
    req: "macOS 11 or later, Apple Silicon or Intel",
    button: "Download Kantor.dmg",
    steps: [
      "Open <strong>Kantor.dmg</strong> from your Downloads folder.",
      "Drag <strong>Kantor</strong> into the Applications folder.",
      "Open Kantor from Applications or Launchpad. It's signed and notarised by Apple, so it opens like any other app.",
    ],
  },
  linux: {
    name: "Linux",
    req: "64-bit Linux: Ubuntu 22.04, Debian 12, RHEL 9, Fedora 35 or newer (glibc 2.34). One file, nothing else to install.",
    buttonX64: "Download for most PCs",
    buttonX64Meta: "x86_64, Intel or AMD",
    buttonArm: "Download for ARM",
    buttonArmMeta: "aarch64",
    steps: [
      "Download the file for your computer. If you're not sure, it's almost always the first one.",
      "Allow it to run: right-click the file, choose <strong>Properties</strong> and turn on <strong>Allow executing file as program</strong>. The wording differs a little between file managers.",
      "Double-click the file to open Kantor.",
    ],
    termH: "Prefer the terminal?",
    termText:
      "This command installs Kantor in <code>~/.local/bin</code> and adds it to your app menu. It picks the right file for your computer and installs the newest release.",
    copy: "Copy",
    copied: "Copied",
    copyFail: "Couldn't copy. Select the command and copy it yourself.",
  },
  windows: {
    name: "Windows",
    text: "Not available yet. Kantor runs on Mac and Linux for now.",
  },
  // Shown once build.mjs has WINDOWS_RELEASED (the first release with Windows downloads).
  win: {
    title: "Kantor: Sheets, Docs and Slides for Windows, Mac and Linux",
    lede: "Kantor is a small, fast office app for Windows, Mac and Linux. Open a Word document, an Excel sheet or a PowerPoint deck, edit it, and save it back in the same format. It works offline and needs no account.",
    fact: "Windows, Mac and Linux",
    req: "Windows 10 or 11. No administrator rights needed.",
    buttonX64: "Download for most PCs",
    buttonX64Meta: "x64, Intel or AMD",
    buttonArm: "Download for Arm",
    buttonArmMeta: "arm64, Snapdragon",
    steps: [
      "Open <strong>Kantor-Setup-x64.exe</strong> from your Downloads folder.",
      "If Windows says <strong>Windows protected your PC</strong>, choose <strong>More info</strong> and then <strong>Run anyway</strong>. This appears because Kantor isn't code-signed yet.",
      "Choose <strong>Install</strong>. Kantor is in the Start menu, and Word, Excel and PowerPoint files now list Kantor under <strong>Open with</strong>. Your default apps stay as they are.",
    ],
    portable:
      'No installer? Get the portable zip for <a href="{dl}/Kantor-x64.zip">x64</a> or <a href="{dl}/Kantor-arm64.zip">Arm</a>, unzip it anywhere and open <strong>kantor.exe</strong>.',
  },

  navThesis: "Thesis",
  thesis: {
    h2: "For your thesis: SPSS-style statistics and PLS-SEM in Sheets, citations and equations in Docs",
    lede:
      "Run the tests your results chapter needs, from validity and reliability to regression, or the structural model in PLS-SEM or AMOS-style CB-SEM, next to the survey data, code your interview transcripts, keep your Zotero or Mendeley citations working while you write, and type your equations in LaTeX, format the whole thesis to your campus's guide, and turn it into your defense slides. All of it is part of the app and works offline on Windows, Mac and Linux.",
    statsShot: "stats",
    statsShotAlt: "Kantor Sheets on its Output tab. On the left, the output contents list five runs: validity, reliability, descriptives, classical assumption tests and linear regression. On the right, an SPSS-style Coefficients table for Y with B, Std. Error, Beta, t, Sig., Tolerance and VIF for the constant and predictors X1, X2 and X3, all significant with VIF near 1. Below it, an interpretation box gives the regression equation and, with green check marks, says the F and t tests are significant, R Square 0.465 means 46.5% of Y is explained, and there is no multicollinearity or autocorrelation.",
    statsShotCaption:
      "The Output tab after the classical assumption tests and a regression: SPSS's tables, with what they mean written underneath.",
    statsH3: "Statistics like SPSS, for the questionnaire chapter",
    stats: [
      ["From Google Forms answers", "<strong>Import Questionnaire</strong> reads a Google Forms or Microsoft Forms export, codes Sangat Setuju … Sangat Tidak Setuju (or SS … STS) as 5 … 1, groups the items into X1, X2 and Y, suggests which items to reverse, flags duplicates and same-answer respondents, and writes a codebook. <strong>Compute Total Score</strong> adds the totals."],
      ["Validity and reliability", "Item-total r against the r table, and Cronbach's alpha with the Item-Total Statistics table, so you see which item to drop."],
      ["Classical assumptions in one go", "<strong>Uji Asumsi Klasik</strong> runs normality of the residuals (Kolmogorov-Smirnov), multicollinearity (VIF), heteroscedasticity (Glejser) and Durbin-Watson."],
      ["Regression and the other tests", "Multiple and logistic regression, t-tests, one-way, two-way and repeated-measures ANOVA, exploratory factor analysis, PROCESS-style mediation and moderation, chi-square, correlations, Mann-Whitney, Wilcoxon, Kruskal-Wallis, descriptives and frequencies."],
      ["Tables that look like SPSS's", "The same table and column names your supervisor knows, Sig. printed as .000, footnotes, and a line under each test saying what it means. The output is saved in the workbook."],
      ["A Bab 4 report", "Export the results as an APA-style .docx in Indonesian or English, in the order of a results chapter, ending with each hypothesis accepted or rejected, or ask Paparan AI to explain them."],
    ],
    statsCheck:
      "Checked against R on every build, and against SPSS's own printed output for public textbook examples to the last digit SPSS prints. Where SPSS and R compute something differently, Kantor does it SPSS's way.",
    importShot: "survey",
    importShotAlt: "The Import Questionnaire dialog in Kantor Sheets: the columns of a Google Forms export with their type (Timestamp, Email, Name, Category, Checkboxes, Likert item), variable names X1.1 to Y.4 and constructs X1, X2 and Y. The side panel suggests reverse-coding the negatively worded item X1.4 (r = −.636), and below, the respondents flagged: blank items, the same answer to every item, a duplicate and a second submission.",
    importShotCaption:
      "Import Questionnaire on a Google Forms export: items coded and grouped, a reverse-coded item suggested, odd respondents flagged but kept.",
    modShot: "pls-moderation",
    modShotAlt: "Kantor Sheets PLS-SEM model with an interaction term SAT × SC pointing at LOY, path coefficients and p values on the arrows, and below it, on the Moderation tab, the simple slope plot of SAT → LOY at SC −1 SD, mean and +1 SD.",
    modShotCaption:
      "Moderation the way SmartPLS 4 does it: a two-stage interaction term, its f², and the simple slope plot for chapter 4.",
    shot: "pls",
    shotAlt:
      "Kantor Sheets with a PLS-SEM model tab. The path diagram shows construct X pointing to Y directly and through a mediator M, with ten indicators on M laid out in two staggered rows. The loadings sit on the indicator links, the paths show coefficients with bootstrap p values in brackets, and the significant paths are drawn in green. Below the diagram, the results pane lists reliability and convergent validity for each construct.",
    shotCaption:
      "A mediation model after a bootstrap: loadings, path coefficients with p values and R² on the diagram, the tables below it.",
    plsH3: "PLS-SEM, drawn the way SmartPLS draws it",
    pls: [
      ["Draw the model", "Select the questionnaire data, drag the item columns onto the canvas to make constructs, then draw the paths. Reflective or formative constructs, PLS or consistent PLS (PLSc)."],
      ["Bootstrap", "5,000 subsamples by default, on every processor core, with a progress bar and a Stop button. t and p values, one- or two-tailed, with percentile and BCa intervals."],
      ["Every table your results chapter needs", "Loadings, Cronbach's alpha, rho_A, composite reliability, AVE, Fornell-Larcker, HTMT, cross-loadings, VIF, R², f², indirect effects, SRMR and NFI. Values outside the usual thresholds (Hair et al.) are marked."],
      ["Moderation, mediation and beyond", "Two-stage interaction terms with f² and the simple slope plot, quadratic effects, moderated mediation, the type of each mediation (full or partial), higher-order constructs, PLSpredict, CVPAT, IPMA, multigroup analysis with MICOM, and FIMIX segments."],
      ["A report to start from", "Export an APA-style report in Indonesian or English (.docx) or every table as .xlsx, or insert the tables as a new sheet. The model is saved inside the workbook."],
      ["Ask Paparan AI to explain", 'Explain results hands the model, the data and the results to <a href="#paparan">Paparan AI</a>, which writes the discussion of the results (paid, and optional).'],
    ],
    plsCheck:
      "Checked against SmartPLS 4's own output for 14 textbook models: the numbers match to the three decimals SmartPLS prints. Moderation, higher-order constructs, PLSpredict, IPMA and multigroup analysis are checked against the R packages seminr and cSEM. There's no limit on the number of respondents.",
    citeH3: "Citations that still work in Word",
    cite: [
      "Docs opens a thesis written with Zotero, Mendeley, Mendeley Cite, Word or EndNote with its citations intact, and saves it so your plug-in still works when you go back to Word.",
      "With Zotero open, <strong>Insert Citation</strong> and <strong>Insert Bibliography</strong> add new ones. <strong>Citation Style</strong> switches the whole document between APA, IEEE, Harvard, Chicago, Vancouver, MLA and about 80 other styles, in Indonesian or English.",
      "No Zotero? Import a .bib, RIS or CSL-JSON file into the document and cite from that.",
    ],
    eqShot: "eq",
    eqShotAlt:
      "Kantor Docs with a thesis page, section 3.2 Research model. The Equation dialog is open with the LaTeX Q^2 = 1 - \\frac{\\sum_{D} \\mathrm{SSE}_D}{\\sum_{D} \\mathrm{SSO}_D} typed in and a typeset preview below it. Under the dialog the page shows three numbered equations: composite reliability (3.1), AVE (3.2) and the effect size f squared (3.3), with body text between them.",
    eqShotCaption:
      "Type LaTeX, see the equation as you type, and get numbered equations that Word can still edit.",
    fmtShot: "thesisfmt",
    fmtShotAlt: "Kantor Docs with an Indonesian skripsi page after Apply Thesis Format: BAB II TINJAUAN PUSTAKA centred in bold capitals, the 2.1 Landasan Teori subheading, double-spaced justified Times New Roman text with a first-line indent, and a bar chart with its caption Gambar 2.1 Kerangka Pemikiran below it. The Thesis Format Check panel on the right lists 8 findings grouped under Headings, Tables and figures, Contents and lists, Citations and Typing, such as a subheading numbered 1.4 that should be 1.3, a citation with no bibliography entry, and two spaces in a row with a Fix button. Apply Format, Format… and Check Again buttons sit at the top.",
    fmtShotCaption:
      "Check Thesis Format lists what's still off against the guide, grouped, with a fix where one is safe.",
    fmtH3: "Your campus's thesis format, applied and checked",
    fmt: [
      ["Start from a template", "<strong>New Thesis</strong> makes a skripsi, tesis or English thesis with the title page, approval page, five chapters, contents, lists of tables and figures, and a bibliography, all with the right styles."],
      ["Apply the format in one step", "<strong>Apply Thesis Format</strong> sets margins, Times New Roman 12, spacing, chapter headings on new pages and page numbers on a draft typed any old way, keeping your headers, footers and title page."],
      ["Check before your supervisor does", "<strong>Check Thesis Format</strong> finds heading numbers out of order, captions on the wrong side, figures never mentioned, citations missing from the bibliography and double spaces. Edit the format to your faculty's guide and share it as a file."],
    ],
    cbShot: "cbsem",
    cbShotAlt: "Kantor Sheets CB-SEM model: an AMOS-style path diagram with constructs Quality and Trust predicting Satisfaction and Loyalty, error circles e1 to e16, disturbances d1 and d2, a curved two-headed arrow between the exogenous constructs and standardized estimates on every arrow; below, AMOS's Regression Weights table with Estimate, S.E., C.R., P (*** for p < .001) and Standardized.",
    cbShotCaption:
      "The same questionnaire as CB-SEM: error terms and two-headed arrows as AMOS draws them, and AMOS's Regression Weights table.",
    cbH3: "CB-SEM, for supervisors who ask for AMOS",
    cb: [
      ["Switch the method", "On the PLS-SEM model tab, choose <strong>CB-SEM (AMOS)</strong>: each indicator gets its error circle, each endogenous construct its disturbance, and Shift+drag between two indicators correlates their errors. Maximum likelihood, as AMOS estimates it."],
      ["AMOS's tables", "Regression weights with S.E., C.R. and P, standardized weights, squared multiple correlations, fit indices from chi-square and CMIN/DF to GFI, AGFI, CFI, TLI and RMSEA with their cut-offs, construct reliability, AVE, HTMT, normality and Mahalanobis outliers."],
      ["When the fit is poor", "The <strong>Modification indices</strong> tab lists the biggest suggestions, and one click draws a correlated error and calculates again. A bootstrap gives bias-corrected intervals for indirect effects; FIML for missing answers, MLR, WLSMV for Likert answers, parameter labels, second-order factors, latent interactions and scalar and strict invariance are there too. Checked against lavaan and AMOS's own printed example."],
    ],
    qualShot: "qualitative",
    qualShotAlt: "Kantor Qualitative: an Indonesian interview transcript with coloured coding stripes and code names in the margin, the code tree of themes (barriers, emotional impact, social support, coping) on the left, and the selected segment with its citation (Informan 1, line 9) on the right.",
    qualShotCaption:
      "Interview transcripts coded in the Qualitative app: coding stripes in the margin, codes grouped into themes, each quote with its line number.",
    qualH3: "Qualitative coding, as NVivo does it",
    qual: [
      ["Code the transcripts", "Import interviews, FGDs (each speaker becomes a case), open questionnaire answers, PDFs or pictures, select text or an area and give it a code, or search and code every hit. Coloured stripes show what is coded where, and codes group into categories and themes."],
      ["The tables for chapter 4", "Every quote of a code with its informant and line, codes by participant, co-occurrence and word frequencies (filtered by coder, case attributes or sets of transcripts and cases), links between codes and passages with their relation, concept maps, and a thematic analysis report in Indonesian or English (.docx) with the quotes and maps in place."],
      ["Works with NVivo and ATLAS.ti", "Projects open in and come from NVivo, ATLAS.ti and MAXQDA as REFI-QDA (.qdpx) files. Merge a second coder's copy and compare the two with Cohen's kappa, Krippendorff's alpha and segment agreement."],
    ],
    defShot: "defense",
    defShotAlt: "Kantor Slides with a defense deck made from an English thesis, slide 10 of 15, Hypothesis Test Results: a table of H1 to H3 with path, coefficient, t-statistic, p-value and Supported, under the eyebrow Chapter 4 · Results and Discussion. The thumbnails show the research method, key results, a path coefficient chart and the discussion, and the speaker notes below hold the thesis's paragraph with the β, t and p values.",
    defShotCaption:
      "A deck made from the thesis: its own results table on the slide, its own paragraph in the speaker notes.",
    defH3: "Defense slides from the thesis",
    def: [
      ["A first draft in seconds", "<strong>Make Defense Slides</strong> reads the thesis and opens a deck in Slides: cover, background, research questions, objectives, theory and hypotheses, method, results, conclusion and recommendations."],
      ["Your own tables, figures and equations", "Results slides carry the thesis's tables, charts and equations as they are; the paragraphs behind each slide go to the speaker notes, so you know what to say."],
      ["About as long as your slot", "Pick the language, the look and roughly how many slides, about 15 for a 10 to 15 minute defense. The deck is a normal .pptx that opens in PowerPoint."],
    ],
    eqH3: "Equations in LaTeX, saved for Word",
    eq: [
      "<strong>Insert Equation</strong> takes LaTeX such as <code>\\frac{a}{b}</code> or <code>\\sum_{i=1}^{n} x_i</code>, or just a/b, and saves it as a Word equation, so it stays editable when your supervisor opens the file in Word. Double-click an equation to change it.",
      "Equations written in Word show and print with proper math layout, numbered equations keep their number at the right margin, and Slides takes LaTeX equations too.",
    ],
  },

  navPaparan: "Paparan AI",
  pap: {
    h2: "Let Paparan AI make the deck, document or workbook",
    lede:
      "Paparan AI is the paid AI inside Kantor. Say what you need and attach your files, and it builds a real PowerPoint deck, Word document or Excel workbook. Before it hands the file back, it runs Kantor's checks on it and looks at the pages.",
    shot: "paparan",
    shotAlt:
      "Kantor with the Paparan AI chat panel on the right. The request was to turn penjualan-2026.csv into a workbook with monthly totals per city and a line chart. The panel shows a picture of the printed page the agent checked, a summary of what it made, and the file kopi-senja-2026.xlsx with an Open button. On the left the workbook is open: each city's sales for every month of 2026, a Total column and row, and a line chart of the monthly total below.",
    shotCaption:
      "A CSV file in, a checked workbook out: formulas that stay live, totals and a chart, opened in Sheets next to the chat.",
    asksH3: "What you can ask for",
    asks: [
      {
        app: "slides",
        ask: "A 6-slide deck on this quarter's sales for the board, from sales.xlsx",
        get: "An editable .pptx with the key figures, a chart drawn from your numbers, and speaker notes.",
      },
      {
        app: "docs",
        ask: "Tighten proposal.docx and show the edits as tracked changes",
        get: "Your document back with every edit tracked, to accept or reject in Kantor or Word.",
      },
      {
        app: "sheets",
        ask: "Is rekap.xlsx right? Fix the totals.",
        get: "What was wrong (formula errors, typed totals, sums that skip rows, numbers stored as text) and a fixed copy. Your own file is never changed.",
      },
    ],
    startH3: "How to start",
    start: [
      'Install Kantor 0.25.0 or later from the <a href="#download">downloads</a> above.',
      "Open the chat with the sparkle button at the top right of the window, or find <strong>Paparan AI Chat</strong> in the command palette <span class=\"nowrap\">(<span class=\"kbd\">Ctrl K</span>)</span>.",
      "Choose <strong>Sign in</strong> and connect a Paparan account (Google sign-in works). The first connection adds 300 free credits.",
      "Describe the job, attach CSV, Excel, Word or PowerPoint files or pictures, and send. Ask for changes in the same chat and it works on the same files.",
    ],
    priceH3: "What it costs",
    priceText:
      "You pay per job with credits, and 1 credit is Rp10. In our tests a 6-slide deck took about 120 credits (about Rp1,200), and a checked workbook with a chart from a CSV file about 100. Bigger jobs take more; the panel shows the credits you have left after each job.",
    packsLabel: "Credit packs",
    packs: [
      ["5,000 credits", "Rp50,000", "US$3"],
      ["22,000 credits", "Rp200,000", "US$12"],
      ["60,000 credits", "Rp500,000", "US$30"],
    ],
    packsNote: "Pay in rupiah by QRIS, virtual account or e-wallet, or by card in US dollars. No subscription needed.",
    privacy:
      "Paparan AI gets only what each step of a job needs, such as text from your files and pictures of the pages it checks, and doesn't keep your documents. The job's files stay in a folder on your computer.",
    free:
      "Kantor works fully without it. Its built-in AI tools also run with your own key for an OpenAI-compatible service, or with Ollama on your own computer.",
    more: "Plans, your account and more about Paparan AI",
  },

  limitsH2: "What's missing in this preview",
  limitsIntro:
    "Kantor is early software. It has been tried on a few hundred real-world files, but not yet for how pages look next to Office. Keep a copy of anything important, and expect these gaps:",
  limits: [
    "Printing goes through your PDF viewer: Kantor makes the pages and the viewer sends them to the printer.",
    "PDF: Kantor adds comments, stamps, form entries and signatures (pictures, or digital signatures with your own certificate), organizes pages and checks digital signatures (password-protected PDFs too), but doesn't edit the text on a page. e-Meterai and certified signatures need your own account at a provider and haven't been tried against the providers' live services yet, and a password-protected PDF gets an e-meterai only as a copy without the password; providers without public API documentation (Peruri, Privy, Tilaka…) aren't available.",
    "Word: SmartArt's text can be edited (its pictures are drawn too), its layout changed (lists, processes, cycles, hierarchies, Venn, matrix, pyramid and picture layouts) and items added and removed in those layouts, with Organization Chart assistants and hanging layouts (other layouts keep their items).",
    "Word: fields show their results and F9 updates them (dates, cross-references, captions, tables of contents, formulas, IF, STYLEREF, LISTNUM), Alt+F9 shows and edits field codes, and Insert Field, Bookmark and Cross-reference work as in Word; an index (INDEX) lists its entries, pages, cross-references and letter headings, in its columns. Mail merge fills letters, certificates and labels from a workbook or CSV file as Word's Mailings tab does, Address Block and Greeting Line included (one document, or one .docx or PDF per recipient); unticked recipients aren't saved in the file, and envelopes, label sheets and e-mail aren't made.",
    "Word: Track Changes records your edits (text, formatting, table rows and columns, merged and split cells, field codes and updates, headers, footers and notes) and you can accept or reject them. Comments can be replied to and resolved.",
    "Word 97-2003 (.doc): floating pictures (WMF and EMF too), shapes, groups and text boxes (in headers and footers too), comments, nested tables and tracked changes come in, but files from Word 6 or Word 95 and password-protected files don't open.",
    "Excel: conditional formatting rules, tables (Format as Table) and their custom table styles, data validation and page setup can be made and changed in Kantor; files changed this way haven't been opened in Excel itself yet.",
    "Excel: VBA macros in .xlsm workbooks run once you click Enable Content, and can be written and changed in the Macro Editor, but there is no form designer or debugger, and not every Excel object is there; saving as .xlsx warns that they'll be left out, as Excel does. Pivot tables can be created, rearranged, grouped, refreshed and deleted, with calculated fields and items (items named by position too), Show Values As, filters (several per field when the pivot allows it) and styles.",
    "OpenDocument (.ods): charts are brought in as column, bar, line, area, pie, doughnut, scatter, radar, bubble and stock charts; freehand shapes, groups (with the charts inside them), hatched fills (as patterns) and form controls come in too (controls are drawn, not run).",
    "Excel: charts can be inserted (column, bar, line, pie, area, scatter) and changed in a Chart panel, including charts that came with the file (combo charts with a secondary axis, 3-D charts and the Office 2016 types too); chart sheets are shown, printed and edited (their chart in the Chart panel; Rename, Delete, Move or Copy, Tab Color, Hide and Unhide from the tab), and Move Chart puts a chart on its own chart sheet and back, keeping its data link and user shapes; shapes, text boxes and groups (with the charts inside them) are shown, printed and added (a text box and a few common shapes), and their text, fill (also a picture or a pattern), outline and shadow can be changed (Format Shape); 3-D effects are drawn approximately, and text with fields or equations is shown but not edited. Sparklines (line, column and win/loss) can be made and changed, but copying cells doesn't copy them.",
    "PLS-SEM: CVPAT compares a model with its benchmarks but not two competing models, FIMIX-PLS has no POS segmentation or explanatory variables for the segments, IPMA can't take a different answer scale per indicator, and Gaussian copulas (endogeneity) aren't there yet.",
    "CB-SEM: latent interactions use product indicators only (no LMS, no simple slopes), ordinal (WLSMV) indicators need complete answers and can't form interaction terms, MLR stops at 40 indicators, and standardized estimates have no standard errors of their own (the bootstrap gives intervals).",
    "Qualitative coding: audio and video aren't played or coded on a timeline inside Kantor (a timestamp opens the recording at that time in VLC or mpv); scanned PDFs are coded by area, their text isn't recognised; concept maps show project items only, without free shapes.",
    "Statistics: mixed (between and within) ANOVA, ANCOVA, MANOVA, PROCESS models other than 4 and 1, categorical predictors and stepwise methods in logistic regression, and saving factor scores to the sheet aren't there yet.",
    "Citations: Word and EndNote citations are kept and listed but not restyled, footnote styles put the citation in the text, and punctuation can differ slightly from Zotero's own output, so Refresh Citations runs only when you ask.",
    "Equations: long inline equations don't break across lines yet, a <code>\\newcommand</code> holds only for the equation it's written in, and equations are always drawn in the STIX Two Math font.",
    "PowerPoint: chart data (series and categories inserted, deleted or reordered anywhere) is edited in a panel, not on the slide; SmartArt text can be edited and its shapes moved and resized; its layout can be changed to a list, process, cycle, hierarchy, Venn, matrix, pyramid or picture layout, and items added and removed in those layouts, with Organization Chart assistants and hanging layouts (some SmartArt shows as a plain box); map charts list their values when their map data is in a form Kantor can't read, and the series of the newer chart types (waterfall, treemap…) can't be added or removed (their data can be edited).",
  ],
  reportH3: "Found a file that Kantor gets wrong?",
  reportText:
    "Tell us what happened. Attach the file only if it holds nothing private.",
  reportButton: "Report a problem on GitHub",

  footSource: "Source code",
  footReleases: "What's new",
  footChangelog: "Changelog",
  footLicense: "AGPL-3.0 licence",
  footPrivacy: "Privacy",
  footBy: "by",

  navReleases: "What's new",
  rel: {
    title: "What's new in Kantor: release notes",
    description:
      "Every Kantor release and what it changed in Docs, Sheets, Slides, PDF, Notes and Paparan AI.",
    h1: "What's new",
    lede: "What changed in each release of Kantor, newest first. Kantor updates itself, and shows the same notes in the app under What's New.",
    dev: 'Developers: the detailed list of changes is in <a href="https://github.com/dzulfikar08/kantor/blob/main/CHANGELOG.md">CHANGELOG.md</a> on GitHub.',
    latest: "Latest",
    types: { breaking: "Breaking", feat: "New", fix: "Fixed" },
  },
};

export const id = {
  lang: "id",
  path: "/id/",
  locale: "id_ID",
  title: "Kantor: Sheets, Docs, dan Slides untuk Mac dan Linux",
  description:
    "Aplikasi perkantoran yang ringan dan cepat untuk membuka dan menyimpan file Word, Excel, dan PowerPoint. Bisa juga membuka file Microsoft Publisher. Tanpa internet, tanpa akun. Bayar sekali.",
  ogAlt: "Ikon Kantor di samping laporan penjualan yang dibuka di Kantor Sheets",
  skip: "Langsung ke isi",
  navLabel: "Utama",
  navDownload: "Beli",
  navLimits: "Yang belum ada",
  navSource: "GitHub",
  switchLang: "English",
  switchLangShort: "EN",
  switchLangLabel: "Read in English",

  h1: "Sheets, Docs, dan Slides untuk file Office Anda",
  lede:
    "Kantor adalah aplikasi perkantoran yang ringan dan cepat untuk Mac dan Linux. Buka dokumen Word, lembar Excel, atau presentasi PowerPoint, edit, lalu simpan lagi dalam format yang sama. Bisa dipakai tanpa internet dan tanpa akun.",
  facts: ["US$29,99 sekali bayar, tanpa langganan", "Sekitar 65 MB", "Mac dan Linux"],
  buyCta: "Beli Kantor, US$29,99",
  buyMeta: "Sekali bayar. Untuk Windows, Mac, dan Linux.",
  buyOther: "Yang Anda dapatkan",
  preview:
    'Versi awal: Kantor masih baru dan beberapa hal belum ada. <a href="#limits">Baca daftarnya</a> sebelum memakainya untuk pekerjaan penting.',


  shotsLabel: "Tangkapan layar Kantor",
  shots: {
    sheets: {
      tab: "Sheets",
      alt: "Kantor Sheets membuka penjualan sebuah kedai kopi per kota tahun 2026, dalam juta rupiah. Kolom kuartal diwarnai skala warna hijau, kota yang di bawah target disorot merah, menu terlaris punya bilah data, dan grafik batang di samping tabel membandingkan kuartal pertama dan keempat. Total setahun dipilih dan bilah status menampilkan jumlah, rata-rata, dan banyaknya.",
      caption: "Penjualan per kota di Sheets, dengan pemformatan bersyarat, bilah data, dan grafik yang mengikuti isi sel. Pilih beberapa sel, lalu jumlah, rata-rata, dan banyaknya muncul di bagian bawah.",
    },
    docs: {
      tab: "Docs",
      alt: "Kantor Docs menampilkan laporan kuartalan di kertas A4: judul bagian, tabel penjualan per kota, dan paragraf dengan perubahan terlacak, kata yang ditambahkan bergaris bawah dan yang dihapus dicoret dengan warna peninjau. Kartu komentar ada di samping halaman, kata yang salah eja bergaris bawah merah bergelombang, dan dua catatan kaki ada di bagian bawah halaman.",
      caption: "Laporan di Docs dengan tabel, perubahan terlacak, komentar, cek ejaan, dan catatan kaki, tersusun seperti di Word.",
    },
    slides: {
      tab: "Slides",
      alt: "Kantor Slides dengan presentasi empat slide. Gambar kecil slide ada di kiri, dan slide yang dibuka berisi judul, tiga angka utama dalam kotak bersudut bulat, dan grafik kolom penjualan per kota selama empat kuartal, dengan catatan pembicara di bawahnya.",
      caption: "Presentasi di Slides dengan angka utama dan grafik, tampil seperti di PowerPoint.",
    },
  },
  shotsNote: "Tangkapan layar asli Kantor di Linux. Tampilannya mengikuti mode terang atau gelap sistem Anda.",

  whatH2: "Dibuat untuk file yang sudah Anda punya",
  apps: {
    sheets: {
      name: "Sheets",
      formats: [".xlsx", ".csv", ".ods", ".xls"],
      text: "Lembar kerja dengan rumus, beberapa sheet, format angka (termasuk Rupiah), tabel Excel, grafik, pivot table, format bersyarat, validasi data, catatan sel (notes), urutkan, dan filter. Bisa membuka file .csv, .ods, dan .xls (tetap dengan format, komentar, validasi data, format bersyarat, grafik, dan gambarnya), lalu menyimpannya sebagai .xlsx.",
    },
    docs: {
      name: "Docs",
      formats: [".docx", ".doc", ".rtf", ".odt", ".wpd"],
      text: "Surat dan laporan dengan judul, daftar, tabel, gambar, header dan footer dengan nomor halaman, serta ukuran kertas seperti A4, Letter, dan F4, termasuk halaman lanskap. Ada komentar dan lacak perubahan, cari dan ganti, penghitung kata, persamaan yang diketik dengan LaTeX, dan sitasi dari Zotero. Bisa membuka file .doc, .rtf, .odt, dan .wpd dari WordPerfect, lalu menyimpannya sebagai .docx.",
    },
    slides: {
      name: "Slides",
      formats: [".pptx", ".ppt", ".odp", ".pub"],
      text: "Presentasi dengan teks, bentuk, dan gambar yang bisa dipindah dan diubah ukurannya, tabel dan data grafik yang bisa diedit, persamaan yang diketik dengan LaTeX, catatan pembicara, dan tayangan layar penuh. Bisa membuka file .ppt, .odp, dan .pub dari Microsoft Publisher, lalu menyimpannya sebagai .pptx.",
    },
  },
  keepH3: "Menyimpan tidak membuang yang belum bisa ditampilkan Kantor",
  keepText:
    "Kalau file berisi sesuatu yang belum dipahami Kantor, misalnya kontrol formulir di Excel, Kantor membiarkannya apa adanya dan menuliskannya kembali saat Anda menyimpan. Kalau itu tidak bisa dilakukan dengan aman, Kantor menyimpan ke file baru atau memberi tahu bagian mana yang tidak ikut tersimpan.",
  more: [
    ["File Microsoft Publisher", "Publisher sudah tidak ada, tetapi file .pub Anda masih ada. Kantor membuka file dari Publisher 2002 ke atas: setiap halaman menjadi satu slide, lengkap dengan gambar, tabel, bingkai hias, kolom, kotak teks bertaut, dan WordArt. Simpan sebagai PowerPoint atau PDF; file .pub-nya tidak pernah diubah. Kantor tidak menulis file .pub, file dari Publisher 98 dan 2000 tidak bisa dibuka, dan font yang tidak Anda punya diganti dengan yang mirip."],
    ["File WordPerfect", "Surat, skripsi, dan kontrak dari zaman WordPerfect masih bisa dibuka. Kantor membaca file .wpd dan .wp dari WordPerfect 5 untuk DOS sampai versi terkini, lengkap dengan font, tab, tabel, catatan kaki, header, nomor halaman, kotak teks, dan gambarnya. Simpan sebagai Word atau PDF; file aslinya tidak pernah diubah. Semuanya berjalan di komputer Anda, jadi tidak ada yang diunggah. Kantor tidak menulis file .wpd, dan file berkata sandi, file dari WordPerfect 4.2 atau yang lebih lama, serta file dari WordPerfect untuk Mac tidak bisa dibuka."],
    ["Cetak dan ekspor ke PDF", "Docs dan Slides menyimpan PDF yang sama dengan tampilan di layar dan mencetaknya lewat penampil PDF; Slides juga bisa mencetak halaman catatan dan handout. Sheets mencetak halaman seperti Excel: ukuran kertas termasuk F4, muat selebar halaman, judul cetak, header, dan footer."],
    ["Baca dan atur PDF", "Buka berkas .pdf di Kantor: gulir, perbesar, cari dan salin teks, ikuti tautan, dan cetak. Seret gambar mini untuk menyusun ulang halaman, putar atau hapus, sisipkan halaman dari PDF lain atau gambar, gabungkan dan pisahkan berkas, tambahkan nomor halaman atau tanda air, lalu simpan. Sorot dan beri komentar, isi formulir, bubuhkan stempel perusahaan atau tanda tangan Anda, atau tanda tangani secara digital dengan sertifikat Anda sendiri (berkas .p12/.pfx, token USB, atau kartu pintar). Dengan akun penyedia Anda, bubuhkan e-meterai (VIDA, Mekari Sign) atau tanda tangan elektronik tersertifikasi (Xignature). Lakukan sekaligus untuk satu folder dengan Batch: stempel, isi formulir dari spreadsheet, beri nomor halaman, lalu tanda tangani setiap berkas secara digital dengan satu kata sandi. PDF yang dilindungi kata sandi tetap terlindungi, dan PDF bertanda tangan digital tetap sah."],
    ["Tanpa internet, tanpa akun", "File Anda tetap di komputer Anda. Tidak perlu mendaftar apa pun."],
    ["Dalam Bahasa Indonesia atau Inggris", "Seluruh aplikasi, dari menu sampai pesan, tersedia dalam Bahasa Indonesia. Bahasanya mengikuti sistem Anda, dan palet perintah menemukan perintah dalam kedua bahasa."],
    ["Penyimpanan cloud tim Anda", "Buka dan simpan berkas di Nextcloud, OpenCloud, atau server WebDAV lain. Kalau rekan Anda sudah menyimpan lebih dulu, Kantor bertanya sebelum ada yang ditimpa; berkas yang sedang dibuka orang lain terbuka hanya-baca dengan namanya. Tanpa internet Anda tetap bisa bekerja, lalu berkas disinkronkan saat server kembali tersedia."],
    ["Cek ejaan Bahasa Indonesia dan Inggris", "Docs dan Slides menggarisbawahi kata yang salah eja saat Anda mengetik dan memberi saran perbaikan; Sheets memeriksa sel teks Anda dengan F7, seperti Excel. Tanpa perlu internet. Kata Anda sendiri bisa ditambahkan ke kamus pribadi."],
    ["Persamaan dengan LaTeX", "Ketik <code>\\frac{a}{b}</code> atau <code>\\sum_{i=1}^{n} x_i</code> di Docs atau Slides dan dapatkan persamaan dengan tata letak matematika yang rapi, tersimpan sehingga tetap bisa diedit di Word dan PowerPoint. Persamaan bawaan berkas tampil dan tercetak dengan cara yang sama. <a href=\"#thesis\">Selengkapnya untuk skripsi</a>."],
    ["Sitasi dengan Zotero, pengganti Mendeley", "Sisipkan sitasi dan daftar pustaka dari pustaka Zotero Anda dengan gaya APA, IEEE, Harvard, dan sekitar 85 gaya lain. Skripsi yang ditulis dengan Mendeley, Zotero, Word, atau EndNote tetap utuh sitasinya, dan plug-in Word Anda tetap jalan di berkas itu. <a href=\"#thesis\">Selengkapnya untuk skripsi</a>."],
    ["Statistik seperti SPSS", "Uji validitas dan reliabilitas, uji asumsi klasik, regresi, uji t, ANOVA, chi-square, dan uji peringkat untuk data kuesioner Anda di Sheets, dengan tabel seperti SPSS dan arti setiap hasil tertulis di bawahnya. <a href=\"#thesis\">Selengkapnya untuk skripsi</a>."],
    ["Format skripsi dan slide sidang", "Mulai skripsi dari templat, terapkan format kampus pada draf dan periksa sesuai pedoman, lalu buat slide sidang dari skripsi yang sudah jadi. <a href=\"#thesis\">Selengkapnya untuk skripsi</a>."],
    [
      "Pekerjaan Anda aman",
      'Selama dokumen punya perubahan yang belum disimpan, Kantor menyimpan salinannya di komputer Anda. Setelah aplikasi tertutup mendadak atau listrik padam, Kantor menawarkan untuk memulihkan perubahan Anda, dan file Anda tidak ditimpa sampai Anda menyimpannya. Simpan otomatis juga <a href="' + GH + '#your-work-is-safe">bisa dinyalakan</a> (bahasa Inggris).',
    ],
    [
      "Pembaruan",
      'Kantor memeriksa pembaruan paling sering sekali sehari, hanya dengan mengirim versi dan sistem operasinya, lalu memasang versi baru saat Anda membukanya ulang. Fitur ini <a href="' + GH + '#updates">bisa dimatikan</a> (bahasa Inggris).',
    ],
    [
      "AI hanya kalau Anda mau",
      'Mati sampai Anda menyalakannya. Pakai <a href="#paparan">Paparan AI</a> dengan akun dan kredit, kunci API Anda sendiri dari penyedia seperti Anthropic, OpenAI, atau Google, atau model di komputer sendiri dengan Ollama.',
    ],
    [
      "Asisten AI bisa mengedit file yang terbuka",
      'Asisten seperti Claude bisa membaca dan mengubah dokumen yang sedang Anda buka, sementara Anda melihatnya. Setiap perubahan bisa dibatalkan satu per satu. Asisten juga bisa membuat presentasi utuh, lengkap dengan bentuk, gambar, tabel, dan latar, dari sebuah deskripsi (juga lewat baris perintah: <code>kantor slides build</code>). Fitur ini memakai <a href="https://modelcontextprotocol.io">MCP</a>; cara memasangnya ada di <a href="' + GH + '#ai-agents-mcp">README</a> (bahasa Inggris).',
    ],
  ],

  buyH2: "Beli Kantor",
  buyIntro: "Bayar sekali, jadi milik Anda. Tanpa langganan dan tanpa akun.",
  buyPrice: "US$29,99",
  buyPriceNote: "Satu pembayaran per orang. Pajak ditambahkan saat pembayaran bila berlaku.",
  buyList: [
    "Aplikasi untuk Windows, Mac, dan Linux, di semua komputer Anda sendiri",
    "Termasuk pembaruan: Kantor menawarkan sendiri setiap versi baru",
    "Untuk di rumah dan untuk bekerja",
    "Bantuan lewat email dari pembuat Kantor",
  ],
  buyButton: "Beli Kantor",
  buyAfter: "Bayar dengan kartu lewat Polar, mitra pembayaran kami. Unduhan langsung tersedia setelah membayar, dan tanda terimanya dikirim lewat email.",
  thanks: {
    title: "Unduh Kantor",
    h1: "Terima kasih sudah membeli Kantor",
    text: "Unduh di bawah ini. Simpan alamat halaman ini untuk komputer Anda yang lain; alamatnya juga ada di email tanda terima.",
    help: 'Ada yang tidak berfungsi? Tulis ke <a href="mailto:hi@paparanai.id?subject=Kantor">hi@paparanai.id</a>.',
  },
  dlH2: "Unduh Kantor",
  licH3: "Perlu diketahui",
  lic: [
    ["Open source", "Kode sumber Kantor dan hasil build-nya ada di <a href=\"" + GH + "\">GitHub</a> dengan lisensi AGPL-3.0. Dengan membeli di sini, Anda mendapat aplikasi yang siap dipasang beserta bantuan, dan ikut membiayai pengembangannya."],
    ["Dibayar terpisah", "<a href=\"#paparan\">Paparan AI</a>, hanya kalau Anda mau: kredit untuk presentasi, dokumen, dan buku kerja yang dibuat dengan AI. Selain itu tidak ada biaya tambahan."],
    ["Lisensi bisnis", "Untuk organisasi yang kebijakannya tidak membolehkan perangkat lunak AGPL, atau yang ingin mengubah Kantor dan membagikannya ke pihak lain tanpa memublikasikan perubahannya. Disertai invoice dan perjanjian tertulis. Hubungi <a href=\"mailto:hi@paparanai.id?subject=Kantor%20business%20licence\">hi@paparanai.id</a>."],
  ],
  verLoading: "Memeriksa versi terbaru…",
  verOk: "Versi terbaru: {tag}, dirilis {date}.",
  verNotes: "Apa yang baru",
  verError: "Versi terbaru tidak bisa diperiksa saat ini. Tombol unduh tetap mengambil rilis terbaru.",
  verNone: "Belum ada rilis yang diterbitkan, jadi tombol unduh belum berfungsi. Coba lagi nanti.",
  assetMissing:
    'Rilis terbaru ({tag}) belum menyertakan unduhan ini. <a href="{url}">Lihat file yang tersedia di rilis itu</a>.',
  yourComputer: "Sepertinya komputer Anda",
  mac: {
    name: "Mac",
    req: "macOS 11 ke atas, Apple Silicon atau Intel",
    button: "Unduh Kantor.dmg",
    steps: [
      "Buka <strong>Kantor.dmg</strong> dari folder Downloads.",
      "Seret <strong>Kantor</strong> ke folder Applications.",
      "Buka Kantor dari Applications atau Launchpad. Aplikasinya sudah ditandatangani dan dinotarisasi Apple, jadi bisa dibuka seperti aplikasi lain.",
    ],
  },
  linux: {
    name: "Linux",
    req: "Linux 64-bit: Ubuntu 22.04, Debian 12, RHEL 9, Fedora 35 atau yang lebih baru (glibc 2.34). Satu file, tidak perlu memasang apa pun lagi.",
    buttonX64: "Unduh untuk kebanyakan PC",
    buttonX64Meta: "x86_64, Intel atau AMD",
    buttonArm: "Unduh untuk ARM",
    buttonArmMeta: "aarch64",
    steps: [
      "Unduh file untuk komputer Anda. Kalau ragu, hampir selalu yang pertama.",
      "Izinkan file dijalankan: klik kanan file, pilih <strong>Properties</strong>, lalu nyalakan <strong>Allow executing file as program</strong>. Tulisannya sedikit berbeda di tiap pengelola file.",
      "Klik dua kali file itu untuk membuka Kantor.",
    ],
    termH: "Lebih suka terminal?",
    termText:
      "Perintah ini memasang Kantor di <code>~/.local/bin</code> dan menambahkannya ke menu aplikasi. File yang cocok dipilih otomatis, dan yang terpasang adalah rilis terbaru.",
    copy: "Salin",
    copied: "Tersalin",
    copyFail: "Tidak bisa menyalin. Pilih perintahnya dan salin sendiri.",
  },
  windows: {
    name: "Windows",
    text: "Belum tersedia. Untuk saat ini Kantor hanya untuk Mac dan Linux.",
  },
  win: {
    title: "Kantor: Sheets, Docs, dan Slides untuk Windows, Mac, dan Linux",
    lede: "Kantor adalah aplikasi perkantoran yang ringan dan cepat untuk Windows, Mac, dan Linux. Buka dokumen Word, lembar Excel, atau presentasi PowerPoint, edit, lalu simpan lagi dalam format yang sama. Bisa dipakai tanpa internet dan tanpa akun.",
    fact: "Windows, Mac, dan Linux",
    req: "Windows 10 atau 11. Tidak perlu hak administrator.",
    buttonX64: "Unduh untuk kebanyakan PC",
    buttonX64Meta: "x64, Intel atau AMD",
    buttonArm: "Unduh untuk Arm",
    buttonArmMeta: "arm64, Snapdragon",
    steps: [
      "Buka <strong>Kantor-Setup-x64.exe</strong> dari folder Downloads.",
      "Kalau Windows menampilkan <strong>Windows protected your PC</strong>, pilih <strong>More info</strong> lalu <strong>Run anyway</strong>. Pesan ini muncul karena Kantor belum ditandatangani secara digital.",
      "Pilih <strong>Install</strong>. Kantor ada di menu Start, dan file Word, Excel, serta PowerPoint kini bisa dibuka lewat <strong>Open with</strong> &gt; Kantor. Aplikasi bawaan Anda tidak berubah.",
    ],
    portable:
      'Tidak mau pakai installer? Unduh zip portabel untuk <a href="{dl}/Kantor-x64.zip">x64</a> atau <a href="{dl}/Kantor-arm64.zip">Arm</a>, ekstrak di mana saja, lalu buka <strong>kantor.exe</strong>.',
  },

  navThesis: "Skripsi",
  thesis: {
    h2: "Untuk skripsi: statistik ala SPSS dan PLS-SEM di Sheets, sitasi dan persamaan di Docs",
    lede:
      "Jalankan uji untuk Bab 4, dari validitas dan reliabilitas sampai regresi, atau model struktural dengan PLS-SEM maupun CB-SEM ala AMOS, langsung di samping data kuesioner, beri kode transkrip wawancara, tetap pakai sitasi Zotero atau Mendeley selama menulis, ketik persamaan dengan LaTeX, rapikan seluruh skripsi sesuai pedoman kampus, lalu jadikan slide sidang. Semuanya bagian dari aplikasi ini dan jalan tanpa internet di Windows, Mac, dan Linux.",
    statsShot: "stats-id",
    statsShotAlt: "Kantor Sheets pada tab Output. Di kiri, daftar isi output berisi lima analisis: uji validitas, uji reliabilitas, deskriptif, uji asumsi klasik, dan regresi linear. Di kanan, tabel Coefficients seperti SPSS untuk Y dengan B, Std. Error, Beta, t, Sig., Tolerance, dan VIF untuk konstanta serta X1, X2, dan X3, semuanya signifikan dengan VIF mendekati 1. Di bawahnya, kotak interpretasi berisi persamaan regresi dan, dengan tanda centang hijau, menyatakan uji F dan uji t signifikan, R Square 0,465 berarti 46,5% variasi Y terjelaskan, serta tidak terjadi multikolinearitas maupun autokorelasi.",
    statsShotCaption:
      "Tab Output setelah uji asumsi klasik dan regresi: tabel seperti SPSS, dengan artinya tertulis di bawahnya.",
    statsH3: "Statistik seperti SPSS, untuk bab hasil kuesioner",
    stats: [
      ["Dari jawaban Google Forms", "<strong>Impor Kuesioner</strong> membaca ekspor Google Forms atau Microsoft Forms, mengodekan Sangat Setuju … Sangat Tidak Setuju (atau SS … STS) menjadi 5 … 1, mengelompokkan butir ke X1, X2, dan Y, menyarankan butir yang perlu dibalik, menandai responden duplikat dan yang menjawab sama semua, serta membuat buku kode. <strong>Hitung Skor Total</strong> menjumlahkan skornya."],
      ["Validitas dan reliabilitas", "r item-total dibandingkan dengan r tabel, dan Cronbach's alpha dengan tabel Item-Total Statistics, sehingga terlihat butir mana yang perlu dibuang."],
      ["Uji asumsi klasik sekali jalan", "<strong>Uji Asumsi Klasik</strong> menjalankan uji normalitas residual (Kolmogorov-Smirnov), multikolinearitas (VIF), heteroskedastisitas (Glejser), dan Durbin-Watson."],
      ["Regresi dan uji lainnya", "Regresi berganda dan logistik, uji t, ANOVA satu arah, dua arah, dan pengukuran berulang, analisis faktor eksploratori, mediasi dan moderasi ala PROCESS, chi-square, korelasi, Mann-Whitney, Wilcoxon, Kruskal-Wallis, statistik deskriptif, dan frekuensi."],
      ["Tabel seperti di SPSS", "Nama tabel dan kolom yang sama dengan yang dikenal dosen pembimbing, Sig. tertulis ,000, catatan kaki, dan satu kalimat di bawah setiap uji tentang artinya. Output tersimpan di dalam buku kerja."],
      ["Laporan Bab 4", "Ekspor hasilnya sebagai .docx bergaya APA dalam Bahasa Indonesia atau Inggris, berurutan seperti bab hasil, diakhiri dengan setiap hipotesis diterima atau ditolak, atau minta Paparan AI menjelaskannya."],
    ],
    statsCheck:
      "Dicek terhadap R di setiap build, dan terhadap output cetak SPSS sendiri untuk contoh buku teks publik sampai digit terakhir yang dicetak SPSS. Bila SPSS dan R menghitung dengan cara berbeda, Kantor mengikuti cara SPSS.",
    importShot: "survey-id",
    importShotAlt: "Dialog Impor Kuesioner di Kantor Sheets: daftar kolom ekspor Google Forms dengan jenis (Waktu, Email, Nama, Kategori, Kotak centang, Item Likert), nama variabel X1.1 sampai Y.4, dan konstruk X1, X2, Y. Panel kanan menyarankan agar item X1.4 yang berkalimat negatif dibalik (r = −0,636), dan di bawahnya responden yang ditandai: item kosong, jawaban sama semua, duplikat, dan mengisi dua kali.",
    importShotCaption:
      "Impor Kuesioner pada ekspor Google Forms: butir dikodekan dan dikelompokkan, butir yang perlu dibalik disarankan, responden janggal ditandai tanpa dihapus.",
    modShot: "pls-moderation-id",
    modShotAlt: "Model PLS-SEM di Kantor Sheets dengan term interaksi SAT × SC menuju LOY, koefisien jalur dan nilai p pada panah, dan di bawahnya, pada tab Moderasi, plot simple slope SAT → LOY pada SC −1 SB, rata-rata, dan +1 SB.",
    modShotCaption:
      "Moderasi seperti SmartPLS 4: term interaksi dua tahap, f²-nya, dan plot simple slope untuk Bab 4.",
    shot: "pls-id",
    shotAlt:
      "Kantor Sheets dengan tab model PLS-SEM. Diagram jalurnya menunjukkan konstruk X menuju Y secara langsung dan lewat mediator M, dengan sepuluh indikator M tersusun dalam dua baris berselang-seling. Nilai loading ada di garis indikator, jalur menampilkan koefisien dengan nilai p bootstrap dalam kurung, dan jalur yang signifikan berwarna hijau. Di bawah diagram, panel hasil menampilkan reliabilitas dan validitas konvergen tiap konstruk.",
    shotCaption:
      "Model mediasi setelah bootstrap: loading, koefisien jalur dengan nilai p, dan R² di diagram, tabelnya di bawah.",
    plsH3: "PLS-SEM dengan diagram jalur seperti di SmartPLS",
    pls: [
      ["Gambar modelnya", "Pilih data kuesioner, seret kolom item ke kanvas untuk membuat konstruk, lalu tarik jalurnya. Konstruk reflektif atau formatif, PLS atau PLS konsisten (PLSc)."],
      ["Bootstrap", "Bawaannya 5.000 subsampel, memakai semua inti prosesor, lengkap dengan bilah kemajuan dan tombol Berhenti. Nilai t dan p satu atau dua arah, dengan interval persentil dan BCa."],
      ["Semua tabel untuk Bab 4", "Loading, Cronbach's alpha, rho_A, reliabilitas komposit, AVE, Fornell-Larcker, HTMT, cross-loading, VIF, R², f², efek tidak langsung, SRMR, dan NFI. Nilai yang di luar batas lazim (Hair dkk.) langsung ditandai."],
      ["Moderasi, mediasi, dan lainnya", "Term interaksi dua tahap dengan f² dan plot simple slope, efek kuadratik, mediasi termoderasi, jenis setiap mediasi (penuh atau parsial), konstruk orde tinggi, PLSpredict, CVPAT, IPMA, analisis multigrup dengan MICOM, dan segmen FIMIX."],
      ["Laporan sebagai titik awal", "Ekspor laporan gaya APA dalam Bahasa Indonesia atau Inggris (.docx) atau semua tabel sebagai .xlsx, atau sisipkan tabelnya ke lembar kerja baru. Modelnya ikut tersimpan di dalam buku kerja."],
      ["Minta Paparan AI menjelaskan", 'Tombol Jelaskan hasil mengirim model, data, dan hasilnya ke <a href="#paparan">Paparan AI</a>, yang lalu menuliskan pembahasan hasilnya (berbayar, dan tidak wajib).'],
    ],
    plsCheck:
      "Sudah dicocokkan dengan keluaran SmartPLS 4 untuk 14 model dari buku teks: angkanya sama sampai tiga desimal yang dicetak SmartPLS. Moderasi, konstruk orde tinggi, PLSpredict, IPMA, dan analisis multigrup dicocokkan dengan paket R seminr dan cSEM. Jumlah responden tidak dibatasi.",
    citeH3: "Sitasi yang tetap jalan di Word",
    cite: [
      "Docs membuka skripsi yang ditulis dengan Zotero, Mendeley, Mendeley Cite, Word, atau EndNote tanpa merusak sitasinya, lalu menyimpannya sehingga plug-in Anda tetap jalan saat kembali ke Word.",
      "Selama Zotero terbuka, <strong>Sisipkan Sitasi</strong> dan <strong>Sisipkan Daftar Pustaka</strong> menambahkan yang baru. <strong>Gaya Sitasi</strong> mengganti gaya seluruh dokumen ke APA, IEEE, Harvard, Chicago, Vancouver, MLA, atau sekitar 80 gaya lain, dalam Bahasa Indonesia atau Inggris.",
      "Tidak pakai Zotero? Impor berkas .bib, RIS, atau CSL-JSON ke dokumen, lalu kutip dari situ.",
    ],
    eqShot: "eq-id",
    eqShotAlt:
      "Kantor Docs dengan halaman skripsi, subbab 3.2 Model penelitian. Kotak Persamaan terbuka dengan LaTeX Q^2 = 1 - \\frac{\\sum_{D} \\mathrm{SSE}_D}{\\sum_{D} \\mathrm{SSO}_D} dan pratinjau persamaannya di bawahnya. Di bawah kotak itu, halaman menampilkan tiga persamaan bernomor: reliabilitas komposit (3.1), AVE (3.2), dan effect size f kuadrat (3.3), dengan teks di antaranya.",
    eqShotCaption:
      "Ketik LaTeX, lihat persamaannya saat mengetik, dan dapatkan persamaan bernomor yang tetap bisa diedit di Word.",
    fmtShot: "thesisfmt-id",
    fmtShotAlt: "Kantor Docs dengan halaman skripsi setelah Terapkan Format Skripsi: BAB II TINJAUAN PUSTAKA rata tengah dengan huruf kapital tebal, subjudul 2.1 Landasan Teori, teks Times New Roman rata kanan-kiri berspasi ganda dengan inden baris pertama, dan grafik batang dengan keterangan Gambar 2.1 Kerangka Pemikiran di bawahnya. Panel Pemeriksaan Format Skripsi di kanan mendaftar 8 temuan yang dikelompokkan, seperti subjudul bernomor 1.4 yang seharusnya 1.3, sitasi tanpa entri di daftar pustaka, dan dua spasi berturut-turut dengan tombol perbaikan.",
    fmtShotCaption:
      "Periksa Format Skripsi mendaftar yang belum sesuai pedoman, dikelompokkan, dengan perbaikan bila aman.",
    fmtH3: "Format skripsi kampus Anda, diterapkan dan diperiksa",
    fmt: [
      ["Mulai dari templat", "<strong>Skripsi Baru</strong> membuat skripsi, tesis, atau thesis berbahasa Inggris dengan halaman judul, halaman pengesahan, lima bab, daftar isi, daftar tabel dan gambar, serta daftar pustaka, semuanya dengan gaya yang tepat."],
      ["Terapkan format sekali klik", "<strong>Terapkan Format Skripsi</strong> mengatur margin, Times New Roman 12, spasi, judul bab di halaman baru, dan nomor halaman pada draf yang diketik seadanya, tanpa mengubah header, footer, dan halaman judul Anda."],
      ["Periksa sebelum dosen pembimbing", "<strong>Periksa Format Skripsi</strong> menemukan nomor subjudul yang tidak urut, keterangan di sisi yang salah, gambar yang tidak disebut, sitasi yang tidak ada di daftar pustaka, dan spasi ganda. Ubah format sesuai pedoman fakultas dan bagikan sebagai berkas."],
    ],
    cbShot: "cbsem-id",
    cbShotAlt: "Model CB-SEM di Kantor Sheets: diagram jalur gaya AMOS dengan konstruk Quality dan Trust yang memengaruhi Satisfaction dan Loyalty, lingkaran error e1 sampai e16, disturbance d1 dan d2, panah melengkung berkepala dua antarkonstruk eksogen dan estimasi terstandar di setiap panah; di bawahnya tabel Regression Weights seperti AMOS dengan Estimasi, S.E., C.R., P (*** untuk p < 0,001) dan Terstandar.",
    cbShotCaption:
      "Kuesioner yang sama sebagai CB-SEM: error dan panah berkepala dua seperti gambar AMOS, dan tabel Regression Weights seperti AMOS.",
    cbH3: "CB-SEM, untuk pembimbing yang meminta AMOS",
    cb: [
      ["Ganti metodenya", "Di tab model PLS-SEM, pilih <strong>CB-SEM (AMOS)</strong>: setiap indikator mendapat lingkaran error, setiap konstruk endogen disturbance-nya, dan Shift+seret di antara dua indikator mengorelasikan error-nya. Estimasi maximum likelihood seperti AMOS."],
      ["Tabel seperti AMOS", "Regression weights dengan S.E., C.R., dan P, bobot terstandar, squared multiple correlation, indeks kecocokan dari chi-square dan CMIN/DF sampai GFI, AGFI, CFI, TLI, dan RMSEA beserta batasnya, construct reliability, AVE, HTMT, normalitas, dan outlier Mahalanobis."],
      ["Saat model belum fit", "Tab <strong>Modification indices</strong> mendaftar saran terbesar, dan satu klik menggambar korelasi error lalu menghitung ulang. Bootstrap memberi interval bias-corrected untuk efek tidak langsung; FIML untuk jawaban kosong, MLR, WLSMV untuk jawaban Likert, label parameter, faktor orde kedua, interaksi laten, serta invariansi skalar dan ketat juga ada. Dicocokkan dengan lavaan dan contoh cetak AMOS sendiri."],
    ],
    qualShot: "qualitative-id",
    qualShotAlt: "Kualitatif di Kantor: transkrip wawancara dengan garis kode berwarna dan nama kode di margin, pohon kode berisi tema (hambatan, dampak emosional, dukungan sosial, strategi coping) di kiri, dan segmen terpilih beserta kutipannya (Informan 1, baris 9) di kanan.",
    qualShotCaption:
      "Transkrip wawancara yang diberi kode di aplikasi Kualitatif: garis kode di margin, kode dikelompokkan menjadi tema, setiap kutipan dengan nomor barisnya.",
    qualH3: "Pengodean kualitatif, seperti NVivo",
    qual: [
      ["Beri kode transkrip", "Impor wawancara, FGD (setiap pembicara menjadi satu kasus), jawaban terbuka kuesioner, PDF, atau gambar, pilih teks atau area lalu beri kode, atau cari dan beri kode pada semua hasil. Garis berwarna menunjukkan bagian mana diberi kode apa, dan kode dikelompokkan ke dalam kategori dan tema."],
      ["Tabel untuk Bab 4", "Semua kutipan sebuah kode beserta informan dan barisnya, matriks kode per informan, ko-okurensi, frekuensi kata (bisa disaring per pengode, atribut kasus, atau himpunan transkrip dan kasus), tautan antarkode dan antarkutipan beserta relasinya, peta konsep, dan laporan analisis tematik dalam bahasa Indonesia atau Inggris (.docx) lengkap dengan kutipan dan petanya."],
      ["Bisa bertukar dengan NVivo dan ATLAS.ti", "Proyek dapat dibuka di dan diambil dari NVivo, ATLAS.ti, dan MAXQDA sebagai berkas REFI-QDA (.qdpx). Gabungkan salinan pengode kedua dan bandingkan keduanya dengan kappa Cohen, alfa Krippendorff, dan kesepakatan segmen."],
    ],
    defShot: "defense-id",
    defShotAlt: "Kantor Slides dengan slide sidang yang dibuat dari skripsi, slide 10 dari 15, Hasil Uji Hipotesis: tabel H1 sampai H3 dengan jalur, koefisien, t-statistik, p-value, dan Diterima, di bawah label Bab IV · Hasil dan Pembahasan. Gambar mini menampilkan metode, hasil penelitian, grafik koefisien jalur, dan pembahasan, dan catatan pembicara di bawah berisi paragraf skripsi dengan nilai β, t, dan p.",
    defShotCaption:
      "Slide yang dibuat dari skripsi: tabel hasilnya sendiri di slide, paragrafnya sendiri di catatan pembicara.",
    defH3: "Slide sidang dari skripsi",
    def: [
      ["Draf awal dalam hitungan detik", "<strong>Buat Slide Sidang</strong> membaca skripsi dan membuka slide di Slides: sampul, latar belakang, rumusan masalah, tujuan, kajian teori dan hipotesis, metode, hasil, kesimpulan, dan saran."],
      ["Tabel, gambar, dan persamaan Anda sendiri", "Slide hasil memuat tabel, grafik, dan persamaan dari skripsi apa adanya; paragraf di balik setiap slide masuk ke catatan pembicara, jadi Anda tahu apa yang harus disampaikan."],
      ["Sepanjang waktu sidang Anda", "Pilih bahasa, tampilan, dan kira-kira jumlah slide, sekitar 15 untuk sidang 10 sampai 15 menit. Hasilnya .pptx biasa yang terbuka di PowerPoint."],
    ],
    eqH3: "Persamaan dengan LaTeX, tersimpan untuk Word",
    eq: [
      "<strong>Sisipkan Persamaan</strong> menerima LaTeX seperti <code>\\frac{a}{b}</code> atau <code>\\sum_{i=1}^{n} x_i</code>, atau cukup a/b, lalu menyimpannya sebagai persamaan Word, jadi tetap bisa diedit saat dosen pembimbing membuka berkasnya di Word. Klik ganda persamaan untuk mengubahnya.",
      "Persamaan yang ditulis di Word tampil dan tercetak dengan tata letak matematika yang rapi, nomor persamaan tetap di margin kanan, dan Slides juga menerima persamaan LaTeX.",
    ],
  },

  navPaparan: "Paparan AI",
  pap: {
    h2: "Biar Paparan AI yang membuat paparan, dokumen, atau buku kerjanya",
    lede:
      "Paparan AI adalah AI berbayar di dalam Kantor. Tulis apa yang Anda perlukan dan lampirkan berkasnya, lalu Paparan AI membuat presentasi PowerPoint, dokumen Word, atau buku kerja Excel sungguhan. Sebelum berkasnya diserahkan, Paparan AI memeriksanya dengan pemeriksaan Kantor sendiri dan melihat halamannya.",
    shot: "paparan-id",
    shotAlt:
      "Kantor dengan panel obrolan Paparan AI di kanan. Permintaannya mengubah penjualan-2026.csv menjadi buku kerja berisi total bulanan per kota dan grafik garis. Panel menampilkan gambar halaman cetak yang diperiksa, ringkasan hasilnya, dan berkas kopi-senja-2026.xlsx dengan tombol Buka. Di kiri buku kerjanya terbuka: penjualan tiap kota per bulan sepanjang 2026, kolom dan baris Total, dan grafik garis total bulanan di bawahnya.",
    shotCaption:
      "CSV masuk, buku kerja yang sudah dicek keluar: rumus yang tetap hidup, total, dan grafik, dibuka di Sheets di samping obrolan.",
    asksH3: "Yang bisa Anda minta",
    asks: [
      {
        app: "slides",
        ask: "Paparan 6 slide tentang penjualan kuartal ini untuk direksi, dari sales.xlsx",
        get: "Berkas .pptx yang bisa diedit, berisi angka utama, grafik dari angka Anda, dan catatan pembicara.",
      },
      {
        app: "docs",
        ask: "Rapikan proposal.docx dan tandai perubahannya dengan lacak perubahan",
        get: "Dokumen Anda kembali dengan setiap suntingan terlacak, untuk diterima atau ditolak di Kantor atau Word.",
      },
      {
        app: "sheets",
        ask: "Rekap.xlsx ini sudah benar? Perbaiki totalnya.",
        get: "Daftar yang salah (rumus galat, total yang diketik manual, SUM yang melewatkan baris, angka yang tersimpan sebagai teks) dan salinan yang sudah diperbaiki. Berkas asli Anda tidak pernah diubah.",
      },
    ],
    startH3: "Cara mulai",
    start: [
      'Pasang Kantor 0.25.0 atau yang lebih baru dari <a href="#download">unduhan</a> di atas.',
      "Buka obrolan dengan tombol ikon kilau di kanan atas jendela, atau cari <strong>Obrolan Paparan AI</strong> di palet perintah <span class=\"nowrap\">(<span class=\"kbd\">Ctrl K</span>)</span>.",
      "Pilih <strong>Masuk</strong> dan hubungkan akun Paparan (bisa masuk dengan Google). Koneksi pertama mendapat 300 kredit gratis.",
      "Jelaskan pekerjaannya, lampirkan berkas CSV, Excel, Word, PowerPoint, atau gambar, lalu kirim. Minta perubahan di obrolan yang sama dan Paparan AI mengerjakan berkas yang sama.",
    ],
    priceH3: "Biayanya",
    priceText:
      "Anda membayar per pekerjaan dengan kredit, dan 1 kredit sama dengan Rp10. Dalam uji coba kami, paparan 6 slide memakai sekitar 120 kredit (sekitar Rp1.200), dan buku kerja dengan grafik dari berkas CSV yang sudah dicek sekitar 100. Pekerjaan yang lebih besar memakai lebih banyak; panel menampilkan sisa kredit Anda setelah setiap pekerjaan.",
    packsLabel: "Paket kredit",
    packs: [
      ["5.000 kredit", "Rp50.000", "US$3"],
      ["22.000 kredit", "Rp200.000", "US$12"],
      ["60.000 kredit", "Rp500.000", "US$30"],
    ],
    packsNote: "Bayar dalam rupiah lewat QRIS, virtual account, atau dompet digital, atau dengan kartu dalam dolar AS. Tanpa langganan.",
    privacy:
      "Paparan AI hanya menerima yang diperlukan tiap langkah pekerjaan, misalnya teks dari berkas Anda dan gambar halaman yang diperiksanya, dan tidak menyimpan dokumen Anda. Berkas pekerjaannya tetap di folder di komputer Anda.",
    free:
      "Kantor tetap berfungsi penuh tanpa Paparan AI. Fitur AI bawaannya juga jalan dengan kunci Anda sendiri untuk layanan yang kompatibel dengan OpenAI, atau dengan Ollama di komputer Anda.",
    more: "Paket, akun Anda, dan info lain tentang Paparan AI",
  },

  limitsH2: "Yang belum ada di versi awal ini",
  limitsIntro:
    "Kantor masih baru. Kantor sudah dicoba dengan beberapa ratus file dari dunia nyata, tetapi tampilan halamannya belum dibandingkan dengan Office. Simpan salinan file penting, dan perhatikan kekurangan berikut:",
  limits: [
    "Pencetakan lewat penampil PDF: Kantor menyiapkan halamannya, lalu penampil PDF mengirimnya ke printer.",
    "PDF: Kantor bisa menambahkan komentar, stempel, isian formulir, dan tanda tangan (gambar, atau tanda tangan digital dengan sertifikat Anda sendiri), menyusun halaman, serta memeriksa tanda tangan digital (juga pada PDF yang dilindungi kata sandi), tetapi tidak mengedit teks di halaman. e-Meterai dan tanda tangan tersertifikasi memerlukan akun Anda sendiri di penyedia dan belum dicoba pada layanan penyedia yang sebenarnya, dan PDF yang dilindungi kata sandi hanya dapat dibubuhi e-meterai sebagai salinan tanpa kata sandi; penyedia yang dokumentasi API-nya tidak terbuka (Peruri, Privy, Tilaka…) belum tersedia.",
    "Word: teks SmartArt bisa diedit (gambarnya juga ditampilkan), tata letaknya bisa diubah (daftar, proses, siklus, hierarki, Venn, matriks, piramida, dan tata letak gambar), dan item bisa ditambah atau dihapus pada tata letak tersebut, termasuk asisten dan tata letak menggantung pada Bagan Organisasi (tata letak lain tetap dengan itemnya).",
    "Word: bidang (field) menampilkan hasilnya dan F9 memperbaruinya (tanggal, referensi silang, keterangan, daftar isi, rumus, IF, STYLEREF, LISTNUM), Alt+F9 menampilkan dan mengedit kode bidang, dan Sisipkan Bidang, Penanda, serta Referensi Silang bekerja seperti di Word; indeks (INDEX) berisi entri, halaman, referensi silang, dan judul huruf, dalam kolom-kolomnya. Surat massal (mail merge) mengisi surat, sertifikat, dan label dari buku kerja atau file CSV seperti tab Mailings di Word, termasuk Blok Alamat dan Baris Salam (satu dokumen, atau satu .docx atau PDF per penerima); penerima yang tidak dicentang tidak disimpan di file, dan amplop, lembar label, serta email belum bisa dibuat.",
    "Word: Track Changes mencatat suntingan Anda (teks, format, baris dan kolom tabel, sel yang digabung dan dipecah, kode dan pembaruan field, header, footer, dan catatan kaki) dan Anda bisa menerima atau menolaknya. Komentar bisa dibalas dan ditandai selesai.",
    "Word 97-2003 (.doc): gambar mengambang (termasuk WMF dan EMF), bentuk, grup bentuk, dan kotak teks (juga di header dan footer), komentar, tabel bertingkat, serta perubahan terlacak ikut terbuka, tetapi file dari Word 6 atau Word 95 serta file berkata sandi tidak bisa dibuka.",
    "Excel: aturan format bersyarat, tabel (Format as Table) beserta gaya tabel kustomnya, validasi data, dan pengaturan halaman bisa dibuat dan diubah di Kantor; file yang diubah dengan cara ini belum dicoba dibuka di Excel sendiri.",
    "Excel: makro VBA di buku kerja .xlsm berjalan setelah Anda mengeklik Aktifkan Konten, dan bisa ditulis serta diubah di Editor Makro, tetapi belum ada perancang formulir atau debugger, dan belum semua objek Excel tersedia; menyimpan sebagai .xlsx memperingatkan bahwa makro akan dibuang, seperti di Excel. Pivot table bisa dibuat, disusun ulang, dikelompokkan, di-refresh, dan dihapus, lengkap dengan calculated field dan calculated item (item juga bisa disebut menurut posisinya), Show Values As, filter (beberapa per bidang bila pivot mengizinkannya), dan gaya.",
    "OpenDocument (.ods): grafik ikut terbuka sebagai grafik kolom, batang, garis, area, pai, donat, sebar, radar, gelembung, dan saham; bentuk gambar tangan bebas, grup bentuk (beserta grafik di dalamnya), isian arsir (sebagai pola), dan kontrol formulir juga ikut terbuka (kontrol hanya digambar, tidak dijalankan).",
    "Excel: grafik bisa disisipkan (kolom, batang, garis, pai, area, sebar) dan diubah lewat panel Grafik, termasuk grafik bawaan file (juga grafik kombinasi dengan sumbu sekunder, grafik 3-D, dan jenis Office 2016); chart sheet sudah ditampilkan, dicetak, dan bisa diubah (grafiknya lewat panel Grafik; Ganti Nama, Hapus, Pindah atau Salin, Warna Tab, Sembunyikan, dan Tampilkan dari tabnya), dan Pindahkan Grafik memindahkan grafik ke chart sheet sendiri dan sebaliknya, dengan tautan data dan bentuk penggunanya; bentuk (shape), kotak teks, dan grup (beserta grafik di dalamnya) sudah ditampilkan, dicetak, dan bisa ditambahkan (kotak teks dan beberapa bentuk umum), dan teks, isian (juga gambar atau pola), garis tepi, serta bayangannya bisa diubah (Format Bentuk); efek 3-D digambar secara mendekati, dan teks dengan bidang atau persamaan ditampilkan tetapi tidak bisa diedit. Sparkline (garis, kolom, dan menang/kalah) bisa dibuat dan diubah, tetapi tidak ikut tersalin saat sel disalin.",
    "PLS-SEM: CVPAT membandingkan model dengan benchmark-nya tetapi belum dengan model pesaing, FIMIX-PLS belum punya segmentasi POS atau variabel penjelas segmen, IPMA belum menerima skala jawaban yang berbeda per indikator, dan Gaussian copula (endogenitas) belum tersedia.",
    "CB-SEM: interaksi laten baru memakai indikator produk (belum LMS, belum simple slope), indikator ordinal (WLSMV) memerlukan jawaban lengkap dan belum bisa membentuk suku interaksi, MLR dibatasi 40 indikator, dan estimasi terstandar belum punya standard error sendiri (bootstrap memberi intervalnya).",
    "Pengodean kualitatif: audio dan video belum diputar atau diberi kode pada linimasa di dalam Kantor (penanda waktu membuka rekaman tepat di waktunya di VLC atau mpv); PDF hasil pindai diberi kode per area, teksnya tidak dikenali; peta konsep hanya memuat item proyek, tanpa bentuk bebas.",
    "Statistik: ANOVA campuran (antar dan dalam subjek), ANCOVA, MANOVA, model PROCESS selain 4 dan 1, prediktor kategorikal dan metode stepwise pada regresi logistik, serta menyimpan skor faktor ke sheet belum ada.",
    "Sitasi: sitasi Word dan EndNote tetap tersimpan dan terdaftar tetapi gayanya tidak diubah, gaya catatan kaki menaruh sitasi di dalam teks, dan tanda bacanya bisa sedikit berbeda dari keluaran Zotero sendiri, jadi Perbarui Sitasi hanya berjalan saat Anda memintanya.",
    "Persamaan: persamaan sebaris yang panjang belum bisa dipenggal ke baris berikutnya, <code>\\newcommand</code> hanya berlaku untuk persamaan tempatnya ditulis, dan persamaan selalu digambar dengan fon STIX Two Math.",
    "PowerPoint: data grafik (termasuk menyisipkan, menghapus, atau mengurutkan ulang seri dan kategori di posisi mana pun) diedit lewat panel, bukan langsung di slide; teks SmartArt bisa diedit dan bentuknya bisa dipindah serta diubah ukurannya; tata letaknya bisa diubah ke daftar, proses, siklus, hierarki, Venn, matriks, piramida, atau tata letak gambar, dan item bisa ditambah atau dihapus pada tata letak tersebut, termasuk asisten dan tata letak menggantung pada Bagan Organisasi (sebagian SmartArt tampil sebagai kotak polos); grafik peta menampilkan daftar nilainya bila data petanya tersimpan dalam bentuk yang belum bisa dibaca Kantor, dan seri jenis grafik baru (waterfall, treemap…) belum bisa ditambah atau dihapus (datanya bisa diedit).",
  ],
  reportH3: "Menemukan file yang salah tampil di Kantor?",
  reportText:
    "Ceritakan apa yang terjadi. Lampirkan file-nya hanya jika tidak berisi data pribadi.",
  reportButton: "Laporkan masalah di GitHub",

  footSource: "Kode sumber",
  footReleases: "Yang baru",
  footChangelog: "Catatan perubahan",
  footLicense: "Lisensi AGPL-3.0",
  footPrivacy: "Privasi",
  footBy: "oleh",

  navReleases: "Yang baru",
  rel: {
    title: "Yang baru di Kantor: catatan rilis",
    description:
      "Setiap rilis Kantor dan perubahannya di Docs, Sheets, Slides, PDF, Notes, dan Paparan AI.",
    h1: "Yang baru",
    lede: "Perubahan di setiap rilis Kantor, dari yang terbaru. Kantor memperbarui dirinya sendiri, dan catatan yang sama ada di aplikasi, di menu Yang Baru.",
    dev: 'Untuk developer: daftar perubahan yang lebih rinci ada di <a href="https://github.com/dzulfikar08/kantor/blob/main/CHANGELOG.md">CHANGELOG.md</a> di GitHub.',
    latest: "Terbaru",
    types: { breaking: "Perubahan besar", feat: "Baru", fix: "Diperbaiki" },
  },
};
