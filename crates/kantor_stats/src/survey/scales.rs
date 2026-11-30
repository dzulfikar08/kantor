//! Answer scales: each family (agreement, frequency, satisfaction,
//! importance, quality) is a ladder of seven rungs, lowest first, with the
//! Indonesian and English words (and the abbreviations questionnaires use)
//! for each rung. A questionnaire uses some of the rungs: SS, S, N, TS, STS
//! are rungs 7, 6, 4, 2 and 1 of the agreement ladder, coded 5…1. The rungs
//! a scale has are the smallest known form that holds every answer seen
//! (so a five-point form where nobody chose "Sangat Tidak Setuju" is still
//! coded 1…5), else exactly the rungs seen.

use serde::{Deserialize, Serialize};

use super::Lang;

/// A family of answer words.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Family {
    /// Sangat Setuju … Sangat Tidak Setuju; Strongly agree … Strongly
    /// disagree (also Sesuai … Tidak Sesuai).
    Agree,
    /// Selalu … Tidak Pernah; Always … Never.
    Frequency,
    /// Sangat Puas … Sangat Tidak Puas; Very satisfied … Very dissatisfied.
    Satisfaction,
    /// Sangat Penting … Tidak Penting; Very important … Not important.
    Importance,
    /// Sangat Baik … Sangat Buruk; Excellent … Poor.
    Quality,
    /// Numbers already (1–5, 1–7, a linear scale).
    Numbers,
}

impl Family {
    /// The families with words, in the order a tie is settled.
    pub const WORDS: [Family; 5] = [
        Family::Agree,
        Family::Frequency,
        Family::Satisfaction,
        Family::Importance,
        Family::Quality,
    ];

    pub fn label(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (Family::Agree, Lang::En) => "Agreement",
            (Family::Agree, Lang::Id) => "Persetujuan",
            (Family::Frequency, Lang::En) => "Frequency",
            (Family::Frequency, Lang::Id) => "Frekuensi",
            (Family::Satisfaction, Lang::En) => "Satisfaction",
            (Family::Satisfaction, Lang::Id) => "Kepuasan",
            (Family::Importance, Lang::En) => "Importance",
            (Family::Importance, Lang::Id) => "Kepentingan",
            (Family::Quality, Lang::En) => "Quality",
            (Family::Quality, Lang::Id) => "Kualitas",
            (Family::Numbers, Lang::En) => "Numbers",
            (Family::Numbers, Lang::Id) => "Angka",
        }
    }
}

/// One rung: its number on the ladder (1–7), the Indonesian and English
/// words a scale prints for it, and every spelling read as it (normalised:
/// lower case, single spaces, no hyphens).
struct Rung {
    rank: u8,
    id: &'static str,
    en: &'static str,
    words: &'static [&'static str],
}

const AGREE: &[Rung] = &[
    Rung {
        rank: 1,
        id: "Sangat Tidak Setuju",
        en: "Strongly disagree",
        words: &[
            "sangat tidak setuju",
            "sts",
            "strongly disagree",
            "sangat tidak sesuai",
            "completely disagree",
            "totally disagree",
        ],
    },
    Rung {
        rank: 2,
        id: "Tidak Setuju",
        en: "Disagree",
        words: &[
            "tidak setuju",
            "ts",
            "disagree",
            "tidak sesuai",
            "tdk setuju",
        ],
    },
    Rung {
        rank: 3,
        id: "Agak Tidak Setuju",
        en: "Somewhat disagree",
        words: &[
            "agak tidak setuju",
            "ats",
            "somewhat disagree",
            "slightly disagree",
            "agak tidak sesuai",
        ],
    },
    Rung {
        rank: 4,
        id: "Netral",
        en: "Neutral",
        words: &[
            "netral",
            "n",
            "ragu ragu",
            "ragu",
            "rr",
            "kurang setuju",
            "ks",
            "cukup setuju",
            "cs",
            "neutral",
            "neither agree nor disagree",
            "neither agree or disagree",
            "undecided",
            "biasa saja",
            "kurang sesuai",
            "cukup sesuai",
        ],
    },
    Rung {
        rank: 5,
        id: "Agak Setuju",
        en: "Somewhat agree",
        words: &[
            "agak setuju",
            "as",
            "somewhat agree",
            "slightly agree",
            "agak sesuai",
        ],
    },
    Rung {
        rank: 6,
        id: "Setuju",
        en: "Agree",
        words: &["setuju", "s", "agree", "sesuai"],
    },
    Rung {
        rank: 7,
        id: "Sangat Setuju",
        en: "Strongly agree",
        words: &[
            "sangat setuju",
            "ss",
            "strongly agree",
            "sangat sesuai",
            "completely agree",
            "totally agree",
        ],
    },
];

const FREQUENCY: &[Rung] = &[
    Rung {
        rank: 1,
        id: "Tidak Pernah",
        en: "Never",
        words: &["tidak pernah", "tp", "never", "tdk pernah"],
    },
    Rung {
        rank: 2,
        id: "Hampir Tidak Pernah",
        en: "Almost never",
        words: &[
            "hampir tidak pernah",
            "htp",
            "almost never",
            "sangat jarang",
            "sj",
            "very rarely",
        ],
    },
    Rung {
        rank: 3,
        id: "Jarang",
        en: "Rarely",
        words: &["jarang", "jr", "rarely", "seldom"],
    },
    Rung {
        rank: 4,
        id: "Kadang-kadang",
        en: "Sometimes",
        words: &[
            "kadang kadang",
            "kadang",
            "kadangkala",
            "kadang kala",
            "kd",
            "kk",
            "sometimes",
            "occasionally",
        ],
    },
    Rung {
        rank: 5,
        id: "Sering",
        en: "Often",
        words: &["sering", "sr", "often", "frequently"],
    },
    Rung {
        rank: 6,
        id: "Sangat Sering",
        en: "Very often",
        words: &[
            "sangat sering",
            "ssr",
            "very often",
            "hampir selalu",
            "almost always",
            "usually",
        ],
    },
    Rung {
        rank: 7,
        id: "Selalu",
        en: "Always",
        words: &["selalu", "sl", "sll", "always"],
    },
];

const SATISFACTION: &[Rung] = &[
    Rung {
        rank: 1,
        id: "Sangat Tidak Puas",
        en: "Very dissatisfied",
        words: &[
            "sangat tidak puas",
            "stp",
            "very dissatisfied",
            "extremely dissatisfied",
        ],
    },
    Rung {
        rank: 2,
        id: "Tidak Puas",
        en: "Dissatisfied",
        words: &["tidak puas", "tp", "dissatisfied"],
    },
    Rung {
        rank: 3,
        id: "Kurang Puas",
        en: "Somewhat dissatisfied",
        words: &[
            "kurang puas",
            "kp",
            "agak tidak puas",
            "somewhat dissatisfied",
            "slightly dissatisfied",
        ],
    },
    Rung {
        rank: 4,
        id: "Cukup Puas",
        en: "Neutral",
        words: &[
            "cukup puas",
            "cp",
            "netral",
            "neutral",
            "neither satisfied nor dissatisfied",
            "biasa saja",
        ],
    },
    Rung {
        rank: 5,
        id: "Agak Puas",
        en: "Somewhat satisfied",
        words: &["agak puas", "somewhat satisfied", "slightly satisfied"],
    },
    Rung {
        rank: 6,
        id: "Puas",
        en: "Satisfied",
        words: &["puas", "p", "satisfied"],
    },
    Rung {
        rank: 7,
        id: "Sangat Puas",
        en: "Very satisfied",
        words: &["sangat puas", "sp", "very satisfied", "extremely satisfied"],
    },
];

const IMPORTANCE: &[Rung] = &[
    Rung {
        rank: 1,
        id: "Sangat Tidak Penting",
        en: "Not at all important",
        words: &[
            "sangat tidak penting",
            "not at all important",
            "tidak penting sama sekali",
        ],
    },
    Rung {
        rank: 2,
        id: "Tidak Penting",
        en: "Not important",
        words: &["tidak penting", "not important", "unimportant"],
    },
    Rung {
        rank: 3,
        id: "Kurang Penting",
        en: "Slightly important",
        words: &["kurang penting", "slightly important", "less important"],
    },
    Rung {
        rank: 4,
        id: "Cukup Penting",
        en: "Moderately important",
        words: &["cukup penting", "moderately important", "netral", "neutral"],
    },
    Rung {
        rank: 5,
        id: "Penting",
        en: "Important",
        words: &["penting", "important"],
    },
    Rung {
        rank: 6,
        id: "Sangat Penting",
        en: "Very important",
        words: &["sangat penting", "very important"],
    },
    Rung {
        rank: 7,
        id: "Sangat Penting Sekali",
        en: "Extremely important",
        words: &["sangat penting sekali", "extremely important"],
    },
];

const QUALITY: &[Rung] = &[
    Rung {
        rank: 1,
        id: "Sangat Buruk",
        en: "Very poor",
        words: &[
            "sangat buruk",
            "sangat jelek",
            "sangat kurang",
            "very poor",
            "very bad",
        ],
    },
    Rung {
        rank: 2,
        id: "Buruk",
        en: "Poor",
        words: &["buruk", "jelek", "tidak baik", "poor", "bad"],
    },
    Rung {
        rank: 3,
        id: "Kurang Baik",
        en: "Below average",
        words: &["kurang baik", "kurang", "below average"],
    },
    Rung {
        rank: 4,
        id: "Cukup",
        en: "Fair",
        words: &["cukup", "cukup baik", "sedang", "average", "fair"],
    },
    Rung {
        rank: 5,
        id: "Baik",
        en: "Good",
        words: &["baik", "good", "bagus"],
    },
    Rung {
        rank: 6,
        id: "Sangat Baik",
        en: "Very good",
        words: &["sangat baik", "sangat bagus", "very good"],
    },
    Rung {
        rank: 7,
        id: "Istimewa",
        en: "Excellent",
        words: &["istimewa", "excellent", "sangat baik sekali"],
    },
];

fn ladder(f: Family) -> &'static [Rung] {
    match f {
        Family::Agree => AGREE,
        Family::Frequency => FREQUENCY,
        Family::Satisfaction => SATISFACTION,
        Family::Importance => IMPORTANCE,
        Family::Quality => QUALITY,
        Family::Numbers => &[],
    }
}

/// The forms each family is printed in (rungs, lowest first), smallest
/// first: the scale is the first form holding every answer seen.
fn forms(f: Family) -> &'static [&'static [u8]] {
    match f {
        Family::Agree => &[
            &[1, 2, 6, 7],
            &[1, 2, 4, 6, 7],
            &[1, 2, 3, 5, 6, 7],
            &[1, 2, 3, 4, 5, 6, 7],
        ],
        Family::Frequency => &[
            &[1, 3, 5, 7],
            &[1, 4, 5, 7],
            &[1, 3, 4, 5, 7],
            &[1, 3, 4, 5, 6],
            &[3, 4, 5, 6, 7],
            &[1, 2, 3, 4, 5, 7],
            &[1, 3, 4, 5, 6, 7],
            &[1, 2, 3, 4, 5, 6, 7],
        ],
        Family::Satisfaction => &[
            &[1, 2, 6, 7],
            &[1, 2, 4, 6, 7],
            &[2, 3, 4, 6, 7],
            &[1, 3, 4, 6, 7],
            &[1, 2, 3, 5, 6, 7],
            &[1, 2, 3, 4, 5, 6, 7],
        ],
        Family::Importance => &[
            &[1, 2, 5, 6],
            &[2, 3, 4, 5, 6],
            &[1, 3, 4, 6, 7],
            &[1, 2, 4, 5, 6],
            &[1, 2, 3, 4, 5, 6, 7],
        ],
        Family::Quality => &[
            &[1, 2, 5, 6],
            &[2, 3, 5, 6],
            &[1, 3, 4, 5, 6],
            &[2, 4, 5, 6, 7],
            &[2, 3, 4, 5, 6],
            &[1, 2, 4, 5, 6],
            &[1, 2, 3, 4, 5, 6, 7],
        ],
        Family::Numbers => &[],
    }
}

/// An answer as the ladders spell it: lower case, hyphens, underscores and
/// slashes as spaces, single spaces, no full stop at the end, a leading
/// number ("5 - Sangat Setuju", "(4) Setuju") and a trailing abbreviation
/// in brackets ("Setuju (S)") dropped.
pub fn normalize(s: &str) -> String {
    let mut s = s.trim().to_lowercase();
    // "Setuju (S)" → "setuju".
    if s.ends_with(')')
        && let Some(open) = s.rfind('(')
        && open > 0
    {
        s.truncate(open);
    }
    let (_, rest) = split_number(&s);
    let s = rest
        .trim()
        .trim_end_matches(['.', ',', ';'])
        .replace(['-', '_', '/'], " ");
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// A leading number and the text after it: "5 - Sangat Setuju" → (5,
/// "Sangat Setuju"), "(4) Setuju" → (4, "Setuju"), "Setuju" → (None, …).
pub fn split_number(s: &str) -> (Option<f64>, &str) {
    let t = s.trim();
    let inner = t.strip_prefix('(').unwrap_or(t);
    let digits: usize = inner
        .char_indices()
        .take_while(|(_, c)| c.is_ascii_digit())
        .map(|(_, c)| c.len_utf8())
        .sum();
    if digits == 0 || digits > 2 {
        return (None, t);
    }
    let rest = &inner[digits..];
    let after = rest.trim_start();
    let Some(first) = after.chars().next() else {
        return (None, t);
    };
    if !matches!(first, '-' | '.' | ')' | ':' | '=' | '–') {
        return (None, t);
    }
    let rest = after[first.len_utf8()..].trim_start();
    if rest.is_empty() || rest.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        return (None, t);
    }
    (inner[..digits].parse().ok(), rest)
}

/// The rung of `answer` on `f`'s ladder.
pub fn rank(f: Family, answer: &str) -> Option<u8> {
    let n = normalize(answer);
    if n.is_empty() {
        return None;
    }
    ladder(f)
        .iter()
        .find(|r| r.words.contains(&n.as_str()))
        .map(|r| r.rank)
}

/// The scale whose form holds every rung in `seen` (sorted, distinct).
pub fn form_for(f: Family, seen: &[u8]) -> Vec<u8> {
    forms(f)
        .iter()
        .find(|form| seen.iter().all(|r| form.contains(r)))
        .map(|form| form.to_vec())
        .unwrap_or_else(|| seen.to_vec())
}

/// The scale's word for rung `rank`.
pub fn word(f: Family, rank: u8, lang: Lang) -> String {
    ladder(f)
        .iter()
        .find(|r| r.rank == rank)
        .map(|r| match lang {
            Lang::Id => r.id,
            Lang::En => r.en,
        })
        .unwrap_or("?")
        .to_owned()
}

/// The forms of `f` as point counts and rungs, for a front end to offer.
pub fn forms_of(f: Family) -> Vec<Vec<u8>> {
    forms(f).iter().map(|f| f.to_vec()).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_and_forms() {
        assert_eq!(rank(Family::Agree, "Sangat Setuju"), Some(7));
        assert_eq!(rank(Family::Agree, "  STS "), Some(1));
        assert_eq!(rank(Family::Agree, "5 - Sangat setuju"), Some(7));
        assert_eq!(rank(Family::Agree, "Setuju (S)"), Some(6));
        assert_eq!(rank(Family::Agree, "Ragu-ragu"), Some(4));
        assert_eq!(rank(Family::Agree, "Neither agree nor disagree"), Some(4));
        assert_eq!(rank(Family::Frequency, "Kadang-Kadang"), Some(4));
        assert_eq!(rank(Family::Satisfaction, "Kurang Puas"), Some(3));
        assert_eq!(rank(Family::Agree, "Puas"), None);
        assert_eq!(form_for(Family::Agree, &[2, 4, 6, 7]), vec![1, 2, 4, 6, 7]);
        assert_eq!(form_for(Family::Agree, &[1, 2, 6, 7]), vec![1, 2, 6, 7]);
        assert_eq!(form_for(Family::Agree, &[1, 3, 6]), vec![1, 2, 3, 5, 6, 7]);
        assert_eq!(
            form_for(Family::Satisfaction, &[2, 3, 4, 6, 7]),
            vec![2, 3, 4, 6, 7]
        );
        assert_eq!(
            split_number("5 - Sangat Setuju"),
            (Some(5.0), "Sangat Setuju")
        );
        assert_eq!(split_number("(4) Setuju"), (Some(4.0), "Setuju"));
        assert_eq!(split_number("2024 report").0, None);
        assert_eq!(split_number("20-25 tahun").0, None);
        assert_eq!(word(Family::Agree, 7, Lang::Id), "Sangat Setuju");
    }
}
