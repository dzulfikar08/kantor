//! Colours in equations: LaTeX's `\color` and `\textcolor` names and
//! models, and which items are one colour all through (their fraction bars,
//! roots and brackets are drawn in it, as `m:ctrlPr` says in Word).

use crate::ast::{Node, Rgb, Row, rows, rows_mut};

/// xcolor's own names and the dvipsnames people use most.
const NAMES: &[(&str, u32)] = &[
    ("black", 0x000000),
    ("white", 0xFFFFFF),
    ("red", 0xFF0000),
    ("green", 0x00FF00),
    ("blue", 0x0000FF),
    ("cyan", 0x00FFFF),
    ("magenta", 0xFF00FF),
    ("yellow", 0xFFFF00),
    ("gray", 0x808080),
    ("grey", 0x808080),
    ("darkgray", 0x404040),
    ("lightgray", 0xBFBFBF),
    ("brown", 0xBF8040),
    ("lime", 0xBFFF00),
    ("olive", 0x808000),
    ("orange", 0xFF8000),
    ("pink", 0xFFBFBF),
    ("purple", 0xBF0040),
    ("teal", 0x008080),
    ("violet", 0x800080),
    ("Black", 0x221E1F),
    ("Blue", 0x2D2F92),
    ("BlueViolet", 0x473992),
    ("BrickRed", 0xB6321C),
    ("Brown", 0x792500),
    ("BurntOrange", 0xF7921D),
    ("Cerulean", 0x00A2E3),
    ("Cyan", 0x00AEEF),
    ("ForestGreen", 0x009B55),
    ("Fuchsia", 0x8C368C),
    ("Gray", 0x949698),
    ("Green", 0x00A64F),
    ("Magenta", 0xEC008C),
    ("Maroon", 0xAF3235),
    ("MidnightBlue", 0x006795),
    ("NavyBlue", 0x006EB8),
    ("OliveGreen", 0x3C8031),
    ("Orange", 0xF58137),
    ("Plum", 0x92268F),
    ("ProcessBlue", 0x00B0F0),
    ("Purple", 0x99479B),
    ("Red", 0xED1B23),
    ("RoyalBlue", 0x0071BC),
    ("RoyalPurple", 0x613F99),
    ("SkyBlue", 0x46C5DD),
    ("TealBlue", 0x00AEB3),
    ("Turquoise", 0x00B4CE),
    ("Violet", 0x58429B),
    ("Yellow", 0xFFF200),
];

fn rgb(v: u32) -> Rgb {
    [(v >> 16) as u8, (v >> 8) as u8, v as u8]
}

/// `RRGGBB`.
pub(crate) fn hex(s: &str) -> Option<Rgb> {
    if s.len() != 6 || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    u32::from_str_radix(s, 16).ok().map(rgb)
}

pub(crate) fn to_hex(c: Rgb) -> String {
    format!("{:02X}{:02X}{:02X}", c[0], c[1], c[2])
}

/// The colour `\color[model]{spec}` names: a name, a mix (`red!50`,
/// `red!50!blue`), or numbers in the `HTML`, `RGB`, `rgb` and `gray`
/// models. A `#RRGGBB` works too.
pub(crate) fn parse(model: Option<&str>, spec: &str) -> Option<Rgb> {
    let spec = spec.trim();
    let numbers = |n: usize, max: f32| -> Option<Vec<u8>> {
        let v = spec
            .split(',')
            .map(|p| p.trim().parse::<f32>().ok())
            .map(|v| v.filter(|v| (0.0..=max).contains(v)))
            .map(|v| v.map(|v| (v / max * 255.0).round() as u8))
            .collect::<Option<Vec<u8>>>()?;
        (v.len() == n).then_some(v)
    };
    match model.map(str::trim) {
        Some("HTML") => hex(spec),
        Some("RGB") => numbers(3, 255.0).map(|v| [v[0], v[1], v[2]]),
        Some("rgb") => numbers(3, 1.0).map(|v| [v[0], v[1], v[2]]),
        Some("gray") => numbers(1, 1.0).map(|v| [v[0]; 3]),
        Some(_) => None,
        None => {
            if let Some(h) = spec.strip_prefix('#') {
                return hex(h);
            }
            let named = |n: &str| {
                let n = n.trim();
                NAMES.iter().find(|(k, _)| *k == n).map(|(_, v)| rgb(*v))
            };
            let mut parts = spec.split('!');
            let mut c = named(parts.next()?)?;
            while let Some(p) = parts.next() {
                let p = p.trim().parse::<f32>().ok()?;
                if !(0.0..=100.0).contains(&p) {
                    return None;
                }
                let with = parts.next().map_or(Some([255; 3]), named)?;
                for (a, b) in c.iter_mut().zip(with) {
                    *a = ((f32::from(*a) * p + f32::from(b) * (100.0 - p)) / 100.0).round() as u8;
                }
            }
            Some(c)
        }
    }
}

/// `\textcolor`'s arguments for a colour: a name where one fits.
pub(crate) fn latex(c: Rgb) -> String {
    match NAMES.iter().find(|(_, v)| rgb(*v) == c) {
        Some((n, _)) => format!("{{{n}}}"),
        None => format!("[HTML]{{{}}}", to_hex(c)),
    }
}

/// Colours what has no colour yet (an inner `\textcolor` wins).
pub(crate) fn paint(row: &mut Row, c: Rgb) {
    each(row, &mut |old| *old = old.or(Some(c)));
}

/// Takes every colour off.
pub(crate) fn clear(row: &mut Row) {
    each(row, &mut |old| *old = None);
}

fn each(row: &mut Row, f: &mut dyn FnMut(&mut Option<Rgb>)) {
    for n in row {
        if let Node::Text(r) = n {
            f(&mut r.style.color);
        } else {
            for r in rows_mut(n) {
                each(r, f);
            }
        }
    }
}

/// The colour an item is in all through, if it is one colour. Spaces and
/// alignment points don't count: they show nothing.
pub fn uniform(n: &Node) -> Option<Rgb> {
    fn go(n: &Node, seen: &mut Option<Rgb>) -> bool {
        if let Node::Text(r) = n {
            if r.text.chars().all(|c| c == '&' || c.is_whitespace()) {
                return true;
            }
            return match (r.style.color, *seen) {
                (None, _) => false,
                (Some(c), Some(s)) => c == s,
                (c, None) => {
                    *seen = c;
                    true
                }
            };
        }
        rows(n).into_iter().flatten().all(|n| go(n, seen))
    }
    let mut seen = None;
    if go(n, &mut seen) { seen } else { None }
}
