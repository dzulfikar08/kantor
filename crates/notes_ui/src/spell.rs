//! Spell checking in notes: the red wavy underlines and right-click
//! suggestions Docs and Slides have, from the same checker, dictionaries,
//! language setting and menu ([`kantor_spell`], [`kantor_ui::spelling`]).
//!
//! Only lines on screen are checked. What a line's prose is comes from
//! [`notes_engine::spell::check_text`] (code, links, wiki-link targets,
//! tags, front matter and markup left out); results are cached by that
//! text and the dictionary, so scrolling back or editing another line
//! costs nothing. Lines not in the cache are checked together on a
//! background thread (which also loads a dictionary the first time) and
//! their underlines appear when it's done.

use std::collections::{HashMap, HashSet};
use std::hash::{Hash as _, Hasher as _};
use std::ops::Range;
use std::rc::Rc;
use std::sync::Arc;

use gpui_kit::component::menu::{PopupMenu, PopupMenuItem};
use gpui_kit::*;
use kantor_spell::{Lang, SpellItem, SpellMenu, Speller};
use notes_engine::{Merge, Selection};

use crate::NotesView;
use crate::layout::Mode;

/// Misspelled byte ranges of one line's check text.
type Flags = Arc<[Range<usize>]>;

/// Results kept at most (cleared past this).
const CACHE_MAX: usize = 8192;

#[derive(Default)]
pub(crate) struct SpellState {
    cache: HashMap<u64, Flags>,
    in_flight: HashSet<u64>,
    lang: Option<Lang>,
    /// The caret is where the user is typing: the word it's in isn't
    /// flagged until it moves on (as in Docs).
    pub typing: bool,
    /// The flagged word under the last right-click: where its line starts
    /// and the menu (its range is in the line).
    pub menu: Option<(usize, SpellMenu)>,
}

fn key(text: &str, lang: Lang) -> u64 {
    let mut h = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut h);
    lang.hash(&mut h);
    h.finish()
}

impl NotesView {
    /// Misspelled words on `lines` (buffer ranges, by line). Lines not
    /// checked yet are checked in the background.
    pub(crate) fn misspelled(
        &mut self,
        lines: Range<usize>,
        cx: &mut Context<Self>,
    ) -> HashMap<usize, Vec<Range<usize>>> {
        let mut out = HashMap::new();
        if self.mode == Mode::Reading || self.broken || !kantor_ui::spelling::enabled(cx) {
            return out;
        }
        let lang = kantor_ui::spelling::default_lang(cx);
        let st = &mut self.spell;
        if st.lang != Some(lang) {
            st.cache.clear();
            st.lang = Some(lang);
        }
        let buf = self.editor.buffer();
        let parsed = self.editor.parsed();
        let sel = self.editor.selection();
        let caret = (st.typing && sel.is_empty()).then_some(sel.head);
        let sp = Speller::global();
        let mut jobs: Vec<(u64, String)> = Vec::new();
        for l in lines {
            let Some(text) = notes_engine::spell::check_text(buf, parsed, l) else {
                continue;
            };
            let k = key(&text, lang);
            match st.cache.get(&k) {
                Some(flags) => {
                    let start = buf.line_start(l);
                    let words: Vec<Range<usize>> = flags
                        .iter()
                        .map(|r| start + r.start..start + r.end)
                        .filter(|r| !caret.is_some_and(|c| r.start <= c && c <= r.end))
                        .filter(|r| !sp.is_accepted(buf.slice(r.clone())))
                        .collect();
                    if !words.is_empty() {
                        out.insert(l, words);
                    }
                }
                None => {
                    if st.in_flight.insert(k) {
                        jobs.push((k, text));
                    }
                }
            }
        }
        if !jobs.is_empty() {
            let task = cx.background_spawn(async move {
                let sp = Speller::global();
                jobs.into_iter()
                    .map(|(k, text)| {
                        let spans = [(0..text.len(), Some(lang))];
                        let flags: Flags = sp.misspelled_in(&text, &spans).into();
                        (k, flags)
                    })
                    .collect::<Vec<_>>()
            });
            cx.spawn(async move |this, cx| {
                let done = task.await;
                let _ = this.update(cx, |this, cx| {
                    let st = &mut this.spell;
                    if st.cache.len() + done.len() > CACHE_MAX {
                        st.cache.clear();
                    }
                    for (k, flags) in done {
                        st.in_flight.remove(&k);
                        if st.lang == Some(lang) {
                            st.cache.insert(k, flags);
                        }
                    }
                    cx.notify();
                });
            })
            .detach();
        }
        out
    }

    /// Right mouse button down: put the caret there (unless it's inside
    /// the selection) and remember a flagged word under it.
    pub(crate) fn on_right_down(
        &mut self,
        ev: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        window.focus(&self.focus, cx);
        self.spell.menu = None;
        self.completion = None;
        if self.mode == Mode::Reading {
            return;
        }
        let at = self
            .laid
            .hit(self.doc_point(ev.position), self.editor.buffer());
        let sel = self.editor.selection().range();
        if sel.is_empty() || at < sel.start || at > sel.end {
            self.editor.set_selection(Selection::caret(at));
        }
        self.spell.typing = false;
        if kantor_ui::spelling::enabled(cx) {
            let lang = kantor_ui::spelling::default_lang(cx);
            let buf = self.editor.buffer();
            let line = buf.line_of(at);
            if let Some(text) = notes_engine::spell::check_text(buf, self.editor.parsed(), line) {
                let flags: Option<Vec<Range<usize>>> = match self.spell.cache.get(&key(&text, lang))
                {
                    Some(f) => Some(f.to_vec()),
                    None => Speller::global().misspelled(lang, &text),
                };
                let start = buf.line_start(line);
                if let Some(flags) = flags {
                    self.spell.menu =
                        SpellMenu::at(&text, at - start, &flags, lang).map(|m| (start, m));
                }
            }
        }
        cx.notify();
    }

    fn apply_spell_item(
        &mut self,
        line_start: usize,
        menu: &SpellMenu,
        item: &SpellItem,
        cx: &mut Context<Self>,
    ) {
        match item {
            SpellItem::Replace(with) => {
                let r = line_start + menu.range.start..line_start + menu.range.end;
                if !self.editable() || self.editor.text().get(r.clone()) != Some(menu.word.as_str())
                {
                    return;
                }
                self.editor.edit(vec![(r, with.clone())], None, Merge::No);
                self.edited(cx);
                self.spell.typing = false;
            }
            other => {
                kantor_ui::spelling::accept_word(other, &menu.word, cx);
                cx.notify();
            }
        }
    }
}

/// The editor's right-click menu: spelling items for a flagged word, then
/// Cut, Copy and Paste.
pub(crate) fn context_menu(
    mut menu: PopupMenu,
    view: &WeakEntity<NotesView>,
    _: &mut Window,
    cx: &mut Context<PopupMenu>,
) -> PopupMenu {
    let Some(v) = view.upgrade() else {
        return menu;
    };
    if let Some((start, m)) = v.read(cx).spell.menu.clone() {
        let weak = view.clone();
        let m2 = m.clone();
        menu = kantor_ui::spelling::menu_items(
            menu,
            &m,
            Rc::new(move |item, _, cx| {
                let _ = weak.update(cx, |v, cx| v.apply_spell_item(start, &m2, item, cx));
            }),
        );
    }
    type Run = fn(&mut NotesView, &mut Window, &mut Context<NotesView>);
    // The actions only label the items with their shortcuts: the click
    // handler runs instead of dispatching them.
    let items: [(&str, Box<dyn Action>, Run); 3] = [
        (
            kantor_ui::i18n::t("Cut"),
            Box::new(crate::Cut),
            NotesView::cut_doc,
        ),
        (
            kantor_ui::i18n::t("Copy"),
            Box::new(crate::Copy),
            NotesView::copy_doc,
        ),
        (
            kantor_ui::i18n::t("Paste"),
            Box::new(crate::Paste),
            NotesView::paste_doc,
        ),
    ];
    for (label, action, run) in items {
        let v = view.clone();
        menu = menu.item(PopupMenuItem::new(label).action(action).on_click(
            move |_, window, cx| {
                let _ = v.update(cx, |v, cx| run(v, window, cx));
            },
        ));
    }
    menu
}
