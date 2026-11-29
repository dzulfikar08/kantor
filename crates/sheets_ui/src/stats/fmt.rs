//! How the statistics output writes numbers and words: SPSS's way of
//! printing numbers (".000", no leading zero), with the decimal comma of
//! the workbook's number locale (Indonesian ",000"), and the strings of one
//! language, which needn't be the interface's (a report can be written in
//! English from the Indonesian interface).

use std::fmt::Display;

use kantor_ui::i18n::{self, Lang};

/// The language and decimal mark output is written in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Fmt {
    pub lang: Lang,
    /// Decimal comma (`0,05`).
    pub comma: bool,
}

impl Fmt {
    pub fn new(lang: Lang, comma: bool) -> Self {
        Self { lang, comma }
    }

    /// The interface's language and the number locale's decimal mark.
    pub fn ui() -> Self {
        Self {
            lang: i18n::lang(),
            comma: matches!(
                i18n::number_locale(),
                kantor_numfmt::DisplayLocale::Indonesian
            ),
        }
    }

    /// A report's: Indonesian with a decimal comma, or English.
    pub fn report(indonesian: bool) -> Self {
        if indonesian {
            Self::new(Lang::Id, true)
        } else {
            Self::new(Lang::En, false)
        }
    }

    pub fn id(&self) -> bool {
        self.lang == Lang::Id
    }

    /// A catalog string in this language.
    pub fn t(&self, en: &'static str) -> &'static str {
        i18n::t_in(self.lang, en)
    }

    /// A catalog string with `{}` placeholders, in this language.
    pub fn tf(&self, template: &'static str, args: &[&dyn Display]) -> String {
        i18n::fill(self.t(template), args)
    }

    fn mark(&self, s: String) -> String {
        if self.comma { s.replace('.', ",") } else { s }
    }

    /// As SPSS prints it: `decimals` places and no leading zero (`.000`,
    /// `-.512`, `12.345`); `.` when it can't be computed.
    pub fn spss(&self, x: f64, decimals: usize) -> String {
        if !x.is_finite() {
            return ".".to_owned();
        }
        let mut s = format!("{x:.decimals$}");
        if s.starts_with('-') && s[1..].chars().all(|c| c == '0' || c == '.') {
            s.remove(0);
        }
        let s = if let Some(rest) = s.strip_prefix("0.") {
            format!(".{rest}")
        } else if let Some(rest) = s.strip_prefix("-0.") {
            format!("-.{rest}")
        } else {
            s
        };
        self.mark(s)
    }

    /// With a leading zero, for sentences (`0.050`, `0,050`).
    pub fn plain(&self, x: f64, decimals: usize) -> String {
        if !x.is_finite() {
            return "–".to_owned();
        }
        let mut s = format!("{x:.decimals$}");
        if s.starts_with('-') && s[1..].chars().all(|c| c == '0' || c == '.') {
            s.remove(0);
        }
        self.mark(s)
    }

    /// A level or a threshold as typed (`0.05`, `0,6`, `10`).
    pub fn level(&self, x: f64) -> String {
        let s = format!("{}", (x * 1e6).round() / 1e6);
        self.mark(s)
    }

    /// A percentage with one decimal (`61.2`).
    pub fn pct(&self, x: f64) -> String {
        self.plain(x, 1)
    }

    /// A list of names: `X1, X2 and X3` (`X1, X2 dan X3`).
    pub fn and_list(&self, names: &[String]) -> String {
        match names {
            [] => String::new(),
            [one] => one.clone(),
            [rest @ .., last] => format!("{} {} {last}", rest.join(", "), self.t("and")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[std::prelude::v1::test]
    fn numbers_as_spss_prints_them() {
        let en = Fmt::new(Lang::En, false);
        let id = Fmt::new(Lang::Id, true);
        assert_eq!(en.spss(0.0001, 3), ".000");
        assert_eq!(en.spss(-0.0001, 3), ".000");
        assert_eq!(en.spss(-0.5123, 3), "-.512");
        assert_eq!(en.spss(12.3456, 3), "12.346");
        assert_eq!(en.spss(f64::NAN, 3), ".");
        assert_eq!(id.spss(0.2, 3), ",200");
        assert_eq!(id.plain(0.05, 3), "0,050");
        assert_eq!(en.level(0.05), "0.05");
        assert_eq!(id.level(0.6), "0,6");
        assert_eq!(en.level(10.0), "10");
        assert_eq!(
            en.and_list(&["X1".into(), "X2".into(), "X3".into()]),
            "X1, X2 and X3"
        );
        assert_eq!(id.and_list(&["X1".into(), "X2".into()]), "X1 dan X2");
    }
}
