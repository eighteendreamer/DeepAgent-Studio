use super::model::{self, BackgroundImage, Palette, Result};
use base64::{engine::general_purpose::STANDARD, Engine};
use image::{GenericImageView, ImageDecoder, ImageReader};
use std::{
    io::{Cursor, Read},
    path::Path,
};
pub fn decode(value: &BackgroundImage) -> Result<image::DynamicImage> {
    if value.data_url.len() > 1024 * 1024 {
        return Err("背景图编码超过 1 MB".into());
    }
    let (prefix, bytes) = value
        .data_url
        .split_once(";base64,")
        .ok_or("背景图编码无效")?;
    let format = match prefix {
        "data:image/png" => image::ImageFormat::Png,
        "data:image/jpeg" => image::ImageFormat::Jpeg,
        "data:image/webp" => image::ImageFormat::WebP,
        _ => return Err("仅支持 PNG、JPEG、WebP".into()),
    };
    let bytes = STANDARD.decode(bytes).map_err(|_| "背景图编码无效")?;
    decode_bytes(bytes, format)
}
fn decode_bytes(bytes: Vec<u8>, format: image::ImageFormat) -> Result<image::DynamicImage> {
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(200 * 1024 * 1024);
    reader.limits(limits);
    let mut decoder = reader.into_decoder().map_err(|_| "背景图无法识别")?;
    let orientation = decoder.orientation().map_err(|_| "无法读取背景图方向")?;
    let mut image =
        image::DynamicImage::from_decoder(decoder).map_err(|_| "背景图无法解码或尺寸过大")?;
    image.apply_orientation(orientation);
    if u64::from(image.width()) * u64::from(image.height()) > 40_000_000 {
        return Err("背景图超过 4000 万像素".into());
    }
    Ok(image)
}
pub fn prepare(path: &Path) -> Result<BackgroundImage> {
    let file = std::fs::File::open(path).map_err(|e| format!("无法读取背景图：{e}"))?;
    let mut bytes = Vec::new();
    file.take(10 * 1024 * 1024 + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| e.to_string())?;
    if bytes.is_empty() || bytes.len() > 10 * 1024 * 1024 {
        return Err("请选择 10 MB 以内的图片".into());
    }
    let format = image::guess_format(&bytes).map_err(|_| "背景图无法识别")?;
    if !matches!(
        format,
        image::ImageFormat::Png | image::ImageFormat::Jpeg | image::ImageFormat::WebP
    ) {
        return Err("仅支持 PNG、JPEG、WebP".into());
    }
    let original = decode_bytes(bytes, format)?;
    for edge in [2560, 1920, 1280] {
        let resized = original.thumbnail(edge, edge);
        let mut buffer = Cursor::new(Vec::new());
        // image's existing WebP encoder is lossless. Keep the same bounded data
        // URL contract and downsample sequence instead of invoking a WebView.
        resized
            .write_to(&mut buffer, image::ImageFormat::WebP)
            .map_err(|_| "背景图无法编码")?;
        let value = BackgroundImage {
            data_url: format!(
                "data:image/webp;base64,{}",
                STANDARD.encode(buffer.into_inner())
            )
            .into(),
            name: path
                .file_name()
                .unwrap_or_default()
                .to_string_lossy()
                .chars()
                .filter(|c| !c.is_control())
                .take(255)
                .collect(),
        };
        if value.data_url.len() <= 1024 * 1024 {
            return Ok(value);
        }
    }
    Err("图片编码后仍过大，请选择较小的图片".into())
}
/// Same conservative per-channel contrast bound as themeBackground.ts. Opacity
/// also controls image brightness; tint only content surfaces, not the viewport.
pub fn text_shade(image: &image::DynamicImage, p: &Palette, strength: f32) -> f32 {
    let opacity = strength.clamp(0., 100.) / 100.;
    if opacity == 0. {
        return 0.;
    }
    let ink = model::hex(&model::mix(&p.foreground, &p.foreground_muted, 0.3)).unwrap();
    let foreground = model::luminance(ink);
    let base = model::hex(&p.background).unwrap();
    let lighter = foreground > model::luminance(base);
    let threshold = if lighter {
        (foreground + 0.05) / 4.5 - 0.05
    } else {
        (foreground + 0.05) * 4.5 - 0.05
    };
    let safe = |l: f64| {
        if lighter {
            l <= threshold
        } else {
            l >= threshold
        }
    };
    if !safe(model::luminance(base)) {
        return 1.;
    }
    let mut min = [255_f64; 3];
    let mut max = [0_f64; 3];
    for (_, _, pixel) in image
        .resize_exact(64, 64, image::imageops::FilterType::Triangle)
        .pixels()
    {
        if pixel[3] > 0 {
            for c in 0..3 {
                min[c] = min[c].min(pixel[c] as f64);
                max[c] = max[c].max(pixel[c] as f64);
            }
        }
    }
    let adverse = if lighter { max } else { min }.map(|c| c * opacity as f64);
    let exposure = (1..=100)
        .rev()
        .find(|i| {
            let a = *i as f64 / 100.;
            safe(model::luminance(std::array::from_fn(|c| {
                base[c] + (adverse[c] - base[c]) * a
            })))
        })
        .unwrap_or(0) as f32
        / 100.;
    if opacity > exposure {
        1. - exposure / opacity
    } else {
        0.
    }
}
pub struct Cache {
    pub pixels: std::sync::Arc<image::RgbaImage>,
    pub sample: image::DynamicImage,
    pub preview: std::sync::Arc<gpui_kit::RenderImage>,
}
pub fn cache(value: Option<&BackgroundImage>) -> Result<Option<Cache>> {
    let Some(value) = value else {
        return Ok(None);
    };
    let image = decode(value)?;
    let sample = image.resize_exact(64, 64, image::imageops::FilterType::Triangle);
    let pixels = std::sync::Arc::new(image.to_rgba8());
    let preview = brighten(&pixels, 100);
    Ok(Some(Cache {
        pixels,
        sample,
        preview,
    }))
}
/// GPUI's static decoder uses BGRA frames (platform.rs). Preserve alpha while
/// applying the old CSS brightness; this also handles transparent PNGs correctly.
pub fn brighten(pixels: &image::RgbaImage, strength: u8) -> std::sync::Arc<gpui_kit::RenderImage> {
    let mut frame = pixels.clone();
    for pixel in frame.pixels_mut() {
        for c in 0..3 {
            pixel[c] = (pixel[c] as f32 * strength as f32 / 100.).round() as u8;
        }
        pixel.0.swap(0, 2);
    }
    std::sync::Arc::new(gpui_kit::RenderImage::new(vec![image::Frame::new(frame)]))
}
