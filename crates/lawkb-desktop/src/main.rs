#![cfg_attr(
    all(target_os = "windows", not(debug_assertions), not(test)),
    windows_subsystem = "windows"
)]

#[cfg(any(feature = "gpui-ui", test))]
mod chat;
#[cfg(any(feature = "gpui-ui", test))]
mod preferences;
#[cfg(any(feature = "gpui-ui", test))]
mod presenter;
#[cfg(feature = "gpui-ui")]
mod reader_text;
#[cfg(any(feature = "gpui-ui", test))]
mod retrieval_notices;
#[cfg(any(feature = "gpui-ui", test))]
mod service;
#[cfg(any(feature = "gpui-ui", test))]
mod settings;
#[cfg(feature = "gpui-ui")]
mod settings_controls;
#[cfg(feature = "gpui-ui")]
mod settings_focus;
#[cfg(any(feature = "gpui-ui", test))]
mod single_instance;
#[cfg(feature = "gpui-ui")]
mod view;
#[cfg(any(feature = "gpui-ui", test))]
mod visual;

#[cfg(feature = "gpui-ui")]
use gpui_kit::{
    AppContext as _, TitlebarOptions, WindowBounds, WindowOptions, application, assets, init,
    open_window, px, size,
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
    let _instance = match single_instance::SingleInstanceGuard::acquire_default() {
        Ok(guard) => guard,
        Err(single_instance::SingleInstanceError::AlreadyRunning { path, owner_pid }) => {
            startup_log(format!(
                "another LawKB desktop instance is already running (pid={owner_pid:?} lock={})",
                path.display(),
            ));
            let activated = single_instance::activate_existing_window(owner_pid);
            startup_log(format!(
                "existing desktop activation {}",
                if activated {
                    "requested"
                } else {
                    "was unavailable"
                }
            ));
            return;
        }
        Err(error) => {
            startup_log(format!(
                "could not acquire the single-instance lock: {error}"
            ));
            std::process::exit(1);
        }
    };
    startup_log("entering desktop main");
    application().with_assets(assets::Assets).run(|cx| {
        startup_log("GPUI event loop entered");
        init(cx);
        gpui_kit::component::set_locale("zh-CN");
        startup_log("GPUI initialization completed");
        let options = WindowOptions {
            window_bounds: Some(WindowBounds::centered(
                None,
                size(px(1200.0), px(800.0)),
                cx,
            )),
            titlebar: Some(TitlebarOptions {
                title: Some("LawKB · 离线法律知识库".into()),
                appears_transparent: false,
                traffic_light_position: None,
            }),
            window_min_size: Some(size(px(760.0), px(520.0))),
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
