// made by CasualArclamp
//! Pictures to AVIF or WebP, and the fit of all pictures to an air time.
//!
//! The fit gives all pictures the same quality value, so they look alike: it
//! encodes each picture at a few quality values, finds the highest common
//! quality whose total air time is within the target (with the sizes between
//! the samples found by interpolation of the log of the size), then encodes
//! each picture at that quality. If the real sizes are a little larger than the
//! interpolation said, the quality goes down one step at a time until they fit.

use image::RgbaImage;
use std::sync::Arc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Avif,
    Webp,
}

impl Format {
    pub const fn ext(self) -> &'static str {
        match self {
            Format::Avif => "avif",
            Format::Webp => "webp",
        }
    }

    pub const fn label(self) -> &'static str {
        match self {
            Format::Avif => "AVIF",
            Format::Webp => "WebP",
        }
    }

    pub fn from_name(s: &str) -> Option<Format> {
        match s.to_ascii_lowercase().as_str() {
            "avif" => Some(Format::Avif),
            "webp" => Some(Format::Webp),
            _ => None,
        }
    }
}

/// The longest side of a picture after the transcoder, in pixels; `None` keeps
/// the size.
pub const MAX_SIDES: [Option<u32>; 6] = [
    None,
    Some(1280),
    Some(1024),
    Some(800),
    Some(640),
    Some(480),
];

/// Quality values: 1 (smallest) to 100.
pub const Q_MIN: u8 = 1;
pub const Q_MAX: u8 = 100;

/// The extensions of files that the transcoder reads.
pub fn is_picture(name: &str) -> bool {
    let ext = name.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    matches!(
        ext.as_str(),
        "jpg" | "jpeg" | "png" | "gif" | "bmp" | "webp" | "avif"
    )
}

/// Reads a picture file.
pub fn decode(name: &str, data: &[u8]) -> Result<RgbaImage, String> {
    let lower = name.to_ascii_lowercase();
    let img = if lower.ends_with(".avif") {
        let dec = av1oxide_image::AvifDecoder::new(std::io::Cursor::new(data))
            .map_err(|e| format!("{name}: {e}"))?;
        image::DynamicImage::from_decoder(dec).map_err(|e| format!("{name}: {e}"))?
    } else {
        image::load_from_memory(data).map_err(|e| format!("{name}: {e}"))?
    };
    Ok(img.to_rgba8())
}

/// The picture with its longest side at most `max_side` pixels.
pub fn scaled(img: &RgbaImage, max_side: Option<u32>) -> RgbaImage {
    let (w, h) = img.dimensions();
    match max_side {
        Some(m) if w.max(h) > m => {
            let k = f64::from(m) / f64::from(w.max(h));
            let nw = ((f64::from(w) * k).round() as u32).max(1);
            let nh = ((f64::from(h) * k).round() as u32).max(1);
            image::imageops::resize(img, nw, nh, image::imageops::FilterType::Lanczos3)
        }
        _ => img.clone(),
    }
}

/// The picture in `format` at `quality` (1 to 100).
pub fn encode(img: &RgbaImage, format: Format, quality: u8) -> Result<Vec<u8>, String> {
    let q = f32::from(quality.clamp(Q_MIN, Q_MAX));
    let (w, h) = img.dimensions();
    match format {
        Format::Avif => {
            let px: Vec<rgb::RGBA8> = img
                .pixels()
                .map(|p| rgb::RGBA8::new(p[0], p[1], p[2], p[3]))
                .collect();
            // Speed 6: near the best size of rav1e at a fraction of the time
            // (0.12 s for 320 x 180 on Rory's machine, measured 2026-12-14).
            let out = ravif::Encoder::new()
                .with_quality(q)
                .with_alpha_quality(q)
                .with_speed(6)
                .encode_rgba(ravif::Img::new(px.as_slice(), w as usize, h as usize))
                .map_err(|e| format!("AVIF: {e}"))?;
            Ok(out.avif_file)
        }
        Format::Webp => Ok(webp::Encoder::from_rgba(img.as_raw(), w, h)
            .encode(q)
            .to_vec()),
    }
}

/// The result of one picture: its bytes and the picture they decode to.
#[derive(Clone)]
pub struct Encoded {
    pub format: Format,
    pub quality: u8,
    pub max_side: Option<u32>,
    pub bytes: Vec<u8>,
    pub after: Arc<RgbaImage>,
}

/// Encodes and decodes again, so the preview shows what the listener gets.
pub fn encode_checked(
    src: &RgbaImage,
    format: Format,
    quality: u8,
    max_side: Option<u32>,
) -> Result<Encoded, String> {
    let img = scaled(src, max_side);
    let bytes = encode(&img, format, quality)?;
    let after = decode(&format!("x.{}", format.ext()), &bytes)?;
    Ok(Encoded {
        format,
        quality,
        max_side,
        bytes,
        after: Arc::new(after),
    })
}

/// The quality values the fit encodes each picture at, before it interpolates.
const SAMPLES: [u8; 7] = [1, 10, 25, 40, 55, 70, 85];

/// Size of a picture at `q` from samples `(quality, bytes)` (sorted by
/// quality): linear in the log of the size between two samples.
fn size_at(samples: &[(u8, usize)], q: f64) -> f64 {
    let ln = |n: usize| (n.max(1) as f64).ln();
    let first = samples[0];
    let last = samples[samples.len() - 1];
    if q <= f64::from(first.0) {
        return first.1 as f64;
    }
    if q >= f64::from(last.0) {
        // Above the last sample: the slope of the last two samples.
        let (a, b) = (samples[samples.len() - 2], last);
        let k = (ln(b.1) - ln(a.1)) / f64::from(b.0 - a.0);
        return (ln(b.1) + k * (q - f64::from(b.0))).exp();
    }
    for w in samples.windows(2) {
        let (a, b) = (w[0], w[1]);
        if q <= f64::from(b.0) {
            let t = (q - f64::from(a.0)) / f64::from(b.0 - a.0);
            return (ln(a.1) + t * (ln(b.1) - ln(a.1))).exp();
        }
    }
    last.1 as f64
}

/// What the fit found.
#[derive(Clone, Debug, PartialEq)]
pub struct Fit {
    /// The common quality, or `None` if no quality fits.
    pub quality: Option<u8>,
    /// Air time of the whole carousel at that quality, seconds.
    pub seconds: f64,
}

/// Finds the highest common quality at which the carousel lasts at most
/// `target_s`. `total_s(sizes)` is the air time of the whole carousel with
/// picture `i` at `sizes[i]` bytes (the modem's own timeline, so the fit agrees
/// with the bar of the window). `encode(i, q)` gives the bytes of picture `i`
/// at `q`.
pub fn fit(
    count: usize,
    target_s: f64,
    total_s: &dyn Fn(&[usize]) -> f64,
    encode: &dyn Fn(usize, u8) -> Result<usize, String>,
    progress: &dyn Fn(String),
) -> Result<Fit, String> {
    let mut samples: Vec<Vec<(u8, usize)>> = Vec::with_capacity(count);
    for i in 0..count {
        progress(format!("measuring picture {} of {count}", i + 1));
        let mut s = Vec::new();
        for q in SAMPLES {
            s.push((q, encode(i, q)?));
        }
        samples.push(s);
    }
    let total = total_s;
    let guess = |q: u8| -> Vec<usize> {
        samples
            .iter()
            .map(|s| size_at(s, f64::from(q)).round() as usize)
            .collect()
    };
    // The highest q whose interpolated total fits (the total grows with q).
    // If none fits, the real sizes at the lowest q below say by how much.
    let (mut lo, mut hi) = (Q_MIN, Q_MAX);
    while lo < hi {
        let mid = lo + (hi - lo).div_ceil(2);
        if total(&guess(mid)) <= target_s {
            lo = mid;
        } else {
            hi = mid - 1;
        }
    }
    // The real sizes at that quality; down one step while they do not fit.
    let mut q = lo;
    loop {
        progress(format!("checking quality {q}"));
        let sizes = (0..count)
            .map(|i| encode(i, q))
            .collect::<Result<Vec<usize>, String>>()?;
        let t = total(&sizes);
        if t <= target_s || q == Q_MIN {
            return Ok(Fit {
                quality: (t <= target_s).then_some(q),
                seconds: t,
            });
        }
        q -= 1;
    }
}

/// The name of a picture after the transcoder: the same stem, the new
/// extension.
pub fn new_name(name: &str, format: Format) -> String {
    match name.rfind('.') {
        Some(at) => format!("{}.{}", &name[..at], format.ext()),
        None => format!("{name}.{}", format.ext()),
    }
}

/// The page with each old picture name changed to its new name. A name only
/// changes where it stands alone (not inside a longer name), so `RNEI-1.jpg`
/// does not change inside `RNEI-11.jpg`.
pub fn rewrite_links(page: &[u8], renames: &[(String, String)]) -> Vec<u8> {
    let part_of_name = |c: u8| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.');
    let mut out = page.to_vec();
    // The longest names first, so a short name never cuts a long one.
    let mut renames: Vec<&(String, String)> = renames.iter().collect();
    renames.sort_by_key(|(old, _)| std::cmp::Reverse(old.len()));
    for (old, new) in renames {
        let old = old.as_bytes();
        if old.is_empty() {
            continue;
        }
        let mut next = Vec::with_capacity(out.len());
        let mut i = 0;
        while i < out.len() {
            if out[i..].starts_with(old) {
                let before = i.checked_sub(1).map(|j| out[j]);
                let after = out.get(i + old.len()).copied();
                // A slash before is a path: `pics/RNEI-1.jpg` is that file too.
                let alone = before.is_none_or(|c| !part_of_name(c))
                    && after.is_none_or(|c| !part_of_name(c));
                if alone {
                    next.extend_from_slice(new.as_bytes());
                    i += old.len();
                    continue;
                }
            }
            next.push(out[i]);
            i += 1;
        }
        out = next;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(w: u32, h: u32) -> RgbaImage {
        RgbaImage::from_fn(w, h, |x, y| {
            let v = ((x * 7 + y * 3) % 256) as u8;
            image::Rgba([v, (x % 256) as u8, (y % 256) as u8, 255])
        })
    }

    #[test]
    fn both_formats_come_back_at_their_size() {
        let src = picture(200, 120);
        for f in [Format::Avif, Format::Webp] {
            let e = encode_checked(&src, f, 50, Some(100)).unwrap();
            assert_eq!(e.after.dimensions(), (100, 60), "{f:?}");
            let small = encode(&scaled(&src, Some(100)), f, 10).unwrap();
            let large = encode(&scaled(&src, Some(100)), f, 90).unwrap();
            assert!(
                small.len() < large.len(),
                "{f:?}: {} {}",
                small.len(),
                large.len()
            );
        }
    }

    #[test]
    fn the_fit_takes_the_highest_quality_that_fits() {
        // Sizes grow with q; one second a pass for each 100 bytes.
        let enc = |i: usize, q: u8| Ok(1000 * (i + 1) + 50 * usize::from(q));
        // Two passes, 10 s fixed, one second a pass for each 100 bytes: at q
        // the total is 10 + 2 * (30 + q) s.
        let total = |s: &[usize]| 10.0 + 2.0 * s.iter().map(|&n| n as f64 / 100.0).sum::<f64>();
        let f = fit(2, 150.0, &total, &enc, &|_| ()).unwrap();
        assert_eq!(f.quality, Some(40));
        assert!(f.seconds <= 150.0);
        // Too short for any quality.
        let f = fit(2, 50.0, &total, &enc, &|_| ()).unwrap();
        assert_eq!(f.quality, None);
    }

    #[test]
    fn links_change_only_where_the_name_stands_alone() {
        let page = b"<img src=\"RNEI-1.jpg\"><img src='RNEI-11.jpg'> pics/RNEI-1.jpg xRNEI-1.jpg RNEI-1.jpg.bak";
        let out = rewrite_links(
            page,
            &[
                ("RNEI-1.jpg".into(), "RNEI-1.avif".into()),
                ("RNEI-11.jpg".into(), "RNEI-11.avif".into()),
            ],
        );
        assert_eq!(
            String::from_utf8(out).unwrap(),
            "<img src=\"RNEI-1.avif\"><img src='RNEI-11.avif'> pics/RNEI-1.avif xRNEI-1.jpg RNEI-1.jpg.bak"
        );
        assert_eq!(
            new_name("RNEI-demo-1.jpg", Format::Webp),
            "RNEI-demo-1.webp"
        );
    }
}
