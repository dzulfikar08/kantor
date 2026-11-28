//! `#tags` and YAML front matter, read the way Obsidian reads them.
//!
//! A tag is `#` and then letters, digits, `_`, `-` or `/` (`#nested/tag`),
//! not all digits (`#123` is not a tag), starting a word: at the start of
//! the text, after white space or after markup. The parser
//! ([`crate::parse`]) only looks for them in visible text outside code,
//! links and HTML, so `# Heading`, `` `#x` `` and `[[Note#Part]]` aren't
//! tags.
//!
//! Front matter tags come from `tags:` (or `tag:`), as a list on the
//! following lines (`- a`), an inline list (`[a, b]`) or a plain value
//! (`a, b` or `a b`); `aliases:` (or `alias:`) gives other names a note is
//! linked by. Only these keys are read: Kantor has no YAML parser, and the
//! front matter is never written back.

use std::ops::Range;

/// A character that can be in a tag after the `#`.
pub fn is_tag_char(c: char) -> bool {
    c.is_alphanumeric() || matches!(c, '_' | '-' | '/') || is_emoji(c)
}

/// Emoji are allowed in Obsidian tags.
fn is_emoji(c: char) -> bool {
    matches!(c as u32, 0x1F300..=0x1FAFF | 0x2600..=0x27BF)
}

/// Where the tag whose `#` is at byte `hash` of `text` ends (`limit` at
/// most), or `None` if no tag starts there. The text before `hash` isn't
/// looked at: the caller checks the tag starts a word.
pub fn tag_end(text: &str, hash: usize, limit: usize) -> Option<usize> {
    if text.as_bytes().get(hash) != Some(&b'#') {
        return None;
    }
    let limit = limit.min(text.len());
    let body_start = hash + 1;
    let mut end = body_start;
    for (i, c) in text.get(body_start..limit)?.char_indices() {
        if !is_tag_char(c) {
            break;
        }
        end = body_start + i + c.len_utf8();
    }
    // `#a/` ends before its slash; `#/x` isn't a tag.
    while end > body_start && text.as_bytes()[end - 1] == b'/' {
        end -= 1;
    }
    let body = &text[body_start..end];
    if body.is_empty() || body.starts_with('/') || body.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(end)
}

/// The tags in plain `text` (no Markdown): `(range of "#tag", name)`.
/// A tag starts the text or follows white space.
pub fn scan_plain(text: &str) -> Vec<(Range<usize>, String)> {
    let mut out = Vec::new();
    for (i, _) in text.match_indices('#') {
        let starts_word = text[..i]
            .chars()
            .next_back()
            .is_none_or(char::is_whitespace);
        if !starts_word {
            continue;
        }
        if let Some(end) = tag_end(text, i, text.len()) {
            out.push((i..end, text[i + 1..end].to_owned()));
        }
    }
    out
}

/// The `#tag` being typed: `line_before` is the line up to the caret.
/// Returns where the query starts (after `#`) and the query, when the
/// caret ends a `#` and at least one tag character that start a word (line
/// start, white space or `*_~([`), and the query isn't all digits. A
/// heading's `# ` and `#123` don't count; the caller rules out code.
pub fn tag_query(line_before: &str) -> Option<(usize, &str)> {
    let start = line_before
        .char_indices()
        .rev()
        .find(|&(_, c)| !is_tag_char(c))
        .map_or(0, |(i, c)| i + c.len_utf8());
    let hash = start.checked_sub(1)?;
    if line_before.as_bytes()[hash] != b'#' {
        return None;
    }
    let q = &line_before[start..];
    if q.is_empty() || q.starts_with('/') || q.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let before = line_before[..hash].chars().next_back();
    let starts_word =
        before.is_none_or(|c| c.is_whitespace() || matches!(c, '*' | '_' | '~' | '(' | '['));
    // Inside inline code (an odd number of backticks before it).
    let in_code = line_before[..hash].matches('`').count() % 2 == 1;
    (starts_word && !in_code).then_some((start, q))
}

/// How tags compare: lower case, no `#`.
pub fn tag_key(tag: &str) -> String {
    tag.trim().trim_start_matches('#').to_lowercase()
}

/// Whether a note tagged `tag` matches a search for `want` (both keys):
/// the tag itself or one nested under it (`a` matches `a/b`).
pub fn tag_matches(tag: &str, want: &str) -> bool {
    tag == want
        || tag
            .strip_prefix(want)
            .is_some_and(|rest| rest.starts_with('/'))
}

/// What Kantor reads from a note's front matter.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct FrontMatter {
    /// The block, both `---` lines included.
    pub range: Range<usize>,
    /// `tags:` values: the name (no `#`) and where it is in the text.
    pub tags: Vec<(String, Range<usize>)>,
    /// `aliases:` values.
    pub aliases: Vec<String>,
}

/// The note's front matter: a `---` first line (after an optional
/// byte-order mark) closed by `---` or `...`.
pub fn front_matter(text: &str) -> Option<FrontMatter> {
    let mut lines = line_ranges(text);
    let first = lines.next()?;
    if text[first.clone()].trim_end() != "---" {
        return None;
    }
    let mut body: Vec<Range<usize>> = Vec::new();
    let mut end = None;
    for r in lines {
        let s = text[r.clone()].trim_end();
        if s == "---" || s == "..." {
            end = Some(r.end);
            break;
        }
        body.push(r);
    }
    let end = end?;
    let mut fm = FrontMatter {
        range: 0..end,
        ..FrontMatter::default()
    };
    let mut i = 0;
    while i < body.len() {
        let r = body[i].clone();
        i += 1;
        let line = &text[r.clone()];
        if line.starts_with([' ', '\t', '-', '#']) {
            continue;
        }
        let Some((key, _)) = line.split_once(':') else {
            continue;
        };
        let which = match key.trim().to_ascii_lowercase().as_str() {
            "tags" | "tag" => Key::Tags,
            "aliases" | "alias" => Key::Aliases,
            _ => continue,
        };
        let value_start = r.start + key.len() + 1;
        let mut values: Vec<Range<usize>> = Vec::new();
        let value = trim_range(text, value_start..r.end);
        if !value.is_empty() {
            let v = &text[value.clone()];
            if v.starts_with('[') && v.ends_with(']') {
                values.extend(split_values(text, value.start + 1..value.end - 1, |c| {
                    c == ','
                }));
            } else if which == Key::Tags {
                values.extend(split_values(text, value, |c| c == ',' || c == ' '));
            } else {
                values.push(value);
            }
        } else {
            // A block list on the lines below.
            while i < body.len() {
                let item = &text[body[i].clone()];
                let t = item.trim_start();
                if let Some(rest) = t.strip_prefix('-') {
                    let at = body[i].end - rest.len();
                    values.push(trim_range(text, at..body[i].end));
                    i += 1;
                } else if t.trim().is_empty() {
                    i += 1;
                } else {
                    break;
                }
            }
        }
        for v in values {
            let v = unquote(text, v);
            if v.is_empty() {
                continue;
            }
            match which {
                Key::Tags => {
                    let v = if text[v.clone()].starts_with('#') {
                        v.start + 1..v.end
                    } else {
                        v
                    };
                    let name = &text[v.clone()];
                    if !name.is_empty()
                        && name.chars().all(is_tag_char)
                        && !name.chars().all(|c| c.is_ascii_digit())
                    {
                        fm.tags.push((name.to_owned(), v));
                    }
                }
                Key::Aliases => fm.aliases.push(text[v].to_owned()),
            }
        }
    }
    Some(fm)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Key {
    Tags,
    Aliases,
}

/// Byte ranges of the lines of `text` (without line breaks).
fn line_ranges(text: &str) -> impl Iterator<Item = Range<usize>> + '_ {
    let mut at = 0;
    text.split('\n').map(move |l| {
        let r = at..at + l.trim_end_matches('\r').len();
        at += l.len() + 1;
        r
    })
}

fn trim_range(text: &str, r: Range<usize>) -> Range<usize> {
    let s = &text[r.clone()];
    let lead = s.len() - s.trim_start().len();
    let trail = s.len() - s.trim_end().len();
    if lead == s.len() {
        return r.start..r.start;
    }
    r.start + lead..r.end - trail
}

fn split_values(
    text: &str,
    r: Range<usize>,
    sep: impl Fn(char) -> bool,
) -> impl Iterator<Item = Range<usize>> + '_ {
    let mut out = Vec::new();
    let mut start = r.start;
    let mut quote: Option<char> = None;
    for (i, c) in text[r.clone()].char_indices() {
        let at = r.start + i;
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => {}
            None if c == '"' || c == '\'' => quote = Some(c),
            None if sep(c) => {
                out.push(trim_range(text, start..at));
                start = at + c.len_utf8();
            }
            None => {}
        }
    }
    out.push(trim_range(text, start..r.end));
    out.into_iter().filter(|r| !r.is_empty())
}

/// `r` without surrounding quotes.
fn unquote(text: &str, r: Range<usize>) -> Range<usize> {
    let s = &text[r.clone()];
    for q in ['"', '\''] {
        if s.len() >= 2 && s.starts_with(q) && s.ends_with(q) {
            return trim_range(text, r.start + 1..r.end - 1);
        }
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    fn names(text: &str) -> Vec<String> {
        scan_plain(text).into_iter().map(|(_, n)| n).collect()
    }

    #[test]
    fn plain_tags() {
        assert_eq!(names("a #one and #two/three."), ["one", "two/three"]);
        assert_eq!(names("#start, x#no, #123, #1a, #a/"), ["start", "1a", "a"]);
        assert_eq!(names("#-dash #_u #/x"), ["-dash", "_u"]);
        assert_eq!(names("#émoji #日本 #🎉"), ["émoji", "日本", "🎉"]);
        assert!(names("# heading ##").is_empty());
    }

    #[test]
    fn tag_queries() {
        assert_eq!(tag_query("text #pl"), Some((6, "pl")));
        assert_eq!(tag_query("#plant/li"), Some((1, "plant/li")));
        assert_eq!(tag_query("**#a"), Some((3, "a")));
        assert_eq!(tag_query("text #"), None);
        assert_eq!(tag_query("# "), None);
        assert_eq!(tag_query("## Head"), None);
        assert_eq!(tag_query("issue #12"), None);
        assert_eq!(tag_query("a#b"), None);
        assert_eq!(tag_query("`#co"), None);
        assert_eq!(tag_query("`x` #ok"), Some((5, "ok")));
        assert_eq!(tag_query("#a b"), None);
    }

    #[test]
    fn keys_and_nesting() {
        assert_eq!(tag_key("#Project/Alpha"), "project/alpha");
        assert!(tag_matches("project/alpha", "project"));
        assert!(tag_matches("project", "project"));
        assert!(!tag_matches("projects", "project"));
    }

    #[test]
    fn front_matter_lists() {
        let t = "---\ntitle: x\ntags:\n  - one\n  - \"two/three\"\naliases: [First, 'Second name']\n---\nbody #x\n";
        let fm = front_matter(t).unwrap();
        let tags: Vec<&str> = fm.tags.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(tags, ["one", "two/three"]);
        assert_eq!(&t[fm.tags[1].1.clone()], "two/three");
        assert_eq!(fm.aliases, ["First", "Second name"]);
        assert_eq!(
            &t[fm.range.clone()],
            "---\ntitle: x\ntags:\n  - one\n  - \"two/three\"\naliases: [First, 'Second name']\n---"
        );
    }

    #[test]
    fn front_matter_inline_values() {
        let fm = front_matter("---\r\ntags: [a, \"#b\"]\r\nalias: Other\r\n---\r\n").unwrap();
        let tags: Vec<&str> = fm.tags.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(tags, ["a", "b"]);
        assert_eq!(fm.aliases, ["Other"]);
        let fm = front_matter("---\ntags: one, two three #four 123\n...\n").unwrap();
        let tags: Vec<&str> = fm.tags.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(tags, ["one", "two", "three", "four"]);
    }

    #[test]
    fn not_front_matter() {
        assert!(front_matter("text\n---\ntags: a\n---\n").is_none());
        assert!(front_matter("---\ntags: a\n").is_none());
        let fm = front_matter("---\ntitle: no tags\n---\n").unwrap();
        assert!(fm.tags.is_empty() && fm.aliases.is_empty());
    }
}
