use super::*;

use std::path::Path;

use slides_scene::Paint;

fn open() -> (Workbook, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("charts.xlsx");
    std::fs::copy(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/xlsx/20_charts.xlsx"),
        &path,
    )
    .unwrap();
    (Workbook::open(&path).unwrap(), dir)
}

fn charts(book: &Workbook) -> Vec<Drawing> {
    book.drawings(0)
        .into_iter()
        .filter(|d| matches!(*d.kind, DrawingKind::Chart { .. }))
        .collect()
}

fn texts(items: &[Item]) -> usize {
    items
        .iter()
        .filter(|i| matches!(i.prim, Prim::Text(_)))
        .count()
}

/// Bars of the first series: their heights, in item order.
fn bar_heights(items: &[Item]) -> Vec<f32> {
    items
        .iter()
        .filter_map(|i| match &i.prim {
            Prim::Fill { path, .. } => {
                let p = path.transformed(&i.transform);
                let ys: Vec<f32> = p
                    .segs
                    .iter()
                    .filter_map(|s| match s {
                        slides_scene::Seg::Move(q) | slides_scene::Seg::Line(q) => Some(q.y),
                        _ => None,
                    })
                    .collect();
                let (lo, hi) = ys
                    .iter()
                    .fold((f32::MAX, f32::MIN), |(a, b), y| (a.min(*y), b.max(*y)));
                (ys.len() == 4 || ys.len() == 5).then_some(hi - lo)
            }
            _ => None,
        })
        .collect()
}

#[test]
fn every_chart_of_the_corpus_is_drawn() {
    let (book, _dir) = open();
    let mut engine = Engine::new();
    let mut scenes = DrawingScenes::default();
    let charts = charts(&book);
    assert_eq!(charts.len(), 7);
    for d in &charts {
        let items = scenes.items(&mut engine, &book, d, 480.0, 290.0);
        assert!(
            !items
                .iter()
                .any(|i| matches!(i.prim, Prim::Unsupported { .. })),
            "{} not drawn",
            d.name
        );
        assert!(texts(&items) >= 2, "{} has a title and labels", d.name);
    }
    assert_eq!(scenes.take_builds(), 7);
    // Asking again (scrolling) builds nothing.
    for d in &charts {
        scenes.items(&mut engine, &book, d, 480.0, 290.0);
    }
    assert_eq!(scenes.take_builds(), 0);
}

#[test]
fn charts_follow_their_cells() {
    let (mut book, _dir) = open();
    let mut engine = Engine::new();
    let mut scenes = DrawingScenes::default();
    let column = charts(&book)[0].clone();
    let before = scenes.items(&mut engine, &book, &column, 480.0, 290.0);
    scenes.take_builds();
    // An edit elsewhere: the chart's data is the same, nothing is rebuilt.
    book.set_input(0, 40, 0, "unrelated").unwrap();
    let same = scenes.items(&mut engine, &book, &column, 480.0, 290.0);
    assert!(Arc::ptr_eq(&before, &same));
    assert_eq!(scenes.take_builds(), 0);
    // Jan's sales go up: the chart is rebuilt and its first bar grows.
    book.set_input(0, 1, 1, "400").unwrap();
    let after = scenes.items(&mut engine, &book, &column, 480.0, 290.0);
    assert_eq!(scenes.take_builds(), 1);
    let (b0, b1) = (bar_heights(&before), bar_heights(&after));
    assert!(!b0.is_empty() && b0.len() == b1.len(), "{b0:?} {b1:?}");
    let grew = b0.iter().zip(&b1).any(|(a, b)| b > a);
    assert!(grew, "{b0:?} -> {b1:?}");
    // Rows inserted above the data: same values, same chart.
    book.insert_rows(0, 0, 1).unwrap();
    let moved = charts(&book)[0].clone();
    scenes.items(&mut engine, &book, &moved, 480.0, 290.0);
    assert_eq!(scenes.take_builds(), 0, "the data didn't change");
}

#[test]
fn live_data_replaces_the_caches() {
    let (mut book, _dir) = open();
    let theme = ChartTheme::of(&book);
    let DrawingKind::Chart { xml, .. } = &*charts(&book)[0].kind else {
        panic!()
    };
    let base = theme.parse(xml).unwrap();
    book.set_input(0, 1, 0, "January").unwrap();
    book.set_input(0, 0, 1, "Revenue").unwrap();
    book.set_input(0, 2, 1, "=B2*2").unwrap();
    let (live, _) = live_chart(&base, &book, false);
    let s = &live.groups[0].series[0];
    assert_eq!(s.name.as_deref(), Some("Revenue"));
    assert_eq!(s.cats[0], "January");
    assert_eq!(s.vals[0], Some(120.0));
    assert_eq!(s.vals[1], Some(240.0));
    assert_eq!(s.fmt.as_deref(), Some("#,##0"));
    // The other series keeps its own values.
    assert_eq!(live.groups[0].series[1].vals[0], Some(80.0));
}

#[test]
fn pictures_and_placement() {
    let (book, _dir) = open();
    let mut engine = Engine::new();
    let mut scenes = DrawingScenes::default();
    let pic = book
        .drawings(0)
        .into_iter()
        .find(|d| matches!(*d.kind, DrawingKind::Picture { .. }))
        .unwrap();
    let items = scenes.items(&mut engine, &book, &pic, 60.0, 50.0);
    let Prim::Picture(p) = &items[0].prim else {
        panic!()
    };
    assert_eq!(p.crop, [0.25, 0.25, 0.0, 0.0]);
    assert_eq!(p.rect, [0.0, 0.0, 60.0, 50.0]);
    let moved = translated(&items, 10.0, 20.0);
    let at = moved[0].transform.apply(slides_scene::p(0.0, 0.0));
    assert_eq!((at.x, at.y), (10.0, 20.0));
}

/// A file's chart restyled into every type is still drawn, with its new
/// title, and follows its cells.
#[test]
fn restyled_file_charts_are_drawn() {
    let (mut book, _dir) = open();
    let mut engine = Engine::new();
    let mut scenes = DrawingScenes::default();
    let key = charts(&book)[0].key;
    for kind in sheets_engine::ChartType::ALL {
        let mut spec = book.chart_info(key).unwrap().spec;
        spec.kind = kind;
        spec.title = format!("As {}", kind.label());
        book.set_chart(key, spec).unwrap();
        let d = charts(&book).into_iter().find(|d| d.key == key).unwrap();
        let items = scenes.items(&mut engine, &book, &d, 480.0, 290.0);
        assert!(
            !items
                .iter()
                .any(|i| matches!(i.prim, Prim::Unsupported { .. })),
            "{kind:?} not drawn"
        );
        assert!(texts(&items) >= 2, "{kind:?}");
    }
    // Still live: a changed cell rebuilds it.
    scenes.take_builds();
    book.set_input(0, 1, 1, "999").unwrap();
    let d = charts(&book).into_iter().find(|d| d.key == key).unwrap();
    scenes.items(&mut engine, &book, &d, 480.0, 290.0);
    assert_eq!(scenes.take_builds(), 1);
}

fn strings(items: &[Item]) -> Vec<String> {
    items
        .iter()
        .filter_map(|i| match &i.prim {
            Prim::Text(t) => Some(t.runs.iter().map(|r| r.sample()).collect::<String>()),
            _ => None,
        })
        .collect()
}

/// Data labels and axis options set in the Chart panel are drawn.
#[test]
fn data_labels_and_axis_options_are_drawn() {
    let (mut book, _dir) = open();
    let mut engine = Engine::new();
    let mut scenes = DrawingScenes::default();
    let key = charts(&book)[0].key;
    let info = book.chart_info(key).unwrap();
    let mut spec = info.spec.clone();
    spec.kind = sheets_engine::ChartType::Column;
    spec.labels = vec![
        sheets_engine::DataLabels {
            value: true,
            num_fmt: Some("0.0".into()),
            pos: Some(sheets_engine::LabelPos::InsideEnd),
            ..Default::default()
        };
        info.series.len()
    ];
    spec.y_axis = sheets_engine::AxisOptions {
        units: sheets_engine::DisplayUnits::Hundreds,
        ..Default::default()
    };
    book.set_chart(key, spec).unwrap();
    let d = charts(&book).into_iter().find(|d| d.key == key).unwrap();
    let items = scenes.items(&mut engine, &book, &d, 480.0, 290.0);
    let s = strings(&items);
    assert!(s.iter().any(|t| t == "Hundreds"), "{s:?}");
    assert!(
        s.iter()
            .filter(|t| t.contains('.') && t.parse::<f64>().is_ok())
            .count()
            >= 3,
        "value labels with one decimal: {s:?}"
    );
}

/// `23_shapes.xlsx`'s shapes, by name, built into 200 × 100 px.
fn shape_scenes() -> Vec<(String, Arc<Vec<Item>>)> {
    let book = Workbook::open(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/xlsx/23_shapes.xlsx"),
    )
    .unwrap();
    let mut engine = Engine::new();
    let mut scenes = DrawingScenes::default();
    book.drawings(0)
        .into_iter()
        .filter(|d| matches!(*d.kind, DrawingKind::Shape { .. }))
        .map(|d| {
            let items = scenes.items(&mut engine, &book, &d, 200.0, 100.0);
            (d.name.clone(), items)
        })
        .collect()
}

fn count(items: &[Item], f: impl Fn(&Prim) -> bool) -> usize {
    items.iter().filter(|i| f(&i.prim)).count()
}

#[test]
fn shapes_draw_fills_lines_arrowheads_and_text() {
    let all = shape_scenes();
    let get = |n: &str| all.iter().find(|(m, _)| m == n).unwrap().1.clone();
    for (name, items) in &all {
        assert!(
            !items
                .iter()
                .any(|i| matches!(i.prim, Prim::Unsupported { .. })),
            "{name} is a placeholder"
        );
    }
    // Solid blue fill, dark blue 2 pt outline (2.67 px), white text.
    let rev = get("Revenue box");
    assert!(rev.iter().any(|i| matches!(
        &i.prim,
        Prim::Fill { paint: slides_scene::Paint::Solid(c), .. } if c.0[..3] == [0x44, 0x72, 0xC4]
    )));
    assert!(rev.iter().any(|i| matches!(
        &i.prim,
        Prim::Stroke { stroke, .. } if (stroke.width - 25400.0 / 9525.0).abs() < 0.01
    )));
    let Some(Prim::Text(t)) = rev
        .iter()
        .map(|i| &i.prim)
        .find(|p| matches!(p, Prim::Text(_)))
    else {
        panic!("no text")
    };
    let run = &t.runs[0].run;
    assert_eq!(run.color.0[..3], [255, 255, 255]);
    // Centred: the text starts well right of the left edge.
    assert!(t.origin.x + run.origin_x > 50.0, "{:?}", t.origin);
    // A gradient, no outline.
    let oval = get("Gradient oval");
    assert!(oval.iter().any(|i| matches!(
        &i.prim,
        Prim::Fill {
            paint: slides_scene::Paint::Linear { .. },
            ..
        }
    )));
    assert_eq!(count(&oval, |p| matches!(p, Prim::Stroke { .. })), 0);
    // No fill, a dashed outline, two paragraphs.
    let frame = get("Dashed frame");
    assert_eq!(count(&frame, |p| matches!(p, Prim::Fill { .. })), 0);
    assert!(frame.iter().any(|i| matches!(
        &i.prim,
        Prim::Stroke { stroke, .. } if stroke.dash.is_some()
    )));
    // A line with an oval head and a triangle tail: two filled heads.
    let line = get("Arrow line");
    assert_eq!(count(&line, |p| matches!(p, Prim::Stroke { .. })), 1);
    assert_eq!(count(&line, |p| matches!(p, Prim::Fill { .. })), 2);
    // Filled by the theme's accent 2 (orange in Office's theme).
    let arrow = get("Turned arrow");
    assert!(arrow.iter().any(|i| matches!(&i.prim, Prim::Fill { .. })));
    let turned = arrow
        .iter()
        .find(|i| matches!(i.prim, Prim::Fill { .. }))
        .unwrap();
    assert!(!turned.transform.is_upright());
    // The group's two shapes.
    let pair = get("Pair");
    assert_eq!(count(&pair, |p| matches!(p, Prim::Fill { .. })), 2);
    // Text boxes and the form button show their text.
    for n in ["Notes box", "Button 1", "Note callout"] {
        assert!(count(&get(n), |p| matches!(p, Prim::Text(_))) > 0, "{n}");
    }
}

#[test]
fn shapes_are_built_once_per_size_and_text() {
    let book = Workbook::open(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/xlsx/23_shapes.xlsx"),
    )
    .unwrap();
    let mut book = book;
    let mut engine = Engine::new();
    let mut scenes = DrawingScenes::default();
    let d = book
        .drawings(0)
        .into_iter()
        .find(|d| d.name == "Revenue box")
        .unwrap();
    let a = scenes.items(&mut engine, &book, &d, 200.0, 100.0);
    let b = scenes.items(&mut engine, &book, &d, 200.0, 100.0);
    assert!(Arc::ptr_eq(&a, &b));
    book.set_shape_text(d.key, "Changed").unwrap();
    let d = book
        .drawings(0)
        .into_iter()
        .find(|d| d.name == "Revenue box")
        .unwrap();
    let c = scenes.items(&mut engine, &book, &d, 200.0, 100.0);
    assert!(!Arc::ptr_eq(&a, &c));
}

fn text_colors(items: &[Item]) -> Vec<[u8; 3]> {
    items
        .iter()
        .filter_map(|i| match &i.prim {
            Prim::Text(t) => Some(t.runs.iter().map(|r| {
                let c = r.run.color.0;
                [c[0], c[1], c[2]]
            })),
            _ => None,
        })
        .flatten()
        .collect()
}

#[test]
fn default_text_on_no_fill_reads_on_a_dark_grid() {
    let mut book = Workbook::open(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/xlsx/23_shapes.xlsx"),
    )
    .unwrap();
    let mut engine = Engine::new();
    let mut scenes = DrawingScenes::default();
    let find =
        |book: &Workbook, n: &str| book.drawings(0).into_iter().find(|d| d.name == n).unwrap();
    // A text box with its fill taken off: black text, white on dark.
    let d = find(&book, "Notes box");
    book.edit_shape(d.key, |x| {
        sheets_engine::shape_format::set_fill(x, sheets_engine::ShapeFill::None)
    })
    .unwrap();
    let d = find(&book, "Notes box");
    let light = scenes.items(&mut engine, &book, &d, 200.0, 100.0);
    assert!(
        text_colors(&light).iter().all(|c| *c == [0, 0, 0]),
        "{:?}",
        text_colors(&light)
    );
    scenes.set_dark_text(Some(Rgb([0xEE, 0xEE, 0xEE])));
    let dark = scenes.items(&mut engine, &book, &d, 200.0, 100.0);
    let cs = text_colors(&dark);
    assert!(
        !cs.is_empty() && cs.iter().all(|c| *c == [0xEE, 0xEE, 0xEE]),
        "{cs:?}"
    );
    // White text on a filled shape keeps its colour.
    let rev = scenes.items(
        &mut engine,
        &book,
        &find(&book, "Revenue box"),
        200.0,
        100.0,
    );
    assert!(text_colors(&rev).iter().all(|c| *c == [255, 255, 255]));
}

fn image(sizing: u8, width: Option<f64>, height: Option<f64>) -> CellImage {
    CellImage {
        source: "https://example.com/a.png".to_string(),
        alt_text: String::new(),
        sizing,
        height,
        width,
        data: Arc::new(vec![1, 2, 3]),
        pixel_width: 200,
        pixel_height: 100,
    }
}

#[test]
fn image_formula_sizing_modes() {
    // A 64 × 20 px cell, a 200 × 100 px picture.
    // 0: fit, keeping the aspect ratio (40 × 20, centred).
    assert_eq!(
        cell_image_rect(&image(0, None, None), 64.0, 20.0),
        [12.0, 0.0, 40.0, 20.0]
    );
    // 1: fill.
    assert_eq!(
        cell_image_rect(&image(1, None, None), 64.0, 20.0),
        [0.0, 0.0, 64.0, 20.0]
    );
    // 2: its own size, centred, cut to the cell.
    assert_eq!(
        cell_image_rect(&image(2, None, None), 64.0, 20.0),
        [-68.0, -40.0, 200.0, 100.0]
    );
    // 3: width and height; one alone keeps the aspect ratio.
    assert_eq!(
        cell_image_rect(&image(3, Some(30.0), Some(10.0)), 64.0, 20.0),
        [17.0, 5.0, 30.0, 10.0]
    );
    assert_eq!(
        cell_image_rect(&image(3, None, Some(10.0)), 64.0, 20.0),
        [22.0, 5.0, 20.0, 10.0]
    );

    let items = cell_image_items(&image(2, None, None), 64.0, 20.0);
    let Prim::Picture(p) = &items[0].prim else {
        panic!("not a picture");
    };
    assert_eq!(p.rect, [0.0, 0.0, 64.0, 20.0]);
    assert_eq!(p.crop, [0.34, 0.4, 0.34, 0.4]);
    // The whole picture still lands where it should.
    let whole = p.image_rect();
    for (a, b) in whole.iter().zip([-68.0, -40.0, 200.0, 100.0]) {
        assert!((a - b).abs() < 1e-3, "{whole:?}");
    }
}

/// The Office 2016 chart types of `25_chartex.xlsx` (one per sheet, in
/// `mc:AlternateContent`) are drawn, with live cell values.
#[test]
fn chartex_charts_are_drawn_from_live_cells() {
    let mut book = Workbook::open(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/xlsx/25_chartex.xlsx"),
    )
    .unwrap();
    let mut engine = Engine::new();
    let mut scenes = DrawingScenes::default();
    let expect: [&[&str]; 7] = [
        &["Cash flow", "Start", "Increase", "-30"],
        &["Pipeline", "Leads", "500"],
        &["Sales by store", "North", "Alpha"],
        &["Sales by area", "Europe"],
        &["Scores", "[12, 32]"],
        &["Complaints", "Late", "100%"],
        &["Waiting times", "Mon", "Evening"],
    ];
    for (k, want) in expect.iter().enumerate() {
        let d = book.drawings(k as u32);
        assert_eq!(d.len(), 1, "sheet {k}");
        assert!(matches!(*d[0].kind, DrawingKind::Chart { .. }));
        assert!(d[0].editable, "moved, resized and given a new data range");
        let items = scenes.items(&mut engine, &book, &d[0], 600.0, 360.0);
        assert!(
            !items
                .iter()
                .any(|i| matches!(i.prim, Prim::Unsupported { .. })),
            "sheet {k} is a placeholder"
        );
        let s = strings(&items);
        for t in *want {
            assert!(s.iter().any(|x| x == t), "sheet {k}: {t} in {s:?}");
        }
    }
    // Live: a changed funnel value shows.
    book.set_input(1, 1, 1, "777").unwrap();
    let d = book.drawings(1);
    let s = strings(&scenes.items(&mut engine, &book, &d[0], 600.0, 360.0));
    assert!(s.iter().any(|x| x == "777"), "{s:?}");
}

/// Region maps (`26_region_map.xlsx`) are drawn as maps from the cached
/// region outlines, recoloured from live cell values; without map data,
/// as a list of the values.
#[test]
fn region_maps_are_drawn_from_live_cells() {
    let mut book = Workbook::open(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/xlsx/26_region_map.xlsx"),
    )
    .unwrap();
    let mut engine = Engine::new();
    let mut scenes = DrawingScenes::default();
    let fills = |items: &[Item]| {
        items
            .iter()
            .filter(|i| {
                matches!(
                    i.prim,
                    Prim::Fill {
                        rule: slides_scene::FillRule::EvenOdd,
                        ..
                    }
                )
            })
            .count()
    };
    let d = book.drawings(0);
    let items = scenes.items(&mut engine, &book, &d[0], 700.0, 420.0);
    assert_eq!(fills(&items), 11);
    let s = strings(&items);
    assert!(
        s.iter().any(|x| x == "Sales by country") && s.iter().any(|x| x == "95"),
        "{s:?}"
    );
    // Live: a new highest value tops the colour bar.
    book.set_input(0, 4, 1, "300").unwrap();
    let d = book.drawings(0);
    let s = strings(&scenes.items(&mut engine, &book, &d[0], 700.0, 420.0));
    assert!(s.iter().any(|x| x == "300"), "{s:?}");
    let d = book.drawings(1);
    let s = strings(&scenes.items(&mut engine, &book, &d[0], 700.0, 420.0));
    assert!(s.iter().any(|x| x == "Mercosur"), "{s:?}");
    let d = book.drawings(2);
    let items = scenes.items(&mut engine, &book, &d[0], 700.0, 420.0);
    assert_eq!(fills(&items), 0);
    assert!(strings(&items).iter().any(|x| x == "Japan: 120"));
}

#[test]
fn slicers_and_timelines_are_drawn_with_their_items() {
    let mut book = Workbook::open(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("../../tests/corpus/xlsx/25_slicers.xlsx"),
    )
    .unwrap();
    let mut engine = Engine::new();
    let mut scenes = DrawingScenes::default();
    let drawn = |scenes: &mut DrawingScenes, engine: &mut Engine, book: &Workbook| {
        book.drawings(1)
            .into_iter()
            .map(|d| strings(&scenes.items(engine, book, &d, 260.0, 220.0)))
            .collect::<Vec<_>>()
    };
    let s = drawn(&mut scenes, &mut engine, &book);
    for want in ["Region", "East", "North", "West"] {
        assert!(s[0].iter().any(|t| t == want), "{want} in {:?}", s[0]);
    }
    for want in ["Date", "All Periods", "MONTHS", "Jan", "2026"] {
        assert!(s[1].iter().any(|t| t == want), "{want} in {:?}", s[1]);
    }
    // A click on a button filters: the drawing follows.
    let before = scenes
        .items(&mut engine, &book, &book.drawings(1)[0], 260.0, 220.0)
        .clone();
    book.slicer_select(2, "Region", &[true, false, false])
        .unwrap();
    let after = scenes.items(&mut engine, &book, &book.drawings(1)[0], 260.0, 220.0);
    assert!(!Arc::ptr_eq(&before, &after));
}

#[test]
fn shadows_pictures_and_3d_are_drawn() {
    let theme = ChartTheme::new(None);
    let builder = Builder::default();
    let mut engine = Engine::new();
    let base = |sp: &str| {
        format!(
            r#"<xdr:sp xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships" macro=""><xdr:nvSpPr><xdr:cNvPr id="2" name="S"/><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr><a:prstGeom prst="rect"><a:avLst/></a:prstGeom>{sp}</xdr:spPr></xdr:sp>"#
        )
    };
    let none = ShapeMedia::default();
    let plain = shape_items(
        &builder,
        &mut engine,
        &theme,
        &base(r#"<a:solidFill><a:srgbClr val="4472C4"/></a:solidFill>"#),
        &none,
        100.0,
        50.0,
    );
    let fills = |items: &[Item]| count(items, |p| matches!(p, Prim::Fill { .. }));
    // An outer shadow: a fill under the shape (and blur edges).
    let shadow = shape_items(
        &builder,
        &mut engine,
        &theme,
        &base(
            r#"<a:solidFill><a:srgbClr val="4472C4"/></a:solidFill><a:effectLst><a:outerShdw blurRad="50800" dist="38100" dir="2700000"><a:srgbClr val="000000"><a:alpha val="40000"/></a:srgbClr></a:outerShdw></a:effectLst>"#,
        ),
        &none,
        100.0,
        50.0,
    );
    assert_eq!(fills(&shadow), fills(&plain) + 1);
    assert!(count(&shadow, |p| matches!(p, Prim::Stroke { .. })) >= 3);
    // Bevel and extrusion: shading over it, darker copies behind it.
    let three = shape_items(
        &builder,
        &mut engine,
        &theme,
        &base(
            r#"<a:solidFill><a:srgbClr val="4472C4"/></a:solidFill><a:sp3d extrusionH="76200"><a:bevelT/></a:sp3d>"#,
        ),
        &none,
        100.0,
        50.0,
    );
    assert!(fills(&three) > fills(&plain) + 2, "{}", fills(&three));
    assert!(three.iter().any(|i| matches!(
        &i.prim,
        Prim::Fill {
            paint: slides_scene::Paint::Linear { .. },
            ..
        }
    )));
    // A picture fill, from the bytes the drawing has.
    let pic = base(
        r#"<a:blipFill><a:blip r:embed="rId3"/><a:stretch><a:fillRect/></a:stretch></a:blipFill>"#,
    );
    let media: ShapeMedia =
        vec![("rId3".to_owned(), "png".to_owned(), Arc::from(&b"png"[..]))].into();
    let with = shape_items(&builder, &mut engine, &theme, &pic, &media, 100.0, 50.0);
    assert_eq!(count(&with, |p| matches!(p, Prim::Picture(_))), 1);
    let without = shape_items(&builder, &mut engine, &theme, &pic, &none, 100.0, 50.0);
    assert_eq!(count(&without, |p| matches!(p, Prim::Picture(_))), 0);
}

#[test]
fn patterns_and_charts_inside_groups_are_drawn() {
    let book = Workbook::open(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/corpus/xlsx/27_patterns_group_charts.xlsx"),
    )
    .unwrap();
    let mut engine = Engine::new();
    let mut scenes = DrawingScenes::default();
    let get = |name: &str| {
        book.drawings(0)
            .into_iter()
            .find(|d| d.name == name)
            .unwrap()
    };
    // A pattern: its bitmap in its two colours.
    let boxed = scenes.items(&mut engine, &book, &get("Diagonal box"), 200.0, 100.0);
    let patterns: Vec<&Paint> = boxed
        .iter()
        .filter_map(|i| match &i.prim {
            Prim::Fill { paint, .. } if matches!(paint, Paint::Pattern { .. }) => Some(paint),
            _ => None,
        })
        .collect();
    let [Paint::Pattern { fg, bg, bits, .. }] = patterns.as_slice() else {
        panic!("{patterns:?}")
    };
    assert_eq!(*bits, kantor_ooxml::pattern::bits("dkUpDiag"));
    assert_eq!(
        (fg.0, bg.0),
        ([0x44, 0x72, 0xC4, 255], [255, 255, 255, 255])
    );
    // The group draws its chart: bars (patterned too) and labels, in the
    // group's lower part (below the caption).
    let group = scenes.items(&mut engine, &book, &get("Chart group"), 400.0, 300.0);
    assert!(texts(&group) >= 5, "caption, categories and values");
    let bars = group
        .iter()
        .filter(|i| {
            matches!(&i.prim, Prim::Fill { paint: Paint::Pattern { bits, .. }, .. }
            if *bits == kantor_ooxml::pattern::bits("ltUpDiag"))
        })
        .count();
    assert_eq!(bars, 4, "one patterned bar per region");
    assert!(
        !group
            .iter()
            .any(|i| matches!(i.prim, Prim::Unsupported { .. }))
    );
    // Live: a changed cell changes the grouped chart's bars.
    let heights = |items: &[Item]| -> Vec<f32> {
        items
            .iter()
            .filter(|i| {
                matches!(
                    &i.prim,
                    Prim::Fill {
                        paint: Paint::Pattern { .. },
                        ..
                    }
                )
            })
            .filter_map(|i| match &i.prim {
                Prim::Fill { path, .. } => path.transformed(&i.transform).bounds(),
                _ => None,
            })
            .map(|b| b[3] - b[1])
            .collect()
    };
    let before = heights(&group);
    let mut book = book;
    book.set_input(0, 2, 1, "240").unwrap();
    let after = scenes.items(
        &mut engine,
        &book,
        &get_in(&book, "Chart group"),
        400.0,
        300.0,
    );
    assert_ne!(before, heights(&after));
}

fn get_in(book: &Workbook, name: &str) -> Drawing {
    book.drawings(0)
        .into_iter()
        .find(|d| d.name == name)
        .unwrap()
}

#[test]
fn pictures_are_cut_to_their_shape() {
    let part: Arc<str> = Arc::from("xl/media/image1.png");
    let data = Arc::new(vec![1, 2, 3]);
    let oval = r#"<a:prstGeom xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" prst="ellipse"/>"#;
    let clip = |shape| {
        let items = picture_items(&part, &data, [0.0; 4], shape, 120.0, 60.0);
        let Prim::Picture(p) = &items[0].prim else {
            panic!()
        };
        p.clip.clone()
    };
    assert_eq!(clip(None), None);
    let c = clip(Some(oval)).expect("cut to the ellipse");
    let b = c.bounds().unwrap();
    assert!(
        (b[2] - 120.0).abs() < 0.01 && (b[3] - 60.0).abs() < 0.01,
        "{b:?}"
    );
    assert!(
        c.segs
            .iter()
            .any(|s| matches!(s, slides_scene::geom::Seg::Cubic(..)))
    );
}

/// Pictures cut to a shape draw their outline along it (`a:ln`, theme
/// colours too), over the picture; no outline, no stroke.
#[test]
fn shaped_pictures_draw_their_outline() {
    let book = Workbook::open(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../tests/corpus/xlsx/28_shaped_pictures.xlsx"),
    )
    .unwrap();
    let mut engine = Engine::new();
    let mut scenes = DrawingScenes::default();
    let strokes = |scenes: &mut DrawingScenes, engine: &mut Engine, name: &str| {
        let d = get_in(&book, name);
        let items = scenes.items(engine, &book, &d, 200.0, 160.0);
        assert!(
            matches!(items[0].prim, Prim::Picture(_)),
            "{name}: the picture first"
        );
        items
            .iter()
            .filter_map(|i| match &i.prim {
                Prim::Stroke { path, stroke } => {
                    Some((path.transformed(&i.transform), stroke.clone()))
                }
                _ => None,
            })
            .collect::<Vec<_>>()
    };
    // The oval's outline: dark red, 3 pt, a curve round the box.
    let oval = strokes(&mut scenes, &mut engine, "Oval photo");
    assert_eq!(oval.len(), 1);
    let (path, stroke) = &oval[0];
    assert_eq!(stroke.color.0, [0xC0, 0, 0, 255]);
    assert!(
        (stroke.width - 38100.0 / 9525.0).abs() < 0.01,
        "{}",
        stroke.width
    );
    assert!(
        path.segs
            .iter()
            .any(|s| matches!(s, slides_scene::Seg::Cubic(..)))
    );
    let b = path.bounds().unwrap();
    assert!(
        (b[2] - 200.0).abs() < 0.5 && (b[3] - 160.0).abs() < 0.5,
        "{b:?}"
    );
    // The rounded one: the theme's accent 1, dashed.
    let round = strokes(&mut scenes, &mut engine, "Rounded photo");
    assert_eq!(round.len(), 1);
    assert_eq!(round[0].1.color.0, [0x44, 0x72, 0xC4, 255]);
    assert!(round[0].1.dash.is_some());
    // A rectangle's frame is drawn too.
    let framed = strokes(&mut scenes, &mut engine, "Framed photo");
    assert_eq!(framed.len(), 1);
    assert_eq!(framed[0].1.color.0, [0x40, 0x40, 0x40, 255]);
    // No outline: nothing stroked.
    assert!(strokes(&mut scenes, &mut engine, "Star photo").is_empty());
    assert!(strokes(&mut scenes, &mut engine, "No line").is_empty());
    // Outlined by the picture style only: the theme's third line style
    // (1.5 pt) in accent 2 shaded to half.
    let styled = strokes(&mut scenes, &mut engine, "Styled photo");
    assert_eq!(styled.len(), 1);
    assert_eq!(styled[0].1.color.0, [0x76, 0x3E, 0x18, 255]);
    assert!(
        (styled[0].1.width - 19050.0 / 9525.0).abs() < 0.01,
        "{}",
        styled[0].1.width
    );
    assert!(styled[0].1.dash.is_none());
    // Its own `a:ln` sets the width, the style's `lnRef` the colour.
    let wide = strokes(&mut scenes, &mut engine, "Styled wide");
    assert_eq!(wide.len(), 1);
    assert_eq!(wide[0].1.color.0, [0x70, 0xAD, 0x47, 255]);
    assert!((wide[0].1.width - 38100.0 / 9525.0).abs() < 0.01);
    // `a:noFill` wins over the style.
    assert!(strokes(&mut scenes, &mut engine, "Styled none").is_empty());
}

/// Excel anchors a shape turned by 90° by its turned box (issue #3): a
/// 100 × 50 rectangle turned 90° fills a 50 × 100 anchor, not a 100 × 50
/// box sticking out of it.
#[test]
fn shapes_turned_90_degrees_fill_their_anchor() {
    let theme = ChartTheme::new(None);
    let builder = Builder::default();
    let mut engine = Engine::new();
    let sp = |rot: u32| {
        format!(
            r#"<xdr:sp xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" macro=""><xdr:nvSpPr><xdr:cNvPr id="2" name="S"/><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr><a:xfrm rot="{rot}"><a:off x="0" y="0"/><a:ext cx="952500" cy="476250"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="4472C4"/></a:solidFill></xdr:spPr></xdr:sp>"#
        )
    };
    let bounds = |items: &[Item]| {
        let mut b = [f32::MAX, f32::MAX, f32::MIN, f32::MIN];
        for i in items {
            if let Prim::Fill { path, .. } = &i.prim {
                for s in &path.transformed(&i.transform).segs {
                    if let slides_scene::Seg::Move(q) | slides_scene::Seg::Line(q) = s {
                        b = [b[0].min(q.x), b[1].min(q.y), b[2].max(q.x), b[3].max(q.y)];
                    }
                }
            }
        }
        b
    };
    let none = ShapeMedia::default();
    for rot in [5_400_000, 16_200_000] {
        let items = shape_items(&builder, &mut engine, &theme, &sp(rot), &none, 50.0, 100.0);
        let b = bounds(&items);
        for (got, want) in b.iter().zip([0.0, 0.0, 50.0, 100.0]) {
            assert!((got - want).abs() < 0.5, "rot {rot}: {b:?}");
        }
    }
    // A group turned 90°: its own box (and its members) fill the anchor
    // turned, as the reporter's ring drawing does.
    let group = r#"<xdr:grpSp xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><xdr:nvGrpSpPr><xdr:cNvPr id="3" name="G"/><xdr:cNvGrpSpPr/></xdr:nvGrpSpPr><xdr:grpSpPr><a:xfrm rot="5400000"><a:off x="0" y="0"/><a:ext cx="952500" cy="476250"/><a:chOff x="0" y="0"/><a:chExt cx="952500" cy="476250"/></a:xfrm></xdr:grpSpPr><xdr:sp macro=""><xdr:nvSpPr><xdr:cNvPr id="4" name="R"/><xdr:cNvSpPr/></xdr:nvSpPr><xdr:spPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="952500" cy="476250"/></a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:solidFill><a:srgbClr val="4472C4"/></a:solidFill></xdr:spPr></xdr:sp></xdr:grpSp>"#;
    let items = shape_items(&builder, &mut engine, &theme, group, &none, 50.0, 100.0);
    let b = bounds(&items);
    for (got, want) in b.iter().zip([0.0, 0.0, 50.0, 100.0]) {
        assert!((got - want).abs() < 0.5, "group: {b:?}");
    }
    // A turn nearer the x axis keeps the anchor as the shape's own box.
    let items = shape_items(&builder, &mut engine, &theme, &sp(0), &none, 100.0, 50.0);
    let b = bounds(&items);
    for (got, want) in b.iter().zip([0.0, 0.0, 100.0, 50.0]) {
        assert!((got - want).abs() < 0.5, "rot 0: {b:?}");
    }
}

/// A picture turned 90° fills its anchor turned, and a flipped one is
/// mirrored in place.
#[test]
fn pictures_are_turned_and_flipped() {
    let part: Arc<str> = "p.png".into();
    let data = Arc::new(vec![0u8; 4]);
    let corners = |items: &[Item]| {
        let Prim::Picture(p) = &items[0].prim else {
            panic!("a picture");
        };
        let [x, y, w, h] = p.rect;
        let t = &items[0].transform;
        let pts = [(x, y), (x + w, y), (x, y + h), (x + w, y + h)]
            .map(|(px, py)| t.apply(slides_scene::geom::p(px, py)));
        let xs = pts.map(|q| q.x);
        let ys = pts.map(|q| q.y);
        let min = |v: [f32; 4]| v.iter().copied().fold(f32::MAX, f32::min);
        let max = |v: [f32; 4]| v.iter().copied().fold(f32::MIN, f32::max);
        ([min(xs), min(ys), max(xs), max(ys)], pts[0])
    };
    let build = |w, h| picture_items(&part, &data, [0.0; 4], None, w, h);
    let turned = Turn {
        rot: 5_400_000,
        ..Turn::default()
    };
    let items = turned_items(turned, 50.0, 100.0, build);
    let (b, _) = corners(&items);
    for (got, want) in b.iter().zip([0.0, 0.0, 50.0, 100.0]) {
        assert!((got - want).abs() < 0.01, "turned: {b:?}");
    }
    // Flipped across: the picture's top left lands at the top right.
    let flipped = Turn {
        flip_h: true,
        ..Turn::default()
    };
    let items = turned_items(flipped, 100.0, 50.0, build);
    let (b, top_left) = corners(&items);
    for (got, want) in b.iter().zip([0.0, 0.0, 100.0, 50.0]) {
        assert!((got - want).abs() < 0.01, "flipped: {b:?}");
    }
    assert!(
        (top_left.x - 100.0).abs() < 0.01 && top_left.y.abs() < 0.01,
        "{top_left:?}"
    );
    // Not turned: as drawn.
    let items = turned_items(Turn::default(), 100.0, 50.0, build);
    assert_eq!(corners(&items).0, [0.0, 0.0, 100.0, 50.0]);
}
