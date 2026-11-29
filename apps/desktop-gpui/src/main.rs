#![recursion_limit = "256"]

mod assets;
mod backend;
mod features;
mod feedback;
mod host;
mod performance;
mod plugins;
mod theme;
mod ui;

#[cfg(test)]
mod test_support;
#[cfg(test)]
mod tests;

use gpui_kit::*;

fn main() {
    gpui_kit::application()
        .with_assets(assets::StudioAssets)
        .run(|cx| {
            gpui_kit::init(cx);
            theme::init(cx);
            if std::env::args_os().any(|arg| arg == "--terminal-probe") {
                features::terminal::probe::open(cx);
                cx.activate(true);
                return;
            }
            backend::init(cx);
            gpui_kit::open_window(
                WindowOptions {
                    titlebar: Some(TitlebarOptions {
                        title: Some("DeepAgent Studio · GPUI 迁移预览".into()),
                        ..gpui_kit::component::TitleBar::title_bar_options()
                    }),
                    window_bounds: Some(WindowBounds::Windowed(Bounds::centered(
                        None,
                        size(px(1440.), px(920.)),
                        cx,
                    ))),
                    window_min_size: Some(size(px(640.), px(480.))),
                    ..gpui_kit::component::TitleBar::window_options()
                },
                cx,
                |window, cx| cx.new(|cx| host::DesktopHost::new(window, cx)),
            )
            .expect("open GPUI migration preview window");
            cx.activate(true);
        });
}
