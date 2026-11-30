//! Thesis format in the Docs view (see
//! `docs/decisions/0011-thesis-format.md`):
//!
//! - Check Thesis Format: a panel beside the pages listing what doesn't
//!   follow the guide, grouped by kind with counts; a click goes to the
//!   paragraph, Fix and Fix All repair what Kantor can (one undo step each).
//! - Apply Thesis Format: the whole document formatted as the profile says
//!   (one undo step), with a summary of what changed.
//! - Thesis Format…: the profile editor (margins, font, spacing, headings,
//!   page numbers, captions, bibliography), saved in the document, in the
//!   user's profiles, or exported as a file to share; imported likewise.
//! - Title Page Details…: the New Thesis form that fills the template's
//!   placeholders ([JUDUL SKRIPSI], [Nama Mahasiswa]…) and the logo.
//! - Make Defense Slides…: language, look and length for a first draft of
//!   the sidang deck, which the workspace builds and opens in Slides
//!   ([`crate::DocsEvent::MakeDefenseSlides`]).
//!
//! The engine's findings carry codes; their wording here is the app's, in
//! the interface language.

use std::collections::BTreeSet;
use std::path::PathBuf;

use docs_engine::thesis::{
    AppendixNumbers, CaptionAt, Category, Fix, Issue, NumberAt, Numerals, PageNumbers, Profile,
    Severity, check,
};
use docs_engine::{Position, Selection};
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::input::{Input, InputState};
use gpui_kit::component::{Icon, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use kantor_ui::i18n::{self, Lang, fill, t, t_in, tf, tk};
use kantor_ui::tokens::Elevation;
use kantor_ui::{metrics::*, tokens};

use crate::DocsView;

/// The wording of each finding (the engine's codes; `{}` its arguments).
/// A test checks these are the engine's English.
pub(crate) const MESSAGES: &[(&str, &str)] = &[
    (
        "no_profile",
        tk("No thesis profile is saved in this document yet: checked against {}"),
    ),
    (
        "page_size",
        tk("Section {}: the paper is {} cm; the guide asks for {}"),
    ),
    (
        "margins",
        tk("Section {}: margins are {} cm; the guide asks for {} cm"),
    ),
    ("font", tk("Text in {} instead of {}")),
    ("font_size", tk("Text in {} pt instead of {} pt")),
    ("line_spacing", tk("Line spacing {} instead of {}")),
    ("first_line", tk("First-line indent {} cm instead of {} cm")),
    ("alignment", tk("Body text that isn't justified")),
    (
        "heading_unstyled",
        tk("“{}” is typed as a heading but isn't one: use Heading {}"),
    ),
    (
        "heading_level",
        tk("“{}” is Heading {} but should be Heading {}"),
    ),
    ("chapter_new_page", tk("“{}” doesn't start on a new page")),
    (
        "chapter_format",
        tk("“{}” isn't centred, bold and in capitals"),
    ),
    ("heading_number", tk("“{}”: the number should be {}")),
    (
        "appendix_number",
        tk("“{}”: the appendix number should be {}"),
    ),
    ("empty_heading", tk("An empty heading")),
    ("caption_missing_table", tk("A table without a caption")),
    ("caption_missing_figure", tk("A figure without a caption")),
    (
        "caption_table_below",
        tk("“{}” is below its table; table captions go above"),
    ),
    (
        "caption_figure_above",
        tk("“{}” is above its figure; figure captions go below"),
    ),
    (
        "caption_table_above",
        tk("“{}” is above its table; table captions go below"),
    ),
    (
        "caption_figure_below",
        tk("“{}” is below its figure; figure captions go above"),
    ),
    (
        "table_too_wide",
        tk("A table is {} cm wide; the text area is {} cm"),
    ),
    (
        "figure_too_wide",
        tk("A picture is {} cm wide; the text area is {} cm"),
    ),
    ("equation_number", tk("Equation {} should be numbered {}")),
    (
        "equation_number_place",
        tk(
            "Equation {}: its number isn't at the right margin (use a right tab or Word's equation number)",
        ),
    ),
    (
        "caption_typed",
        tk("“{}” is numbered by hand: the numbers won't follow when tables or figures move"),
    ),
    ("caption_number", tk("{} should be numbered {}")),
    ("caption_style", tk("“{}” isn't in the Caption style")),
    ("not_referenced", tk("{} isn't mentioned in the text")),
    ("toc_missing", tk("No table of contents field")),
    ("list_tables_missing", tk("No list of tables field")),
    ("list_figures_missing", tk("No list of figures field")),
    (
        "toc_stale",
        tk("The table of contents doesn't match the headings: update it"),
    ),
    (
        "list_stale",
        tk("A list of tables or figures doesn't match the captions: update it"),
    ),
    (
        "bibliography_missing",
        tk("Sources are cited but there is no bibliography ({})"),
    ),
    ("cite_no_entry", tk("“{}” has no entry in the bibliography")),
    ("entry_not_cited", tk("“{}” is never cited in the text")),
    (
        "bib_unsorted",
        tk("The bibliography isn't in alphabetical order (from “{}”)"),
    ),
    ("numbers_missing", tk("The pages have no page numbers")),
    (
        "numbers_front",
        tk("The front matter should be numbered {}"),
    ),
    (
        "numbers_restart",
        tk("Page numbers should start again at 1 (1, 2, 3) on the first chapter"),
    ),
    (
        "numbers_chapter_first",
        tk("The first page of a chapter should have its number at the {}"),
    ),
    (
        "numbers_body",
        tk("Pages after a chapter's first should have their number at the {}"),
    ),
    ("double_space", tk("Two spaces in a row")),
    (
        "decimal_mixed",
        tk(
            "Decimals are written with a comma {} time{s} and with a point {} time{s} (for example {})",
        ),
    ),
    ("placeholder", tk("Template text left: {}")),
];

/// Category names (the engine's English).
const CATEGORIES: &[(&str, &str)] = &[
    ("general", tk("Profile")),
    ("page", tk("Page setup")),
    ("text", tk("Font and paragraphs")),
    ("headings", tk("Headings")),
    ("captions", tk("Tables and figures")),
    ("contents", tk("Contents and lists")),
    ("citations", tk("Citations")),
    ("page_numbers", tk("Page numbers")),
    ("typing", tk("Typing")),
];

/// Page number places (the engine's English, in arguments).
const PLACES: &[(NumberAt, &str)] = &[
    (NumberAt::None, tk("none")),
    (NumberAt::TopLeft, tk("top left")),
    (NumberAt::TopCenter, tk("top centre")),
    (NumberAt::TopRight, tk("top right")),
    (NumberAt::BottomLeft, tk("bottom left")),
    (NumberAt::BottomCenter, tk("bottom centre")),
    (NumberAt::BottomRight, tk("bottom right")),
];

/// A finding's text in `lang`; numbers with a decimal comma in
/// Indonesian.
pub fn issue_text(lang: Lang, i: &Issue) -> String {
    let Some(template) = MESSAGES.iter().find(|m| m.0 == i.code).map(|m| m.1) else {
        return i.message.clone();
    };
    let args: Vec<String> = i
        .args
        .iter()
        .map(|a| {
            if let Some(p) = PLACES.iter().find(|p| p.0.words() == a.as_str()) {
                return t_in(lang, p.1).to_owned();
            }
            // Measurements take the decimal comma in Indonesian (heading
            // and caption numbers such as 1.3 don't).
            let measure = matches!(
                i.code,
                "page_size"
                    | "margins"
                    | "font_size"
                    | "line_spacing"
                    | "first_line"
                    | "table_too_wide"
                    | "figure_too_wide"
            );
            if lang == Lang::Id && measure && a.chars().any(|c| c.is_ascii_digit()) {
                return a.replace('.', ",");
            }
            a.clone()
        })
        .collect();
    let refs: Vec<&dyn std::fmt::Display> =
        args.iter().map(|a| a as &dyn std::fmt::Display).collect();
    check::plurals(&fill(t_in(lang, template), &refs))
}

/// A template with a count: `{s}` endings made English plurals
/// ("1 section", "2 sections"); Indonesian has none.
fn tfn(template: &'static str, args: &[&dyn std::fmt::Display]) -> String {
    check::plurals(&fill(t(template), args))
}

/// A category's name in `lang`.
pub fn category_text(lang: Lang, c: Category) -> &'static str {
    CATEGORIES
        .iter()
        .find(|x| x.0 == c.key())
        .map_or(c.title(), |x| t_in(lang, x.1))
}

/// The open check panel.
pub(crate) struct Panel {
    pub profile: Profile,
    pub issues: Vec<Issue>,
    /// The document (instance, revision) checked.
    pub at: (u64, u64),
    pub collapsed: BTreeSet<Category>,
    pub current: Option<usize>,
}

/// The title page form's fields.
pub(crate) const DETAILS: [&str; 8] = [
    tk("Title"),
    tk("Name"),
    tk("Student number (NIM)"),
    tk("Study program"),
    tk("Faculty"),
    tk("University"),
    tk("City"),
    tk("Year"),
];

/// The placeholders each detail fills, and whether in capitals.
const PLACEHOLDERS: [&[(&str, bool)]; 8] = [
    &[
        ("[JUDUL SKRIPSI]", false),
        ("[JUDUL TESIS]", false),
        ("[TITLE OF THE THESIS]", false),
    ],
    &[("[Nama Mahasiswa]", false), ("[Student Name]", false)],
    &[("[NIM]", false), ("[Student Number]", false)],
    &[("[PROGRAM STUDI]", true), ("[STUDY PROGRAM]", true)],
    &[("[FAKULTAS]", true), ("[FACULTY]", true)],
    &[("[UNIVERSITAS]", true), ("[UNIVERSITY]", true)],
    &[
        ("[KOTA]", true),
        ("[CITY]", true),
        ("[Kota]", false),
        ("[City]", false),
    ],
    &[("[TAHUN]", false), ("[Tahun]", false), ("[Year]", false)],
];

/// A choice in the profile editor: label, chosen, what it sets.
type Choice = (String, bool, Box<dyn Fn(&mut Profile)>);

/// The open thesis dialog.
/// Changes one of the Make Defense Slides choices (language, look, slide count).
type DefenseSetter = dyn Fn(&mut &'static str, &mut &'static str, &mut usize);

pub(crate) enum Dialog {
    /// The profile editor.
    Profile {
        profile: Box<Profile>,
        /// Name, margins (top, left, bottom, right), font, size, first-line
        /// indent, chapter word, table label, figure label, bibliography
        /// title.
        inputs: Vec<Entity<InputState>>,
        saved: Vec<Profile>,
    },
    /// What Apply Thesis Format did.
    Summary { lines: Vec<String> },
    /// The title page form.
    Details {
        inputs: Vec<Entity<InputState>>,
        logo: Option<PathBuf>,
    },
    /// Make Defense Slides: the slides' language, look and length.
    Defense {
        lang: &'static str,
        look: &'static str,
        slides: usize,
    },
}

/// Defense slides to make from a thesis (Make Defense Slides…): the
/// workspace builds the deck in the background and opens it in Slides.
pub struct DefenseRequest {
    /// The thesis as it is now (unsaved edits included).
    pub doc: docs_engine::Document,
    /// `id` or `en`.
    pub lang: String,
    /// A slides preset: editorial, swiss, mono.
    pub look: String,
    pub slides: usize,
    /// The thesis's file name without its extension.
    pub name: String,
}

/// The looks offered, as `kantor slides` names them.
const LOOKS: [(&str, &str); 3] = [
    ("editorial", "Editorial"),
    ("swiss", "Swiss"),
    ("mono", "Mono"),
];

/// Lengths offered: minutes and slides.
const LENGTHS: [(u32, usize); 3] = [(10, 12), (15, 15), (20, 20)];

/// Where users' own profiles are kept.
fn profiles_dir() -> Option<PathBuf> {
    kantor_core::settings::config_dir().map(|d| d.join("thesis-profiles"))
}

/// The user's saved profiles.
fn saved_profiles() -> Vec<Profile> {
    let Some(dir) = profiles_dir() else {
        return Vec::new();
    };
    let mut out: Vec<Profile> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.path().extension().is_some_and(|x| x == "json"))
        .filter_map(|e| Profile::from_json(&std::fs::read_to_string(e.path()).ok()?).ok())
        .collect();
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

fn num(v: f32) -> String {
    let s = format!("{v:.2}");
    let s = s.trim_end_matches('0').trim_end_matches('.').to_owned();
    if i18n::lang() == Lang::Id {
        s.replace('.', ",")
    } else {
        s
    }
}

fn parse_num(s: &str) -> Option<f32> {
    s.trim()
        .trim_end_matches("cm")
        .trim_end_matches("pt")
        .trim()
        .replace(',', ".")
        .parse()
        .ok()
}

impl DocsView {
    /// The profile the document follows, else the generic skripsi's.
    fn thesis_profile_now(&self) -> Profile {
        self.main_doc()
            .thesis_profile()
            .map(|p| (*p).clone())
            .unwrap_or_else(Profile::skripsi)
    }

    /// A new thesis made from the template (New Thesis), its title page
    /// form open.
    pub fn new_thesis(
        doc: docs_engine::Document,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let mut v = Self::with_document(
            doc,
            t("New thesis: fill in the title page, then write each chapter").to_owned(),
            None,
            window,
            cx,
        );
        v.open_thesis_details_doc(window, cx);
        v
    }

    /// References ▸ Check Thesis Format: open (or close) the panel.
    pub fn toggle_thesis_check_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.thesis_panel.take().is_some() {
            cx.notify();
            return;
        }
        self.leave_part(window, cx);
        let profile = self.thesis_profile_now();
        self.thesis_panel = Some(Panel {
            profile,
            issues: Vec::new(),
            at: (0, 0),
            collapsed: BTreeSet::new(),
            current: None,
        });
        self.recheck_thesis(cx);
    }

    /// Check again (after edits).
    pub(crate) fn recheck_thesis(&mut self, cx: &mut Context<Self>) {
        let at = (self.doc.instance(), self.doc.revision());
        if let Some(p) = &mut self.thesis_panel {
            let first = p.at == (0, 0);
            p.issues = check::check(&self.doc, &p.profile);
            p.at = at;
            p.current = None;
            // Long groups start folded so the others show.
            if first {
                for (cat, n) in check::counts(&p.issues) {
                    if n > 20 {
                        p.collapsed.insert(cat);
                    }
                }
            }
        }
        cx.notify();
    }

    fn thesis_fix(&mut self, fixes: Vec<Fix>, window: &mut Window, cx: &mut Context<Self>) {
        let Some(profile) = self.thesis_panel.as_ref().map(|p| p.profile.clone()) else {
            return;
        };
        self.leave_part(window, cx);
        let engine = self.engine.clone();
        let rev = self.doc.revision();
        let n = self.doc.fix_thesis(
            &profile,
            &fixes,
            self.sel,
            &crate::fields::now(),
            &mut |d| docs_pdf::field_pages(d, &mut engine.borrow_mut()),
        );
        if self.doc.revision() != rev {
            let sel = self.doc.clamp_selection(self.sel);
            self.edited(sel, window, cx);
        }
        self.status = if n == 0 {
            t("Nothing to fix there").into()
        } else {
            tf("{} fixed: undo with Ctrl+Z", &[&n]).into()
        };
        self.recheck_thesis(cx);
    }

    fn thesis_jump(&mut self, k: usize, window: &mut Window, cx: &mut Context<Self>) {
        let Some(para) = self
            .thesis_panel
            .as_ref()
            .and_then(|p| p.issues.get(k))
            .and_then(|i| i.para)
        else {
            return;
        };
        if let Some(p) = &mut self.thesis_panel {
            p.current = Some(k);
        }
        let len = self.doc.paragraph(para.min(self.doc.len() - 1)).text.len();
        self.sel = Selection {
            anchor: Position::new(para, 0),
            head: Position::new(para, len),
        };
        self.sel = self.doc.clamp_selection(self.sel);
        self.reveal_caret.set(true);
        self.focus(window, cx);
        cx.notify();
    }

    /// References ▸ Apply Thesis Format: the document formatted as its
    /// profile says (one undo step), then what changed.
    pub fn apply_thesis_format_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let profile = self
            .thesis_panel
            .as_ref()
            .map(|p| p.profile.clone())
            .unwrap_or_else(|| self.thesis_profile_now());
        self.apply_profile(profile, window, cx);
    }

    fn apply_profile(&mut self, profile: Profile, window: &mut Window, cx: &mut Context<Self>) {
        self.leave_part(window, cx);
        let engine = self.engine.clone();
        let s = self
            .doc
            .apply_thesis_format(&profile, self.sel, &crate::fields::now(), &mut |d| {
                docs_pdf::field_pages(d, &mut engine.borrow_mut())
            });
        let lines = if s.changed {
            let sel = self.doc.clamp_selection(self.sel);
            self.edited(sel, window, cx);
            let mut l = vec![tf("Format: {}", &[&profile.name])];
            l.push(tfn(
                tk("Page setup: {} cm margins on {} paper ({} section{s} changed)"),
                &[
                    &format!(
                        "{} / {} / {} / {}",
                        num(profile.page.top_cm),
                        num(profile.page.left_cm),
                        num(profile.page.bottom_cm),
                        num(profile.page.right_cm)
                    ),
                    &profile.page.paper,
                    &s.pages,
                ],
            ));
            l.push(tfn(
                tk("Styles: {} {} pt, line spacing {} ({} style{s} set)"),
                &[
                    &profile.text.font,
                    &num(profile.text.size_pt),
                    &num(profile.text.line_spacing),
                    &s.styles,
                ],
            ));
            l.push(tf("Headings set: {}", &[&s.headings]));
            l.push(tf("Captions numbered with fields: {}", &[&s.captions]));
            if s.moved > 0 {
                l.push(tf(
                    "Captions moved to their side of the table or figure: {}",
                    &[&s.moved],
                ));
            }
            if s.fitted > 0 {
                l.push(tf(
                    "Tables and pictures fitted to the text width: {}",
                    &[&s.fitted],
                ));
            }
            l.push(tf(
                "Paragraphs whose fonts, spacing or indents were reset: {}",
                &[&s.paragraphs],
            ));
            if s.contents > 0 {
                l.push(tf("Tables of contents and lists added: {}", &[&s.contents]));
            }
            if s.page_numbers {
                l.push(t("Sections and page numbers set: i, ii, iii before the first chapter, 1, 2, 3 from it").to_owned());
            }
            for k in &s.kept {
                l.push(match (k.footer, k.locked, k.number_in_text) {
                    (false, true, _) => tf(
                        "Header left as it is (Kantor can't edit it): “{}”",
                        &[&k.text],
                    ),
                    (true, true, _) => tf(
                        "Footer left as it is (Kantor can't edit it): “{}”",
                        &[&k.text],
                    ),
                    (false, _, true) => tf(
                        "Header kept: its page number is part of “{}”, so it wasn't moved",
                        &[&k.text],
                    ),
                    (true, _, true) => tf(
                        "Footer kept: its page number is part of “{}”, so it wasn't moved",
                        &[&k.text],
                    ),
                    (false, _, false) => tf(
                        "Header kept: “{}” (only the page number was placed)",
                        &[&k.text],
                    ),
                    (true, _, false) => tf(
                        "Footer kept: “{}” (only the page number was placed)",
                        &[&k.text],
                    ),
                });
            }
            l.push(t("All of it is one step: Ctrl+Z undoes it").to_owned());
            l
        } else {
            vec![t("The document already follows this format").to_owned()]
        };
        if let Some(p) = &mut self.thesis_panel {
            p.profile = profile;
        }
        self.thesis_dialog = Some(Dialog::Summary { lines });
        self.recheck_thesis(cx);
    }

    /// References ▸ Thesis Format…: the profile editor.
    pub fn open_thesis_profile_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let profile = self
            .thesis_panel
            .as_ref()
            .map(|p| p.profile.clone())
            .unwrap_or_else(|| self.thesis_profile_now());
        self.open_profile_editor(profile, window, cx);
    }

    fn open_profile_editor(
        &mut self,
        profile: Profile,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let values = [
            profile.name.clone(),
            num(profile.page.top_cm),
            num(profile.page.left_cm),
            num(profile.page.bottom_cm),
            num(profile.page.right_cm),
            profile.text.font.clone(),
            num(profile.text.size_pt),
            num(profile.text.first_line_cm),
            profile.headings.chapter_word.clone(),
            profile.captions.table.clone(),
            profile.captions.figure.clone(),
            profile.bibliography.title.clone(),
        ];
        let inputs = values
            .into_iter()
            .map(|v| {
                cx.new(|cx| {
                    let mut s = InputState::new(window, cx);
                    s.set_value(v, window, cx);
                    s
                })
            })
            .collect();
        self.thesis_dialog = Some(Dialog::Profile {
            profile: Box::new(profile),
            inputs,
            saved: saved_profiles(),
        });
        cx.notify();
    }

    /// The profile in the editor, with what's typed.
    fn edited_profile(&self, cx: &App) -> Option<Profile> {
        let Some(Dialog::Profile {
            profile, inputs, ..
        }) = &self.thesis_dialog
        else {
            return None;
        };
        let v = |k: usize| inputs[k].read(cx).value().to_string();
        let mut p = (**profile).clone();
        let name = v(0).trim().to_owned();
        if !name.is_empty() && name != p.name {
            p.name = name;
            if Profile::by_id(&p.id).is_some() {
                // A changed built-in becomes the user's own.
                p.id = slug(&p.name);
            }
        }
        let set = |slot: &mut f32, s: String| {
            if let Some(x) = parse_num(&s) {
                *slot = x;
            }
        };
        set(&mut p.page.top_cm, v(1));
        set(&mut p.page.left_cm, v(2));
        set(&mut p.page.bottom_cm, v(3));
        set(&mut p.page.right_cm, v(4));
        if !v(5).trim().is_empty() {
            p.text.font = v(5).trim().to_owned();
        }
        set(&mut p.text.size_pt, v(6));
        set(&mut p.text.first_line_cm, v(7));
        for (k, slot) in [
            (8, &mut p.headings.chapter_word),
            (9, &mut p.captions.table),
            (10, &mut p.captions.figure),
            (11, &mut p.bibliography.title),
        ] {
            let s = v(k).trim().to_owned();
            if !s.is_empty() {
                *slot = s;
            }
        }
        p.sanitize();
        Some(p)
    }

    fn profile_choice(&mut self, f: impl FnOnce(&mut Profile), cx: &mut Context<Self>) {
        if let Some(Dialog::Profile { profile, .. }) = &mut self.thesis_dialog {
            f(profile);
        }
        cx.notify();
    }

    /// Use the edited profile for this document (saved in it): one undo
    /// step; the check follows it.
    fn use_profile(&mut self, apply: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.edited_profile(cx) else {
            return;
        };
        self.thesis_dialog = None;
        if apply {
            self.apply_profile(p, window, cx);
            return;
        }
        self.leave_part(window, cx);
        let rev = self.doc.revision();
        self.doc.set_thesis_profile_step(Some(p.clone()), self.sel);
        if self.doc.revision() != rev {
            let sel = self.sel;
            self.edited(sel, window, cx);
        }
        if let Some(panel) = &mut self.thesis_panel {
            panel.profile = p;
        }
        self.status = t("Thesis format saved in this document").into();
        self.recheck_thesis(cx);
        self.focus(window, cx);
    }

    fn save_profile_mine(&mut self, cx: &mut Context<Self>) {
        let Some(mut p) = self.edited_profile(cx) else {
            return;
        };
        if Profile::by_id(&p.id).is_some() {
            p.id = slug(&p.name);
        }
        let result = profiles_dir()
            .ok_or_else(|| anyhow::anyhow!("no settings folder"))
            .and_then(|d| {
                std::fs::create_dir_all(&d)?;
                std::fs::write(d.join(format!("{}.json", p.id)), p.to_json())?;
                Ok(())
            });
        self.status = match result {
            Ok(()) => tf("Saved to your thesis formats: {}", &[&p.name]).into(),
            Err(e) => tf("Not saved: {}", &[&format!("{e:#}")]).into(),
        };
        if let Some(Dialog::Profile { saved, profile, .. }) = &mut self.thesis_dialog {
            *saved = saved_profiles();
            **profile = p;
        }
        cx.notify();
    }

    fn export_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(p) = self.edited_profile(cx) else {
            return;
        };
        let dir = self
            .doc
            .path()
            .and_then(|p| p.parent().map(PathBuf::from))
            .unwrap_or_default();
        let path = cx.prompt_for_new_path(&dir, Some(&format!("{}.json", p.id)));
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(path))) = path.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                kantor_sandbox::remember(&path);
                this.status = match std::fs::write(&path, p.to_json()) {
                    Ok(()) => tf("Thesis format exported to {}", &[&path.display()]).into(),
                    Err(e) => tf("Not exported: {}", &[&e]).into(),
                };
                cx.notify();
            });
        })
        .detach();
    }

    fn import_profile(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("Import a thesis format (.json)").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let _ = this.update_in(cx, |this, window, cx| {
                kantor_sandbox::remember(&path);
                let read = std::fs::read_to_string(&path)
                    .map_err(anyhow::Error::from)
                    .and_then(|s| Profile::from_json(&s));
                match read {
                    Ok(p) => {
                        this.status = tf("Thesis format imported: {}", &[&p.name]).into();
                        this.open_profile_editor(p, window, cx);
                    }
                    Err(e) => {
                        this.status =
                            tf("Not a thesis format file: {}", &[&format!("{e:#}")]).into();
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// The title page form (New Thesis opens it).
    /// Make Defense Slides…: the dialog, set to the thesis's language.
    pub fn open_defense_slides_doc(&mut self, _: &mut Window, cx: &mut Context<Self>) {
        let lang = if docs_engine::thesis::defense::language(self.main_doc()) == "en" {
            "en"
        } else {
            "id"
        };
        self.thesis_dialog = Some(Dialog::Defense {
            lang,
            look: "editorial",
            slides: 15,
        });
        cx.notify();
    }

    /// Make the slides the dialog describes: the workspace builds them.
    fn make_defense_slides(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Defense { lang, look, slides }) = self.thesis_dialog.take() else {
            return;
        };
        let doc = self.whole_doc().into_owned();
        let name = doc
            .source_path()
            .and_then(|p| p.file_stem())
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_default();
        cx.emit(crate::DocsEvent::MakeDefenseSlides(Box::new(
            DefenseRequest {
                doc,
                lang: lang.to_owned(),
                look: look.to_owned(),
                slides,
                name,
            },
        )));
        self.focus(window, cx);
        cx.notify();
    }

    pub fn open_thesis_details_doc(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let inputs: Vec<Entity<InputState>> = DETAILS
            .iter()
            .map(|label| {
                cx.new(|cx| InputState::new(window, cx).placeholder(t_in(i18n::lang(), label)))
            })
            .collect();
        if let Some(first) = inputs.first() {
            first.update(cx, |s, cx| s.focus(window, cx));
        }
        self.thesis_dialog = Some(Dialog::Details { inputs, logo: None });
        cx.notify();
    }

    fn pick_logo(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let paths = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(t("The university's logo (PNG or JPEG)").into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let Ok(Ok(Some(paths))) = paths.await else {
                return;
            };
            let _ = this.update(cx, |this, cx| {
                if let Some(Dialog::Details { logo, .. }) = &mut this.thesis_dialog {
                    *logo = paths.into_iter().next();
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Fill the template's placeholders from the form: one undo step (the
    /// logo, a second).
    fn fill_details(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(Dialog::Details { inputs, logo }) = &self.thesis_dialog else {
            return;
        };
        let values: Vec<String> = inputs
            .iter()
            .map(|i| i.read(cx).value().trim().to_owned())
            .collect();
        let logo = logo.clone();
        self.thesis_dialog = None;
        self.leave_part(window, cx);
        let mut pairs: Vec<(String, String)> = Vec::new();
        for (k, v) in values.iter().enumerate() {
            if v.is_empty() {
                continue;
            }
            for (ph, upper) in PLACEHOLDERS[k] {
                let v = if *upper { v.to_uppercase() } else { v.clone() };
                pairs.push(((*ph).to_owned(), v));
            }
        }
        let n = self.doc.fill_placeholders(&pairs, self.sel);
        if n > 0 {
            let sel = self.doc.clamp_selection(self.sel);
            self.edited(sel, window, cx);
        }
        if let Some(path) = logo {
            let at = self.doc.paragraphs().iter().position(|p| {
                p.text.contains("[LOGO UNIVERSITAS]") || p.text.contains("[UNIVERSITY LOGO]")
            });
            if let Some(i) = at {
                let p = self.doc.paragraph(i);
                let start = p.text.find('[').unwrap_or(0);
                let end = p.text.find(']').map_or(p.text.len(), |e| e + 1);
                self.sel = Selection {
                    anchor: Position::new(i, start),
                    head: Position::new(i, end),
                };
                self.insert_image_file(&path, window, cx);
            }
        }
        self.status = tf("Title page filled in: {} places", &[&n]).into();
        if self.thesis_panel.is_some() {
            self.recheck_thesis(cx);
        }
        self.focus(window, cx);
        cx.notify();
    }

    // ── rendering ─────────────────────────────────────────────────────────

    /// The check panel beside the pages.
    pub(crate) fn render_thesis_panel(&self, cx: &mut Context<Self>) -> Option<Stateful<Div>> {
        let panel = self.thesis_panel.as_ref()?;
        let tok = tokens(cx);
        let lang = i18n::lang();
        let view = cx.entity().downgrade();
        let stale = panel.at != (self.doc.instance(), self.doc.revision());
        let button = |id: SharedString, label: String, primary: bool| {
            div()
                .id(id)
                .flex_none()
                .h(CONTROL_SM)
                .px(SPACE_3)
                .flex()
                .items_center()
                .rounded(RADIUS_MD)
                .cursor_pointer()
                .text_size(FONT_SMALL)
                .when(primary, |d| d.bg(tok.accent).text_color(tok.accent_fg))
                .when(!primary, |d| {
                    d.border_1()
                        .border_color(tok.border)
                        .text_color(tok.fg)
                        .hover(|s| s.bg(tok.hover))
                })
                .child(label)
        };
        let mut list = v_flex()
            .id("thesis-issues")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .gap(SPACE_1)
            .p(SPACE_3);
        if panel.issues.is_empty() {
            list = list.child(
                h_flex()
                    .gap(SPACE_3)
                    .p(SPACE_4)
                    .child(
                        Icon::new(Lucide::CircleCheck)
                            .with_size(ICON_LG)
                            .text_color(tok.success),
                    )
                    .child(
                        div()
                            .text_color(tok.fg)
                            .child(t("No problems found: the document follows the format")),
                    ),
            );
        }
        let counts = check::counts(&panel.issues);
        for cat in Category::ALL {
            let Some(&count) = counts.get(&cat) else {
                continue;
            };
            let open = !panel.collapsed.contains(&cat);
            let fixes: Vec<Fix> = panel
                .issues
                .iter()
                .filter(|i| i.category == cat)
                .filter_map(|i| i.fix)
                .collect();
            let head = {
                let v = view.clone();
                h_flex()
                    .id(SharedString::from(format!("thesis-cat-{}", cat.key())))
                    .gap(SPACE_2)
                    .px(SPACE_2)
                    .min_h(CONTROL_MD)
                    .rounded(RADIUS_SM)
                    .cursor_pointer()
                    .hover(|s| s.bg(tok.hover))
                    .on_click(move |_, _, cx| {
                        let _ = v.update(cx, |this, cx| {
                            if let Some(p) = &mut this.thesis_panel
                                && !p.collapsed.remove(&cat)
                            {
                                p.collapsed.insert(cat);
                            }
                            cx.notify();
                        });
                    })
                    .child(
                        Icon::new(if open {
                            Lucide::ChevronDown
                        } else {
                            Lucide::ChevronRight
                        })
                        .with_size(ICON_SM)
                        .text_color(tok.fg_muted),
                    )
                    .child(
                        div()
                            .flex_1()
                            .font_weight(FontWeight::SEMIBOLD)
                            .text_color(tok.fg)
                            .child(category_text(lang, cat)),
                    )
                    .child(
                        div()
                            .px(SPACE_2)
                            .rounded(RADIUS_SM)
                            .bg(tok.surface)
                            .text_size(FONT_CAPTION)
                            .text_color(tok.fg_muted)
                            .child(count.to_string()),
                    )
            };
            let head = if fixes.len() > 1 {
                let v = view.clone();
                let all = fixes.clone();
                head.child(
                    button(
                        SharedString::from(format!("thesis-fixall-{}", cat.key())),
                        t("Fix all").to_owned(),
                        false,
                    )
                    .on_click(move |_, window, cx| {
                        cx.stop_propagation();
                        let all = all.clone();
                        let _ = v.update(cx, |this, cx| this.thesis_fix(all, window, cx));
                    }),
                )
            } else {
                head
            };
            list = list.child(head);
            if !open {
                continue;
            }
            for (k, issue) in panel
                .issues
                .iter()
                .enumerate()
                .filter(|(_, i)| i.category == cat)
                .take(300)
            {
                let dot = match issue.severity {
                    Severity::Error => tok.danger,
                    Severity::Warning => tok.warning,
                    Severity::Info => tok.info,
                };
                let v = view.clone();
                let mut row = h_flex()
                    .id(SharedString::from(format!("thesis-issue-{k}")))
                    .items_start()
                    .gap(SPACE_3)
                    .pl(SPACE_6)
                    .pr(SPACE_2)
                    .py(SPACE_2)
                    .rounded(RADIUS_SM)
                    .text_size(FONT_SMALL)
                    .when(panel.current == Some(k), |d| d.bg(tok.selected))
                    .when(issue.para.is_some(), |d| {
                        d.cursor_pointer().hover(|s| s.bg(tok.hover)).on_click(
                            move |_, window, cx| {
                                let _ = v.update(cx, |this, cx| this.thesis_jump(k, window, cx));
                            },
                        )
                    })
                    .child(
                        div()
                            .flex_none()
                            .mt(px(5.))
                            .size(px(7.))
                            .rounded_full()
                            .bg(dot),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .text_color(tok.fg)
                            .child(issue_text(lang, issue)),
                    );
                if let Some(f) = issue.fix {
                    let v = view.clone();
                    row = row.child(
                        button(
                            SharedString::from(format!("thesis-fix-{k}")),
                            t("Fix").to_owned(),
                            false,
                        )
                        .on_click(move |_, window, cx| {
                            cx.stop_propagation();
                            let _ = v.update(cx, |this, cx| this.thesis_fix(vec![f], window, cx));
                        }),
                    );
                }
                list = list.child(row);
            }
        }
        let total = panel.issues.len();
        let close = {
            let v = view.clone();
            div()
                .id("thesis-close")
                .flex_none()
                .size(CONTROL_SM)
                .flex()
                .items_center()
                .justify_center()
                .rounded(RADIUS_SM)
                .cursor_pointer()
                .hover(|s| s.bg(tok.hover))
                .child(
                    Icon::new(Lucide::X)
                        .with_size(ICON_MD)
                        .text_color(tok.fg_muted),
                )
                .on_click(move |_, _, cx| {
                    let _ = v.update(cx, |this, cx| {
                        this.thesis_panel = None;
                        cx.notify();
                    });
                })
        };
        let actions = {
            let (a, b, c, d) = (view.clone(), view.clone(), view.clone(), view.clone());
            h_flex()
                .gap(SPACE_2)
                .flex_wrap()
                .child(
                    button("thesis-apply".into(), t("Apply Format").to_owned(), true).on_click(
                        move |_, window, cx| {
                            let _ =
                                a.update(cx, |this, cx| this.apply_thesis_format_doc(window, cx));
                        },
                    ),
                )
                .child(
                    button("thesis-profile".into(), t("Format…").to_owned(), false).on_click(
                        move |_, window, cx| {
                            let _ =
                                b.update(cx, |this, cx| this.open_thesis_profile_doc(window, cx));
                        },
                    ),
                )
                .child(
                    button("thesis-recheck".into(), t("Check Again").to_owned(), stale).on_click(
                        move |_, _, cx| {
                            let _ = c.update(cx, |this, cx| this.recheck_thesis(cx));
                        },
                    ),
                )
                .child(
                    button(
                        "thesis-defense".into(),
                        t("Defense Slides…").to_owned(),
                        false,
                    )
                    .on_click(move |_, window, cx| {
                        let _ = d.update(cx, |this, cx| this.open_defense_slides_doc(window, cx));
                    }),
                )
        };
        Some(
            v_flex()
                .id("thesis-panel")
                .flex_none()
                .w(REM * 24.)
                .h_full()
                .bg(tok.chrome)
                .border_l_1()
                .border_color(tok.border)
                .text_size(FONT_SMALL)
                .child(
                    v_flex()
                        .gap(SPACE_3)
                        .p(SPACE_4)
                        .border_b_1()
                        .border_color(tok.border)
                        .child(
                            h_flex()
                                .gap(SPACE_2)
                                .child(
                                    div()
                                        .flex_1()
                                        .font_weight(FontWeight::SEMIBOLD)
                                        .text_size(FONT_EMPHASIS)
                                        .text_color(tok.fg)
                                        .child(t("Thesis Format Check")),
                                )
                                .child(close),
                        )
                        .child(
                            div()
                                .text_color(tok.fg_muted)
                                .child(tf("{} · {} findings", &[&panel.profile.name, &total])),
                        )
                        .when(stale, |d| {
                            d.child(
                                div()
                                    .text_color(tok.warning)
                                    .child(t("The document changed since this check")),
                            )
                        })
                        .child(actions),
                )
                .child(list),
        )
    }

    /// The profile editor, the summary or the title page form.
    pub(crate) fn render_thesis_dialog(
        &self,
        cx: &mut Context<Self>,
    ) -> Option<impl IntoElement + use<>> {
        let dialog = self.thesis_dialog.as_ref()?;
        let tok = tokens(cx);
        let lang = i18n::lang();
        let view = cx.entity().downgrade();
        let close = {
            let v = view.clone();
            move |_: &MouseDownEvent, window: &mut Window, cx: &mut App| {
                let _ = v.update(cx, |this, cx| {
                    this.thesis_dialog = None;
                    this.focus(window, cx);
                    cx.notify();
                });
            }
        };
        let panel = |id: &'static str, w: Pixels| {
            v_flex()
                .id(id)
                .key_context(crate::POPOVER_CONTEXT)
                .on_action(|_: &crate::PopoverKey, _, _| {})
                .occlude()
                .w(w)
                .max_h(REM * 46.)
                .overflow_y_scroll()
                .gap(SPACE_4)
                .p(SPACE_6)
                .bg(tok.elevated)
                .border_1()
                .border_color(tok.border)
                .rounded(RADIUS_LG)
                .shadow(tok.shadow(Elevation::Popover))
                .text_size(FONT_SMALL)
                .text_color(tok.fg)
        };
        let title = |s: &str| {
            div()
                .font_weight(FontWeight::SEMIBOLD)
                .text_size(FONT_EMPHASIS)
                .text_color(tok.fg)
                .child(s.to_owned())
        };
        let section = |s: &str| {
            div()
                .pt(SPACE_2)
                .font_weight(FontWeight::SEMIBOLD)
                .text_color(tok.fg_muted)
                .child(s.to_owned())
        };
        let button = |id: SharedString, label: String, primary: bool| {
            div()
                .id(id)
                .flex_none()
                .h(CONTROL_SM)
                .px(SPACE_4)
                .flex()
                .items_center()
                .rounded(RADIUS_MD)
                .cursor_pointer()
                .when(primary, |d| d.bg(tok.accent).text_color(tok.accent_fg))
                .when(!primary, |d| {
                    d.border_1()
                        .border_color(tok.border)
                        .text_color(tok.fg)
                        .hover(|s| s.bg(tok.hover))
                })
                .child(label)
        };
        let chip = |id: SharedString, label: String, on: bool| {
            div()
                .id(id)
                .flex_none()
                .h(CONTROL_SM)
                .px(SPACE_3)
                .flex()
                .items_center()
                .rounded(RADIUS_MD)
                .cursor_pointer()
                .border_1()
                .when(on, |d| {
                    d.bg(tok.selected)
                        .border_color(tok.accent)
                        .text_color(tok.fg)
                })
                .when(!on, |d| {
                    d.border_color(tok.border)
                        .text_color(tok.fg_muted)
                        .hover(|s| s.bg(tok.hover))
                })
                .child(label)
        };
        let field = |label: String, input: &Entity<InputState>, width: Pixels| {
            h_flex()
                .gap(SPACE_3)
                .child(
                    div()
                        .w(REM * 11.)
                        .flex_none()
                        .text_color(tok.fg_muted)
                        .child(label),
                )
                .child(div().w(width).child(Input::new(input).small()))
        };
        let center = {
            let b = self.viewport.get();
            point(b.origin.x + b.size.width / 2., b.origin.y + SPACE_7)
        };
        let body = match dialog {
            Dialog::Summary { lines } => {
                let ok = {
                    let v = view.clone();
                    button("thesis-summary-ok".into(), t("OK").to_owned(), true).on_click(
                        move |_, window, cx| {
                            let _ = v.update(cx, |this, cx| {
                                this.thesis_dialog = None;
                                this.focus(window, cx);
                                cx.notify();
                            });
                        },
                    )
                };
                let mut b =
                    panel("thesis-summary", REM * 30.).child(title(t("Thesis Format Applied")));
                for l in lines {
                    b = b.child(
                        h_flex()
                            .gap(SPACE_3)
                            .items_start()
                            .child(
                                Icon::new(Lucide::Check)
                                    .with_size(ICON_MD)
                                    .text_color(tok.success),
                            )
                            .child(div().flex_1().min_w_0().child(l.clone())),
                    );
                }
                b.child(h_flex().child(div().flex_1()).child(ok))
            }
            Dialog::Details { inputs, logo } => {
                let mut b = panel("thesis-details", REM * 32.)
                    .child(title(t("Title Page Details")))
                    .child(div().text_color(tok.fg_muted).child(t(
                        "These fill the title page, the approval page and the statement of originality",
                    )));
                for (k, input) in inputs.iter().enumerate() {
                    b = b.child(field(t_in(lang, DETAILS[k]).to_owned(), input, REM * 20.));
                }
                let pick = {
                    let v = view.clone();
                    button("thesis-logo".into(), t("Logo…").to_owned(), false).on_click(
                        move |_, window, cx| {
                            let _ = v.update(cx, |this, cx| this.pick_logo(window, cx));
                        },
                    )
                };
                let ok = {
                    let v = view.clone();
                    button("thesis-details-ok".into(), t("Fill In").to_owned(), true).on_click(
                        move |_, window, cx| {
                            let _ = v.update(cx, |this, cx| this.fill_details(window, cx));
                        },
                    )
                };
                let later = {
                    let v = view.clone();
                    button("thesis-details-later".into(), t("Later").to_owned(), false).on_click(
                        move |_, window, cx| {
                            let _ = v.update(cx, |this, cx| {
                                this.thesis_dialog = None;
                                this.focus(window, cx);
                                cx.notify();
                            });
                        },
                    )
                };
                b.child(
                    h_flex()
                        .gap(SPACE_3)
                        .child(
                            div()
                                .w(REM * 11.)
                                .flex_none()
                                .text_color(tok.fg_muted)
                                .child(t("Logo")),
                        )
                        .child(pick)
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_color(tok.fg_muted)
                                .child(
                                    logo.as_ref()
                                        .and_then(|p| p.file_name())
                                        .map(|n| n.to_string_lossy().into_owned())
                                        .unwrap_or_else(|| {
                                            t("None (the placeholder stays)").to_owned()
                                        }),
                                ),
                        ),
                )
                .child(
                    h_flex()
                        .gap(SPACE_2)
                        .child(div().flex_1())
                        .child(later)
                        .child(ok),
                )
            }
            Dialog::Defense {
                lang: chosen_lang,
                look: chosen_look,
                slides: chosen_slides,
            } => {
                let set = |f: Box<DefenseSetter>| {
                    let v = view.clone();
                    move |_: &ClickEvent, _: &mut Window, cx: &mut App| {
                        let _ = v.update(cx, |this, cx| {
                            if let Some(Dialog::Defense { lang, look, slides }) =
                                &mut this.thesis_dialog
                            {
                                f(lang, look, slides);
                            }
                            cx.notify();
                        });
                    }
                };
                let row = |label: String, chips: Div| {
                    h_flex()
                        .gap(SPACE_3)
                        .child(
                            div()
                                .w(REM * 9.)
                                .flex_none()
                                .text_color(tok.fg_muted)
                                .child(label),
                        )
                        .child(chips)
                };
                let mut langs = h_flex().gap(SPACE_2).flex_wrap();
                for (code, name) in [("id", t("Indonesian")), ("en", t("English"))] {
                    langs = langs.child(
                        chip(
                            SharedString::from(format!("defense-lang-{code}")),
                            name.to_owned(),
                            *chosen_lang == code,
                        )
                        .on_click(set(Box::new(
                            move |l: &mut &'static str, _: &mut &'static str, _: &mut usize| {
                                *l = code
                            },
                        ))),
                    );
                }
                let mut looks = h_flex().gap(SPACE_2).flex_wrap();
                for (code, name) in LOOKS {
                    looks = looks.child(
                        chip(
                            SharedString::from(format!("defense-look-{code}")),
                            name.to_owned(),
                            *chosen_look == code,
                        )
                        .on_click(set(Box::new(
                            move |_: &mut &'static str, k: &mut &'static str, _: &mut usize| {
                                *k = code
                            },
                        ))),
                    );
                }
                let mut lengths = h_flex().gap(SPACE_2).flex_wrap();
                for (minutes, n) in LENGTHS {
                    lengths = lengths.child(
                        chip(
                            SharedString::from(format!("defense-len-{n}")),
                            tf("About {} minutes ({} slides)", &[&minutes, &n]),
                            *chosen_slides == n,
                        )
                        .on_click(set(Box::new(
                            move |_: &mut &'static str, _: &mut &'static str, s: &mut usize| *s = n,
                        ))),
                    );
                }
                let make = {
                    let v = view.clone();
                    button("defense-make".into(), t("Make Slides").to_owned(), true).on_click(
                        move |_, window, cx| {
                            let _ = v.update(cx, |this, cx| this.make_defense_slides(window, cx));
                        },
                    )
                };
                let cancel = {
                    let v = view.clone();
                    button("defense-cancel".into(), t("Cancel").to_owned(), false).on_click(
                        move |_, window, cx| {
                            let _ = v.update(cx, |this, cx| {
                                this.thesis_dialog = None;
                                this.focus(window, cx);
                                cx.notify();
                            });
                        },
                    )
                };
                panel("thesis-defense-dialog", REM * 34.)
                    .child(title(t("Make Defense Slides")))
                    .child(div().text_color(tok.fg_muted).child(t(
                        "A first draft of the sidang deck from this thesis: cover, background, research questions, method, results and conclusion, with the thesis's own text in the speaker notes",
                    )))
                    .child(row(t("Slides' language").to_owned(), langs))
                    .child(row(t("Look").to_owned(), looks))
                    .child(row(t("Length").to_owned(), lengths))
                    .child(
                        h_flex()
                            .gap(SPACE_2)
                            .child(div().flex_1())
                            .child(cancel)
                            .child(make),
                    )
            }
            Dialog::Profile {
                profile,
                inputs,
                saved,
            } => {
                let mut choices: Vec<Profile> = Profile::builtin();
                choices.extend(saved.iter().cloned());
                let mut chips = h_flex().gap(SPACE_2).flex_wrap();
                for (k, p) in choices.into_iter().enumerate() {
                    let on = p.id == profile.id;
                    let v = view.clone();
                    chips = chips.child(
                        chip(
                            SharedString::from(format!("thesis-p-{k}")),
                            p.name.clone(),
                            on,
                        )
                        .on_click(move |_, window, cx| {
                            let p = p.clone();
                            let _ =
                                v.update(cx, |this, cx| this.open_profile_editor(p, window, cx));
                        }),
                    );
                }
                let choose = |id: &str, options: Vec<Choice>| {
                    let mut row = h_flex().gap(SPACE_2).flex_wrap();
                    for (k, (label, on, set)) in options.into_iter().enumerate() {
                        let v = view.clone();
                        let set = std::rc::Rc::new(set);
                        row = row.child(
                            chip(SharedString::from(format!("{id}-{k}")), label, on).on_click(
                                move |_, _, cx| {
                                    let set = set.clone();
                                    let _ = v.update(cx, |this, cx| {
                                        this.profile_choice(|p| (set.as_ref())(p), cx)
                                    });
                                },
                            ),
                        );
                    }
                    row
                };
                let labelled = |label: String, el: Div| {
                    h_flex()
                        .gap(SPACE_3)
                        .items_start()
                        .child(
                            div()
                                .w(REM * 11.)
                                .flex_none()
                                .pt(SPACE_2)
                                .text_color(tok.fg_muted)
                                .child(label),
                        )
                        .child(el.flex_1())
                };
                let spacing = choose(
                    "thesis-ls",
                    [1.0f32, 1.5, 2.0]
                        .into_iter()
                        .map(|ls| {
                            (
                                num(ls),
                                (profile.text.line_spacing - ls).abs() < 0.01,
                                Box::new(move |p: &mut Profile| p.text.line_spacing = ls)
                                    as Box<dyn Fn(&mut Profile)>,
                            )
                        })
                        .collect(),
                );
                let numerals = choose(
                    "thesis-num",
                    [(Numerals::Roman, "BAB IV"), (Numerals::Arabic, "BAB 4")]
                        .into_iter()
                        .map(|(n, l)| {
                            (
                                l.replace("BAB", &profile.headings.chapter_word),
                                profile.headings.chapter_numerals == n,
                                Box::new(move |p: &mut Profile| p.headings.chapter_numerals = n)
                                    as Box<dyn Fn(&mut Profile)>,
                            )
                        })
                        .collect(),
                );
                let front = choose(
                    "thesis-front",
                    [
                        (PageNumbers::LowerRoman, "i, ii, iii"),
                        (PageNumbers::UpperRoman, "I, II, III"),
                        (PageNumbers::Arabic, "1, 2, 3"),
                    ]
                    .into_iter()
                    .map(|(n, l)| {
                        (
                            l.to_owned(),
                            profile.page_numbers.front == n,
                            Box::new(move |p: &mut Profile| p.page_numbers.front = n)
                                as Box<dyn Fn(&mut Profile)>,
                        )
                    })
                    .collect(),
                );
                let places = |id: &str, now: NumberAt, set: fn(&mut Profile, NumberAt)| {
                    choose(
                        id,
                        [
                            NumberAt::TopRight,
                            NumberAt::TopCenter,
                            NumberAt::BottomCenter,
                            NumberAt::BottomRight,
                        ]
                        .into_iter()
                        .map(|at| {
                            let label = PLACES
                                .iter()
                                .find(|p| p.0 == at)
                                .map_or("", |p| t_in(lang, p.1))
                                .to_owned();
                            (
                                label,
                                now == at,
                                Box::new(move |p: &mut Profile| set(p, at))
                                    as Box<dyn Fn(&mut Profile)>,
                            )
                        })
                        .collect(),
                    )
                };
                let first_at = places(
                    "thesis-first",
                    profile.page_numbers.chapter_first_at,
                    |p, a| p.page_numbers.chapter_first_at = a,
                );
                let body_at = places("thesis-body", profile.page_numbers.body_at, |p, a| {
                    p.page_numbers.body_at = a
                });
                let toggles = choose(
                    "thesis-tg",
                    vec![
                        (
                            t("Chapters on a new page").to_owned(),
                            profile.headings.chapter_new_page,
                            Box::new(|p: &mut Profile| {
                                p.headings.chapter_new_page = !p.headings.chapter_new_page
                            }) as Box<dyn Fn(&mut Profile)>,
                        ),
                        (
                            t("Justified").to_owned(),
                            profile.text.justify,
                            Box::new(|p: &mut Profile| p.text.justify = !p.text.justify)
                                as Box<dyn Fn(&mut Profile)>,
                        ),
                    ],
                );
                let captions = choose(
                    "thesis-cap",
                    vec![
                        (
                            t("Numbered per chapter (4.1)").to_owned(),
                            profile.captions.per_chapter,
                            Box::new(|p: &mut Profile| {
                                p.captions.per_chapter = !p.captions.per_chapter
                            }) as Box<dyn Fn(&mut Profile)>,
                        ),
                        (
                            t("Table captions above").to_owned(),
                            profile.captions.table_at == CaptionAt::Above,
                            Box::new(|p: &mut Profile| {
                                p.captions.table_at = match p.captions.table_at {
                                    CaptionAt::Above => CaptionAt::Below,
                                    CaptionAt::Below => CaptionAt::Above,
                                }
                            }) as Box<dyn Fn(&mut Profile)>,
                        ),
                    ],
                );
                let styles = choose(
                    "thesis-bib",
                    [
                        ("apa", "APA 7"),
                        ("ieee", "IEEE"),
                        ("harvard-cite-them-right", "Harvard"),
                        ("chicago-author-date", "Chicago"),
                    ]
                    .into_iter()
                    .map(|(id, l)| {
                        (
                            l.to_owned(),
                            profile.bibliography.style == id,
                            Box::new(move |p: &mut Profile| p.bibliography.style = id.to_owned())
                                as Box<dyn Fn(&mut Profile)>,
                        )
                    })
                    .collect(),
                );
                let bib_lines = choose(
                    "thesis-bib-ls",
                    [1.0f32, 1.5, 2.0]
                        .into_iter()
                        .map(|ls| {
                            (
                                num(ls),
                                (profile.bibliography.line_spacing - ls).abs() < 0.01,
                                Box::new(move |p: &mut Profile| p.bibliography.line_spacing = ls)
                                    as Box<dyn Fn(&mut Profile)>,
                            )
                        })
                        .collect(),
                );
                let bib_gap = choose(
                    "thesis-bib-gap",
                    vec![
                        (
                            t("A blank line").to_owned(),
                            profile.bibliography.space_after_pt > 0.5,
                            Box::new(|p: &mut Profile| {
                                p.bibliography.space_after_pt = p.text.size_pt
                            }) as Box<dyn Fn(&mut Profile)>,
                        ),
                        (
                            t("None").to_owned(),
                            profile.bibliography.space_after_pt <= 0.5,
                            Box::new(|p: &mut Profile| p.bibliography.space_after_pt = 0.0)
                                as Box<dyn Fn(&mut Profile)>,
                        ),
                    ],
                );
                let appendix = choose(
                    "thesis-app",
                    [AppendixNumbers::Arabic, AppendixNumbers::Letter]
                        .into_iter()
                        .map(|n| {
                            (
                                format!(
                                    "{} {}, {}",
                                    profile.parts.appendix,
                                    n.label(1),
                                    n.label(2)
                                ),
                                profile.parts.appendix_numbers == n,
                                Box::new(move |p: &mut Profile| p.parts.appendix_numbers = n)
                                    as Box<dyn Fn(&mut Profile)>,
                            )
                        })
                        .collect(),
                );
                let margins = h_flex().gap(SPACE_2).children((1..=4).map(|k| {
                    let label = [t("Top"), t("Left"), t("Bottom"), t("Right")][k - 1];
                    v_flex()
                        .gap(SPACE_1)
                        .child(
                            div()
                                .text_size(FONT_CAPTION)
                                .text_color(tok.fg_muted)
                                .child(label),
                        )
                        .child(div().w(REM * 4.5).child(Input::new(&inputs[k]).small()))
                }));
                let (a, b, c, d, e) = (
                    view.clone(),
                    view.clone(),
                    view.clone(),
                    view.clone(),
                    view.clone(),
                );
                let buttons = h_flex()
                    .gap(SPACE_2)
                    .flex_wrap()
                    .child(
                        button("thesis-import".into(), t("Import…").to_owned(), false).on_click(
                            move |_, window, cx| {
                                let _ = a.update(cx, |this, cx| this.import_profile(window, cx));
                            },
                        ),
                    )
                    .child(
                        button("thesis-export".into(), t("Export…").to_owned(), false).on_click(
                            move |_, window, cx| {
                                let _ = b.update(cx, |this, cx| this.export_profile(window, cx));
                            },
                        ),
                    )
                    .child(
                        button(
                            "thesis-save".into(),
                            t("Save to My Formats").to_owned(),
                            false,
                        )
                        .on_click(move |_, _, cx| {
                            let _ = c.update(cx, |this, cx| this.save_profile_mine(cx));
                        }),
                    )
                    .child(div().flex_1())
                    .child(
                        button(
                            "thesis-use".into(),
                            t("Use for This Document").to_owned(),
                            false,
                        )
                        .on_click(move |_, window, cx| {
                            let _ = d.update(cx, |this, cx| this.use_profile(false, window, cx));
                        }),
                    )
                    .child(
                        button(
                            "thesis-use-apply".into(),
                            t("Apply Format").to_owned(),
                            true,
                        )
                        .on_click(move |_, window, cx| {
                            let _ = e.update(cx, |this, cx| this.use_profile(true, window, cx));
                        }),
                    );
                panel("thesis-profile", REM * 40.)
                    .child(title(t("Thesis Format")))
                    .child(div().text_color(tok.fg_muted).child(t(
                        "Your campus's writing guide (pedoman): the checker and Apply Format follow it. It is saved in the document, so whoever opens it checks against the same rules.",
                    )))
                    .child(chips)
                    .child(field(t("Name").to_owned(), &inputs[0], REM * 20.))
                    .child(section(t("Page")))
                    .child(labelled(t("Margins (cm)").to_owned(), margins))
                    .child(section(t("Text")))
                    .child(field(t("Font").to_owned(), &inputs[5], REM * 14.))
                    .child(field(t("Size (pt)").to_owned(), &inputs[6], REM * 5.))
                    .child(labelled(t("Line spacing").to_owned(), spacing))
                    .child(field(t("First-line indent (cm)").to_owned(), &inputs[7], REM * 5.))
                    .child(labelled(String::new(), toggles))
                    .child(section(t("Headings")))
                    .child(field(t("Chapter word").to_owned(), &inputs[8], REM * 8.))
                    .child(labelled(t("Chapter numbers").to_owned(), numerals))
                    .child(labelled(t("Appendices").to_owned(), appendix))
                    .child(section(t("Page numbers")))
                    .child(labelled(t("Front matter").to_owned(), front))
                    .child(labelled(t("Chapter's first page").to_owned(), first_at))
                    .child(labelled(t("Other pages").to_owned(), body_at))
                    .child(section(t("Captions")))
                    .child(field(t("Table label").to_owned(), &inputs[9], REM * 8.))
                    .child(field(t("Figure label").to_owned(), &inputs[10], REM * 8.))
                    .child(labelled(String::new(), captions))
                    .child(section(t("Bibliography")))
                    .child(field(t("Title").to_owned(), &inputs[11], REM * 14.))
                    .child(labelled(t("Citation style").to_owned(), styles))
                    .child(labelled(t("Line spacing in an entry").to_owned(), bib_lines))
                    .child(labelled(t("Between entries").to_owned(), bib_gap))
                    .child(buttons)
            }
        };
        Some(kantor_ui::overlay::popover(
            anchored()
                .position(center)
                .anchor(Anchor::TopCenter)
                .snap_to_window_with_margin(SPACE_4)
                .child(body.on_mouse_down_out(close)),
        ))
    }
}

/// A file-name-safe id from a profile's name.
fn slug(name: &str) -> String {
    let s: String = name
        .to_lowercase()
        .chars()
        .map(|c| if c.is_alphanumeric() { c } else { '-' })
        .collect();
    let s = s
        .split('-')
        .filter(|x| !x.is_empty())
        .collect::<Vec<_>>()
        .join("-");
    if s.is_empty() { "custom".into() } else { s }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Every engine code has its wording here, the same English.
    #[std::prelude::v1::test]
    fn messages_match_the_engine() {
        for (code, cat, _, english) in check::CODES {
            let m = MESSAGES.iter().find(|m| m.0 == *code);
            assert_eq!(m.map(|m| m.1), Some(*english), "{code}");
            assert!(
                CATEGORIES
                    .iter()
                    .any(|c| c.0 == cat.key() && c.1 == cat.title()),
                "{cat:?}"
            );
        }
        assert_eq!(MESSAGES.len(), check::CODES.len());
        for (at, words) in PLACES {
            assert_eq!(at.words(), *words);
        }
    }

    #[std::prelude::v1::test]
    fn finding_text_in_indonesian() {
        let i = Issue {
            code: "line_spacing",
            category: Category::Text,
            severity: Severity::Warning,
            para: Some(3),
            args: vec!["1.08".into(), "2".into()],
            message: String::new(),
            fix: None,
        };
        assert_eq!(issue_text(Lang::En, &i), "Line spacing 1.08 instead of 2");
        assert!(
            issue_text(Lang::Id, &i).contains("1,08"),
            "{}",
            issue_text(Lang::Id, &i)
        );
        let i = Issue {
            code: "numbers_body",
            args: vec!["top right".into()],
            ..i
        };
        assert_ne!(issue_text(Lang::Id, &i), issue_text(Lang::En, &i));
        assert_eq!(
            slug("Universitas Brawijaya (FEB)"),
            "universitas-brawijaya-feb"
        );
    }
}
