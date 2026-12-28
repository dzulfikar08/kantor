//! WordPerfect's font names, which are often a printer's ("CG Times
//! (Scalable)", "Courier 10cpi", "Times Roman 12pt Bold"), as the names of
//! fonts people have.

/// The font's usual name, and whether the name says bold and italic.
pub fn clean(raw: &str) -> (String, bool, bool) {
    // Printer details in brackets: (Scalable), (TT), (Port), (WP).
    let mut name = String::new();
    let mut depth = 0u32;
    for ch in raw.chars() {
        match ch {
            '(' | '[' => depth += 1,
            ')' | ']' => depth = depth.saturating_sub(1),
            c if depth == 0 && !c.is_control() => name.push(c),
            _ => {}
        }
    }
    let (mut bold, mut italic) = (false, false);
    let mut words: Vec<&str> = Vec::new();
    for w in name.split([' ', ',']) {
        let l = w.trim_end_matches("-WP").to_ascii_lowercase();
        let number = |unit: &str| {
            l.strip_suffix(unit)
                .is_some_and(|n| n.is_empty() || n.parse::<f32>().is_ok())
        };
        if l.is_empty() || number("cpi") || number("pt") {
            continue;
        }
        match l.as_str() {
            "bold" => bold = true,
            "italic" | "oblique" => italic = true,
            "regular" | "normal" | "standard" | "standaard" | "roman" if !words.is_empty() => {}
            _ => words.push(w.trim_end_matches("-WP")),
        }
    }
    let name = words.join(" ").trim_end_matches('-').trim().to_owned();
    let l = name.to_ascii_lowercase();
    let has = |parts: &[&str]| parts.iter().any(|p| l.contains(p));
    let known = if l.is_empty() || l.starts_with("wp ") || l == "roman" {
        "Times New Roman"
    } else if has(&[
        "courier",
        "letter gothic",
        "line printer",
        "lineprinter",
        "prestige",
    ]) || matches!(l.as_str(), "pica" | "elite")
    {
        "Courier New"
    } else if has(&["cg times", "tms rmn", "dutch 801", "dutch"])
        || matches!(l.as_str(), "times" | "times new")
    {
        "Times New Roman"
    } else if has(&["helvetica", "helve", "univers", "swiss", "triumvirate"]) {
        if has(&["narrow", "condensed", "cond"]) {
            "Arial Narrow"
        } else {
            "Arial"
        }
    } else if has(&["century schoolbook", "new century", "schoolbook"]) {
        "Century Schoolbook"
    } else if has(&["palatino", "zapf calligraphic", "palmsprings"]) {
        "Palatino Linotype"
    } else if has(&["bookman"]) {
        "Bookman Old Style"
    } else {
        return (name, bold, italic);
    };
    (known.to_owned(), bold, italic)
}

#[cfg(test)]
mod tests {
    use super::clean;

    #[std::prelude::v1::test]
    fn printer_names() {
        let c = |s: &str| clean(s);
        let plain = |n: &str| (n.to_owned(), false, false);
        assert_eq!(c("CG Times (Scalable)"), plain("Times New Roman"));
        assert_eq!(c("Courier 10cpi"), plain("Courier New"));
        assert_eq!(c("Times New Roman Regular"), plain("Times New Roman"));
        assert_eq!(
            c("Times Roman 12pt Bold"),
            ("Times New Roman".into(), true, false)
        );
        assert_eq!(
            c("Univers Bold Italic (Scalable)"),
            ("Arial".into(), true, true)
        );
        assert_eq!(c("Univers Condensed"), plain("Arial Narrow"));
        assert_eq!(c("Garamond"), plain("Garamond"));
        assert_eq!(c("Arial Black"), plain("Arial Black"));
        assert_eq!(c(""), plain("Times New Roman"));
    }
}
