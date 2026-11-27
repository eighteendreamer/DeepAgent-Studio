mod assets;
mod feedback;
mod host;
mod plugins;
mod theme;

#[cfg(test)]
mod tests;

use gpui_kit::*;

fn main() {
    gpui_kit::application()
        .with_assets(assets::StudioAssets)
        .run(|cx| {
            gpui_kit::init(cx);
            theme::init(cx);
            gpui_kit::open_window(
                WindowOptions {
                    titlebar: Some(TitlebarOptions {
                        title: Some("DeepAgent Studio · GPUI 迁移预览".into()),
                        ..Default::default()
                    }),
                    window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                        None,
                        size(px(1060.), px(780.)),
                        cx,
                    ))),
                    ..Default::default()
                },
                cx,
                |window, cx| cx.new(|cx| host::DesktopHost::new(window, cx)),
            )
            .expect("open GPUI migration preview window");
            cx.activate(true);
        });
}
