mod canvas_style;
mod mcp_http;
#[cfg(test)]
mod graph;
mod node_catalog;
#[cfg(test)]
mod pipeline;
mod studio_preferences;
mod symbols;
mod updates;
mod wangp;
mod wangp_models;
mod wangp_view;
mod workflow_file;
#[cfg(test)]
mod workflow_view;

use gpui::{App, Application};

const APP_NAME: &str = "WNGP Node Studio";

fn main() {
    let mut args = std::env::args_os().skip(1);
    let install = if args.next().as_deref() == Some(std::ffi::OsStr::new("--wangp")) {
        let Some(path) = args.next() else {
            eprintln!("Usage: wngp-node-studio --wangp <path to wgp.py>");
            return;
        };
        Some(path.into())
    } else {
        None
    };
    Application::new().run(move |cx: &mut App| {
        symbols::register(cx);
        wangp_view::open(cx, install);

        cx.on_window_closed(|cx| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();
        cx.activate(true);
    });
}
