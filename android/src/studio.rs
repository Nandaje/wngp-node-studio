use crate::{lan::Endpoint, node_catalog::Kind, wangp::Session, wangp_models::Model, APP_NAME};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use gpui::{prelude::*, *};
use gpui_kit::component::input::{Input, InputEvent, InputState};
use gpui_mobile::packages::shared_preferences::SharedPreferences;
use serde_json::{json, Value};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};

enum Update {
    Connected(String, Vec<Model>),
    Progress(String, Option<f32>),
    Image(Result<Arc<RenderImage>, String>),
    Finished(Result<String, String>),
}

pub struct Studio {
    endpoint: Entity<InputState>,
    prompt: Entity<InputState>,
    filter: Entity<InputState>,
    server: Option<String>,
    models: Vec<Model>,
    image_model: String,
    video_model: String,
    video: bool,
    image: Option<Arc<RenderImage>>,
    preview_message: String,
    status: String,
    progress: Option<f32>,
    busy: Option<Arc<AtomicBool>>,
    running: bool,
    _subscriptions: Vec<Subscription>,
}

impl Studio {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let saved = SharedPreferences::instance()
            .get_string("wan_mcp_endpoint")
            .unwrap_or_default();
        let endpoint = cx.new(|cx| {
            InputState::new(window, cx)
                .placeholder("192.168.1.20:8000")
                .default_value(saved)
        });
        let prompt = cx.new(|cx| InputState::new(window, cx)
            .placeholder("Describe the shot")
            .default_value("Wide shot of a quiet coastal town at sunrise. A soft breeze moves through the scene."));
        let filter = cx.new(|cx| InputState::new(window, cx).placeholder("Search server models"));
        let subscriptions = [&endpoint, &prompt, &filter]
            .into_iter()
            .map(|input| {
                cx.subscribe_in(input, window, |_, _, event, _, cx| {
                    match event {
                        InputEvent::Focus => gpui_mobile::show_keyboard(),
                        InputEvent::Blur => gpui_mobile::hide_keyboard(),
                        _ => {}
                    }
                    cx.notify();
                })
            })
            .collect();
        Self {
            endpoint,
            prompt,
            filter,
            server: None,
            models: Vec::new(),
            image_model: "z_image".into(),
            video_model: "ltx2_25_22B".into(),
            video: false,
            image: None,
            preview_message: "Image preview".into(),
            status: "Connect to WanGP on your local network.".into(),
            progress: None,
            busy: None,
            running: false,
            _subscriptions: subscriptions,
        }
    }

    fn connect(&mut self, cx: &mut Context<Self>) {
        if self.busy.is_some() {
            return;
        }
        let endpoint = match Endpoint::parse(&self.endpoint.read(cx).value()) {
            Ok(endpoint) => endpoint,
            Err(error) => {
                self.status = error;
                cx.notify();
                return;
            }
        };
        self.server = None;
        self.models.clear();
        self.status = "Connecting to WanGP MCP…".into();
        let server = endpoint.to_string();
        self.worker(cx, move |updates, _| {
            let mut session = Session::connect_lan(&endpoint)?;
            let models = session.models()?;
            let count = models.len();
            updates
                .send_blocking(Update::Connected(server.clone(), models))
                .ok();
            Ok(format!("Connected to {server} · {count} models"))
        });
    }

    fn run(&mut self, cx: &mut Context<Self>) {
        let input = self.endpoint.read(cx).value();
        let Ok(endpoint) = Endpoint::parse(&input) else {
            return;
        };
        if self.busy.is_some() || self.server.as_deref() != Some(endpoint.to_string().as_str()) {
            return;
        }
        let prompt = self.prompt.read(cx).value().trim().to_owned();
        if prompt.is_empty() {
            self.status = "Enter a prompt to run the workflow.".into();
            cx.notify();
            return;
        }
        let image_model = self.image_model.clone();
        let video_model = self.video.then(|| self.video_model.clone());
        self.image = None;
        self.preview_message = "Waiting for the image…".into();
        self.running = true;
        self.status = "Starting workflow…".into();
        self.worker(cx, move |updates, cancel| {
            let mut session = Session::connect_lan(&endpoint)?;
            let prompt = Ok(json!(prompt));
            let image = generate(
                &mut session,
                "wngp.image",
                "Image Generator",
                &image_model,
                &[Some(&prompt)],
                cancel,
                updates,
            )?;
            let image_ref = crate::node_catalog::media_reference(&image, Kind::Image)?;
            updates
                .send_blocking(Update::Progress("Loading image preview…".into(), None))
                .ok();
            updates
                .send_blocking(Update::Image(preview(&mut session, &image_ref, cancel)))
                .ok();
            if let Some(model) = video_model {
                let image = Ok(image);
                let video = generate(
                    &mut session,
                    "wngp.video",
                    "Video Generator",
                    &model,
                    &[Some(&prompt), Some(&image)],
                    cancel,
                    updates,
                )?;
                let output = crate::node_catalog::media_reference(&video, Kind::Video)?;
                Ok(format!("Video saved on WanGP · {output}"))
            } else {
                Ok(format!("Image saved on WanGP · {image_ref}"))
            }
        });
    }

    fn worker(
        &mut self,
        cx: &mut Context<Self>,
        work: impl FnOnce(&async_channel::Sender<Update>, &AtomicBool) -> Result<String, String>
            + Send
            + 'static,
    ) {
        let cancel = Arc::new(AtomicBool::new(false));
        self.busy = Some(cancel.clone());
        let (updates, results) = async_channel::unbounded();
        std::thread::spawn(move || {
            let outcome = work(&updates, &cancel);
            let _ = updates.send_blocking(Update::Finished(outcome));
        });
        cx.spawn(async move |this, cx| {
            while let Ok(update) = results.recv().await {
                if this
                    .update(cx, |studio, cx| {
                        match update {
                            Update::Connected(endpoint, models) => {
                                studio.models = models;
                                choose_available(&studio.models, "image", &mut studio.image_model);
                                choose_available(&studio.models, "video", &mut studio.video_model);
                                let _ = SharedPreferences::instance()
                                    .set_string("wan_mcp_endpoint", &endpoint);
                                studio.server = Some(endpoint);
                            }
                            Update::Progress(status, progress) => {
                                studio.status = status;
                                studio.progress = progress;
                            }
                            Update::Image(Ok(image)) => studio.image = Some(image),
                            Update::Image(Err(error)) => studio.preview_message = error,
                            Update::Finished(result) => {
                                studio.busy = None;
                                studio.running = false;
                                studio.progress = None;
                                studio.status = result.unwrap_or_else(|error| error);
                                if studio.image.is_none()
                                    && studio.preview_message == "Waiting for the image…"
                                {
                                    studio.preview_message = "Image preview".into();
                                }
                            }
                        }
                        cx.notify();
                    })
                    .is_err()
                {
                    break;
                }
            }
        })
        .detach();
        cx.notify();
    }

    fn model_picker(&self, output: &'static str, selected: &str, cx: &mut Context<Self>) -> Div {
        let name = self
            .models
            .iter()
            .find(|model| model.id == selected)
            .map_or(selected, |model| model.name.as_str())
            .to_owned();
        let query = self.filter.read(cx).value().to_lowercase();
        let choices = self
            .models
            .iter()
            .filter(|model| {
                model.output == output
                    && model.id != selected
                    && (model.name.to_lowercase().contains(&query)
                        || model.id.to_lowercase().contains(&query))
            })
            .take(4);
        div()
            .flex()
            .flex_col()
            .gap_1()
            .child(div().text_color(rgb(0xAED9C7)).child(name))
            .children(choices.map(|model| {
                let id = model.id.clone();
                button(
                    SharedString::from(id.clone()),
                    model.name.clone(),
                    self.busy.is_none(),
                )
                .on_click(cx.listener(move |studio, _, _, cx| {
                    if studio.busy.is_none() {
                        if output == "image" {
                            studio.image_model = id.clone();
                        } else {
                            studio.video_model = id.clone();
                        }
                        cx.notify();
                    }
                }))
            }))
    }
}

impl Render for Studio {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.busy.is_none();
        let connected = Endpoint::parse(&self.endpoint.read(cx).value())
            .ok()
            .is_some_and(|endpoint| self.server.as_deref() == Some(endpoint.to_string().as_str()));
        div()
            .size_full()
            .relative()
            .bg(rgb(0x111113))
            .text_color(rgb(0xE4E4E8))
            .child(
                div()
                    .id("workflow")
                    .size_full()
                    .overflow_y_scroll()
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .child(div().text_lg().child(APP_NAME))
                    .child(
                        card("WanGP MCP · LAN")
                            .child(Input::new(&self.endpoint).disabled(!active))
                            .child(
                                button("connect", "Connect", active)
                                    .on_click(cx.listener(|studio, _, _, cx| studio.connect(cx))),
                            ),
                    )
                    .child(card("Text Prompt").child(Input::new(&self.prompt).disabled(!active)))
                    .child(link("↓  Prompt"))
                    .child(
                        card("Image Generator")
                            .child(
                                div()
                                    .w_full()
                                    .h(px(166.))
                                    .rounded_md()
                                    .bg(rgb(0x111113))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .overflow_hidden()
                                    .map(|area| match &self.image {
                                        Some(image) => area.child(
                                            img(image.clone())
                                                .size_full()
                                                .object_fit(ObjectFit::Contain),
                                        ),
                                        None => area.child(
                                            div()
                                                .p_3()
                                                .text_sm()
                                                .child(self.preview_message.clone()),
                                        ),
                                    }),
                            )
                            .when(connected, |node| {
                                node.child(Input::new(&self.filter).disabled(!active))
                            })
                            .child(self.model_picker("image", &self.image_model, cx)),
                    )
                    .child(link(if self.video {
                        "↓  Image → Video start frame"
                    } else {
                        "↓  Image → Preview"
                    }))
                    .child(
                        card("Video Generator")
                            .child(
                                button(
                                    "video-toggle",
                                    if self.video {
                                        "Use image as start frame ✓"
                                    } else {
                                        "Use image as start frame"
                                    },
                                    active,
                                )
                                .on_click(cx.listener(
                                    |studio, _, _, cx| {
                                        if studio.busy.is_none() {
                                            studio.video = !studio.video;
                                            cx.notify();
                                        }
                                    },
                                )),
                            )
                            .when(self.video, |node| {
                                node.child(self.model_picker("video", &self.video_model, cx))
                            }),
                    )
                    .child(
                        card("Run Workflow")
                            .child(div().text_sm().child(self.status.clone()))
                            .when_some(self.progress, |node, value| {
                                node.child(
                                    div()
                                        .w_full()
                                        .h(px(4.))
                                        .rounded_full()
                                        .bg(rgb(0x404048))
                                        .child(
                                            div()
                                                .h_full()
                                                .rounded_full()
                                                .w(relative(value / 100.))
                                                .bg(rgb(0xA5B6F0)),
                                        ),
                                )
                            })
                            .child(
                                button(
                                    "run",
                                    "Run",
                                    active && connected && !self.models.is_empty(),
                                )
                                .on_click(cx.listener(|studio, _, _, cx| studio.run(cx))),
                            )
                            .when(self.running, |node| {
                                node.child(button("stop", "Stop", true).on_click(cx.listener(
                                    |studio, _, _, cx| {
                                        if let Some(cancel) = &studio.busy {
                                            cancel.store(true, Ordering::Relaxed);
                                            studio.status = "Stopping workflow…".into();
                                            cx.notify();
                                        }
                                    },
                                )))
                            }),
                    ),
            )
    }
}

fn card(title: &'static str) -> Div {
    div()
        .flex_none()
        .flex()
        .flex_col()
        .gap_2()
        .p_3()
        .rounded_lg()
        .border_1()
        .border_color(rgb(0x38383F))
        .bg(rgb(0x1C1C21))
        .child(div().text_color(rgb(0xCAD4F2)).child(title))
}

fn link(label: &'static str) -> Div {
    div()
        .flex_none()
        .pl_3()
        .text_sm()
        .text_color(rgb(0xAED9C7))
        .child(label)
}

fn button(
    id: impl Into<ElementId>,
    label: impl Into<SharedString>,
    enabled: bool,
) -> Stateful<Div> {
    div()
        .id(id)
        .min_h(px(44.))
        .px_3()
        .py_2()
        .rounded_md()
        .flex()
        .items_center()
        .bg(rgb(if enabled { 0x343A50 } else { 0x292A30 }))
        .text_color(rgb(if enabled { 0xF0F1F6 } else { 0x85858E }))
        .child(label.into())
}

fn choose_available(models: &[Model], output: &str, selected: &mut String) {
    if !models
        .iter()
        .any(|model| model.output == output && model.id == *selected)
    {
        if let Some(model) = models.iter().find(|model| model.output == output) {
            *selected = model.id.clone();
        }
    }
}

fn generate(
    session: &mut Session,
    node: &str,
    label: &str,
    model: &str,
    inputs: &[Option<&Result<Value, String>>],
    cancel: &AtomicBool,
    updates: &async_channel::Sender<Update>,
) -> Result<Value, String> {
    if cancel.load(Ordering::Relaxed) {
        return Err("Run stopped.".into());
    }
    let args = json!({"settings":{"model_type":model}});
    updates
        .send_blocking(Update::Progress(label.into(), None))
        .ok();
    crate::node_catalog::execute(node, args, inputs, &mut |tool, arguments| {
        session.run_tool(tool, arguments, cancel, |status, progress| {
            let message =
                status.map_or_else(|| label.into(), |status| format!("{label} · {status}"));
            updates
                .send_blocking(Update::Progress(message, progress))
                .ok();
        })
    })
}

fn preview(
    session: &mut Session,
    source: &str,
    cancel: &AtomicBool,
) -> Result<Arc<RenderImage>, String> {
    const MAX_PREVIEW_BYTES: u64 = 24 * 1024 * 1024;
    let transfer = session.call(
        "wangp_session",
        json!({"action":"create_file_download","arguments":{"source":source}}),
        Some(cancel),
    )?;
    let size = transfer["size_bytes"]
        .as_u64()
        .filter(|size| (1..=MAX_PREVIEW_BYTES).contains(size))
        .ok_or("Image unavailable or larger than the 24 MB preview limit.")?;
    let token = transfer["token"]
        .as_str()
        .filter(|token| {
            !token.is_empty()
                && token
                    .bytes()
                    .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, b'-' | b'_' | b'.'))
        })
        .ok_or("WanGP returned an invalid preview transfer.")?;
    let mut bytes = Vec::with_capacity(size as usize);
    while (bytes.len() as u64) < size {
        if cancel.load(Ordering::Relaxed) {
            return Err("Run stopped.".into());
        }
        let offset = bytes.len() as u64;
        let length = (size - offset).min(1024 * 1024);
        let uri = format!("wangp://files/{token}/{offset}/{length}");
        let contents = session.read_resource(&uri)?;
        let chunk = contents
            .pointer("/contents/0/blob")
            .and_then(Value::as_str)
            .ok_or("WanGP did not return image data.")?;
        if chunk.len() as u64 != length.div_ceil(3) * 4 {
            return Err("WanGP returned an incomplete image preview.".into());
        }
        let decoded = STANDARD.decode(chunk).map_err(|error| error.to_string())?;
        if decoded.len() as u64 != length {
            return Err("WanGP returned an incomplete image preview.".into());
        }
        bytes.extend(decoded);
    }
    let mut reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| error.to_string())?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(8192);
    limits.max_image_height = Some(8192);
    limits.max_alloc = Some(128 * 1024 * 1024);
    reader.limits(limits);
    let mut frame = reader
        .decode()
        .map_err(|error| error.to_string())?
        .thumbnail(1024, 1024)
        .into_rgba8();
    for pixel in frame.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Ok(Arc::new(RenderImage::new([image::Frame::new(frame)])))
}
