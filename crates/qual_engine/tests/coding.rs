//! The coding model: overlaps, uncoding, recoding, merging, splitting and
//! moving codes, and segments surviving edits of the transcript.

use qual_engine::{MemoTarget, Project, SourceKind};

const T: &str = "Peneliti: Apa yang paling berat?\nInforman 3: Administrasi. Laporan setiap minggu, rapat, belum lagi mengajar.\nPeneliti: Dukungan kepala sekolah?\nInforman 3: Kepala sekolah cukup membantu, tapi waktunya tetap kurang.";

fn at(word: &str) -> std::ops::Range<usize> {
    let s = T.find(word).unwrap();
    s..s + word.len()
}

fn setup() -> (Project, u32) {
    let mut p = Project::new("Guru", "Ani");
    let s = p.add_source("Informan 3", SourceKind::Text, T.into());
    (p, s)
}

#[test]
fn overlapping_codes_and_joining_one_codes_segments() {
    let (mut p, s) = setup();
    let beban = p.add_code("Beban administrasi", None).unwrap();
    let waktu = p.add_code("Kekurangan waktu", None).unwrap();
    let a = p.apply_code(s, at("Laporan setiap minggu"), beban).unwrap();
    // Another code over the same words: two segments.
    p.apply_code(s, at("Laporan setiap minggu, rapat"), waktu)
        .unwrap();
    assert_eq!(p.segments.len(), 2);
    // The same code over overlapping words: one longer segment.
    let b = p.apply_code(s, at("minggu, rapat"), beban).unwrap();
    assert_eq!(a, b);
    let seg = p.segment(a).unwrap();
    assert_eq!(&T[seg.range()], "Laporan setiap minggu, rapat");
    assert_eq!(p.segments_in(s, at("rapat")).len(), 2);
    // Touching segments of one code join too.
    let c = p.apply_code(s, at(", belum lagi"), beban).unwrap();
    assert_eq!(c, a);
    assert_eq!(p.segments_of(beban).count(), 1);
}

#[test]
fn uncode_trims_splits_and_removes() {
    let (mut p, s) = setup();
    let k = p.add_code("Kode", None).unwrap();
    let seg = p
        .apply_code(
            s,
            at("Laporan setiap minggu, rapat, belum lagi mengajar."),
            k,
        )
        .unwrap();
    p.add_memo(MemoTarget::Segment(seg), "", "catatan");
    // A hole in the middle: two segments.
    let ch = p.uncode(s, at("rapat"), k, None);
    assert_eq!((ch.trimmed, ch.added), (1, 1));
    let mut texts: Vec<&str> = p.segments_of(k).map(|x| &T[x.range()]).collect();
    texts.sort();
    assert_eq!(texts, [", belum lagi mengajar.", "Laporan setiap minggu, "]);
    // The first part's end trimmed.
    p.uncode(s, at("minggu, "), k, None);
    assert!(p.segments_of(k).any(|x| &T[x.range()] == "Laporan setiap "));
    // Everything uncoded: memos of removed segments go.
    p.uncode(s, 0..T.len(), k, None);
    assert_eq!(p.segments.len(), 0);
    assert!(p.memos.is_empty());
}

#[test]
fn recode_merge_split_and_move() {
    let (mut p, s) = setup();
    let theme = p.add_code("Tekanan kerja", None).unwrap();
    let a = p.add_code("Administrasi", Some(theme)).unwrap();
    let b = p.add_code("Laporan", None).unwrap();
    let d = p.add_code("Dukungan", None).unwrap();
    p.set_code_description(b, "Laporan rutin").unwrap();
    let s1 = p.apply_code(s, at("Administrasi."), a).unwrap();
    let s2 = p.apply_code(s, at("Laporan setiap minggu"), b).unwrap();
    let s3 = p
        .apply_code(s, at("Kepala sekolah cukup membantu"), d)
        .unwrap();
    p.add_memo(MemoTarget::Code(b), "", "memo laporan");
    // Recode.
    p.recode(s3, a).unwrap();
    assert_eq!(p.segment(s3).unwrap().code, a);
    p.recode(s3, d).unwrap();
    // Merge b into a: segments, memo and description follow.
    p.merge_codes(b, a).unwrap();
    assert!(p.code(b).is_none());
    assert_eq!(p.segment(s2).unwrap().code, a);
    assert_eq!(p.code(a).unwrap().description, "Laporan rutin");
    assert_eq!(p.memos_on(MemoTarget::Code(a)).len(), 1);
    // Can't merge a theme into its own sub-code.
    assert!(p.merge_codes(theme, a).is_err());
    // Split: s2 goes to a new code next to a.
    let n = p.split_code(a, &[s2], "Pelaporan").unwrap();
    assert_eq!(p.segment(s2).unwrap().code, n);
    assert_eq!(p.segment(s1).unwrap().code, a);
    assert_eq!(p.children(Some(theme)), [a, n]);
    // Drag d under the theme, first.
    p.move_code(d, Some(theme), Some(0)).unwrap();
    assert_eq!(p.children(Some(theme)), [d, a, n]);
    assert_eq!(p.path(d), ["Tekanan kerja", "Dukungan"]);
    // No loops.
    assert!(p.move_code(theme, Some(d), None).is_err());
    // Rename clash among siblings.
    assert!(p.rename_code(n, "administrasi").is_err());
    p.rename_code(n, "Laporan berkala").unwrap();
    // Deleting the theme deletes its subtree and segments.
    p.delete_code(theme).unwrap();
    assert!(p.codes.is_empty());
    assert!(p.segments.is_empty());
}

#[test]
fn segments_survive_an_edited_transcript() {
    let (mut p, s) = setup();
    let k = p.add_code("Dukungan", None).unwrap();
    let w = p.add_code("Waktu", None).unwrap();
    p.apply_code(s, at("Kepala sekolah cukup membantu"), k)
        .unwrap();
    p.apply_code(s, at("waktunya tetap kurang"), w).unwrap();
    p.apply_code(s, at("belum lagi mengajar"), w).unwrap();
    // The student fixes a word, adds a header line and deletes a phrase.
    let edited = format!(
        "Transkrip wawancara 3 (12 Maret)\n{}",
        T.replace("cukup membantu", "sangat membantu")
            .replace(", belum lagi mengajar", "")
    );
    let r = p.update_source_text(s, edited.clone()).unwrap();
    assert_eq!(r.lost.len(), 1);
    assert_eq!(r.changed, 1);
    assert_eq!(r.kept, 1);
    let text = &p.source(s).unwrap().text;
    let got: Vec<&str> = p.segments.iter().map(|x| &text[x.range()]).collect();
    assert!(got.contains(&"Kepala sekolah sangat membantu"), "{got:?}");
    assert!(got.contains(&"waktunya tetap kurang"), "{got:?}");
    assert_eq!(
        p.source(s)
            .unwrap()
            .line_of(edited.find("waktunya").unwrap()),
        5
    );
}

#[test]
fn json_round_trip_and_repair() {
    let (mut p, s) = setup();
    let k = p.add_code("Kode", None).unwrap();
    p.apply_code(s, at("Administrasi"), k).unwrap();
    let back = Project::from_json(&p.to_json()).unwrap();
    assert_eq!(back, p);
    // A hand-edited file: a segment past the text and a missing code go.
    let mut v: serde_json::Value = serde_json::from_slice(&p.to_json()).unwrap();
    v["segments"][0]["end"] = serde_json::json!(100_000);
    v["next_id"] = serde_json::json!(0);
    let fixed = Project::from_json(v.to_string().as_bytes()).unwrap();
    assert!(fixed.segments.is_empty());
    assert!(fixed.next_id > k);
    let newer = serde_json::json!({"format": 99, "name": "x"});
    assert!(Project::from_json(newer.to_string().as_bytes()).is_err());
}
