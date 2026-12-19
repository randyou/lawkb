#![cfg_attr(
    all(target_os = "windows", not(debug_assertions), not(test)),
    windows_subsystem = "windows"
)]

#[cfg(any(feature = "gpui-ui", test))]
mod presenter;
#[cfg(any(feature = "gpui-ui", test))]
mod service;
#[cfg(feature = "gpui-ui")]
mod view;

#[cfg(feature = "gpui-ui")]
use gpui_kit::{
    AppContext as _, TaskExt as _, TitlebarOptions, WindowOptions, application, assets, init,
    open_window,
};
#[cfg(feature = "gpui-ui")]
use view::DesktopView;

#[cfg(feature = "gpui-ui")]
fn main() {
    application().with_assets(assets::Assets).run(|cx| {
        init(cx);
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some("LawKB · 离线法律知识库".into()),
                appears_transparent: false,
                traffic_light_position: None,
            }),
            ..WindowOptions::default()
        };
        open_window(options, cx, |window, cx| {
            cx.new(|cx| DesktopView::new(window, cx))
        })
        .detach_and_log_err(cx);
    });
}

#[cfg(not(feature = "gpui-ui"))]
fn main() {
    eprintln!(
        "lawkb-desktop was built without the GUI. Use --features gpui-ui on a machine with the GPUI target SDK and shader tools."
    );
    std::process::exit(2);
}
