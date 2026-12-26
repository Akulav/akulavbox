//! Photo thumbnails: 240, 480 and 960 pixels wide, kept encrypted (16-byte IV, then AES-256-CTR with
//! MASTER_KEY) in box/thumbs/<owner>/<fileId>_<width>.bin. Made on the server: decoded by the `image`
//! crate, shrunk by `fast_image_resize` (SIMD, about 3× faster than `image`'s own resize) and encoded
//! by `jpeg-encoder` (faster, and 4:2:0 chroma makes the files about 40% smaller), or uploaded by the
//! browser for formats the server can't read.
//!
//! Older thumbnails are WebP (made by sharp); new ones are JPEG. Both are served as they are: the type
//! is read from the first bytes.

use std::io::Cursor;
use std::path::PathBuf;

use fast_image_resize as fir;
use image::{DynamicImage, ImageDecoder, ImageReader, RgbImage};
use rusqlite::{Connection, params};

use super::crypto;
use super::storage::{FileRow, segment};
use crate::config::Config;
use crate::state::AppState;

pub const WIDTHS: [u32; 3] = [240, 480, 960];
/// Larger photos are left to the browser.
const MAX_SOURCE: i64 = 200 * 1024 * 1024;
/// Pixels a photo may have (a 16384×16384 image): anything larger is refused, not decoded.
const MAX_PIXELS: u64 = 268_402_689;

pub fn pick_width(w: Option<&str>) -> u32 {
    let n = w.and_then(|s| s.trim().parse::<u32>().ok()).filter(|n| *n > 0).unwrap_or(480);
    WIDTHS.into_iter().find(|x| *x >= n).unwrap_or(WIDTHS[WIDTHS.len() - 1])
}

fn cache_path(cfg: &Config, owner: &str, file_id: &str, width: u32) -> PathBuf {
    cfg.thumbs_dir.join(segment(owner)).join(format!("{}_{width}.bin", segment(file_id)))
}

pub fn type_of(buf: &[u8]) -> &'static str {
    if buf.starts_with(&[0xFF, 0xD8]) {
        "image/jpeg"
    } else if buf.get(8..12) == Some(b"WEBP") {
        "image/webp"
    } else if buf.first() == Some(&0x89) {
        "image/png"
    } else {
        "image/webp"
    }
}

/// Remember an image's real size (photos are laid out at their natural shape).
pub fn save_dims(c: &Connection, file_id: &str, owner: &str, width: f64, height: f64) -> rusqlite::Result<()> {
    if !(width > 0.0 && height > 0.0) {
        return Ok(());
    }
    c.execute(
        "INSERT INTO media_meta (file_id, owner_id, width, height, participants, tags) VALUES (?, ?, ?, ?, '[]', '[]')
         ON CONFLICT(file_id) DO UPDATE SET width = excluded.width, height = excluded.height",
        params![file_id, owner, width.round() as i64, height.round() as i64],
    )?;
    Ok(())
}

/// A cached thumbnail only (never makes one): (bytes, type).
pub async fn cached(cfg: &Config, f: &FileRow, width: u32) -> Option<(Vec<u8>, &'static str)> {
    let sealed = tokio::fs::read(cache_path(cfg, &f.owner_id, &f.id, width)).await.ok()?;
    let buf = crypto::open_with_iv(&cfg.key(), &sealed)?;
    let t = type_of(&buf);
    Some((buf, t))
}

/// Could the server decode this file itself?
pub fn can_make(f: &FileRow) -> bool {
    let m = f.mime();
    f.size_bytes <= MAX_SOURCE && matches!(m.as_str(), "image/jpeg" | "image/png" | "image/webp" | "image/gif" | "image/bmp" | "image/tiff")
}

/// A cached thumbnail, made now if there is none. One decode makes all three sizes.
pub async fn get(state: &AppState, f: &FileRow, width: u32) -> Option<(Vec<u8>, &'static str)> {
    if let Some(hit) = cached(&state.cfg, f, width).await {
        return Some(hit);
    }
    if !can_make(f) {
        return None;
    }
    // two photos at a time: each holds its file and its decoded pixels
    let _permit = state.jobs.thumbs.acquire().await.ok()?;
    // another request may have made it while this one waited
    if let Some(hit) = cached(&state.cfg, f, width).await {
        return Some(hit);
    }
    let src = super::storage::read_all_bytes(&state.cfg, f).await.ok()?;
    let made = tokio::task::spawn_blocking(move || make_all(&src)).await.ok().flatten()?;
    let (fid, owner, (w, h)) = (f.id.clone(), f.owner_id.clone(), made.dims);
    let _ = state.db.call(move |c| Ok(save_dims(c, &fid, &owner, f64::from(w), f64::from(h))?)).await;
    let dir = state.cfg.thumbs_dir.join(segment(&f.owner_id));
    tokio::fs::create_dir_all(&dir).await.ok()?;
    let key = state.cfg.key();
    let mut asked = None;
    for (w, jpeg) in WIDTHS.into_iter().zip(made.sizes) {
        // a thumbnail that couldn't be kept (a full disk) is still shown, and made again next time
        let _ = tokio::fs::write(cache_path(&state.cfg, &f.owner_id, &f.id, w), crypto::seal_with_iv(&key, &jpeg)).await;
        if w == width {
            asked = Some((jpeg, "image/jpeg"));
        }
    }
    asked
}

struct Made {
    /// The photo's size as it is shown (after its EXIF rotation).
    dims: (u32, u32),
    sizes: Vec<Vec<u8>>,
}

fn make_all(src: &[u8]) -> Option<Made> {
    let reader = ImageReader::new(Cursor::new(src)).with_guessed_format().ok()?;
    let (w, h) = reader.into_dimensions().ok()?;
    if u64::from(w) * u64::from(h) > MAX_PIXELS {
        return None;
    }
    let mut decoder = ImageReader::new(Cursor::new(src)).with_guessed_format().ok()?.into_decoder().ok()?;
    let orientation = decoder.orientation().ok();
    let mut img = DynamicImage::from_decoder(decoder).ok()?;
    if let Some(o) = orientation {
        img.apply_orientation(o);
    }
    let dims = (img.width(), img.height());
    let rgb = img.into_rgb8();
    // down to the largest size once; the smaller ones come from those few pixels
    let top = WIDTHS[WIDTHS.len() - 1];
    let mut resizer = fir::Resizer::new();
    let base = fit(&mut resizer, &rgb, top)?.unwrap_or(rgb);
    let mut sizes = Vec::with_capacity(WIDTHS.len());
    for w in WIDTHS {
        let smaller = fit(&mut resizer, &base, w)?;
        let scaled = smaller.as_ref().unwrap_or(&base);
        let quality = if w <= 240 { 72 } else { 78 };
        let (sw, sh) = (u16::try_from(scaled.width()).ok()?, u16::try_from(scaled.height()).ok()?);
        let mut out = Vec::new();
        jpeg_encoder::Encoder::new(&mut out, quality).encode(scaled.as_raw(), sw, sh, jpeg_encoder::ColorType::Rgb).ok()?;
        sizes.push(out);
    }
    Some(Made { dims, sizes })
}

/// The size that fits inside width × 3·width, never enlarging; None when the image already fits.
fn fitted(w: u32, h: u32, width: u32) -> Option<(u32, u32)> {
    if w <= width && h <= width * 3 {
        return None;
    }
    let scale = (f64::from(width) / f64::from(w)).min(f64::from(width * 3) / f64::from(h));
    let px = |n: u32| ((f64::from(n) * scale).round() as u32).max(1);
    Some((px(w), px(h)))
}

/// Fit inside width × 3·width (bilinear, like `image`'s Triangle filter): Some(None) when the image
/// already does.
fn fit(resizer: &mut fir::Resizer, img: &RgbImage, width: u32) -> Option<Option<RgbImage>> {
    let Some((nw, nh)) = fitted(img.width(), img.height(), width) else { return Some(None) };
    let mut dst = RgbImage::new(nw, nh);
    let opts = fir::ResizeOptions::new().resize_alg(fir::ResizeAlg::Convolution(fir::FilterType::Bilinear));
    resizer.resize(img, &mut dst, &opts).ok()?;
    Some(Some(dst))
}

/// Store a thumbnail the browser made (formats the server can't read).
pub async fn store(state: &AppState, f: &FileRow, width: u32, buf: &[u8], dims: Option<(f64, f64)>) -> std::io::Result<()> {
    let dir = state.cfg.thumbs_dir.join(segment(&f.owner_id));
    tokio::fs::create_dir_all(&dir).await?;
    tokio::fs::write(cache_path(&state.cfg, &f.owner_id, &f.id, width), crypto::seal_with_iv(&state.cfg.key(), buf)).await?;
    if let Some((w, h)) = dims {
        let (fid, owner) = (f.id.clone(), f.owner_id.clone());
        let _ = state.db.call(move |c| Ok(save_dims(c, &fid, &owner, w, h)?)).await;
    }
    Ok(())
}

/// Make thumbnails right after upload so the first look at a new photo is instant.
pub fn warm(state: &AppState, f: FileRow) {
    if !can_make(&f) {
        return;
    }
    let st = state.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        let _ = get(&st, &f, 480).await;
    });
}

pub fn purge(cfg: &Config, owner: &str, file_id: &str) {
    for w in WIDTHS {
        let _ = std::fs::remove_file(cache_path(cfg, owner, file_id, w));
    }
}

pub fn purge_user(cfg: &Config, owner: &str) {
    let _ = std::fs::remove_dir_all(cfg.thumbs_dir.join(segment(owner)));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn widths() {
        assert_eq!(pick_width(None), 480);
        assert_eq!(pick_width(Some("100")), 240);
        assert_eq!(pick_width(Some("2000")), 960);
        assert_eq!(pick_width(Some("abc")), 480);
    }

    #[test]
    fn makes_three_sizes() {
        let img = DynamicImage::new_rgb8(2000, 1000);
        let mut png = Vec::new();
        img.write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        let m = make_all(&png).unwrap();
        assert_eq!(m.dims, (2000, 1000));
        // 240 wide: 240 × 120
        assert_eq!(image::load_from_memory(&m.sizes[0]).unwrap().width(), 240);
        assert_eq!(m.sizes.len(), 3);
        assert_eq!(type_of(&m.sizes[0]), "image/jpeg");
    }
}
