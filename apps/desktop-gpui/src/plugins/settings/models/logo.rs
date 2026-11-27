//! Provider logos retain the original data-URL contract; files never leave the host.
use base64::{engine::general_purpose::STANDARD, Engine};
use gpui_kit::{component::ActiveTheme, prelude::*, *};
use std::{path::Path, sync::Arc};

pub fn load(path: &Path) -> crate::backend::Result<String> {
    let file = std::fs::File::open(path).map_err(|e| format!("无法读取图片：{e}"))?;
    use std::io::Read;
    let mut bytes = Vec::new();
    file.take(1_048_577)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("无法读取图片：{e}"))?;
    if bytes.len() > 1_048_576 {
        return Err("请选择 1 MB 以内的 PNG、JPEG、WebP 或 GIF 图片".into());
    }
    let format = image::guess_format(&bytes).map_err(|_| "图片无法解码，请重新选择")?;
    if !matches!(
        format,
        image::ImageFormat::Png
            | image::ImageFormat::Jpeg
            | image::ImageFormat::WebP
            | image::ImageFormat::Gif
    ) {
        return Err("请选择 PNG、JPEG、WebP 或 GIF 图片".into());
    }
    // Use the decoder's allocation/dimension limits before accepting compressed input.
    let mut reader = image::ImageReader::with_format(std::io::Cursor::new(&bytes), format);
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(64 * 1024 * 1024);
    reader.limits(limits);
    reader
        .decode()
        .map_err(|_| "图片无法解码或尺寸过大，请重新选择")?;
    Ok(format!(
        "data:{};base64,{}",
        format.to_mime_type(),
        STANDARD.encode(bytes)
    ))
}
fn source(logo: &str) -> Option<ImageSource> {
    if matches!(logo, "/providers/deepseek.svg" | "/providers/layso.webp") {
        return Some(logo.trim_start_matches('/').to_string().into());
    }
    let (prefix, encoded) = logo.split_once(";base64,")?;
    let format = match prefix {
        "data:image/png" => ImageFormat::Png,
        "data:image/jpeg" => ImageFormat::Jpeg,
        "data:image/webp" => ImageFormat::Webp,
        "data:image/gif" => ImageFormat::Gif,
        _ => return None,
    };
    if encoded.len() > 1_400_000 {
        return None;
    }
    Some(Arc::new(Image::from_bytes(format, STANDARD.decode(encoded).ok()?)).into())
}
pub fn render(logo: &str, name: &str, size: f32, cx: &App) -> Div {
    let initial = name
        .trim()
        .chars()
        .next()
        .map(|s| s.to_uppercase().to_string())
        .unwrap_or_else(|| "+".into());
    let mut element = div()
        .size(px(size))
        .flex_shrink_0()
        .rounded_lg()
        .overflow_hidden()
        .border_1()
        .border_color(cx.theme().border)
        .flex()
        .items_center()
        .justify_center()
        .bg(cx.theme().secondary);
    if let Some(source) = source(logo) {
        element = element.child(
            img(source)
                .size_full()
                .object_fit(ObjectFit::Contain)
                .with_fallback(move || {
                    div()
                        .size_full()
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(initial.clone())
                        .into_any_element()
                }),
        );
    } else {
        element = element.child(initial);
    }
    element
}
