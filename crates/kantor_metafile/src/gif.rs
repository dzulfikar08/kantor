//! GIF to PNG: the first picture, placed on the file's whole canvas.
//!
//! A frame may be smaller than the canvas and sit anywhere on it. krilla
//! takes a frame's pixels for the whole canvas, which skews such a picture
//! into stripes, so PDF export gets GIFs from here.

use resvg::tiny_skia::{ColorU8, Pixmap};

/// The largest canvas side drawn.
const MAX_SIDE: u16 = 8192;

/// The first frame of the GIF `data` as a PNG of the canvas size,
/// transparent where the frame doesn't reach. `None` when `data` isn't a
/// GIF that can be read.
pub fn gif_to_png(data: &[u8]) -> Option<Vec<u8>> {
    if !data.starts_with(b"GIF8") {
        return None;
    }
    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::RGBA);
    let mut decoder = options.read_info(data).ok()?;
    let (width, height) = (decoder.width(), decoder.height());
    if width > MAX_SIDE || height > MAX_SIDE {
        return None;
    }
    let mut map = Pixmap::new(width.into(), height.into())?;
    let frame = decoder.read_next_frame().ok()??;
    let (left, top) = (usize::from(frame.left), usize::from(frame.top));
    let (canvas_w, canvas_h) = (usize::from(width), usize::from(height));
    let row = usize::from(frame.width).max(1) * 4;
    let pixels = map.pixels_mut();
    for (y, line) in frame.buffer.chunks_exact(row).enumerate() {
        for (x, p) in line.as_chunks::<4>().0.iter().enumerate() {
            let (x, y) = (left + x, top + y);
            if x < canvas_w && y < canvas_h {
                pixels[y * canvas_w + x] = ColorU8::from_rgba(p[0], p[1], p[2], p[3]).premultiply();
            }
        }
    }
    map.encode_png().ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A `canvas` GIF whose frame of `size` at `at` is red, with a green
    /// left column.
    fn gif(canvas: (u16, u16), at: (u16, u16), size: (u16, u16)) -> Vec<u8> {
        let mut out = Vec::new();
        let palette = [255, 0, 0, 0, 255, 0];
        let mut encoder = gif::Encoder::new(&mut out, canvas.0, canvas.1, &palette).unwrap();
        let buffer: Vec<u8> = (0..usize::from(size.0) * usize::from(size.1))
            .map(|i| u8::from(i % usize::from(size.0) == 0))
            .collect();
        encoder
            .write_frame(&gif::Frame {
                left: at.0,
                top: at.1,
                width: size.0,
                height: size.1,
                buffer: buffer.into(),
                ..Default::default()
            })
            .unwrap();
        drop(encoder);
        out
    }

    fn at(map: &Pixmap, x: u32, y: u32) -> [u8; 4] {
        let p = map.pixel(x, y).unwrap();
        [p.red(), p.green(), p.blue(), p.alpha()]
    }

    #[test]
    fn a_frame_smaller_than_the_canvas_keeps_its_place() {
        let png = gif_to_png(&gif((9, 7), (2, 1), (5, 4))).unwrap();
        let map = Pixmap::decode_png(&png).unwrap();
        assert_eq!((map.width(), map.height()), (9, 7));
        for y in 0..7 {
            for x in 0..9 {
                let inside = (2..7).contains(&x) && (1..5).contains(&y);
                let want = match (inside, x) {
                    (true, 2) => [0, 255, 0, 255],
                    (true, _) => [255, 0, 0, 255],
                    (false, _) => [0; 4],
                };
                assert_eq!(at(&map, x, y), want, "{x},{y}");
            }
        }
    }

    #[test]
    fn a_frame_past_the_canvas_is_cut_off() {
        // The encoder checks nothing, so the file can lie about its frame.
        if let Some(png) = gif_to_png(&gif((4, 4), (2, 2), (6, 6))) {
            let map = Pixmap::decode_png(&png).unwrap();
            assert_eq!((map.width(), map.height()), (4, 4));
        }
    }

    #[test]
    fn damaged_and_other_files_are_refused() {
        assert_eq!(gif_to_png(b"\x89PNG\r\n\x1a\n"), None);
        let whole = gif((9, 7), (0, 0), (9, 7));
        for n in 0..whole.len() {
            // Cut anywhere: no panic.
            let _ = gif_to_png(&whole[..n]);
        }
    }

    #[test]
    fn a_gif_in_a_png_record_becomes_a_png() {
        let mut body = vec![0; 17];
        body.extend(gif((3, 3), (0, 0), (2, 2)));
        let blip = crate::office_art_blip(0xF01E, 0x6E0, &body).unwrap();
        assert_eq!(blip.ext, "png");
        assert!(blip.data.starts_with(b"\x89PNG"));
    }
}
