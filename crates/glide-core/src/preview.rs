//! Thumbnails (raster images and SVG) and text previews.

use std::fs;
use std::io::Read;
use std::path::Path;
use std::sync::OnceLock;

use resvg::{tiny_skia, usvg};

use crate::kind::Kind;
use crate::search::decode_text;

/// Straight (non-premultiplied) RGBA pixels, ready for the UI toolkit.
pub struct Rgba {
    pub width: u32,
    pub height: u32,
    pub pixels: Vec<u8>,
}

const MAX_IMAGE_BYTES: u64 = 80 * 1024 * 1024;

/// Renders a thumbnail that fits in `max` × `max` pixels.
pub fn thumbnail(path: &Path, kind: Kind, max: u32) -> Option<Rgba> {
    let meta = fs::metadata(path).ok()?;
    if meta.len() > MAX_IMAGE_BYTES {
        return None;
    }
    match kind {
        Kind::Vector => svg_thumbnail(path, max),
        Kind::Image => raster_thumbnail(path, max),
        _ => None,
    }
}

fn raster_thumbnail(path: &Path, max: u32) -> Option<Rgba> {
    let img = image::ImageReader::open(path)
        .ok()?
        .with_guessed_format()
        .ok()?
        .decode()
        .ok()?;
    let img = if img.width() > max || img.height() > max {
        img.thumbnail(max, max)
    } else {
        img
    };
    let rgba = img.to_rgba8();
    Some(Rgba {
        width: rgba.width(),
        height: rgba.height(),
        pixels: rgba.into_raw(),
    })
}

fn svg_options() -> &'static usvg::Options<'static> {
    // Loading system fonts takes a moment: do it once, lazily.
    static OPTIONS: OnceLock<usvg::Options<'static>> = OnceLock::new();
    OPTIONS.get_or_init(|| {
        let mut opt = usvg::Options::default();
        opt.fontdb_mut().load_system_fonts();
        opt
    })
}

fn svg_thumbnail(path: &Path, max: u32) -> Option<Rgba> {
    let data = fs::read(path).ok()?;
    let tree = usvg::Tree::from_data(&data, svg_options()).ok()?;
    let size = tree.size();
    let scale = (max as f32 / size.width().max(size.height())).min(8.0);
    let (w, h) = (
        (size.width() * scale).ceil().max(1.0) as u32,
        (size.height() * scale).ceil().max(1.0) as u32,
    );
    let mut pixmap = tiny_skia::Pixmap::new(w, h)?;
    resvg::render(
        &tree,
        tiny_skia::Transform::from_scale(scale, scale),
        &mut pixmap.as_mut(),
    );
    let pixels = pixmap
        .pixels()
        .iter()
        .flat_map(|p| {
            let c = p.demultiply();
            [c.red(), c.green(), c.blue(), c.alpha()]
        })
        .collect();
    Some(Rgba {
        width: w,
        height: h,
        pixels,
    })
}

/// First lines of a text file (None for binary files).
pub fn text_preview(path: &Path, max_bytes: usize, max_lines: usize) -> Option<(String, bool)> {
    let mut file = fs::File::open(path).ok()?;
    let mut buf = vec![0u8; max_bytes];
    let n = file.read(&mut buf).ok()?;
    buf.truncate(n);
    let text = decode_text(&buf)?;
    let mut lines: Vec<&str> = text.lines().take(max_lines + 1).collect();
    let truncated = lines.len() > max_lines || n == max_bytes;
    lines.truncate(max_lines);
    Some((lines.join("\n").replace('\t', "    "), truncated))
}

/// Number of items directly inside a folder (for the details panel).
pub fn folder_item_count(path: &Path) -> Option<usize> {
    fs::read_dir(path).ok().map(|r| r.count())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn renders_svg_and_png() {
        let dir = std::env::temp_dir().join(format!("glide-thumb-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let svg = dir.join("logo.svg");
        fs::write(&svg, r##"<svg xmlns="http://www.w3.org/2000/svg" width="200" height="100"><rect width="200" height="100" fill="#ff0000"/></svg>"##).unwrap();
        let t = thumbnail(&svg, Kind::Vector, 64).unwrap();
        assert_eq!((t.width, t.height), (64, 32));
        assert_eq!(&t.pixels[..4], &[255, 0, 0, 255]);

        let png = dir.join("pic.png");
        image::RgbaImage::from_pixel(300, 150, image::Rgba([0, 128, 255, 255]))
            .save(&png)
            .unwrap();
        let t = thumbnail(&png, Kind::Image, 96).unwrap();
        assert_eq!((t.width, t.height), (96, 48));
        fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn previews_text_only() {
        let dir = std::env::temp_dir().join(format!("glide-text-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("a.txt"), "one\ntwo\nthree\n").unwrap();
        fs::write(dir.join("b.bin"), [0u8, 159, 146, 150]).unwrap();
        let (text, truncated) = text_preview(&dir.join("a.txt"), 4096, 2).unwrap();
        assert_eq!((text.as_str(), truncated), ("one\ntwo", true));
        assert!(text_preview(&dir.join("b.bin"), 4096, 10).is_none());
        fs::remove_dir_all(&dir).unwrap();
    }
}
