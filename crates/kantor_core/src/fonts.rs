//! Free, metric-compatible stand-ins for common Office fonts (plan §5).
//! Kantor never bundles proprietary fonts; when a document asks for one that
//! isn't installed, its substitute keeps line breaks and column fits close.

/// Carlito (regular, bold, italic, bold italic; SIL OFL 1.1), which has
/// Calibri's metrics. Bundled because Calibri is Office's usual font and
/// macOS and Windows have no stand-in for it: without one, lines are lower
/// and break elsewhere than in Word. An installed Carlito is used instead
/// where there is one.
pub static CARLITO: [&[u8]; 4] = [
    include_bytes!("../fonts/Carlito-Regular.ttf"),
    include_bytes!("../fonts/Carlito-Bold.ttf"),
    include_bytes!("../fonts/Carlito-Italic.ttf"),
    include_bytes!("../fonts/Carlito-BoldItalic.ttf"),
];

/// The metric-compatible free substitute for `font`, if it has one
/// (case-insensitive): Calibri → Carlito, Arial → Liberation Sans, ...
pub fn metric_substitute(font: &str) -> Option<&'static str> {
    Some(match font.to_ascii_lowercase().as_str() {
        "calibri" | "calibri light" => "Carlito",
        "cambria" | "cambria math" => "Caladea",
        "arial" | "helvetica" => "Liberation Sans",
        "times new roman" | "times" => "Liberation Serif",
        "courier new" | "courier" => "Liberation Mono",
        _ => return None,
    })
}

/// Fonts of a similar look and width to `font` (Office and Publisher
/// fonts that are often missing elsewhere), best first: an installed one is
/// closer to the document than a general fallback.
pub fn look_alikes(font: &str) -> &'static [&'static str] {
    let f = font.to_ascii_lowercase();
    let has = |names: &[&str]| names.iter().any(|n| f.starts_with(n));
    let narrow = f.contains("cond") || f.contains("narrow");
    if has(&["rockwell"]) && narrow {
        &[
            "Roboto Slab",
            "Arial Narrow",
            "Avenir Next Condensed",
            "Liberation Sans Narrow",
        ]
    } else if narrow {
        &[
            "Arial Narrow",
            "Avenir Next Condensed",
            "Liberation Sans Narrow",
        ]
    } else if has(&["franklin gothic heavy", "impact", "haettenschweiler"]) {
        &["Impact", "Anton", "Arial Black"]
    } else if has(&[
        "franklin gothic",
        "corbel",
        "candara",
        "segoe ui",
        "trebuchet",
    ]) {
        &["Libre Franklin", "Open Sans", "Arial"]
    } else if has(&["gill sans"]) {
        &["Gill Sans", "Gillius ADF", "Lato"]
    } else if has(&["century gothic", "tw cen", "eras", "berlin sans"]) {
        &["Futura", "URW Gothic", "Questrial", "Avenir Next"]
    } else if has(&["rockwell"]) {
        &["Rockwell", "Roboto Slab", "American Typewriter"]
    } else if has(&[
        "garamond",
        "perpetua",
        "goudy",
        "centaur",
        "footlight",
        "high tower",
    ]) {
        &["EB Garamond", "Baskerville", "Palatino", "Times New Roman"]
    } else if has(&["baskerville", "californian", "calisto", "bell mt"]) {
        &["Baskerville", "Libre Baskerville", "Times New Roman"]
    } else if has(&["bodoni", "elephant", "modern no"]) {
        &["Bodoni 72", "Bodoni Moda", "Didot"]
    } else if has(&["book antiqua", "palatino"]) {
        &["Palatino", "TeX Gyre Pagella", "Times New Roman"]
    } else if has(&[
        "bookman",
        "century",
        "georgia",
        "constantia",
        "lucida bright",
        "sylfaen",
    ]) {
        &["Georgia", "Gelasio", "Times New Roman"]
    } else if has(&["copperplate", "engravers"]) {
        &["Copperplate", "Cinzel"]
    } else if has(&["comic", "kristen", "maiandra", "tempus"]) {
        &["Comic Sans MS", "Comic Neue", "Chalkboard"]
    } else if has(&[
        "monotype corsiva",
        "lucida calligraphy",
        "lucida handwriting",
    ]) {
        &["Apple Chancery", "Z003"]
    } else if has(&[
        "edwardian",
        "kunstler",
        "vivaldi",
        "french script",
        "palace script",
    ]) {
        &["Snell Roundhand", "Z003"]
    } else if has(&["papyrus"]) {
        &["Papyrus"]
    } else if has(&["bradley", "freestyle", "mistral", "ink free", "segoe print"]) {
        &["Bradley Hand", "Marker Felt"]
    } else {
        &[]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn substitutes() {
        assert_eq!(metric_substitute("Calibri"), Some("Carlito"));
        assert_eq!(metric_substitute("ARIAL"), Some("Liberation Sans"));
        assert_eq!(metric_substitute("Inter"), None);
    }
}
