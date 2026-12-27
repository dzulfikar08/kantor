//! Slide → [`SlideScene`].

use std::cell::RefCell;
use std::collections::HashMap;
use std::sync::Arc;

use docs_layout::Engine;
use slides_engine::frame::{ChartRef, Frame, FrameContent, Group, Vert, compose};
use slides_engine::{
    EMU_PER_PX, Fill, Layer, LineStyle, Presentation, RenderShape, RenderText, Rgb, Shape,
    ShapeKind, Xfrm,
};

use crate::geom::{Affine, P, Path, PathFill, p, shape_outline};
use crate::paint::{Head, arrow_inset, arrowhead, dash_array, fill_paint, rgba};
use crate::text::{LaidText, TextCache, glyph_runs};
use crate::{FillRule, Item, Paint, Picture, Prim, SlideScene, Stroke, Text};

/// What to draw besides the slide itself.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Options {
    /// Prompts ("Click to add title") and dashed outlines in empty
    /// placeholders (the editor's canvas).
    pub prompts: bool,
    /// A slide shape drawn at another position (live drag).
    pub preview: Option<(usize, Xfrm)>,
    /// A slide shape being edited: its own (possibly empty) text, no prompt.
    pub editing: Option<usize>,
}

/// Builds scenes, caching text layouts and picture bytes.
#[derive(Default)]
pub struct Builder {
    pub texts: TextCache,
    bytes: RefCell<HashMap<String, Option<Arc<Vec<u8>>>>>,
    /// SmartArt drawings by data part.
    diagrams: RefCell<HashMap<String, Option<Arc<Group>>>>,
    /// Chart items by chart part, master and frame size.
    charts: RefCell<HashMap<ChartKey, Option<Arc<Vec<Item>>>>>,
}

type ChartKey = (String, String, u32, u32);

pub(crate) fn px(emu: i64) -> f32 {
    emu as f32 / EMU_PER_PX
}

/// Shape box → slide px: flip in the box, turn about its centre, place.
pub fn shape_transform(x: &Xfrm) -> Affine {
    let (w, h) = (px(x.cx), px(x.cy));
    let flip = Affine::scale(
        if x.flip_h { -1.0 } else { 1.0 },
        if x.flip_v { -1.0 } else { 1.0 },
    );
    Affine::translate(-w / 2.0, -h / 2.0)
        .then(flip)
        .then(Affine::rotate(x.angle() as f32))
        .then(Affine::translate(px(x.x) + w / 2.0, px(x.y) + h / 2.0))
}

/// Shape box → slide px for its text: turned, never flipped.
pub fn text_transform(x: &Xfrm) -> Affine {
    let (w, h) = (px(x.cx), px(x.cy));
    Affine::translate(-w / 2.0, -h / 2.0)
        .then(Affine::rotate(x.angle() as f32))
        .then(Affine::translate(px(x.x) + w / 2.0, px(x.y) + h / 2.0))
}

impl Builder {
    pub fn new() -> Self {
        Self::default()
    }

    /// Text placement of a resolved body inside `xfrm` (cached layout).
    pub fn place(&self, engine: &mut Engine, t: &RenderText, xfrm: &Xfrm) -> LaidText {
        self.texts.place(engine, t, xfrm)
    }

    fn bytes(&self, pres: &Presentation, part: &str) -> Option<Arc<Vec<u8>>> {
        if let Some(b) = self.bytes.borrow().get(part) {
            return b.clone();
        }
        let b = pres.part_bytes(part);
        let mut cache = self.bytes.borrow_mut();
        if cache.len() > 256 {
            cache.clear();
        }
        cache.insert(part.to_owned(), b.clone());
        b
    }

    /// Forget cached picture bytes (the presentation was replaced).
    pub fn clear_pictures(&self) {
        self.bytes.borrow_mut().clear();
        self.diagrams.borrow_mut().clear();
        self.charts.borrow_mut().clear();
    }

    /// A chart part's items in a `w` × `h` frame (cached).
    fn chart(
        &self,
        engine: &mut Engine,
        pres: &Presentation,
        slide: usize,
        part: &str,
        w: f32,
        h: f32,
    ) -> Option<Arc<Vec<Item>>> {
        // Data edited in Kantor changes the version (and isn't cached by
        // part name).
        let version = pres.chart_version(part);
        let key = (
            format!("{part}#{version}"),
            pres.master_of(slide).part.clone(),
            w.to_bits(),
            h.to_bits(),
        );
        if let Some(c) = self.charts.borrow().get(&key) {
            return c.clone();
        }
        let bytes = if version == 0 {
            self.bytes(pres, part)
        } else {
            pres.part_bytes(part)
        };
        let items = bytes.and_then(|xml| {
            crate::chart::chart_items(engine, &xml, &pres.color_ctx(slide), w, h).map(Arc::new)
        });
        let mut cache = self.charts.borrow_mut();
        if cache.len() > 128 {
            cache.clear();
        }
        cache.insert(key, items.clone());
        items
    }

    /// Everything drawn on slide `slide`.
    pub fn slide(
        &self,
        engine: &mut Engine,
        pres: &Presentation,
        slide: usize,
        opts: &Options,
    ) -> SlideScene {
        let (w, h) = (px(pres.size.cx), px(pres.size.cy));
        let mut items = Vec::new();
        let bg = pres.background_fill(slide);
        self.background(pres, &bg, w, h, &mut items);
        let mut list = pres.render_list(slide, opts.prompts);
        if let Some(i) = opts.editing
            && opts.prompts
        {
            // The edited placeholder shows its own text, even when empty.
            let own = pres.render_list(slide, false);
            if let (Some(a), Some(b)) = (
                list.iter_mut().find(|r| r.layer == Layer::Slide(i)),
                own.into_iter().find(|r| r.layer == Layer::Slide(i)),
            ) {
                a.text = b.text;
            }
        }
        for r in &list {
            let xfrm = match (r.layer, opts.preview) {
                (Layer::Slide(i), Some((j, x))) if i == j => x,
                _ => r.xfrm,
            };
            self.shape(engine, pres, slide, r, &xfrm, opts.prompts, &mut items);
        }
        SlideScene {
            width: w,
            height: h,
            background: pres.background(slide),
            items,
            hidden: pres.slide(slide).hidden,
        }
    }

    fn background(&self, pres: &Presentation, fill: &Fill, w: f32, h: f32, out: &mut Vec<Item>) {
        let rect = Path::rect(0.0, 0.0, w, h);
        match fill {
            Fill::Picture(b) => {
                // Pictures may be transparent: white below, as PowerPoint.
                out.push(Item {
                    layer: None,
                    transform: Affine::IDENTITY,
                    prim: Prim::Fill {
                        path: rect.clone(),
                        paint: Paint::Solid(rgba(Rgb([255, 255, 255]), 255)),
                        rule: FillRule::NonZero,
                    },
                });
                if let Some(pic) = self.blip(pres, b, [0.0, 0.0, w, h], None) {
                    out.push(Item {
                        layer: None,
                        transform: Affine::IDENTITY,
                        prim: Prim::Picture(pic),
                    });
                }
            }
            f => {
                let paint = fill_paint(f, PathFill::Norm, w, h, &Affine::IDENTITY)
                    .unwrap_or(Paint::Solid(rgba(Rgb([255, 255, 255]), 255)));
                out.push(Item {
                    layer: None,
                    transform: Affine::IDENTITY,
                    prim: Prim::Fill {
                        path: rect,
                        paint,
                        rule: FillRule::NonZero,
                    },
                });
            }
        }
    }

    pub(crate) fn blip(
        &self,
        pres: &Presentation,
        b: &slides_engine::BlipFill,
        rect: [f32; 4],
        clip: Option<Path>,
    ) -> Option<Picture> {
        let part = b.part.as_deref()?;
        let data = self.bytes(pres, part)?;
        Some(Picture {
            part: Arc::from(part),
            data,
            rect,
            crop: b.crop.map(|v| v as f32 / 100_000.0),
            alpha: b.alpha as f32 / 255.0,
            clip,
        })
    }

    #[allow(clippy::too_many_arguments)]
    fn shape(
        &self,
        engine: &mut Engine,
        pres: &Presentation,
        slide: usize,
        r: &RenderShape,
        xfrm: &Xfrm,
        editor: bool,
        out: &mut Vec<Item>,
    ) {
        let outline = editor && r.is_empty_placeholder();
        let d = Draw {
            slide,
            layer: Some(r.layer),
        };
        self.draw(
            engine,
            pres,
            d,
            r.shape,
            xfrm,
            r.text.as_ref(),
            outline,
            out,
        );
    }

    /// One shape at `xfrm` with its resolved text.
    #[allow(clippy::too_many_arguments)]
    fn draw(
        &self,
        engine: &mut Engine,
        pres: &Presentation,
        d: Draw,
        shape: &Shape,
        xfrm: &Xfrm,
        text: Option<&RenderText>,
        outline: bool,
        out: &mut Vec<Item>,
    ) {
        let layer = d.layer;
        let (w, h) = (px(xfrm.cx), px(xfrm.cy));
        let t = shape_transform(xfrm);
        let push = |out: &mut Vec<Item>, prim: Prim| {
            out.push(Item {
                layer,
                transform: t,
                prim,
            })
        };
        let look = &shape.look;
        // The fill and line as shown: edits in Kantor replace what was read.
        let fill = if let (Some(slides_engine::Paint::Pattern { .. }), Some(f)) =
            (&shape.paint.fill, &look.fill_as_read)
        {
            f.clone()
        } else if shape.paint.fill.is_some() {
            look.fill.map_or(Fill::None, |c| Fill::Solid(c, 255))
        } else {
            look.fill_as_read
                .clone()
                .or_else(|| look.fill.map(|c| Fill::Solid(c, 255)))
                .unwrap_or(Fill::None)
        };
        let line = look.line.map(|(c, wd)| {
            let style = &look.line_style;
            let alpha = if shape.paint.line.is_some() {
                255
            } else {
                style.alpha
            };
            (rgba(c, alpha), (wd as f32 / EMU_PER_PX).max(0.0), style)
        });
        match &shape.kind {
            ShapeKind::Shape { .. } => {
                let outline = shape_outline(shape, w, h);
                for sp in outline.iter().filter(|s| s.fill != PathFill::None) {
                    match &fill {
                        Fill::Picture(b) => {
                            if let Some(pic) =
                                self.blip(pres, b, [0.0, 0.0, w, h], Some(sp.path.clone()))
                            {
                                push(out, Prim::Picture(pic));
                            }
                        }
                        f => {
                            if let Some(paint) = fill_paint(f, sp.fill, w, h, &t) {
                                push(
                                    out,
                                    Prim::Fill {
                                        path: sp.path.clone(),
                                        paint,
                                        rule: FillRule::EvenOdd,
                                    },
                                );
                            }
                        }
                    }
                }
                if let Some((color, width, style)) = &line
                    && *width > 0.0
                {
                    let stroked: Vec<Path> = outline
                        .iter()
                        .filter(|s| s.stroke)
                        .map(|s| s.path.clone())
                        .collect();
                    strokes(stroked, *color, *width, style, &mut |prim| push(out, prim));
                }
            }
            ShapeKind::Picture { part, .. } => {
                let clip = crate::geom::picture_clip(shape, w, h);
                if let Some(paint) = fill_paint(&fill, PathFill::Norm, w, h, &t) {
                    push(
                        out,
                        Prim::Fill {
                            path: clip.clone().unwrap_or_else(|| Path::rect(0.0, 0.0, w, h)),
                            paint,
                            rule: FillRule::NonZero,
                        },
                    );
                }
                let pic = part.as_deref().and_then(|part| {
                    let data = self.bytes(pres, part)?;
                    Some(Picture {
                        part: Arc::from(part),
                        data,
                        rect: [0.0, 0.0, w, h],
                        crop: look.picture.crop.map(|v| v as f32 / 100_000.0),
                        alpha: look.picture.alpha as f32 / 255.0,
                        clip: clip.clone(),
                    })
                });
                match pic {
                    Some(pic) => push(out, Prim::Picture(pic)),
                    None => push(out, Prim::Unsupported { w, h }),
                }
                if let Some((color, width, style)) = &line
                    && *width > 0.0
                {
                    let rect = picture_lines(shape, w, h);
                    strokes(rect, *color, *width, style, &mut |prim| push(out, prim));
                }
            }
            ShapeKind::Other { frame, .. } => {
                let own = shape.xfrm.unwrap_or(*xfrm);
                if !self.frame(engine, pres, d, frame, &own, xfrm, out) {
                    push(out, Prim::Unsupported { w, h });
                }
            }
        }
        let tt = text_transform(xfrm);
        if outline {
            out.push(Item {
                layer,
                transform: tt,
                prim: Prim::PlaceholderOutline { w, h },
            });
        }
        if let Some(text) = text {
            if let Some(warp) = shape.text.as_ref().and_then(|t| t.body.warp)
                && self.word_art(engine, shape, text, warp, xfrm, layer, out)
            {
                return;
            }
            let local = Xfrm::new(0, 0, xfrm.cx, xfrm.cy);
            self.push_text(engine, text, &local, &tt, layer, out);
        }
    }

    /// Text bent into a shape ([`crate::word_art`]), with its shadow and
    /// outline. `false` if there is nothing to draw.
    #[allow(clippy::too_many_arguments)]
    fn word_art(
        &self,
        engine: &mut Engine,
        shape: &Shape,
        text: &RenderText,
        warp: &str,
        xfrm: &Xfrm,
        layer: Option<Layer>,
        out: &mut Vec<Item>,
    ) -> bool {
        let flat = RenderText {
            wrap: false,
            ..text.clone()
        };
        let laid = self.texts.layout(engine, &flat, xfrm);
        let [l, t, r, b] = text.insets;
        let (w, h) = (px(xfrm.cx - l - r), px(xfrm.cy - t - b));
        let letters = crate::word_art::bend(&glyph_runs(&laid), warp, w, h);
        if letters.is_empty() {
            return false;
        }
        let at = Affine::translate(px(l), px(t)).then(shape_transform(xfrm));
        let mut push = |transform: Affine, prim: Prim| {
            out.push(Item {
                layer,
                transform,
                prim,
            })
        };
        let fill = |path: &Path, color| Prim::Fill {
            path: path.clone(),
            paint: Paint::Solid(color),
            rule: FillRule::NonZero,
        };
        if let Some(s) = shape.look.effects.shadow {
            let a = (s.dir as f32 / 60_000.0).to_radians();
            let d = px(s.dist);
            let off = at.then(Affine::translate(d * a.cos(), d * a.sin()));
            for l in &letters {
                push(off, fill(&l.path, rgba(s.color, s.alpha)));
            }
        }
        let line = shape
            .text
            .iter()
            .flat_map(|t| &t.paras)
            .flat_map(|p| &p.runs)
            .find_map(|r| r.props.shown_line);
        for l in &letters {
            push(at, fill(&l.path, l.color));
            if let Some((color, width)) = line.filter(|l| l.1 > 0) {
                push(
                    at,
                    Prim::Stroke {
                        path: l.path.clone(),
                        stroke: Stroke {
                            width: px(width),
                            color: rgba(color, 255),
                            dash: None,
                            cap: slides_engine::LineCap::Round,
                            join: slides_engine::LineJoin::Round,
                        },
                    },
                );
            }
        }
        true
    }

    /// The content of a group or graphic frame drawn at `xfrm` (`own` is
    /// its box as read). `false` if there's nothing Kantor can draw.
    #[allow(clippy::too_many_arguments)]
    fn frame(
        &self,
        engine: &mut Engine,
        pres: &Presentation,
        d: Draw,
        frame: &Frame,
        own: &Xfrm,
        xfrm: &Xfrm,
        out: &mut Vec<Item>,
    ) -> bool {
        match frame.get() {
            Some(FrameContent::Group(g)) => {
                self.group(engine, pres, d, g, &g.child_box, xfrm, out);
                true
            }
            Some(FrameContent::Table(t)) => {
                // Being resized: columns and rows scale with the frame.
                if (xfrm.cx, xfrm.cy) != (own.cx, own.cy) && own.cx > 0 && own.cy > 0 {
                    let t = t.scaled(xfrm.cx.max(1), xfrm.cy.max(1));
                    return self.table(engine, pres, d, &t, xfrm, out);
                }
                self.table(engine, pres, d, t, xfrm, out)
            }
            Some(FrameContent::Diagram(dg)) => {
                if let Some(dd) = &dg.drawing {
                    // Read with the file (and edited in Kantor): drawn in the
                    // frame's size when read.
                    self.group(engine, pres, d, &dd.group, &dd.group.child_box, xfrm, out);
                    return true;
                }
                let Some(key) = dg.data.clone() else {
                    return false;
                };
                let cached = self.diagrams.borrow().get(&key).cloned();
                let g = match cached {
                    Some(g) => g,
                    None => {
                        let g = pres.diagram_drawing(d.slide, dg).map(Arc::new);
                        self.diagrams.borrow_mut().insert(key, g.clone());
                        g
                    }
                };
                let Some(g) = g else { return false };
                // The drawing is in the frame's own space.
                let space = Xfrm::new(0, 0, own.cx, own.cy);
                self.group(engine, pres, d, &g, &space, xfrm, out);
                true
            }
            Some(FrameContent::Chart(c)) => self.chart_frame(engine, pres, d, c, xfrm, out),
            None => false,
        }
    }

    /// Charts, from the chart part's cached values ([`crate::chart`]);
    /// `false` (uncommon chart types, a missing part) keeps the placeholder.
    #[allow(clippy::too_many_arguments)]
    fn chart_frame(
        &self,
        engine: &mut Engine,
        pres: &Presentation,
        d: Draw,
        chart: &ChartRef,
        xfrm: &Xfrm,
        out: &mut Vec<Item>,
    ) -> bool {
        let Some(part) = chart.part.as_deref() else {
            return false;
        };
        let (w, h) = (px(xfrm.cx), px(xfrm.cy));
        let Some(items) = self.chart(engine, pres, d.slide, part, w, h) else {
            return false;
        };
        let t = shape_transform(xfrm);
        out.extend(items.iter().map(|i| Item {
            layer: d.layer,
            transform: i.transform.then(t),
            prim: i.prim.clone(),
        }));
        true
    }

    /// The children of a group (child space `space`) drawn into `xfrm`.
    #[allow(clippy::too_many_arguments)]
    fn group(
        &self,
        engine: &mut Engine,
        pres: &Presentation,
        d: Draw,
        g: &Group,
        space: &Xfrm,
        xfrm: &Xfrm,
        out: &mut Vec<Item>,
    ) {
        for (i, child) in g.children.iter().enumerate() {
            let Some(own) = child.xfrm else { continue };
            // Unmodelled content (ink) isn't drawn.
            if matches!(&child.kind, ShapeKind::Other { frame, .. } if frame.get().is_none()) {
                continue;
            }
            let at = compose(xfrm, space, &own);
            match g.text_boxes.get(i).copied().flatten() {
                Some(tb) => {
                    // SmartArt: the text has its own box.
                    let tx = compose(xfrm, space, &tb);
                    self.draw(engine, pres, d, child, &at, None, false, out);
                    if let Some(text) = pres.shape_text(d.slide, child, &tx, true) {
                        let local = Xfrm::new(0, 0, tx.cx, tx.cy);
                        self.push_text(engine, &text, &local, &text_transform(&tx), d.layer, out);
                    }
                }
                None => {
                    let text = pres.shape_text(d.slide, child, &at, false);
                    self.draw(engine, pres, d, child, &at, text.as_ref(), false, out);
                }
            }
        }
    }

    /// Text laid out in `bx` (EMU, in the coordinates `base` maps to slide
    /// px), turned a quarter for vertical text.
    pub(crate) fn push_text(
        &self,
        engine: &mut Engine,
        text: &RenderText,
        bx: &Xfrm,
        base: &Affine,
        layer: Option<Layer>,
        out: &mut Vec<Item>,
    ) {
        let (x, y, w, h) = (px(bx.x), px(bx.y), px(bx.cx), px(bx.cy));
        let (laid, transform) = match text.vert {
            Vert::Horz => {
                let laid = self
                    .texts
                    .place(engine, text, &Xfrm::new(0, 0, bx.cx, bx.cy));
                (laid, Affine::translate(x, y).then(*base))
            }
            v => {
                // Laid out in the box turned a quarter: its insets turn too.
                let [l, t, r, b] = text.insets;
                let (insets, angle) = if v.is_down() {
                    ([t, r, b, l], std::f32::consts::FRAC_PI_2)
                } else {
                    ([b, l, t, r], -std::f32::consts::FRAC_PI_2)
                };
                let turned = RenderText {
                    insets,
                    ..text.clone()
                };
                let laid = self
                    .texts
                    .place(engine, &turned, &Xfrm::new(0, 0, bx.cy, bx.cx));
                let t = Affine::translate(-h / 2.0, -w / 2.0)
                    .then(Affine::rotate(angle))
                    .then(Affine::translate(x + w / 2.0, y + h / 2.0))
                    .then(*base);
                (laid, t)
            }
        };
        let mut runs = glyph_runs(&laid.layout);
        let origin = p(laid.dx, laid.dy);
        if text.vert == Vert::Mongolian {
            // Lines stack left to right: each line's place across the box
            // mirrored (the box is `w` px across, the layout's height).
            mirror_lines(&mut runs, &laid.layout, w, laid.dy);
        }
        if matches!(text.vert, Vert::EaDown | Vert::Mongolian | Vert::Stacked) {
            // East Asian vertical text: CJK characters (all characters when
            // stacked) stand upright, each turned back about its centre;
            // characters the font has vertical forms of (brackets, ー) take
            // them and stand upright too.
            let all = text.vert == Vert::Stacked;
            let (upright, kept) = upright_glyphs(runs, all);
            runs = kept;
            for (run, substituted) in upright {
                let g = &run.run.glyphs[0];
                let size = run.run.font_size;
                // The centre of the glyph's em box (ideographic: 0.88 em
                // above the baseline to 0.12 below).
                let c = p(
                    origin.x + g.x + g.advance / 2.0,
                    origin.y + g.y - size * 0.38,
                );
                // Ideographic commas and full stops sit at the top right
                // of their em box in vertical text (bottom left across):
                // up and right on the slide is back along the line and
                // against the line advance here.
                let (sx, sy) = match run.sample().chars().next() {
                    // A vertical form is already placed by the font.
                    Some('、' | '。' | '，' | '．') if !substituted => {
                        (-size * 0.6, -size * 0.6)
                    }
                    _ => (0.0, 0.0),
                };
                let back = Affine::translate(-c.x, -c.y)
                    .then(Affine::rotate(-std::f32::consts::FRAC_PI_2))
                    .then(Affine::translate(c.x + sx, c.y + sy))
                    .then(transform);
                out.push(Item {
                    layer,
                    transform: snap(back),
                    prim: Prim::Text(Text {
                        origin,
                        runs: vec![run],
                    }),
                });
            }
        }
        if !runs.is_empty() {
            out.push(Item {
                layer,
                transform,
                prim: Prim::Text(Text { origin, runs }),
            });
        }
        // Lines equations draw (fraction bars, radicals, boxes), and
        // strikethrough.
        let rules = laid.layout.paged.tab_rules(0);
        for r in rules.iter().chain(&laid.layout.strikes) {
            let [x, y, w, h] = r.rect;
            out.push(Item {
                layer,
                transform,
                prim: Prim::Fill {
                    path: Path::rect(origin.x + x, origin.y + y, w.max(0.5), h.max(0.5)),
                    paint: Paint::Solid(r.color),
                    rule: FillRule::NonZero,
                },
            });
        }
    }
}

/// An affine with float noise in its turn removed (a quarter turn and its
/// inverse leave ~1e-8 behind), so upright text is drawn as such.
fn snap(mut t: Affine) -> Affine {
    for v in [&mut t.a, &mut t.b, &mut t.c, &mut t.d] {
        if v.abs() < 1e-5 {
            *v = 0.0;
        }
        for k in [-1.0f32, 1.0] {
            if (*v - k).abs() < 1e-5 {
                *v = k;
            }
        }
    }
    t
}

/// `mongolianVert`: move each run's line to the mirrored place across
/// the text box (`across` px; `dy` the layout's offset in it), so the first
/// line is on the left once turned.
fn mirror_lines(
    runs: &mut [crate::TextRun],
    layout: &crate::text::TextLayout,
    across: f32,
    dy: f32,
) {
    let Some(page) = layout.paged.pages.first() else {
        return;
    };
    for tr in runs {
        let b = tr.run.baseline;
        let Some(line) = page
            .lines
            .iter()
            .find(|l| b >= l.top - 0.01 && b <= l.top + l.height + 0.01)
        else {
            continue;
        };
        let moved = across - 2.0 * dy - line.top - line.height;
        let delta = moved - line.top;
        tr.run.baseline += delta;
        for g in &mut tr.run.glyphs {
            g.y += delta;
        }
    }
}

/// Split glyph runs into single-glyph runs of the glyphs that stand
/// upright in vertical text (every glyph if `all`), each with whether it
/// was swapped for the font's vertical form, and the runs of the rest (in
/// pieces, so each piece keeps its glyphs in order).
fn upright_glyphs(
    runs: Vec<crate::TextRun>,
    all: bool,
) -> (Vec<(crate::TextRun, bool)>, Vec<crate::TextRun>) {
    let mut up = Vec::new();
    let mut kept = Vec::new();
    for tr in runs {
        let first = |g: &docs_layout::PositionedGlyph| {
            tr.text
                .get(g.cluster.clone())
                .and_then(|s| s.chars().next())
        };
        // The font's vertical form of a glyph of East Asian text.
        let vertical = |g: &docs_layout::PositionedGlyph| {
            first(g)
                .filter(|c| *c as u32 >= 0x2000)
                .and_then(|_| crate::vert::vertical_glyph(&tr.run.font, g.id))
        };
        let is_up = |g: &docs_layout::PositionedGlyph| {
            all || first(g).is_some_and(slides_engine::frame::upright_in_vertical)
                || vertical(g).is_some()
        };
        if !tr.run.glyphs.iter().any(&is_up) {
            kept.push(tr);
            continue;
        }
        let mut rest: Vec<docs_layout::PositionedGlyph> = Vec::new();
        let flush = |rest: &mut Vec<docs_layout::PositionedGlyph>,
                     kept: &mut Vec<crate::TextRun>| {
            if rest.is_empty() {
                return;
            }
            let mut r = tr.clone();
            let glyphs = std::mem::take(rest);
            r.run.origin_x = glyphs[0].x;
            r.run.advance = glyphs.iter().map(|g| g.advance).sum();
            r.run.text_range = glyphs[0]
                .cluster
                .start
                .min(glyphs[glyphs.len() - 1].cluster.start)
                ..glyphs[0]
                    .cluster
                    .end
                    .max(glyphs[glyphs.len() - 1].cluster.end);
            r.run.glyphs = glyphs;
            kept.push(r);
        };
        for g in &tr.run.glyphs {
            if is_up(g) {
                flush(&mut rest, &mut kept);
                let mut r = tr.clone();
                r.run.origin_x = g.x;
                r.run.advance = g.advance;
                r.run.underline = None;
                r.run.text_range = g.cluster.clone();
                let mut g2 = g.clone();
                let v = vertical(g);
                if let Some(id) = v {
                    g2.id = id;
                }
                r.run.glyphs = vec![g2];
                up.push((r, v.is_some()));
            } else {
                rest.push(g.clone());
            }
        }
        flush(&mut rest, &mut kept);
    }
    (up, kept)
}

/// Where a shape is drawn from: the slide (for its master, rels and
/// text styles) and the layer its items belong to.
#[derive(Clone, Copy)]
pub(crate) struct Draw {
    pub slide: usize,
    pub layer: Option<Layer>,
}

/// The strokes of `paths` (and their arrowheads: the head on the first
/// open path's start, the tail on the last one's end).
pub(crate) fn strokes(
    mut paths: Vec<Path>,
    color: crate::Rgba,
    width: f32,
    style: &LineStyle,
    push: &mut dyn FnMut(Prim),
) {
    let stroke = Stroke {
        width,
        color,
        dash: dash_array(style, width),
        cap: style.cap,
        join: style.join,
    };
    let mut heads: Vec<(P, P, slides_engine::Arrow)> = Vec::new();
    if let Some(a) = style.head
        && let Some(first) = paths.iter_mut().find(|p| !p.is_closed())
        && let Some((at, dir)) = first.start_end()
    {
        first.shorten(true, arrow_inset(&a, width));
        heads.push((at, dir, a));
    }
    if let Some(a) = style.tail
        && let Some(last) = paths.iter_mut().rev().find(|p| !p.is_closed())
        && let Some((at, dir)) = last.finish_end()
    {
        last.shorten(false, arrow_inset(&a, width));
        heads.push((at, dir, a));
    }
    for path in paths {
        push(Prim::Stroke {
            path,
            stroke: stroke.clone(),
        });
    }
    for (at, dir, a) in heads {
        match arrowhead(&a, at, dir, width) {
            Head::Filled(path) => push(Prim::Fill {
                path,
                paint: Paint::Solid(color),
                rule: FillRule::NonZero,
            }),
            Head::Open(path) => push(Prim::Stroke {
                path,
                stroke: Stroke {
                    dash: None,
                    ..stroke.clone()
                },
            }),
        }
    }
}

/// The lines of a picture shape: its outline's stroked parts (the box for
/// a plain picture).
pub(crate) fn picture_lines(shape: &slides_engine::Shape, w: f32, h: f32) -> Vec<Path> {
    shape_outline(shape, w, h)
        .into_iter()
        .filter(|s| s.stroke)
        .map(|s| s.path)
        .collect()
}
