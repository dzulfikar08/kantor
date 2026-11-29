//! The statistics output stored in the workbook (a custom XML part beside
//! the PLS-SEM models part): saved, carried, replaced, removed, and the
//! package stays valid for Excel.

use std::collections::BTreeMap;
use std::io::Read;
use std::path::{Path, PathBuf};

use sheets_engine::Workbook;
use sheets_engine::pls_models::PlsModel;

fn scratch(name: &str) -> PathBuf {
    let dir = Path::new(env!("CARGO_TARGET_TMPDIR")).join("stats_output");
    std::fs::create_dir_all(&dir).unwrap();
    dir.join(name)
}

fn parts(path: &Path) -> BTreeMap<String, Vec<u8>> {
    let mut zip = zip::ZipArchive::new(std::fs::File::open(path).unwrap()).unwrap();
    let mut out = BTreeMap::new();
    for i in 0..zip.len() {
        let mut e = zip.by_index(i).unwrap();
        let mut data = Vec::new();
        e.read_to_end(&mut data).unwrap();
        out.insert(e.name().unwrap().into_owned(), data);
    }
    out
}

fn custom_items(path: &Path) -> usize {
    parts(path)
        .keys()
        .filter(|k| k.starts_with("customXml/item") && !k.contains("Props"))
        .count()
}

fn part_text(path: &Path, name: &str) -> String {
    String::from_utf8(parts(path).remove(name).unwrap()).unwrap()
}

const OUTPUT: &str = r#"{"version":1,"runs":[{"kind":"descriptives","title":"Statistik & <Deskriptif>"}],"columns":[]}"#;

#[test]
fn output_round_trips_beside_pls_models() {
    let first = scratch("first.xlsx");
    let mut wb = Workbook::new_empty().unwrap();
    wb.set_input(0, 0, 0, "x1").unwrap();
    assert_eq!(wb.stats_output().unwrap(), None);
    wb.set_stats_output(Some(OUTPUT.to_owned()));
    wb.set_pls_models(vec![PlsModel::new(
        "Model 1",
        r#"{"constructs":[],"paths":[]}"#,
    )]);
    assert!(wb.is_dirty());
    wb.save_as(&first).unwrap();
    assert_eq!(wb.save_notes(), &[] as &[String]);
    let bytes = std::fs::read(&first).unwrap();
    assert_eq!(
        sheets_engine::package_problems(&bytes),
        Vec::<String>::new()
    );
    assert_eq!(custom_items(&first), 2);
    assert!(part_text(&first, "[Content_Types].xml").contains("customXml"));

    // Reopened, and carried by a save that didn't touch it.
    let mut wb = Workbook::open(&first).unwrap();
    assert_eq!(wb.stats_output().unwrap().as_deref(), Some(OUTPUT));
    wb.set_input(0, 1, 0, "x2").unwrap();
    let second = scratch("second.xlsx");
    wb.save_as(&second).unwrap();
    let wb = Workbook::open(&second).unwrap();
    assert_eq!(wb.stats_output().unwrap().as_deref(), Some(OUTPUT));
    assert_eq!(wb.pls_models().unwrap().len(), 1);
    assert_eq!(custom_items(&second), 2);

    // Replaced, then removed; the models stay.
    let mut wb = Workbook::open(&second).unwrap();
    let changed = r#"{"version":1,"runs":[],"columns":[]}"#;
    wb.set_stats_output(Some(changed.to_owned()));
    let third = scratch("third.xlsx");
    wb.save_as(&third).unwrap();
    let wb = Workbook::open(&third).unwrap();
    assert_eq!(wb.stats_output().unwrap().as_deref(), Some(changed));
    assert_eq!(custom_items(&third), 2);
    let mut wb = Workbook::open(&third).unwrap();
    wb.set_stats_output(None);
    let fourth = scratch("fourth.xlsx");
    wb.save_as(&fourth).unwrap();
    let bytes = std::fs::read(&fourth).unwrap();
    assert_eq!(
        sheets_engine::package_problems(&bytes),
        Vec::<String>::new()
    );
    assert_eq!(custom_items(&fourth), 1);
    let wb = Workbook::open(&fourth).unwrap();
    assert_eq!(wb.stats_output().unwrap(), None);
    assert_eq!(wb.pls_models().unwrap().len(), 1);
}
