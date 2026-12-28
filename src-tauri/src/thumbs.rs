//! Small previews of picture files (v1.25.0): cards made from files, the
//! files in a stack, the collage window's list. Before, the page got the
//! whole file — nine 12-megapixel photos on the line took about 65 MB more.
//!
//! Kept in memory by path + modification time + size, so drawing the line
//! again costs nothing and an edited picture shows its new self.

use std::collections::HashMap;
use std::sync::Mutex;
use std::time::SystemTime;

use once_cell::sync::Lazy;

/// Previews kept (roughly 10–30 KB each); the least recently used go first.
const KEEP: usize = 120;

type Key = (String, u32);
struct Entry {
    mtime: Option<SystemTime>,
    len: u64,
    used: u64,
    data: String,
}
struct Cache {
    map: HashMap<Key, Entry>,
    clock: u64,
}
static CACHE: Lazy<Mutex<Cache>> = Lazy::new(|| Mutex::new(Cache { map: HashMap::new(), clock: 0 }));
/// One picture is decoded at a time: a 12-megapixel photo takes about 36 MB
/// while it is open, and a line full of them asks for all at once.
static DECODE: Mutex<()> = Mutex::new(());

fn cached(key: &Key, mtime: Option<SystemTime>, len: u64) -> Option<String> {
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    c.clock += 1;
    let now = c.clock;
    let e = c.map.get_mut(key)?;
    if e.mtime != mtime || e.len != len {
        return None;
    }
    e.used = now;
    Some(e.data.clone())
}

fn keep(key: Key, mtime: Option<SystemTime>, len: u64, data: String) {
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    c.clock += 1;
    let used = c.clock;
    c.map.insert(key, Entry { mtime, len, used, data });
    while c.map.len() > KEEP {
        let Some(old) = c.map.iter().min_by_key(|(_, e)| e.used).map(|(k, _)| k.clone()) else { break };
        c.map.remove(&old);
    }
}

/// A data URL of the picture with its long edge at most `size` pixels,
/// turned the way the camera held it. Blocking.
pub fn get(path: &str, size: u32) -> Result<String, String> {
    let size = size.clamp(32, 512);
    let meta = std::fs::metadata(path).map_err(|e| e.to_string())?;
    let (mtime, len) = (meta.modified().ok(), meta.len());
    let key = (path.to_string(), size);
    if let Some(d) = cached(&key, mtime, len) {
        return Ok(d);
    }
    let _one = DECODE.lock().unwrap_or_else(|e| e.into_inner());
    // Asked for twice while the first was being made?
    if let Some(d) = cached(&key, mtime, len) {
        return Ok(d);
    }
    let data = make(path, size)?;
    keep(key, mtime, len, data.clone());
    Ok(data)
}

/// The whole picture, turned the way the camera held it — as a page shows it.
pub fn upright(path: &str) -> Result<image::DynamicImage, String> {
    let (mut img, turn) = decode(path)?;
    img.apply_orientation(turn);
    Ok(img)
}

fn decode(path: &str) -> Result<(image::DynamicImage, image::metadata::Orientation), String> {
    use image::{DynamicImage, ImageDecoder, ImageReader};
    let mut dec = ImageReader::open(path)
        .and_then(|r| r.with_guessed_format())
        .map_err(|e| e.to_string())?
        .into_decoder()
        .map_err(|e| e.to_string())?;
    let turn = dec.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    Ok((DynamicImage::from_decoder(dec).map_err(|e| e.to_string())?, turn))
}

fn make(path: &str, size: u32) -> Result<String, String> {
    use base64::Engine;
    use image::ImageFormat;
    let (img, turn) = decode(path)?;
    // Never enlarged: a small icon stays sharp.
    let mut th = if img.width().max(img.height()) > size { img.thumbnail(size, size) } else { img };
    th.apply_orientation(turn);
    // Photos as JPEG (a tenth of the PNG); anything see-through stays PNG.
    let clear = th.color().has_alpha() && th.to_rgba8().pixels().any(|p| p.0[3] < 255);
    let mut buf = std::io::Cursor::new(Vec::new());
    let mime = if clear {
        th.write_to(&mut buf, ImageFormat::Png).map_err(|e| e.to_string())?;
        "image/png"
    } else {
        let enc = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut buf, 86);
        th.to_rgb8().write_with_encoder(enc).map_err(|e| e.to_string())?;
        "image/jpeg"
    };
    let b64 = base64::engine::general_purpose::STANDARD.encode(buf.into_inner());
    Ok(format!("data:{mime};base64,{b64}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dir() -> std::path::PathBuf {
        let d = std::env::temp_dir().join(format!("clipline-thumbs-{}", std::process::id()));
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    #[test]
    fn small_and_right_type() {
        let p = dir().join("photo.png");
        image::RgbaImage::from_pixel(1200, 600, image::Rgba([200, 40, 40, 255])).save(&p).unwrap();
        let s = get(p.to_str().unwrap(), 340).unwrap();
        assert!(s.starts_with("data:image/jpeg"), "opaque → JPEG");
        assert!(s.len() < 20_000);
        let q = dir().join("clear.png");
        image::RgbaImage::from_pixel(400, 400, image::Rgba([0, 0, 0, 10])).save(&q).unwrap();
        assert!(get(q.to_str().unwrap(), 340).unwrap().starts_with("data:image/png"), "see-through → PNG");
        assert!(get(dir().join("none.png").to_str().unwrap(), 340).is_err());
    }

    #[test]
    fn a_changed_file_is_read_again() {
        let p = dir().join("edit.png");
        image::RgbImage::from_pixel(64, 64, image::Rgb([255, 0, 0])).save(&p).unwrap();
        let a = get(p.to_str().unwrap(), 340).unwrap();
        assert_eq!(a, get(p.to_str().unwrap(), 340).unwrap());
        image::RgbImage::from_fn(80, 80, |x, _| image::Rgb([0, x as u8, 255])).save(&p).unwrap();
        assert_ne!(a, get(p.to_str().unwrap(), 340).unwrap());
    }

    #[test]
    fn never_more_than_kept() {
        for i in 0..(KEEP + 30) {
            keep((format!("x{i}"), 100), None, 0, String::new());
        }
        assert!(CACHE.lock().unwrap().map.len() <= KEEP);
        assert!(cached(&(format!("x{}", KEEP + 29), 100), None, 0).is_some());
        assert!(cached(&("x0".to_string(), 100), None, 0).is_none());
    }
}
