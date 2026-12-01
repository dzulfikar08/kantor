//! PDF pages and pictures: the page (or picture) fitted in the middle,
//! its coded areas drawn over it in their codes' colours, and drawing an
//! area to code (drag, then C or Enter as with text).

use std::path::PathBuf;
use std::sync::Arc;

use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::button::{Button, ButtonVariants as _};
use gpui_kit::component::{Disableable as _, Selectable as _, Sizable as _, h_flex, v_flex};
use gpui_kit::prelude::*;
use gpui_kit::*;
use kantor_ui::i18n::{fill, tr};
use kantor_ui::{metrics::*, tokens};
use qual_engine::{Id, Region, Source, SourceKind};

use crate::QualView;

/// Rendered pages kept at most.
const KEEP: usize = 12;

/// A page or picture as an image GPUI paints (BGRA), `width` pixels wide.
fn rgba_to_image(mut bytes: Vec<u8>, w: u32, h: u32) -> Option<Arc<RenderImage>> {
    for c in bytes.as_chunks_mut::<4>().0 {
        c.swap(0, 2);
    }
    let buf = image::RgbaImage::from_raw(w, h, bytes)?;
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(buf)])))
}

fn render(
    file: &std::path::Path,
    src: &Source,
    page: usize,
    width: u32,
) -> Option<Arc<RenderImage>> {
    match src.kind {
        SourceKind::Pdf => {
            let bytes = std::fs::read(file).ok()?;
            let doc = pdf_engine::PdfDoc::open(Arc::new(bytes), "").ok()?;
            let (pw, _) = *doc.page_sizes().get(page)?;
            let r = pdf_engine::Renderer::new(&doc).render(
                page,
                width as f32 / pw.max(1.0),
                pdf_engine::Turn(0),
            )?;
            rgba_to_image(r.rgba, r.width, r.height)
        }
        SourceKind::Picture => {
            let img = image::open(file).ok()?;
            let img = if img.width() > width {
                img.thumbnail(width, u32::MAX)
            } else {
                img
            };
            let rgba = img.to_rgba8();
            let (w, h) = rgba.dimensions();
            rgba_to_image(rgba.into_raw(), w, h)
        }
        _ => None,
    }
}

impl QualView {
    /// The file of a source: beside the project, or where it was read.
    pub(crate) fn source_path(&self, src: &Source) -> Option<PathBuf> {
        match &self.path {
            Some(p) => qual_engine::source_file(p, src),
            None => src.path.as_ref().map(PathBuf::from),
        }
        .filter(|p| p.exists())
    }

    fn page_image(&mut self, src: &Source, page: usize, width: u32) -> Option<Arc<RenderImage>> {
        let key = (src.id, page, width);
        if let Some(img) = self.page_images.get(&key) {
            return img.clone();
        }
        let img = self
            .source_path(src)
            .and_then(|f| render(&f, src, page, width));
        if self.page_images.len() >= KEEP {
            self.page_images.clear();
        }
        self.page_images.insert(key, img.clone());
        img
    }

    /// The number of pages of the shown source (1 for a picture).
    fn page_count(&self) -> usize {
        self.source
            .and_then(|s| self.project.source(s))
            .map_or(1, |s| s.sizes.len().max(1))
    }

    pub(crate) fn turn_page(&mut self, by: i32, cx: &mut Context<Self>) {
        let n = self.page_count() as i32;
        let p = (self.page as i32 + by).clamp(0, n - 1) as usize;
        if p != self.page {
            self.page = p;
            self.region_sel = None;
            cx.notify();
        }
    }

    /// Text / Pages for a PDF.
    pub(crate) fn pages_toggle(&self, cx: &mut Context<Self>) -> impl IntoElement + use<> {
        h_flex()
            .gap(SPACE_1)
            .child(
                Button::new("qual-pdf-text")
                    .label(tr("Text", "Teks"))
                    .xsmall()
                    .ghost()
                    .selected(!self.pages_mode)
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.pages_mode = false;
                        this.region_sel = None;
                        cx.notify();
                    })),
            )
            .child(
                Button::new("qual-pdf-pages")
                    .label(tr("Pages", "Halaman"))
                    .xsmall()
                    .ghost()
                    .selected(self.pages_mode)
                    .tooltip(tr(
                        "See the pages and code areas of them",
                        "Lihat halaman dan beri kode pada areanya",
                    ))
                    .on_click(cx.listener(|this, _, _, cx| {
                        // The page of the selection or the scroll position.
                        if let (Some(src), Some(layout)) = (
                            this.source.and_then(|s| this.project.source(s)),
                            this.layout.as_ref(),
                        ) {
                            let at = this.selection.as_ref().map_or_else(
                                || {
                                    let y = this.scroll;
                                    layout
                                        .paras
                                        .iter()
                                        .find(|p| p.y >= y)
                                        .map_or(0, |p| p.range.start)
                                },
                                |r| r.start,
                            );
                            this.page = src.page_of(at).unwrap_or(1) - 1;
                        }
                        this.pages_mode = true;
                        this.selection = None;
                        cx.notify();
                    })),
            )
    }

    /// The fraction of the page under a window point.
    fn page_point(&self, pos: Point<Pixels>) -> Option<(f32, f32)> {
        let b = self.page_viewport.get();
        if b.size.width <= px(0.) || b.size.height <= px(0.) {
            return None;
        }
        let x = (pos.x - b.origin.x) / b.size.width;
        let y = (pos.y - b.origin.y) / b.size.height;
        Some((x, y))
    }

    fn on_page_down(&mut self, ev: &MouseDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        window.focus(&self.focus, cx);
        let Some((x, y)) = self.page_point(ev.position) else {
            return;
        };
        self.region_drag = Some((x.clamp(0., 1.), y.clamp(0., 1.)));
        self.region_sel = None;
        cx.notify();
    }

    fn on_page_move(&mut self, ev: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        let (Some((x0, y0)), Some(MouseButton::Left)) = (self.region_drag, ev.pressed_button)
        else {
            return;
        };
        let Some((x, y)) = self.page_point(ev.position) else {
            return;
        };
        let (x, y) = (x.clamp(0., 1.), y.clamp(0., 1.));
        self.region_sel = Some(Region {
            page: self.page,
            x: x0.min(x),
            y: y0.min(y),
            w: (x - x0).abs(),
            h: (y - y0).abs(),
        });
        self.segment = None;
        cx.notify();
    }

    fn on_page_up(&mut self, ev: &MouseUpEvent, window: &mut Window, cx: &mut Context<Self>) {
        let Some((x0, y0)) = self.region_drag.take() else {
            return;
        };
        let small = self.region_sel.is_none_or(|r| r.w < 0.01 || r.h < 0.01);
        if small {
            self.region_sel = None;
            // A click: the (smallest) coded area under it.
            let Some(src) = self.source else { return };
            let page = self.page;
            let (x, y) = self.page_point(ev.position).unwrap_or((x0, y0));
            let seg = {
                let shown = self.shown();
                shown
                    .segments
                    .iter()
                    .filter(|s| s.source == src)
                    .filter_map(|s| s.region.map(|r| (s.id, r)))
                    .filter(|(_, r)| {
                        r.page == page && r.x <= x && x <= r.x + r.w && r.y <= y && y <= r.y + r.h
                    })
                    .min_by(|a, b| {
                        (a.1.w * a.1.h)
                            .partial_cmp(&(b.1.w * b.1.h))
                            .unwrap_or(std::cmp::Ordering::Equal)
                    })
                    .map(|x| x.0)
            };
            self.segment = seg;
            if let Some(s) = seg.and_then(|s| self.project.segment(s)) {
                self.code = Some(s.code);
                self.select_code_fields(window, cx);
            }
        }
        cx.notify();
    }

    pub(crate) fn render_pages(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let t = tokens(cx);
        let Some(src) = self.source.and_then(|s| self.project.source(s)).cloned() else {
            return self.render_empty(window, cx);
        };
        let pages = src.sizes.len().max(1);
        self.page = self.page.min(pages - 1);
        let page = self.page;
        let [pw, ph] = src.sizes.get(page).copied().unwrap_or([600.0, 800.0]);
        // Fit the page in the area (known from the last frame).
        let area = self.viewport.get();
        let (aw, ah) = (
            (area.size.width.max(px(500.)) - px(48.)).max(px(200.)),
            (area.size.height.max(px(400.)) - px(32.)).max(px(200.)),
        );
        let scale = (aw / px(pw)).min(ah / px(ph));
        let (w, h) = (px(pw) * scale, px(ph) * scale);
        let device = (f32::from(w) * window.scale_factor()).round().max(1.0) as u32;
        let image = self.page_image(&src, page, device);
        let missing = image.is_none();
        // Coded areas of this page, as the filter shows them.
        let areas: Vec<(Id, Id, Region)> = self
            .shown()
            .segments
            .iter()
            .filter(|s| s.source == src.id)
            .filter_map(|s| {
                s.region
                    .filter(|r| r.page == page)
                    .map(|r| (s.id, s.code, r))
            })
            .collect();
        let labels: Vec<(Region, Hsla, SharedString, bool)> = areas
            .iter()
            .map(|&(seg, code, r)| {
                let active = self.segment == Some(seg)
                    || (self.segment.is_none() && self.code == Some(code));
                (
                    r,
                    self.color_of(code),
                    self.project
                        .code(code)
                        .map(|c| c.name.clone())
                        .unwrap_or_default()
                        .into(),
                    active,
                )
            })
            .collect();
        let sel = self.region_sel.filter(|r| r.page == page);
        let accent = t.accent;
        let paper = t.paper;
        let font = window.text_style().font();
        let page_bounds = self.page_viewport.clone();
        let area_bounds = self.viewport.clone();
        let entity = cx.entity().downgrade();
        let page_canvas = canvas(
            move |bounds, _, _| page_bounds.set(bounds),
            move |bounds, _, window, cx| {
                window.paint_quad(gpui_kit::fill(bounds, paper));
                if let Some(img) = &image {
                    let _ = window.paint_image(
                        bounds,
                        bounds,
                        Corners::default(),
                        img.clone(),
                        0,
                        false,
                    );
                }
                let at = |r: &Region| {
                    Bounds::new(
                        point(
                            bounds.origin.x + bounds.size.width * r.x,
                            bounds.origin.y + bounds.size.height * r.y,
                        ),
                        size(bounds.size.width * r.w, bounds.size.height * r.h),
                    )
                };
                let ts = window.text_system().clone();
                for (r, color, name, active) in &labels {
                    let b = at(r);
                    window.paint_quad(gpui_kit::fill(
                        b,
                        color.opacity(if *active { 0.28 } else { 0.16 }),
                    ));
                    window.paint_quad(
                        outline(b, *color, BorderStyle::Solid).border_widths(if *active {
                            px(3.)
                        } else {
                            px(2.)
                        }),
                    );
                    let run = TextRun {
                        len: name.len(),
                        font: Font {
                            weight: FontWeight::SEMIBOLD,
                            ..font.clone()
                        },
                        color: gpui_kit::white(),
                        background_color: None,
                        underline: None,
                        strikethrough: None,
                    };
                    let line = ts.shape_line(name.clone(), px(11.), &[run], None);
                    let tag = Bounds::new(b.origin, size(line.width + px(8.), px(16.)));
                    window.paint_quad(gpui_kit::fill(tag, *color));
                    let _ = line.paint(
                        point(b.origin.x + px(4.), b.origin.y + px(1.)),
                        px(14.),
                        TextAlign::Left,
                        None,
                        window,
                        cx,
                    );
                }
                if let Some(r) = &sel {
                    let b = at(r);
                    window.paint_quad(gpui_kit::fill(b, accent.opacity(0.12)));
                    window.paint_quad(outline(b, accent, BorderStyle::Solid).border_widths(px(2.)));
                }
            },
        )
        .size_full();
        // The area's size, for fitting the page at the next frame.
        let measure = canvas(
            move |bounds, _, cx| {
                let old = area_bounds.replace(bounds);
                if old.size != bounds.size {
                    let entity = entity.clone();
                    cx.defer(move |cx| {
                        let _ = entity.update(cx, |_, cx| cx.notify());
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_full();
        let header = h_flex()
            .h(px(34.))
            .px(SPACE_6)
            .gap(SPACE_4)
            .border_b_1()
            .border_color(t.border)
            .bg(t.chrome)
            .child(
                div()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(src.name.clone()),
            )
            .child(div().flex_1())
            .when(pages > 1, |d| {
                d.child(
                    Button::new("qual-page-prev")
                        .icon(Lucide::ChevronsLeft)
                        .xsmall()
                        .ghost()
                        .disabled(page == 0)
                        .on_click(cx.listener(|this, _, _, cx| this.turn_page(-1, cx))),
                )
                .child(
                    div()
                        .text_size(FONT_SMALL)
                        .text_color(t.fg_muted)
                        .child(fill(
                            tr("Page {} of {}", "Halaman {} dari {}"),
                            &[&(page + 1), &pages],
                        )),
                )
                .child(
                    Button::new("qual-page-next")
                        .icon(Lucide::ChevronsRight)
                        .xsmall()
                        .ghost()
                        .disabled(page + 1 >= pages)
                        .on_click(cx.listener(|this, _, _, cx| this.turn_page(1, cx))),
                )
            })
            .child(
                div()
                    .text_size(FONT_SMALL)
                    .text_color(t.fg_muted)
                    .child(fill(
                        tr("{} areas coded", "{} area berkode"),
                        &[&areas.len()],
                    )),
            )
            .when(src.kind == SourceKind::Pdf && !src.is_scanned(), |d| {
                d.child(self.pages_toggle(cx))
            });
        // A scanned PDF (or scanned pages of one): say why there's no text.
        let no_text = src.pages_without_text();
        let scan_note = (src.is_scanned() || no_text.contains(&page)).then(|| {
            h_flex()
                .px(SPACE_6)
                .py(SPACE_2)
                .gap(SPACE_3)
                .border_b_1()
                .border_color(t.border)
                .bg(t.surface)
                .text_size(FONT_SMALL)
                .text_color(t.fg_muted)
                .child(
                    gpui_kit::component::Icon::new(Lucide::ScanText)
                        .with_size(ICON_SM)
                        .text_color(t.fg_muted),
                )
                .child(div().flex_1().min_w_0().child(if src.is_scanned() {
                    tr(
                        "A scanned PDF: it has no text, so code areas of its pages. Kantor doesn’t recognise text in scans; a PDF with recognised text (from the scanner’s or Acrobat’s OCR) can be coded as text.",
                        "PDF hasil pindai: tidak ada teksnya, jadi beri kode pada area halamannya. Kantor tidak mengenali teks pada hasil pindai; PDF yang teksnya sudah dikenali (OCR pemindai atau Acrobat) dapat dikode sebagai teks.",
                    )
                } else {
                    tr(
                        "This page is scanned (no text): code areas of it.",
                        "Halaman ini hasil pindai (tanpa teks): beri kode pada areanya.",
                    )
                }))
        });
        let hint = div()
            .absolute()
            .bottom(SPACE_6)
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(
                div()
                    .px(SPACE_5)
                    .py(SPACE_2)
                    .rounded(RADIUS_MD)
                    .bg(t.elevated)
                    .border_1()
                    .border_color(t.border)
                    .text_size(FONT_SMALL)
                    .text_color(t.fg_muted)
                    .child(if self.region_sel.is_some() {
                        tr("C or Enter: code this area", "C atau Enter: beri kode pada area ini")
                    } else if missing {
                        tr(
                            "The file isn’t where it was: put it beside the project to see it.",
                            "Berkas tidak ada di tempatnya: letakkan di samping proyek untuk melihatnya.",
                        )
                    } else {
                        tr(
                            "Drag over the page to mark an area to code",
                            "Seret di atas halaman untuk menandai area yang akan diberi kode",
                        )
                    }),
            );
        let picker = self.render_picker(cx);
        v_flex()
            .size_full()
            .child(header)
            .children(scan_note)
            .child(
                div()
                    .id("qual-pages")
                    .flex_1()
                    .min_h_0()
                    .relative()
                    .overflow_hidden()
                    .bg(t.bg)
                    .flex()
                    .justify_center()
                    .pt(SPACE_6)
                    .child(measure)
                    .child(
                        div()
                            .id("qual-page")
                            .w(w)
                            .h(h)
                            .flex_shrink_0()
                            .shadow_md()
                            .cursor(CursorStyle::Crosshair)
                            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_page_down))
                            .on_mouse_move(cx.listener(Self::on_page_move))
                            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_page_up))
                            .child(page_canvas),
                    )
                    .child(hint)
                    .children(picker),
            )
            .into_any_element()
    }
}
