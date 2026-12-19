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
    AppContext as _, TitlebarOptions, WindowOptions, application, assets, init, open_window,
};
#[cfg(feature = "gpui-ui")]
use view::DesktopView;

#[cfg(feature = "gpui-ui")]
fn startup_log(message: impl AsRef<str>) {
    let Some(path) = std::env::var_os("LAWKB_DESKTOP_STARTUP_LOG") else {
        return;
    };
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |duration| duration.as_secs());
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
    {
        let _ = std::io::Write::write_fmt(
            &mut file,
            format_args!("{timestamp} {}\n", message.as_ref()),
        );
    }
}

#[cfg(feature = "gpui-ui")]
fn main() {
    startup_log("entering desktop main");
    application().with_assets(assets::Assets).run(|cx| {
        startup_log("GPUI event loop entered");
        init(cx);
        startup_log("GPUI initialization completed");
        let options = WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some("LawKB · 离线法律知识库".into()),
                appears_transparent: false,
                traffic_light_position: None,
            }),
            ..WindowOptions::default()
        };
        let opening = open_window(options, cx, |window, cx| {
            cx.new(|cx| DesktopView::new(window, cx))
        });
        startup_log("GPUI window creation requested");
        cx.spawn(async move |_| match opening.await {
            Ok(_) => startup_log("GPUI window opened"),
            Err(error) => startup_log(format!("GPUI window creation failed: {error:#}")),
        })
        .detach();
    });
    startup_log("GPUI event loop returned");
}

#[cfg(not(feature = "gpui-ui"))]
fn main() {
    eprintln!(
        "lawkb-desktop was built without the GUI. Use --features gpui-ui on a machine with the GPUI target SDK and shader tools."
    );
    std::process::exit(2);
}
