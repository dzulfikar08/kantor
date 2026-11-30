//! Reading the questions: item codes in front of them ("X1.1 Saya…"),
//! Google Forms grid rows ("Kualitas Pelayanan [Petugas ramah]"), what a
//! header says about its column (timestamp, email, name, demographics),
//! short variable names, and the times in timestamp columns.

/// Lower case, single spaces, no punctuation at the ends.
pub fn plain(s: &str) -> String {
    let s = s.trim().to_lowercase().replace(['_', '-'], " ");
    let s: String = s
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == ' ' {
                c
            } else {
                ' '
            }
        })
        .collect();
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn has_word(text: &str, words: &[&str]) -> bool {
    let t = format!(" {} ", plain(text));
    words.iter().any(|w| t.contains(&format!(" {w} ")))
}

/// An item code in front of a question: `X1.1 Saya…` → ("X1", 1, "Saya…"),
/// `[KP3] Petugas…` → ("KP", 3, …), `Y.2: …` → ("Y", 2, …).
pub fn item_code(header: &str) -> Option<(String, u32, String)> {
    let s = header.trim();
    let (s, close) = match s.chars().next() {
        Some('[') => (&s[1..], Some(']')),
        Some('(') => (&s[1..], Some(')')),
        _ => (s, None),
    };
    let letters: usize = s
        .char_indices()
        .take_while(|(_, c)| c.is_ascii_alphabetic())
        .map(|(_, c)| c.len_utf8())
        .sum();
    if letters == 0 || letters > 5 {
        return None;
    }
    let (prefix, rest) = s.split_at(letters);
    let d1: usize = rest
        .char_indices()
        .take_while(|(_, c)| c.is_ascii_digit())
        .map(|(_, c)| c.len_utf8())
        .sum();
    let (num1, rest) = rest.split_at(d1);
    let mut construct = prefix.to_uppercase();
    let mut item = num1;
    let mut rest = rest;
    if let Some(sep) = rest.chars().next()
        && matches!(sep, '.' | '_' | '-')
    {
        let after = &rest[1..];
        let d2: usize = after
            .char_indices()
            .take_while(|(_, c)| c.is_ascii_digit())
            .map(|(_, c)| c.len_utf8())
            .sum();
        if d2 > 0 {
            construct = format!("{construct}{num1}");
            item = &after[..d2];
            rest = &after[d2..];
        }
    }
    if item.is_empty() || item.len() > 3 {
        return None;
    }
    let rest = match close {
        Some(c) => rest.strip_prefix(c)?,
        None => rest,
    };
    // The code ends the question or is followed by a separator.
    let question = match rest.chars().next() {
        None => String::new(),
        Some(c) if matches!(c, ' ' | '.' | ':' | ')' | '-' | '–' | '\t') => rest[c.len_utf8()..]
            .trim_start_matches([' ', '.', ':', ')', '-', '–', '\t'])
            .trim()
            .to_owned(),
        Some(_) => return None,
    };
    Some((construct, item.parse().ok()?, question))
}

/// Item codes that only number the questions (`P1`, `Q2`, `No3`): a
/// single prefix with no construct number.
pub fn numbering_only(prefix: &str) -> bool {
    matches!(
        prefix.to_lowercase().as_str(),
        "p" | "q" | "no" | "item" | "soal" | "butir" | "pert" | "pern"
    )
}

/// A Google Forms grid row: `Kualitas Pelayanan [Petugas ramah]` →
/// ("Kualitas Pelayanan", "Petugas ramah").
pub fn grid_row(header: &str) -> Option<(String, String)> {
    let s = header.trim();
    let inner = s.strip_suffix(']')?;
    let open = inner.rfind('[')?;
    let title = inner[..open].trim();
    let row = inner[open + 1..].trim();
    (!title.is_empty() && !row.is_empty()).then(|| (title.to_owned(), row.to_owned()))
}

/// What a header names among the identifying and time columns.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MetaHeader {
    Timestamp,
    Start,
    End,
    Email,
    Name,
    Id,
}

pub fn meta_header(header: &str) -> Option<MetaHeader> {
    let p = plain(header);
    if p.is_empty() {
        return None;
    }
    const START: &[&str] = &["start time", "waktu mulai", "started", "start date"];
    const END: &[&str] = &[
        "completion time",
        "waktu selesai",
        "waktu penyelesaian",
        "end time",
        "end date",
        "completed",
    ];
    const TIME: &[&str] = &[
        "timestamp",
        "stempel waktu",
        "cap waktu",
        "last modified time",
        "waktu modifikasi terakhir",
        "submitted at",
        "submission time",
        "submission date",
        "date submitted",
        "tanggal pengisian",
        "waktu pengisian",
    ];
    if START
        .iter()
        .any(|w| p == *w || p.starts_with(&format!("{w} ")))
    {
        return Some(MetaHeader::Start);
    }
    if END
        .iter()
        .any(|w| p == *w || p.starts_with(&format!("{w} ")))
    {
        return Some(MetaHeader::End);
    }
    if TIME
        .iter()
        .any(|w| p == *w || p.starts_with(&format!("{w} ")))
    {
        return Some(MetaHeader::Timestamp);
    }
    if has_word(&p, &["email", "e mail", "surel", "surat elektronik"])
        || p.starts_with("alamat email")
    {
        return Some(MetaHeader::Email);
    }
    const NAME: &[&str] = &[
        "name",
        "nama",
        "nama lengkap",
        "full name",
        "your name",
        "nama anda",
        "nama responden",
        "nama mahasiswa",
        "nama karyawan",
        "nama siswa",
        "nama inisial",
        "inisial",
        "nama atau inisial",
        "respondent name",
    ];
    if NAME.contains(&p.as_str())
        || p.starts_with("nama lengkap")
        || p.starts_with("nama responden")
        || (p.starts_with("nama ")
            && (p.contains("boleh") || p.contains("opsional") || p.contains("inisial")))
    {
        return Some(MetaHeader::Name);
    }
    const ID: &[&str] = &[
        "id",
        "no",
        "nomor",
        "no responden",
        "nomor responden",
        "respondent id",
        "response id",
        "respondent",
        "responden",
        "kode responden",
        "nim",
        "nip",
        "npm",
    ];
    if ID.contains(&p.as_str()) {
        return Some(MetaHeader::Id);
    }
    None
}

/// A header short enough to name a characteristic (not a numbered
/// statement that happens to mention one, as "P4. Saya aktif di kelas").
fn short(header: &str) -> bool {
    item_code(header).is_none() && plain(header).split(' ').count() <= 5
}

/// A demographic question (gender, age, semester…): a short header naming
/// one (a statement mentioning a word like "status" isn't).
pub fn demographic_header(header: &str) -> bool {
    short(header)
        && has_word(
            header,
            &[
                "jenis kelamin",
                "kelamin",
                "gender",
                "sex",
                "usia",
                "umur",
                "age",
                "semester",
                "angkatan",
                "pendidikan",
                "pendidikan terakhir",
                "education",
                "pekerjaan",
                "occupation",
                "profesi",
                "status",
                "jurusan",
                "program studi",
                "prodi",
                "fakultas",
                "major",
                "kelas",
                "domisili",
                "asal",
                "tempat tinggal",
                "pendapatan",
                "penghasilan",
                "income",
                "uang saku",
                "masa kerja",
                "lama bekerja",
                "jabatan",
                "position",
                "agama",
                "religion",
                "suku",
                "pernikahan",
                "marital",
                "departemen",
                "department",
                "divisi",
                "unit kerja",
                "tahun",
            ],
        )
}

/// A header asking for an amount (age in years, semester, income…), whose
/// small whole numbers aren't a rating scale: a short header naming one,
/// or any asking "how many".
pub fn amount_header(header: &str) -> bool {
    if has_word(header, &["berapa", "how many", "how much", "jumlah"]) {
        return true;
    }
    plain(header).split(' ').count() <= 3
        && has_word(
            header,
            &[
                "usia",
                "umur",
                "age",
                "semester",
                "angkatan",
                "tahun",
                "year",
                "years",
                "ipk",
                "gpa",
                "pendapatan",
                "penghasilan",
                "income",
                "uang saku",
                "lama",
                "masa kerja",
                "tinggi",
                "berat",
                "nilai",
                "skor",
                "score",
                "anak",
                "kali",
                "times",
            ],
        )
}

/// Words that make a statement negative ("Saya **tidak** puas…"): a
/// reverse-coded item is likely.
pub fn negative_word(question: &str) -> Option<&'static str> {
    const WORDS: &[&str] = &[
        "tidak",
        "tak",
        "bukan",
        "belum",
        "jarang",
        "kurang",
        "sulit",
        "susah",
        "malas",
        "enggan",
        "tanpa",
        "jangan",
        "bosan",
        "ragu",
        "not",
        "never",
        "dont",
        "doesnt",
        "didnt",
        "isnt",
        "arent",
        "cannot",
        "cant",
        "rarely",
        "hardly",
        "difficult",
        "seldom",
        "no",
    ];
    let p = plain(&question.replace('\'', ""));
    p.split(' ')
        .find_map(|w| WORDS.iter().find(|x| **x == w).copied())
}

/// A short variable name for a header: ASCII letters, digits and
/// underscores, up to three words and 24 characters (`Jenis Kelamin` →
/// `jenis_kelamin`).
pub fn slug(header: &str) -> String {
    let p = plain(header);
    let ascii: String = p
        .chars()
        .filter_map(|c| {
            if c.is_ascii_alphanumeric() || c == ' ' {
                Some(c)
            } else if c.is_alphabetic() {
                // Accented letters: drop the accent if it's simple.
                Some(match c {
                    'á' | 'à' | 'â' | 'ä' => 'a',
                    'é' | 'è' | 'ê' | 'ë' => 'e',
                    'í' | 'ì' | 'î' | 'ï' => 'i',
                    'ó' | 'ò' | 'ô' | 'ö' => 'o',
                    'ú' | 'ù' | 'û' | 'ü' => 'u',
                    _ => ' ',
                })
            } else {
                None
            }
        })
        .collect();
    let words: Vec<&str> = ascii.split_whitespace().take(3).collect();
    let mut s = words.join("_");
    if s.len() > 24 {
        s.truncate(24);
        s = s.trim_end_matches('_').to_owned();
    }
    if s.is_empty() || s.starts_with(|c: char| c.is_ascii_digit()) {
        s = format!("v{s}");
    }
    s
}

/// Initials for a construct's label: `Kualitas Pelayanan` → `KP`,
/// `Customer Satisfaction` → `CS`.
pub fn initials(label: &str) -> String {
    const SKIP: &[&str] = &[
        "dan", "and", "of", "the", "yang", "di", "ke", "dari", "terhadap", "pada", "untuk", "for",
        "to", "in", "a", "an",
    ];
    let p = plain(label);
    let s: String = p
        .split(' ')
        .filter(|w| !SKIP.contains(w))
        .filter_map(|w| w.chars().next())
        .filter(|c| c.is_ascii_alphanumeric())
        .flat_map(char::to_uppercase)
        .take(4)
        .collect();
    if s.is_empty() || s.starts_with(|c: char| c.is_ascii_digit()) {
        format!("K{s}")
    } else {
        s
    }
}

/// A date and time as seconds since an arbitrary start, for durations: an
/// Excel serial number, or text such as `2024/03/05 10:12:33 PM GMT+7`,
/// `2024-03-05 10:12`, `3/5/2024 10:12:33`, `05/03/2024 10.12.33`.
pub fn seconds(text: &str, serial: Option<f64>) -> Option<f64> {
    if let Some(x) = serial {
        return (x > 0.0).then_some(x * 86_400.0);
    }
    let s = text.trim();
    let mut parts = s.split_whitespace();
    let date = parts.next()?;
    let time = parts.next().unwrap_or("0:00");
    let pm = parts.clone().any(|p| p.eq_ignore_ascii_case("pm"));
    let am = parts.any(|p| p.eq_ignore_ascii_case("am"));
    let nums: Vec<u32> = date
        .split(['/', '-', '.'])
        .map(|p| p.parse().ok())
        .collect::<Option<Vec<_>>>()?;
    if nums.len() != 3 {
        return None;
    }
    let (y, m, d) = if nums[0] > 31 {
        (nums[0], nums[1], nums[2])
    } else if nums[0] > 12 {
        (nums[2], nums[1], nums[0])
    } else {
        // Month first (Google's and Microsoft's US exports).
        (nums[2], nums[0], nums[1])
    };
    if !(1..=12).contains(&m) || !(1..=31).contains(&d) {
        return None;
    }
    let t: Vec<u32> = time
        .split([':', '.'])
        .map(|p| p.parse().ok())
        .collect::<Option<Vec<_>>>()?;
    let mut h = *t.first()?;
    let min = t.get(1).copied().unwrap_or(0);
    let sec = t.get(2).copied().unwrap_or(0);
    if pm && h < 12 {
        h += 12;
    }
    if am && h == 12 {
        h = 0;
    }
    // Days from a fixed epoch (proleptic Gregorian, good enough for gaps).
    let y = i64::from(if y < 100 { y + 2000 } else { y });
    let (yy, mm) = if m <= 2 {
        (y - 1, m as i64 + 9)
    } else {
        (y, m as i64 - 3)
    };
    let days = 365 * yy + yy / 4 - yy / 100 + yy / 400 + (153 * mm + 2) / 5 + d as i64;
    Some(days as f64 * 86_400.0 + (h * 3600 + min * 60 + sec) as f64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_grids_and_meta() {
        assert_eq!(
            item_code("X1.1 Saya merasa puas"),
            Some(("X1".into(), 1, "Saya merasa puas".into()))
        );
        assert_eq!(
            item_code("[KP3] Petugas ramah"),
            Some(("KP".into(), 3, "Petugas ramah".into()))
        );
        assert_eq!(item_code("Y.2: Saya akan kembali").unwrap().0, "Y");
        assert_eq!(
            item_code("X2_10").unwrap(),
            ("X2".into(), 10, String::new())
        );
        assert_eq!(item_code("Saya merasa puas"), None);
        assert_eq!(item_code("Covid19membuat"), None);
        assert_eq!(item_code("1. Saya"), None);
        assert_eq!(
            grid_row("Kualitas Pelayanan [Petugas ramah]"),
            Some(("Kualitas Pelayanan".into(), "Petugas ramah".into()))
        );
        assert_eq!(meta_header("Timestamp"), Some(MetaHeader::Timestamp));
        assert_eq!(meta_header("Stempel waktu"), Some(MetaHeader::Timestamp));
        assert_eq!(meta_header("Start time"), Some(MetaHeader::Start));
        assert_eq!(meta_header("Completion time"), Some(MetaHeader::End));
        assert_eq!(meta_header("Alamat email"), Some(MetaHeader::Email));
        assert_eq!(meta_header("Email Address"), Some(MetaHeader::Email));
        assert_eq!(meta_header("Nama Lengkap"), Some(MetaHeader::Name));
        assert_eq!(meta_header("Nama (boleh inisial)"), Some(MetaHeader::Name));
        assert_eq!(meta_header("ID"), Some(MetaHeader::Id));
        assert_eq!(meta_header("Jenis Kelamin"), None);
        assert!(demographic_header("Jenis Kelamin"));
        assert!(demographic_header("Usia Anda"));
        assert!(amount_header("Semester saat ini"));
        assert_eq!(negative_word("Saya tidak suka antre"), Some("tidak"));
        assert_eq!(negative_word("I don't like waiting"), Some("dont"));
        assert_eq!(negative_word("Saya puas"), None);
        assert_eq!(slug("Jenis Kelamin"), "jenis_kelamin");
        assert_eq!(slug("Usia (tahun)"), "usia_tahun");
        assert_eq!(initials("Kualitas Pelayanan"), "KP");
        assert_eq!(initials("Kepuasan dan Loyalitas"), "KL");
    }

    #[test]
    fn times() {
        let a = seconds("2024/03/05 10:12:33 PM GMT+7", None).unwrap();
        let b = seconds("2024/03/05 10:20:33 PM GMT+7", None).unwrap();
        assert_eq!(b - a, 480.0);
        let c = seconds("3/5/2024 23:59:00", None).unwrap();
        let d = seconds("3/6/2024 0:01:00", None).unwrap();
        assert_eq!(d - c, 120.0);
        assert_eq!(seconds("", Some(1.5)), Some(1.5 * 86_400.0));
        assert_eq!(seconds("kemarin", None), None);
    }
}
