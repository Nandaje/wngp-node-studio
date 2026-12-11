mod lan;

#[cfg(target_os = "android")]
mod studio;

#[cfg(target_os = "android")]
#[allow(dead_code)]
#[path = "../../src/mcp_http.rs"]
mod mcp_http;
#[cfg(target_os = "android")]
#[allow(dead_code)]
#[path = "../../src/node_catalog.rs"]
mod node_catalog;
#[cfg(target_os = "android")]
#[allow(dead_code)]
#[path = "../../src/wangp.rs"]
mod wangp;
#[cfg(target_os = "android")]
#[allow(dead_code)]
#[path = "../../src/wangp_models.rs"]
mod wangp_models;

#[cfg(target_os = "android")]
const APP_NAME: &str = "WNGP Node Studio";

#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(app: android_activity::AndroidApp) {
    use gpui::{App, AppContext, Application, WindowOptions};
    use gpui_kit::component::{Root, Theme, ThemeMode};
    use gpui_mobile::android::jni;

    android_logger::init_once(
        android_logger::Config::default()
            .with_max_level(log::LevelFilter::Info)
            .with_tag("wngp-node-studio"),
    );
    jni::install_panic_hook();
    let _platform = jni::init_platform(&app);
    let Some(platform) = jni::shared_platform() else {
        log::error!("Android platform initialization failed");
        return;
    };
    Application::with_platform(platform.into_rc()).run(|cx: &mut App| {
        gpui_kit::init(cx);
        Theme::change(ThemeMode::Dark, None, cx);
        if let Err(error) = cx.open_window(WindowOptions::default(), |window, cx| {
            let studio = cx.new(|cx| studio::Studio::new(window, cx));
            cx.new(|cx| Root::new(studio, window, cx))
        }) {
            log::error!("Could not open WNGP Node Studio. {error:#}");
        }
        cx.activate(true);
    });
}
