//! Fonts for Chinese, Japanese and Korean text.
//!
//! parley takes a character from the first font of the family list that has
//! it, then from the *one* family fontique names as the system's fallback
//! for the script. On Windows that family is DirectWrite's answer for a
//! single sample character (今), whatever the text is: often a Japanese
//! font, which has no 销 or 报, and those were drawn as boxes although
//! Microsoft YaHei was installed.
//!
//! [`EastAsianFonts::pick`] looks at the text instead and gives each East
//! Asian stretch a family list that covers it:
//!
//! 1. the document's East Asian font, then the text's own font;
//! 2. the first installed font that has *every* character they lack, the
//!    text's language first (from the document, else from its kana, hangul
//!    or bopomofo), so a word isn't put together from two fonts;
//! 3. where no font has all of them, one after another until each
//!    character has a font, in the end from any font installed.
//!
//! The list goes into the layout, so measuring, the screen and PDFs all
//! get the same fonts. Other text is left alone.

use std::collections::{BTreeSet, HashMap, HashSet};
use std::ops::Range;
use std::sync::Arc;

use parley::FontContext;
use parley::fontique::{
    FallbackKey, FamilyId, GenericFamily, Language, QueryFamily, QueryFont, QueryStatus, Script,
};
use skrifa::MetadataProvider as _;

/// What the document says about the East Asian characters of some text.
#[derive(Clone, Debug, Default, PartialEq, Eq, Hash)]
pub struct EastAsian {
    /// The font it names for them (`w:eastAsia`, `a:ea`).
    pub font: Option<String>,
    /// Their language (`zh-CN`, `ja-JP`...); others are ignored.
    pub lang: Option<String>,
}

/// A range of text in one family list; later ones win where they overlap.
pub struct FontPart<'a> {
    pub range: Range<usize>,
    /// CSS-style family list.
    pub family: &'a str,
    pub hint: &'a EastAsian,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Lang {
    Hans,
    Hant,
    Ja,
    Ko,
}

impl Lang {
    fn of_tag(tag: &str) -> Option<Self> {
        let tag = tag.to_ascii_lowercase();
        let mut parts = tag.split(['-', '_']);
        match parts.next()? {
            "zh" if parts.any(|p| matches!(p, "hant" | "tw" | "hk" | "mo")) => Some(Self::Hant),
            "zh" => Some(Self::Hans),
            "yue" => Some(Self::Hant),
            "ja" => Some(Self::Ja),
            "ko" => Some(Self::Ko),
            _ => None,
        }
    }

    /// The language a well-known font is made for, installed or not.
    fn of_font(name: &str) -> Option<Self> {
        let is = |n: &&str| n.eq_ignore_ascii_case(name);
        Self::ALL
            .into_iter()
            .find(|l| l.families().iter().any(is) || l.other_names().iter().any(is))
    }

    const ALL: [Self; 4] = [Self::Hans, Self::Hant, Self::Ja, Self::Ko];

    fn tag(self) -> &'static str {
        match self {
            Self::Hans => "zh-CN",
            Self::Hant => "zh-TW",
            Self::Ja => "ja",
            Self::Ko => "ko",
        }
    }

    /// Fonts for this language on Windows, macOS and Linux, best first.
    fn families(self) -> &'static [&'static str] {
        match self {
            Self::Hans => &[
                "Microsoft YaHei",
                "PingFang SC",
                "Noto Sans CJK SC",
                "Noto Sans SC",
                "Source Han Sans SC",
                "Source Han Sans CN",
                "Hiragino Sans GB",
                "Heiti SC",
                "WenQuanYi Micro Hei",
                "WenQuanYi Zen Hei",
                "DengXian",
                "SimHei",
                "Noto Serif CJK SC",
                "Noto Serif SC",
                "SimSun",
                "NSimSun",
            ],
            Self::Hant => &[
                "Microsoft JhengHei",
                "PingFang TC",
                "PingFang HK",
                "Heiti TC",
                "Noto Sans CJK TC",
                "Noto Sans TC",
                "Noto Sans CJK HK",
                "Noto Sans HK",
                "Source Han Sans TC",
                "Source Han Sans TW",
                "Noto Serif CJK TC",
                "Noto Serif TC",
                "PMingLiU",
                "MingLiU",
            ],
            Self::Ja => &[
                "Yu Gothic",
                "Meiryo",
                "Hiragino Sans",
                "Hiragino Kaku Gothic ProN",
                "Noto Sans CJK JP",
                "Noto Sans JP",
                "Source Han Sans JP",
                "IPAexGothic",
                "MS PGothic",
                "MS Gothic",
                "Noto Serif CJK JP",
                "Noto Serif JP",
                "Yu Mincho",
                "MS Mincho",
            ],
            Self::Ko => &[
                "Malgun Gothic",
                "Apple SD Gothic Neo",
                "Noto Sans CJK KR",
                "Noto Sans KR",
                "Source Han Sans KR",
                "NanumGothic",
                "Noto Serif CJK KR",
                "Noto Serif KR",
                "Gulim",
                "Batang",
            ],
        }
    }

    /// Names that only tell the language of a document's font: its own
    /// language's spelling, and fonts not worth falling back to.
    fn other_names(self) -> &'static [&'static str] {
        match self {
            Self::Hans => &[
                "微软雅黑",
                "宋体",
                "新宋体",
                "黑体",
                "等线",
                "楷体",
                "仿宋",
                "KaiTi",
                "FangSong",
                "STSong",
                "STHeiti",
                "Songti SC",
            ],
            Self::Hant => &[
                "微軟正黑體",
                "新細明體",
                "細明體",
                "標楷體",
                "DFKai-SB",
                "Songti TC",
            ],
            Self::Ja => &[
                "游ゴシック",
                "游明朝",
                "メイリオ",
                "ＭＳ ゴシック",
                "ＭＳ Ｐゴシック",
                "ＭＳ 明朝",
                "ＭＳ Ｐ明朝",
                "MS PMincho",
                "Yu Gothic UI",
                "Hiragino Mincho ProN",
            ],
            Self::Ko => &[
                "맑은 고딕",
                "바탕",
                "굴림",
                "돋움",
                "궁서",
                "Dotum",
                "Gungsuh",
                "AppleMyungjo",
            ],
        }
    }
}

/// Characters written in East Asian fonts: Han, kana, hangul, bopomofo and
/// their punctuation and width forms. Quotes, dashes and the like that
/// Latin fonts have too aren't.
pub fn is_east_asian(c: char) -> bool {
    matches!(c as u32,
        0x1100..=0x11FF      // hangul jamo
        | 0x2E80..=0x2FDF    // radicals
        | 0x2FF0..=0x31EF    // punctuation, kana, bopomofo, hangul, strokes
        | 0x31F0..=0x4DBF    // kana, enclosed and square forms, extension A
        | 0x4E00..=0x9FFF
        | 0xA960..=0xA97F
        | 0xAC00..=0xD7FF
        | 0xF900..=0xFAFF
        | 0xFE30..=0xFE4F    // vertical forms
        | 0xFF00..=0xFFEF    // full and half width
        | 0x1AFF0..=0x1B16F  // more kana
        | 0x20000..=0x3FFFD)
}

/// A variation selector: part of the character before it.
fn is_selector(c: char) -> bool {
    matches!(c as u32, 0xFE00..=0xFE0F | 0xE0100..=0xE01EF)
}

/// The language only these characters' script is written in.
fn script_lang(c: char) -> Option<Lang> {
    match c as u32 {
        0x3041..=0x309F
        | 0x30A1..=0x30FA
        | 0x30FD..=0x30FF
        | 0x31F0..=0x31FF
        | 0xFF66..=0xFF9F
        | 0x1AFF0..=0x1B16F => Some(Lang::Ja),
        0x1100..=0x11FF | 0x3131..=0x318E | 0xA960..=0xA97F | 0xAC00..=0xD7FF => Some(Lang::Ko),
        0x3105..=0x312F | 0x31A0..=0x31BF => Some(Lang::Hant),
        _ => None,
    }
}

/// A family list taken apart.
struct Families {
    /// The names up to the first installed family (the text's own font, or
    /// what stands in for it), and the rest.
    lead: String,
    tail: String,
    lead_ids: Vec<FamilyId>,
    tail_ids: Vec<FamilyId>,
    /// The language of the first name.
    lang: Option<Lang>,
}

/// Neighbouring East Asian characters in one [`FontPart`].
struct Piece {
    range: Range<usize>,
    part: usize,
    chars: BTreeSet<char>,
    /// The language its script gives away.
    script: Option<Lang>,
}

/// Picks fonts for East Asian text. Keeps what it learns about the
/// installed fonts, so keep it next to the [`FontContext`] it is used with.
pub struct EastAsianFonts {
    /// Whether the system's fallback goes before the well-known fonts.
    system_first: bool,
    lists: HashMap<String, Arc<Families>>,
    /// Families by language preferred and script, best first.
    preferred: HashMap<(Option<Lang>, Option<Lang>), Arc<[FamilyId]>>,
    faces: HashMap<FamilyId, Vec<QueryFont>>,
    /// Every installed family with East Asian characters, by name (built
    /// when a character is in none of the usual fonts).
    installed: Option<Arc<[FamilyId]>>,
}

impl Default for EastAsianFonts {
    fn default() -> Self {
        Self {
            // CoreText goes by the user's own languages.
            system_first: cfg!(target_os = "macos"),
            lists: HashMap::new(),
            preferred: HashMap::new(),
            faces: HashMap::new(),
            installed: None,
        }
    }
}

impl EastAsianFonts {
    /// The family lists for the East Asian ranges of `text` whose own list
    /// doesn't do. `parts` give the families the text is in.
    pub fn pick(
        &mut self,
        fonts: &mut FontContext,
        text: &str,
        parts: &[FontPart<'_>],
    ) -> Vec<(Range<usize>, String)> {
        let pieces = pieces(text, parts);
        if pieces.is_empty() {
            return Vec::new();
        }
        // The text around them tells the language of pieces only in Han.
        let around = pieces.iter().find_map(|p| p.script);

        // Pieces alike get one font if one has all their characters.
        let mut groups: Vec<(Option<Lang>, Vec<&Piece>)> = Vec::new();
        for p in &pieces {
            let part = &parts[p.part];
            let alike = groups.iter_mut().find(|(_, g)| {
                let first = &parts[g[0].part];
                g[0].script == p.script && first.family == part.family && first.hint == part.hint
            });
            match alike {
                Some((_, g)) => g.push(p),
                None => {
                    let hint = part.hint;
                    let own = self.families(fonts, part.family);
                    let lang = hint
                        .lang
                        .as_deref()
                        .and_then(Lang::of_tag)
                        .or_else(|| hint.font.as_deref().and_then(Lang::of_font))
                        .or(own.lang)
                        .or(p.script)
                        .or(around);
                    groups.push((lang, vec![p]));
                }
            }
        }

        let mut out = Vec::new();
        for (lang, group) in groups {
            let part = &parts[group[0].part];
            let own = self.families(fonts, part.family);
            let named = part
                .hint
                .font
                .as_deref()
                .and_then(|f| fonts.collection.family_id(f))
                .filter(|id| !own.lead_ids.contains(id));
            // Characters neither the East Asian font nor the text's has.
            let lacking = |me: &mut Self, fonts: &mut FontContext, chars: &BTreeSet<char>| {
                let ids: Vec<FamilyId> = named.iter().chain(&own.lead_ids).copied().collect();
                me.uncovered(fonts, &ids, chars)
            };
            let all: BTreeSet<char> = group.iter().flat_map(|p| &p.chars).copied().collect();
            let named = named.filter(|&id| self.uncovered(fonts, &[id], &all).len() < all.len());
            let missing = lacking(self, fonts, &all);
            if missing.is_empty() && named.is_none() {
                continue; // its own font has everything
            }
            let usual = self.usual(fonts, lang, group[0].script, &own);
            let one = usual
                .iter()
                .copied()
                .find(|&id| self.uncovered(fonts, &[id], &missing).is_empty());
            for p in group {
                let picked = match one {
                    Some(id) if !missing.is_empty() => vec![id],
                    _ => {
                        let missing = lacking(self, fonts, &p.chars);
                        self.cover(fonts, &usual, missing)
                    }
                };
                let mut list = String::new();
                let mut add = |s: &str| {
                    if !s.is_empty() {
                        if !list.is_empty() {
                            list.push_str(", ");
                        }
                        list.push_str(s);
                    }
                };
                if let Some(id) = named {
                    add(&quoted(fonts, id));
                }
                add(&own.lead);
                for id in picked {
                    add(&quoted(fonts, id));
                }
                add(&own.tail);
                out.push((p.range.clone(), list));
            }
        }
        out
    }

    /// Families that together have `missing`: one if any of `usual` does,
    /// else as many as it takes, then any installed font.
    fn cover(
        &mut self,
        fonts: &mut FontContext,
        usual: &[FamilyId],
        mut missing: BTreeSet<char>,
    ) -> Vec<FamilyId> {
        let mut out = Vec::new();
        if missing.is_empty() {
            return out;
        }
        if let Some(&id) = usual
            .iter()
            .find(|&&id| self.uncovered(fonts, &[id], &missing).is_empty())
        {
            return vec![id];
        }
        let mut take = |me: &mut Self, fonts: &mut FontContext, ids: &[FamilyId]| {
            for &id in ids {
                if missing.is_empty() {
                    return true;
                }
                let left = me.uncovered(fonts, &[id], &missing);
                if left.len() < missing.len() {
                    missing = left;
                    out.push(id);
                }
            }
            missing.is_empty()
        };
        if !take(self, fonts, usual) {
            let installed = self.installed(fonts);
            take(self, fonts, &installed);
        }
        out
    }

    /// The fonts to try for text in `lang` and `script`, best first.
    fn usual(
        &mut self,
        fonts: &mut FontContext,
        lang: Option<Lang>,
        script: Option<Lang>,
        own: &Families,
    ) -> Vec<FamilyId> {
        // Not for traditional Chinese: fontique can't use macOS's PingFang
        // and answers with the simplified Heiti SC.
        let system_first = self.system_first && lang != Some(Lang::Hant);
        let (mut out, system): (Vec<FamilyId>, Vec<FamilyId>) = {
            let known = self.preferred(fonts, lang, script);
            let system = system_fallbacks(fonts, lang, script);
            if system_first {
                (system, known.to_vec())
            } else {
                // The list's own fonts go before the system's, as parley
                // would have it.
                let mut v = known.to_vec();
                v.extend(&own.tail_ids);
                (v, system)
            }
        };
        out.extend(system);
        out.extend(&own.tail_ids);
        let mut seen = HashSet::new();
        out.retain(|id| seen.insert(*id));
        out
    }

    /// The installed ones of the well-known fonts: `lang`'s, the script's
    /// language's, then the others'.
    fn preferred(
        &mut self,
        fonts: &mut FontContext,
        lang: Option<Lang>,
        script: Option<Lang>,
    ) -> Arc<[FamilyId]> {
        self.preferred
            .entry((lang, script))
            .or_insert_with(|| {
                let mut out = Vec::new();
                for l in lang.into_iter().chain(script).chain(Lang::ALL) {
                    for name in l.families() {
                        if let Some(id) = fonts.collection.family_id(name)
                            && !out.contains(&id)
                        {
                            out.push(id);
                        }
                    }
                }
                out.into()
            })
            .clone()
    }

    /// `chars` that none of `ids` has a glyph for.
    fn uncovered(
        &mut self,
        fonts: &mut FontContext,
        ids: &[FamilyId],
        chars: &BTreeSet<char>,
    ) -> BTreeSet<char> {
        let mut left = chars.clone();
        for &id in ids {
            if left.is_empty() {
                break;
            }
            let faces = self.faces.entry(id).or_insert_with(|| faces(fonts, id));
            for face in faces.iter() {
                if let Some(map) = face.charmap() {
                    left.retain(|&c| !map.map(c).is_some_and(|g| g != 0));
                }
            }
        }
        left
    }

    /// Every installed family with East Asian characters.
    fn installed(&mut self, fonts: &mut FontContext) -> Arc<[FamilyId]> {
        if let Some(ids) = &self.installed {
            return ids.clone();
        }
        let ids: HashSet<FamilyId> = fonts.collection.family_ids().collect();
        let mut named: Vec<(String, FamilyId)> = ids
            .into_iter()
            .filter_map(|id| Some((fonts.collection.family_name(id)?.to_owned(), id)))
            // Fonts with a box for every character, and macOS's hidden ones.
            .filter(|(n, _)| {
                !n.starts_with('.')
                    && !n.replace(' ', "").eq_ignore_ascii_case("LastResort")
                    && !n.starts_with("Adobe Blank")
            })
            .collect();
        named.sort();
        let mut out = Vec::new();
        for (_, id) in named {
            let has = |f: &QueryFont| {
                skrifa::FontRef::from_index(f.blob.data(), f.index).is_ok_and(|font| {
                    font.charmap()
                        .mappings()
                        .any(|(c, _)| char::from_u32(c).is_some_and(is_east_asian))
                })
            };
            let found = match self.faces.get(&id) {
                Some(f) => f.iter().any(has),
                None => {
                    let f = faces(fonts, id);
                    let found = f.iter().any(has);
                    if found {
                        self.faces.insert(id, f);
                    }
                    found
                }
            };
            if found {
                out.push(id);
            }
        }
        let out: Arc<[FamilyId]> = out.into();
        self.installed = Some(out.clone());
        out
    }

    /// A family list taken apart, cached.
    fn families(&mut self, fonts: &mut FontContext, list: &str) -> Arc<Families> {
        if let Some(f) = self.lists.get(list) {
            return f.clone();
        }
        let names = names(list);
        let mut out = Families {
            lead: String::new(),
            tail: String::new(),
            lead_ids: Vec::new(),
            tail_ids: Vec::new(),
            lang: names.first().and_then(|n| Lang::of_font(unquoted(n))),
        };
        for name in names {
            let ids: Vec<FamilyId> = match GenericFamily::parse(name) {
                Some(g) => fonts.collection.generic_families(g).collect(),
                None => fonts
                    .collection
                    .family_id(unquoted(name))
                    .into_iter()
                    .collect(),
            };
            let (text, to) = if out.lead_ids.is_empty() {
                (&mut out.lead, &mut out.lead_ids)
            } else {
                (&mut out.tail, &mut out.tail_ids)
            };
            if !text.is_empty() {
                text.push_str(", ");
            }
            text.push_str(name);
            to.extend(ids);
        }
        let out = Arc::new(out);
        self.lists.insert(list.to_owned(), out.clone());
        out
    }
}

/// The regular faces of a family.
fn faces(fonts: &mut FontContext, id: FamilyId) -> Vec<QueryFont> {
    let mut out = Vec::new();
    let mut query = fonts.collection.query(&mut fonts.source_cache);
    query.set_families([QueryFamily::Id(id)]);
    query.matches_with(|f| {
        out.push(f.clone());
        QueryStatus::Continue
    });
    out
}

/// What the system falls back to for the script and for Han in `lang`.
fn system_fallbacks(
    fonts: &mut FontContext,
    lang: Option<Lang>,
    script: Option<Lang>,
) -> Vec<FamilyId> {
    let own: &[&[u8; 4]] = match script {
        Some(Lang::Ja) => &[b"Hira", b"Kana"],
        Some(Lang::Ko) => &[b"Hang"],
        Some(Lang::Hant) => &[b"Bopo"],
        _ => &[],
    };
    let mut out = Vec::new();
    for s in own {
        out.extend(
            fonts
                .collection
                .fallback_families(FallbackKey::new(Script::from_bytes(**s), None)),
        );
    }
    let han = Script::from_bytes(*b"Hani");
    let tag = lang.and_then(|l| Language::parse(l.tag()).ok());
    out.extend(
        fonts
            .collection
            .fallback_families(FallbackKey::new(han, tag.as_ref())),
    );
    out
}

/// The East Asian characters of `text`, neighbours in one part together.
fn pieces(text: &str, parts: &[FontPart<'_>]) -> Vec<Piece> {
    let mut out: Vec<Piece> = Vec::new();
    if text.is_ascii() {
        return out;
    }
    let mut chars = text.char_indices().peekable();
    while let Some((at, c)) = chars.next() {
        let end = at + c.len_utf8();
        if is_selector(c) {
            if let Some(p) = out.last_mut().filter(|p| p.range.end == at) {
                p.range.end = end;
            }
            continue;
        }
        // ㊗️ and the like asked for as emoji.
        let emoji = chars.peek().is_some_and(|&(_, n)| n == '\u{FE0F}');
        if !is_east_asian(c) || emoji {
            continue;
        }
        let Some(part) = parts.iter().rposition(|p| p.range.contains(&at)) else {
            continue;
        };
        let script = script_lang(c);
        match out
            .last_mut()
            .filter(|p| p.range.end == at && p.part == part)
        {
            Some(p) => {
                p.range.end = end;
                p.chars.insert(c);
                p.script = p.script.or(script);
            }
            None => out.push(Piece {
                range: at..end,
                part,
                chars: BTreeSet::from([c]),
                script,
            }),
        }
    }
    out
}

/// The entries of a CSS-style family list, quotes kept.
fn names(list: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let (mut from, mut quote) = (0, None);
    for (i, c) in list.char_indices() {
        match (c, quote) {
            ('"' | '\'', None) => quote = Some(c),
            (c, Some(q)) if c == q => quote = None,
            (',', None) => {
                out.push(list[from..i].trim());
                from = i + 1;
            }
            _ => {}
        }
    }
    out.push(list[from..].trim());
    out.retain(|n| !n.is_empty());
    out
}

fn unquoted(name: &str) -> &str {
    name.trim_matches(['"', '\''])
}

fn quoted(fonts: &mut FontContext, id: FamilyId) -> String {
    let name = fonts.collection.family_name(id).unwrap_or_default();
    format!("\"{}\"", name.replace('"', ""))
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use parley::fontique::{
        Blob, Collection, CollectionOptions, FontInfoOverride, Script, SourceCache,
    };

    use super::*;
    use crate::{Engine, GlyphRun, PageSetup, Paragraph, Span};

    const LATIN: &[u8] = include_bytes!("../../../tests/fonts/KantorVarTest.ttf");
    // scripts/fonts/make_east_asian_fixtures.py: the Japanese one has no
    // 销 or 报, the simplified one no 銷 or 報, only the Korean one hangul.
    const JA: &[u8] = include_bytes!("../../../tests/fonts/KantorHanJa.ttf");
    const HANS: &[u8] = include_bytes!("../../../tests/fonts/KantorHanSc.ttf");
    const HANT: &[u8] = include_bytes!("../../../tests/fonts/KantorHanTc.ttf");
    const KO: &[u8] = include_bytes!("../../../tests/fonts/KantorHanKo.ttf");
    const RARE: &[u8] = include_bytes!("../../../tests/fonts/KantorHanRare.ttf");

    /// What `docs_engine::font_stack` gives for Calibri.
    const STACK: &str = "\"Calibri\", Carlito, Liberation Sans, Noto Sans, \
        Noto Sans CJK SC, Noto Sans Arabic, sans-serif";

    /// Windows's names for the fixtures.
    const WINDOWS: &[(&str, &[u8])] = &[
        ("Calibri", LATIN),
        ("Yu Gothic", JA),
        ("Microsoft YaHei", HANS),
        ("Microsoft JhengHei", HANT),
        ("Malgun Gothic", KO),
    ];

    /// Only these fonts, the system falling back to `fallback` for every
    /// East Asian script.
    fn fonts(list: &[(&str, &[u8])], fallback: &str) -> FontContext {
        let mut collection = Collection::new(CollectionOptions {
            shared: false,
            system_fonts: false,
        });
        for (name, data) in list {
            collection.register_fonts(
                Blob::new(Arc::new(data.to_vec())),
                Some(FontInfoOverride {
                    family_name: Some(name),
                    ..FontInfoOverride::default()
                }),
            );
        }
        let id = collection.family_id(fallback);
        for script in [b"Hani", b"Hira", b"Kana", b"Hang"] {
            collection.set_fallbacks(Script::from_bytes(*script), id.into_iter());
        }
        FontContext {
            collection,
            source_cache: SourceCache::default(),
        }
    }

    fn windows() -> Engine {
        let mut e = Engine::with_fonts(fonts(WINDOWS, "Yu Gothic"));
        e.east_asian.system_first = false;
        e
    }

    /// The font file's own name.
    fn font_name(run: &GlyphRun) -> String {
        let f = skrifa::FontRef::from_index(run.font.data.data(), run.font.index).unwrap();
        f.localized_strings(skrifa::string::StringId::FAMILY_NAME)
            .english_or_first()
            .unwrap()
            .to_string()
    }

    fn lay(engine: &mut Engine, para: &Paragraph) -> Vec<GlyphRun> {
        engine
            .layout_document(std::slice::from_ref(para), PageSetup::a4())
            .glyph_runs(0)
    }

    /// The font each piece of `para` is drawn in; every character must have
    /// a glyph.
    fn drawn(engine: &mut Engine, para: &Paragraph) -> Vec<(String, String)> {
        let mut out: Vec<(String, String)> = Vec::new();
        for run in lay(engine, para) {
            let text = &para.text[run.text_range.clone()];
            assert!(
                run.glyphs.iter().all(|g| g.id != 0),
                "{text:?} has a box in {}",
                font_name(&run)
            );
            if text.trim().is_empty() {
                if let Some((t, _)) = out.last_mut() {
                    t.push_str(text);
                }
                continue;
            }
            let font = font_name(&run);
            match out.last_mut() {
                Some((t, f)) if *f == font => t.push_str(text),
                _ => out.push((text.to_owned(), font)),
            }
        }
        for (t, _) in &mut out {
            *t = t.trim().to_owned();
        }
        out
    }

    fn para(text: &str) -> Paragraph {
        let mut p = Paragraph::new(text);
        p.family = STACK.into();
        p
    }

    fn hinted(text: &str, font: Option<&str>, lang: Option<&str>) -> Paragraph {
        let mut p = para(text);
        p.spans = vec![Span {
            east_asian: EastAsian {
                font: font.map(Into::into),
                lang: lang.map(Into::into),
            },
            ..Span::new(0..text.len())
        }];
        p
    }

    fn pairs<'a>(v: &'a [(String, String)]) -> Vec<(&'a str, &'a str)> {
        v.iter().map(|(a, b)| (&a[..], &b[..])).collect()
    }

    /// parley alone stops at the system's one fallback family: the fault
    /// this module is for. When this fails, parley looks further itself.
    #[test]
    fn parley_alone_stops_at_the_systems_fallback() {
        let mut fonts = fonts(WINDOWS, "Yu Gothic");
        let mut cx = parley::LayoutContext::<crate::Rgba>::new();
        let text = "销售报告";
        let mut b = cx.ranged_builder(&mut fonts, text, 1.0, true);
        b.push_default(parley::StyleProperty::FontFamily(
            parley::FontFamily::Source(STACK.into()),
        ));
        let mut layout = b.build(text);
        layout.break_all_lines(None);
        let ids: Vec<bool> = layout
            .lines()
            .flat_map(|l| l.items().collect::<Vec<_>>())
            .filter_map(|i| match i {
                parley::PositionedLayoutItem::GlyphRun(r) => Some(r),
                _ => None,
            })
            .flat_map(|r| r.glyphs().map(|g| g.id != 0).collect::<Vec<_>>())
            .collect();
        assert_eq!(ids, [false, true, false, true]);
    }

    #[test]
    fn simplified_chinese_is_drawn_in_one_font_that_has_it_all() {
        let mut e = windows();
        assert_eq!(
            pairs(&drawn(&mut e, &para("Judul 中文 销售报告 ok"))),
            [
                ("Judul", "Kantor Var Test"),
                ("中文 销售报告", "Kantor Han Sc"),
                ("ok", "Kantor Var Test"),
            ]
        );
        // Bold text too, and a list marker.
        let mut p = para("报");
        p.spans = vec![Span {
            bold: true,
            ..Span::new(0..p.text.len())
        }];
        p.marker = Some(crate::Marker {
            text: "销、".into(),
            style: Span::new(0..0),
        });
        let runs = lay(&mut e, &p);
        assert_eq!(runs.len(), 2);
        for r in runs {
            assert!(r.glyphs.iter().all(|g| g.id != 0));
            assert_eq!(font_name(&r), "Kantor Han Sc");
        }
    }

    #[test]
    fn four_languages_in_one_line_each_get_their_font() {
        let mut e = windows();
        let p = para("销售报告, 銷售報告, 日本語テスト, 한국어 보고서");
        let got: Vec<(String, String)> = drawn(&mut e, &p)
            .into_iter()
            .filter(|(_, f)| f != "Kantor Var Test")
            .collect();
        assert_eq!(
            pairs(&got),
            [
                ("销售报告", "Kantor Han Sc"),
                ("銷售報告", "Kantor Han Tc"),
                ("日本語テスト", "Kantor Han Ja"),
                ("한국어 보고서", "Kantor Han Ko"),
            ]
        );
        // Written together, with no font that has it all.
        let p = para("销銷テ한");
        assert_eq!(drawn(&mut e, &p).len(), 4);
    }

    #[test]
    fn the_documents_language_and_font_come_first() {
        let mut e = windows();
        let font = |e: &mut Engine, p: &Paragraph| {
            let v = drawn(e, p);
            assert_eq!(v.len(), 1, "{v:?}");
            v[0].1.clone()
        };
        // 中文 is in every font.
        for (lang, want) in [
            (Some("zh-CN"), "Kantor Han Sc"),
            (Some("zh-TW"), "Kantor Han Tc"),
            (Some("zh-Hant-HK"), "Kantor Han Tc"),
            (Some("ja-JP"), "Kantor Han Ja"),
            (Some("ko-KR"), "Kantor Han Ko"),
            (Some("en-US"), "Kantor Han Sc"),
        ] {
            assert_eq!(font(&mut e, &hinted("中文", None, lang)), want, "{lang:?}");
        }
        // A named font wins over the language; one that isn't installed
        // still tells the language.
        let p = hinted("中文", Some("Malgun Gothic"), Some("zh-CN"));
        assert_eq!(font(&mut e, &p), "Kantor Han Ko");
        let p = hinted("中文", Some("ＭＳ 明朝"), None);
        assert_eq!(font(&mut e, &p), "Kantor Han Ja");
        // So does the text's own font.
        let mut p = para("中文");
        p.family = "\"PMingLiU\", Carlito, sans-serif".into();
        assert_eq!(font(&mut e, &p), "Kantor Han Tc");
        // Kana tell the language of the kanji around them.
        let v = drawn(&mut e, &para("第 1 章 テスト"));
        assert!(
            v.iter().all(|(t, f)| t == "1" || f == "Kantor Han Ja"),
            "{v:?}"
        );
        // The wrong language for the text doesn't leave boxes.
        let p = hinted("中文 销售报告", None, Some("ja-JP"));
        assert_eq!(font(&mut e, &p), "Kantor Han Sc");
        // What the named font lacks comes from another, the rest stays.
        let p = hinted("销售", Some("Yu Gothic"), Some("ja-JP"));
        assert_eq!(
            pairs(&drawn(&mut e, &p)),
            [("销", "Kantor Han Sc"), ("售", "Kantor Han Ja")]
        );
    }

    /// macOS, for a user whose first language is Japanese.
    #[test]
    fn the_systems_choice_comes_first_only_where_it_has_the_text() {
        let mut e = windows();
        e.east_asian.system_first = true;
        for (text, want) in [
            ("中文", "Kantor Han Ja"),
            ("中文 销售报告", "Kantor Han Sc"),
        ] {
            assert_eq!(pairs(&drawn(&mut e, &para(text))), [(text, want)]);
        }
    }

    #[test]
    fn a_font_nobody_knows_is_found() {
        let mut e = Engine::with_fonts(fonts(
            &[
                ("Calibri", LATIN),
                ("Aaa", JA),
                ("Bbb", HANS),
                ("Ccc", RARE),
            ],
            "Aaa",
        ));
        let p = para("报 龘\u{20BB7}");
        assert_eq!(
            pairs(&drawn(&mut e, &p)),
            [("报", "Kantor Han Sc"), ("龘\u{20BB7}", "Kantor Han Rare")]
        );
        // In no font at all: a box, as before.
        let runs = lay(&mut e, &para("한"));
        assert_eq!(runs[0].glyphs[0].id, 0);
    }

    #[test]
    fn other_text_is_left_alone() {
        let mut fonts = fonts(WINDOWS, "Yu Gothic");
        let mut picker = EastAsianFonts::default();
        let hint = EastAsian::default();
        let mut pick = |text: &str, family: &str| {
            let part = FontPart {
                range: 0..text.len(),
                family,
                hint: &hint,
            };
            picker.pick(&mut fonts, text, &[part])
        };
        for text in [
            "",
            "Laporan “A” – 5 €…",
            "العربية हिन्दी Ελληνικά",
            "🎉㊗\u{FE0F}",
        ] {
            assert!(pick(text, STACK).is_empty(), "{text}");
        }
        // Nor text whose own font has it.
        assert!(pick("テスト", "\"Yu Gothic\", Carlito").is_empty());
        // Names with a comma, and generic families, survive.
        let got = pick("销", "'A, b', Calibri, sans-serif");
        assert_eq!(
            got,
            [(
                0..3,
                "'A, b', Calibri, \"Microsoft YaHei\", sans-serif".to_owned()
            )]
        );
    }

    /// On this machine's own fonts: a character any installed font has is
    /// drawn. Prints which fonts were used (`--nocapture`); without East
    /// Asian fonts there is nothing to check.
    #[test]
    fn system_fonts_draw_what_any_of_them_has() {
        let mut e = Engine::new();
        let mut look = EastAsianFonts::default();
        let mut fonts = e.fonts.clone();
        let installed = look.installed(&mut fonts);
        println!("{} families with East Asian characters", installed.len());
        for text in [
            "中文 销售报告",
            "銷售報告 體驗",
            "日本語テスト 東京",
            "한국어 보고서",
            "销售 銷售 テスト 한국어",
        ] {
            let all: BTreeSet<char> = text.chars().filter(|c| is_east_asian(*c)).collect();
            let none = look.uncovered(&mut fonts, &installed, &all);
            for run in lay(&mut e, &para(text)) {
                let piece = &text[run.text_range.clone()];
                println!("{piece:?}: {}", font_name(&run));
                for g in &run.glyphs {
                    let c = text[g.cluster.clone()].chars().next().unwrap();
                    assert!(
                        g.id != 0 || !is_east_asian(c) || none.contains(&c),
                        "{c} is a box in {}",
                        font_name(&run)
                    );
                }
            }
            println!("in no installed font: {none:?}");
        }
    }
}
