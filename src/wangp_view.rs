mod chrome;
mod deepy_settings;
mod mmgp;
mod text_editor;
mod updater;
use chrome::is_generator;
use text_editor::TextField;
use updater::PendingUpdateSlot;

use std::{
    path::{Component, Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
};

use gpui::prelude::*;
use gpui::{
    canvas, div, fill, point, px, rgb, size, App, Bounds, ClipboardItem, Context, Div, FocusHandle,
    FontWeight, KeyDownEvent, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent,
    PathPromptOptions, Pixels, Point, PromptLevel, ScrollWheelEvent, TitlebarOptions, Window,
    WindowBounds, WindowOptions,
};
use serde_json::Value;

use crate::canvas_style::{control, link_bounds, paint_grid, paint_link, port};
use crate::node_catalog::{self, Kind};
use crate::studio_preferences::{StudioPreferences, WanGpConnection};
use crate::symbols::{self, icon};
use crate::wangp::{
    dependency_order, local_tools, python_for, run_graph, MediaFolders, Results, Session, Tool,
    ToolNode,
};
use crate::wangp_models::{self, Model, ReferenceModel};
use crate::workflow_file::WorkflowFile;

const BAR: u32 = 0x242426;
const PANEL: u32 = 0x1c1c1e;
const CANVAS: u32 = 0x101012;
const BORDER: u32 = 0x303035;
const SELECTED: u32 = 0x648df6;
const PRIMARY: u32 = 0x3868d4;
const MUTED: u32 = 0xa2a2a9;
const HEADER: f32 = 44.0;
const RAIL: f32 = 46.0;
const SIDEBAR: f32 = 230.0;
const RIGHT_PANEL: f32 = 304.0;
const CARD: f32 = 222.0;
const SOCKET_Y: f32 = 52.0;
const SOCKET_GAP: f32 = 24.0;
const GENERATOR_PREVIEW_TOP: f32 = 36.0;
const PREVIEW_SPACE: f32 = 119.0;
const TERMINAL: f32 = 64.0;
const STATUS_HEIGHT: f32 = 24.0;
const CARET: &str = "▏";

pub fn open(cx: &mut App, install: Option<PathBuf>) {
    let pending_update: PendingUpdateSlot = Arc::new(std::sync::Mutex::new(None));
    let update_on_quit = pending_update.clone();
    cx.on_app_quit(move |_| {
        if let Some((update, _)) = update_on_quit.lock().unwrap().take() {
            if let Err(error) = update.launch() {
                eprintln!("Could not launch the update installer. {error}");
            }
        }
        std::future::ready(())
    })
    .detach();
    let bounds = Bounds::centered(None, size(px(1440.0), px(864.0)), cx);
    let window = cx.open_window(
        WindowOptions {
            titlebar: Some(TitlebarOptions {
                title: Some(crate::APP_NAME.into()),
                ..Default::default()
            }),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            window_min_size: Some(size(px(950.0), px(600.0))),
            ..Default::default()
        },
        |window, cx| {
            cx.new(|cx| {
                let mut view = WanGpView::new(cx, pending_update);
                view.apply_document(WorkflowFile::starter(), None);
                view.fit(window);
                view.check_updates(cx);
                if let Some(script) = install {
                    let python = if view.preferences.wangp.script.as_ref() == Some(&script) {
                        view.preferences.wangp.python.clone()
                    } else {
                        None
                    };
                    let port = (view.preferences.wangp.script.as_ref() == Some(&script))
                        .then_some(view.preferences.wangp.mcp_port)
                        .flatten();
                    view.load_tools(Some(script), python, port, cx);
                } else if view.preferences.wangp_auto_connect
                    && (view.preferences.wangp.script.is_some() || view.preferences.wangp.mcp_port.is_some())
                {
                    view.load_tools(
                        view.preferences.wangp.script.clone(),
                        view.preferences.wangp.python.clone(),
                        view.preferences.wangp.mcp_port,
                        cx,
                    );
                }
                view
            })
        },
    );
    if let Err(error) = window {
        eprintln!("Could not open WanGP Nodes: {error}");
        cx.quit();
    }
}

enum Drag {
    Node(usize, Point<Pixels>),
    Grab(usize, Point<Pixels>, Point<Pixels>),
    Resize(usize, Point<Pixels>),
    Pan(Point<Pixels>),
    Link(usize, Point<Pixels>, Option<(usize, usize)>),
    LazyLink(usize, Point<Pixels>),
    Prompt(gpui::TextLayout, Option<usize>),
}

enum DocumentAction {
    New,
    Starter,
    Open,
    Assistant(WorkflowFile),
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum RightPanel {
    Assistant,
    Inspector,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
enum AgentProvider {
    #[default]
    Deepy,
    Codex,
    Antigravity,
}

impl AgentProvider {
    fn label(self) -> &'static str {
        match self {
            Self::Deepy => "WanGP Deepy",
            Self::Codex => "Codex",
            Self::Antigravity => "Antigravity",
        }
    }

    fn id(self) -> &'static str {
        match self {
            Self::Deepy => "deepy",
            Self::Codex => "codex",
            Self::Antigravity => "antigravity",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum TerminalTab {
    Terminal,
    Logs,
    Console,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Menu {
    Workflow,
    Edit,
    View,
    Help,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum SettingsSection {
    General,
    Appearance,
    WanGp,
    Deepy,
    Models,
    Canvas,
    Shortcuts,
    Extensions,
    About,
}

impl SettingsSection {
    fn glyph(self) -> char {
        match self {
            Self::General => symbols::SETTINGS,
            Self::Appearance => symbols::PALETTE,
            Self::WanGp => symbols::CABLE,
            Self::Deepy => symbols::AGENT,
            Self::Models => symbols::MODELS,
            Self::Canvas => symbols::NODES,
            Self::Shortcuts => symbols::KEYBOARD,
            Self::Extensions => symbols::EXTENSION,
            Self::About => symbols::INFO,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Self::General => "General",
            Self::Appearance => "Appearance",
            Self::WanGp => "WanGP",
            Self::Deepy => "Deepy",
            Self::Models => "Models",
            Self::Canvas => "Nodes & Canvas",
            Self::Shortcuts => "Shortcuts",
            Self::Extensions => "Extensions",
            Self::About => "About",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Library {
    Nodes,
    Models,
    Guide,
}

struct WanGpView {
    pending_update: PendingUpdateSlot,
    available_update: Option<crate::updates::Update>,
    update_message: String,
    update_busy: bool,
    session: Option<Session>,
    active_connection: Option<(PathBuf, PathBuf)>,
    active_mcp_port: Option<u16>,
    connecting: bool,
    connection_status: Option<Result<String, String>>,
    tools: Vec<Tool>,
    models: Vec<Model>,
    model_files: std::collections::HashMap<String, bool>,
    mcp_model_check: Option<Arc<AtomicBool>>,
    mcp_model_download: Option<bool>,
    mmgp_menu: mmgp::MemoryMenu,
    mmgp_picker: Option<mmgp::MemoryPicker>,
    checking_model_files: bool,
    downloading_model: Option<String>,
    model_reference: Vec<ReferenceModel>,
    library: Library,
    guide_entry: Option<usize>,
    nodes: Vec<ToolNode>,
    origins: Vec<Point<Pixels>>,
    card_sizes: Vec<[f32; 2]>,
    results: Results,
    video_posters: std::collections::HashMap<PathBuf, Option<Arc<gpui::RenderImage>>>,
    selected: Option<usize>,
    canvas_focus: FocusHandle,
    drag: Option<Drag>,
    offset: Point<Pixels>,
    zoom: f32,
    busy: bool,
    message: String,
    document: Option<PathBuf>,
    dirty: bool,
    search: String,
    search_focus: FocusHandle,
    model_picker: Option<usize>,
    model_search: String,
    model_search_focus: FocusHandle,
    prompt_focus: FocusHandle,
    editing_field: Option<TextField>,
    inline_prompt_scroll: gpui::ScrollHandle,
    prompt_anchor: usize,
    prompt_cursor: usize,
    running_node: Option<usize>,
    running_percent: Option<f32>,
    cancellation: Option<Arc<AtomicBool>>,
    media_folders: MediaFolders,
    connected: bool,
    library_open: bool,
    right_panel: Option<RightPanel>,
    terminal_open: bool,
    terminal_tab: TerminalTab,
    menu: Option<Menu>,
    pan_mode: bool,
    preferences: StudioPreferences,
    settings: Option<(SettingsSection, StudioPreferences)>,
    settings_query: String,
    mcp_port_text: String,
    settings_error: Option<String>,
    assistant_focus: FocusHandle,
    assistant_text: String,
    assistant_provider: AgentProvider,
    assistant_history: [Vec<(bool, String)>; 3],
    assistant_working: bool,
    assistant_plans: [Option<WorkflowFile>; 3],
    deepy_models: Vec<(String, String)>,
    deepy_default: String,
    deepy_model: String,
    deepy_picker: bool,
    deepy_quantization_menu: std::collections::HashMap<String, deepy_settings::DeepyQuantization>,
    deepy_quantization: String,
    deepy_quantization_picker: bool,
    deepy_configuration: Option<deepy_settings::DeepyConfiguration>,
    deepy_config_loading: bool,
    deepy_config_draft: std::collections::HashMap<String, String>,
    deepy_config_dropdown: Option<String>,
    deepy_config_tab: &'static str,
    deepy_config_status: String,
    agent_models: String,
}

impl Drop for WanGpView {
    fn drop(&mut self) {
        self.cancel_mcp_model_check();
        if let Some(flag) = &self.cancellation {
            flag.store(true, Ordering::Relaxed);
        }
    }
}

impl WanGpView {
    fn new(cx: &mut Context<Self>, pending_update: PendingUpdateSlot) -> Self {
        let preferences = StudioPreferences::load();
        Self {
            pending_update,
            available_update: None,
            update_message: String::new(),
            update_busy: false,
            session: None,
            active_connection: None,
            active_mcp_port: None,
            connecting: false,
            connection_status: None,
            tools: node_catalog::tools()
                .into_iter()
                .chain(local_tools())
                .collect(),
            models: Vec::new(),
            model_files: Default::default(),
            mcp_model_check: None,
            mcp_model_download: None,
            mmgp_menu: Default::default(),
            mmgp_picker: None,
            checking_model_files: false,
            downloading_model: None,
            model_reference: wangp_models::reference_catalog(),
            library: Library::Nodes,
            guide_entry: None,
            nodes: Vec::new(),
            origins: Vec::new(),
            card_sizes: Vec::new(),
            results: Vec::new(),
            video_posters: Default::default(),
            selected: None,
            drag: None,
            offset: Point::default(),
            zoom: 1.0,
            busy: false,
            message: "Add a node or connect WanGP to load its models and tools.".into(),
            document: None,
            dirty: false,
            search: String::new(),
            search_focus: cx.focus_handle(),
            model_picker: None,
            model_search: String::new(),
            model_search_focus: cx.focus_handle(),
            prompt_focus: cx.focus_handle(),
            editing_field: None,
            inline_prompt_scroll: gpui::ScrollHandle::new(),
            prompt_anchor: 0,
            prompt_cursor: 0,
            running_node: None,
            running_percent: None,
            cancellation: None,
            media_folders: MediaFolders::default(),
            connected: false,
            library_open: false,
            right_panel: preferences.assistant.then_some(RightPanel::Assistant),
            terminal_open: preferences.terminal,
            terminal_tab: TerminalTab::Terminal,
            menu: None,
            pan_mode: false,
            preferences,
            settings: None,
            settings_query: String::new(),
            mcp_port_text: String::new(),
            settings_error: None,
            assistant_focus: cx.focus_handle(),
            assistant_text: String::new(),
            assistant_provider: AgentProvider::default(),
            assistant_history: Default::default(),
            assistant_working: false,
            canvas_focus: cx.focus_handle(),
            assistant_plans: Default::default(),
            deepy_models: Vec::new(),
            deepy_default: String::new(),
            deepy_model: String::new(),
            deepy_picker: false,
            deepy_quantization_menu: Default::default(),
            deepy_quantization: String::new(),
            deepy_quantization_picker: false,
            deepy_configuration: None,
            deepy_config_loading: false,
            deepy_config_draft: Default::default(),
            deepy_config_dropdown: None,
            deepy_config_tab: "Engine",
            deepy_config_status: String::new(),
            agent_models: String::new(),
        }
    }
}

impl WanGpView {
    fn pick_path(&mut self, python: bool, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let prompt = if python {
            "Select the Python executable used by WanGP"
        } else {
            "Select WanGP's wgp.py"
        };
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(prompt.into()),
        });
        self.busy = true;
        cx.spawn(async move |view, cx| {
            let result = picker.await;
            let _ = view.update(cx, |view, cx| {
                view.busy = false;
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let (Some(path), Some((_, draft))) =
                            (paths.into_iter().next(), &mut view.settings)
                        {
                            if python {
                                draft.wangp.python = Some(path);
                                view.connection_status = None;
                            } else if path.file_name() == Some(std::ffi::OsStr::new("wgp.py"))
                                && path.is_file()
                            {
                                draft.wangp.script = Some(path);
                                view.connection_status = None;
                            } else {
                                view.connection_status =
                                    Some(Err("Select wgp.py in your WanGP installation.".into()));
                            }
                        }
                    }
                    Ok(Ok(None)) => {}
                    _ => {
                        view.connection_status =
                            Some(Err("The file picker could not select a path.".into()));
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn select_upload(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let picker = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Choose an image, video, or audio file".into()),
        });
        self.busy = true;
        cx.spawn(async move |view, cx| {
            let result = picker.await;
            let _ = view.update(cx, |view, cx| {
                view.busy = false;
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.first() {
                            if node_catalog::media_kind(path).is_some() {
                                view.nodes[index].arguments["path"] =
                                    Value::String(path.to_string_lossy().into_owned());
                                let removed = view.prune_links(index);
                                view.changed();
                                view.message = if removed == 0 {
                                    "File ready to upload when the node runs.".into()
                                } else {
                                    format!("File selected. Removed {removed} incompatible links.")
                                };
                            } else {
                                view.message =
                                    "Choose a supported image, video, or audio file.".into();
                            }
                        }
                    }
                    Ok(Ok(None)) => {}
                    _ => view.message = "The file picker could not select a path.".into(),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn export_result(&mut self, value: Value, media: Option<PathBuf>, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let directory = std::env::current_dir().unwrap_or_default();
        let name = media
            .as_ref()
            .and_then(|path| path.file_name())
            .and_then(|name| name.to_str())
            .unwrap_or("render-output.json");
        let picker = cx.prompt_for_new_path(&directory, Some(name));
        self.busy = true;
        cx.spawn(async move |view, cx| {
            let result = picker.await;
            let export = cx
                .background_spawn(async move {
                    let path = match result {
                        Ok(Ok(Some(path))) => path,
                        Ok(Ok(None)) => return Ok(None),
                        _ => return Err("The export dialog could not select a path.".to_owned()),
                    };
                    use std::io::Write;
                    let parent = path.parent().ok_or("Choose an export folder.")?;
                    let mut file = tempfile::NamedTempFile::new_in(parent)
                        .map_err(|error| error.to_string())?;
                    if let Some(media) = media {
                        let mut source =
                            std::fs::File::open(media).map_err(|error| error.to_string())?;
                        std::io::copy(&mut source, &mut file).map_err(|error| error.to_string())?;
                    } else {
                        serde_json::to_writer_pretty(&mut file, &value)
                            .map_err(|error| error.to_string())?;
                    }
                    file.flush().map_err(|error| error.to_string())?;
                    file.persist(&path)
                        .map_err(|error| error.error.to_string())?;
                    Ok(Some(path))
                })
                .await;
            let _ = view.update(cx, |view, cx| {
                view.busy = false;
                match export {
                    Ok(Some(path)) => view.message = format!("Exported {}", path.display()),
                    Ok(None) => {}
                    Err(error) => view.message = error,
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn load_tools(
        &mut self,
        script: Option<PathBuf>,
        python: Option<PathBuf>,
        port: Option<u16>,
        cx: &mut Context<Self>,
    ) {
        let local = script.map(|script| {
            let script = std::path::absolute(&script).unwrap_or(script);
            let python = python.unwrap_or_else(|| python_for(&script));
            (script, python)
        });
        self.busy = true;
        self.connecting = true;
        self.connection_status = None;
        self.message = "Connecting to WanGP…".into();
        let task = cx.background_spawn(async move {
            let mut session = if let Some(port) = port {
                Session::connect_http(port, local.as_ref())?
            } else {
                let (script, python) = local.as_ref().ok_or("Enter an MCP port or choose WanGP's wgp.py.")?;
                Session::start(script, python)?
            };
            let tools = session.discover()?;
            let mcp_download = if port.is_some() {
                tools.iter().find(|tool| tool.name == "wangp_plugins")
                    .filter(|_| session.has_checkpoint_plugin())
                    .map(|tool| tool.schema.pointer("/properties/wait").is_some())
            } else {
                None
            };
            let models = if tools.iter().any(|tool| tool.name == "wangp_models") {
                session.models()
            } else {
                Ok(Vec::new())
            };
            let media_folders = if tools.iter().any(|tool| tool.name == "wangp_workspace") {
                session.media_folders()
            } else {
                MediaFolders::default()
            };
            Ok::<_, String>((session, tools, models, media_folders, local, mcp_download))
        });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |view, cx| {
                view.busy = false;
                view.connecting = false;
                match result {
                    Ok((session, tools, models, media_folders, local, mcp_download)) => {
                        let count = tools.len();
                        view.session = Some(session);
                        view.connected = true;
                        view.active_connection = local;
                        view.active_mcp_port = port;
                        view.mcp_model_download = mcp_download;
                        view.cancel_mcp_model_check();
                        view.model_files.clear();
                        view.mmgp_menu = Default::default();
                        view.mmgp_picker = None;
                        view.deepy_models.clear();
                        view.deepy_quantization_menu.clear();
                        view.deepy_quantization.clear();
                        view.deepy_quantization_picker = false;
                        view.deepy_configuration = None;
                        view.deepy_model.clear();
                        view.deepy_default.clear();
                        view.agent_models.clear();
                        view.tools = node_catalog::tools()
                            .into_iter()
                            .chain(local_tools())
                            .chain(tools)
                            .collect();
                        view.media_folders = media_folders;
                        view.results.fill(None);
                        view.message = match models {
                            Ok(models) => {
                                let model_count = models.len();
                                view.models = models;
                                format!("WanGP connected. {model_count} models and {count} tool entries available.")
                            }
                            Err(error) => {
                                view.models.clear();
                                format!("WanGP connected. Model lookup failed. {error}")
                            }
                        };
                        view.connection_status = Some(Ok(view.message.clone()));
                        view.update_model_files(None, cx);
                    }
                    Err(error) => {
                        view.message = error.clone();
                        view.connection_status = Some(Err(error));
                    }
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn disconnect_wangp(&mut self) {
        self.cancel_mcp_model_check();
        self.session = None;
        self.active_connection = None;
        self.active_mcp_port = None;
        self.mcp_model_download = None;
        self.deepy_models.clear();
        self.deepy_configuration = None;
        self.deepy_default.clear();
        self.deepy_model.clear();
        self.deepy_picker = false;
        self.deepy_quantization_menu.clear();
        self.deepy_quantization.clear();
        self.deepy_quantization_picker = false;
        self.agent_models.clear();
        self.connected = false;
        self.models.clear();
        self.model_files.clear();
        self.mmgp_menu = Default::default();
        self.mmgp_picker = None;
        self.tools = node_catalog::tools()
            .into_iter()
            .chain(local_tools())
            .collect();
        self.media_folders = MediaFolders::default();
        self.results.fill(None);
        self.message = "WanGP disconnected.".into();
        self.connection_status = Some(Ok(self.message.clone()));
    }

    fn add(&mut self, tool: Tool, window: &Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let index = self.nodes.len();
        let viewport = self.canvas_size(window);
        let center = point(viewport.x * 0.5, (viewport.y * 0.35).max(px(110.0)));
        let top_left = (center - self.offset) * (1.0 / self.zoom) - point(px(CARD * 0.5), px(40.0));
        let shift = px(26.0 * (index % 6) as f32);
        self.origins.push(top_left + point(shift, shift));
        self.card_sizes.push([CARD, 0.0]);
        self.results.push(None);
        self.nodes.push(ToolNode {
            arguments: tool.default_arguments(),
            tool,
            sources: Vec::new(),
        });
        self.selected = Some(index);
        self.dirty = true;
        cx.notify();
    }

    fn switch_library(&mut self, library: Library, cx: &mut Context<Self>) {
        if self.library != library {
            self.library = library;
            self.search.clear();
            self.guide_entry = None;
            cx.notify();
        }
    }

    fn model_target(&self) -> Option<usize> {
        self.selected.filter(|&index| {
            matches!(
                self.nodes[index].tool.name.as_str(),
                "wngp.image"
                    | "wngp.mesh"
                    | "wngp.zimage"
                    | "wngp.video"
                    | "wngp.ltx25"
                    | "wngp.voice"
                    | "wangp_generate"
            )
        })
    }

    fn model_fits(&self, model: &Model, index: usize) -> bool {
        let tool = &self.nodes[index].tool;
        let output = match tool.name.as_str() {
            "wngp.zimage" => return model.id.starts_with("z_image"),
            "wngp.ltx25" => return model.id.starts_with("ltx2_25_"),
            "wngp.image" => "image",
            "wngp.mesh" => "3d",
            "wngp.video" => "video",
            "wngp.voice" => "audio",
            _ => match tool.preset.as_deref() {
                Some("gen_image") => "image",
                Some("gen_video") => "video",
                Some("gen_3d") => "3d",
                _ => return true,
            },
        };
        model.output.split('/').any(|kind| kind == output)
    }

    fn choose_model(&mut self, model: &Model, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if let Some(index) = self.model_target() {
            if !self.model_fits(model, index) {
                return;
            }
            let args = &mut self.nodes[index].arguments;
            if args.get("settings").is_none() {
                args["settings"] = serde_json::json!({"prompt":""});
            }
            if let Some(settings) = args["settings"].as_object_mut() {
                settings.insert("model_type".into(), Value::String(model.id.clone()));
                settings.remove("template");
                self.model_picker = None;
                self.changed();
                self.message = format!("Selected {} ({})", model.name, model.id);
            } else {
                self.message = "The model picker edits one settings object. Edit batch settings with Paste JSON.".into();
            }
        } else {
            cx.write_to_clipboard(ClipboardItem::new_string(model.id.clone()));
            self.message = format!("Copied WanGP model ID {}", model.id);
        }
        cx.notify();
    }

    fn model_library(&self, query: &str, cx: &mut Context<Self>) -> Div {
        let target = self.model_target();
        let mut models = self
            .models
            .iter()
            .enumerate()
            .filter(|(_, model)| {
                target.is_none_or(|index| self.model_fits(model, index))
                    && wangp_models::query_matches(query, &[&model.name, &model.id, &model.output])
            })
            .peekable();
        let empty = models.peek().is_none();
        let guidance = if self.models.is_empty() {
            "Connect WanGP to load model IDs. The Guide is available offline.".to_owned()
        } else if let Some(index) = target {
            format!("Choose a model for {}.", self.nodes[index].tool.label())
        } else {
            "Select a generator to apply a model. Click a model here to copy its ID.".to_owned()
        };
        div()
            .child(
                div()
                    .px_3()
                    .py_2()
                    .text_color(rgb(0xbcbcbc))
                    .child(guidance),
            )
            .when(empty && !self.models.is_empty(), |list| {
                list.child(div().px_3().child("No matching models"))
            })
            .when(self.connected && self.active_connection.is_none() && !self.models.is_empty()
                && (self.mcp_model_download.is_some() || self.tools.iter().any(|tool| tool.name == "wangp_validate")), |list| {
                list.child(div().px_2().pb_2().child(
                    control("refresh-mcp-models", if self.mcp_model_check.is_some() { "Checking model files…" } else { "Refresh model status" })
                        .on_click(cx.listener(|view, _, _, cx| view.refresh_mcp_model_files(cx))),
                ))
            })
            .children(models.map(|(index, model)| {
                let model = model.clone();
                let action_model = model.id.clone();
                let local = self.model_files.get(&model.id).copied();
                let active = self.downloading_model.as_deref() == Some(model.id.as_str());
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .pr_2()
                    .child(
                        div()
                            .id(("backend-model", index))
                            .flex_1()
                            .min_w_0()
                            .px_2()
                            .py_2()
                            .cursor_pointer()
                            .hover(|style| style.bg(rgb(0x454545)))
                            .child(model.name.clone())
                            .child(
                                div()
                                    .text_size(px(10.0))
                                    .text_color(rgb(0xa7a7a7))
                                    .child(format!("{} · {}", model.output, model.id)),
                            )
                            .on_click(
                                cx.listener(move |view, _, _, cx| view.choose_model(&model, cx)),
                            ),
                    )
                    .child(if local == Some(true) {
                        div()
                            .px_2()
                            .py_1()
                            .rounded_full()
                            .bg(rgb(0x253e32))
                            .text_color(rgb(0x9cddb1))
                            .text_size(px(10.0))
                            .child("Local")
                            .into_any_element()
                    } else if active || self.checking_model_files && local.is_none() {
                        div()
                            .text_size(px(10.0))
                            .text_color(rgb(MUTED))
                            .child(if active {
                                "Downloading…"
                            } else {
                                "Checking…"
                            })
                            .into_any_element()
                    } else if self.active_connection.is_none()
                        && !(self.mcp_model_download.is_some() && local == Some(false))
                    {
                        div().text_size(px(10.0)).text_color(rgb(MUTED))
                            .child(if local == Some(false) { "Weights missing" } else if self.mcp_model_check.is_some() { "Checking…" } else { "Unknown" })
                            .into_any_element()
                    } else {
                        control(
                            if local.is_none() {
                                "check-model-files"
                            } else {
                                "download-model-files"
                            },
                            if local.is_none() { "Check" } else { "Download" },
                        )
                        .id(("model-file-action", index))
                        .text_size(px(10.0))
                        .flex_none()
                        .when(self.busy, |button| button.opacity(0.5))
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.update_model_files(
                                local.is_some().then(|| action_model.clone()),
                                cx,
                            );
                        }))
                        .into_any_element()
                    })
            }))
    }

    fn update_model_files(&mut self, download: Option<String>, cx: &mut Context<Self>) {
        if self.busy || self.checking_model_files {
            return;
        }
        if let Some(model) = download.as_ref() {
            if let (Some(port), Some(asynchronous)) = (self.active_mcp_port, self.mcp_model_download) {
                self.download_model_through_mcp(port, asynchronous, model.clone(), cx);
                return;
            }
        }
        let Some((script, python)) = self.active_connection.clone() else {
            if download.is_none() {
                self.refresh_mcp_model_files(cx);
            }
            return;
        };
        self.checking_model_files = true;
        if let Some(id) = &download {
            self.downloading_model = Some(id.clone());
            self.busy = true;
            self.message = format!("Downloading {id}…");
        }
        let connection = (script.clone(), python.clone());
        let requested = download.clone();
        let task = cx.background_spawn(async move {
            Session::model_files(&script, &python, requested.as_deref())
        });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |view, cx| {
                view.checking_model_files = false;
                if download.is_some() {
                    view.downloading_model = None;
                    view.busy = false;
                }
                if view.active_connection.as_ref() == Some(&connection) {
                    match result {
                        Ok(result) => {
                            if let Ok(statuses) = serde_json::from_value(result["statuses"].clone())
                            {
                                view.model_files = statuses;
                            }
                            if let Ok(menu) = serde_json::from_value(result["mmgp_menu"].clone()) {
                                view.mmgp_menu = menu;
                            }
                            if let Ok(models) =
                                serde_json::from_value(result["deepy_models"].clone())
                            {
                                view.deepy_models = models;
                            }
                            if let Ok(menu) =
                                serde_json::from_value(result["deepy_quantization"].clone())
                            {
                                view.deepy_quantization_menu = menu;
                            }
                            view.deepy_default =
                                result["deepy_default"].as_str().unwrap_or_default().into();
                            view.agent_models =
                                result["agent_models"].as_str().unwrap_or_default().into();
                            if let Some(id) = download {
                                view.message = match result["error"].as_str() {
                                    Some(error) => {
                                        format!("Could not finish downloading {id}. {error}")
                                    }
                                    None => format!("{id} is now available locally."),
                                };
                            }
                        }
                        Err(error) => view.message = error,
                    }
                } else if view.connected {
                    view.update_model_files(None, cx);
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn cancel_mcp_model_check(&mut self) {
        if let Some(cancel) = self.mcp_model_check.take() {
            cancel.store(true, Ordering::Relaxed);
        }
    }

    fn refresh_mcp_model_files(&mut self, cx: &mut Context<Self>) {
        let Some(port) = self.active_mcp_port else { return };
        let plugin = self.mcp_model_download.is_some();
        if !self.connected || self.models.is_empty() || self.mcp_model_check.is_some()
            || (!plugin && !self.tools.iter().any(|tool| tool.name == "wangp_validate"))
        {
            return;
        }
        let cancel = Arc::new(AtomicBool::new(false));
        self.mcp_model_check = Some(cancel.clone());
        let scan_cancel = cancel.clone();
        let models = self.models.clone();
        let task = cx.background_spawn(async move {
            let mut session = Session::connect_http(port, None)?;
            if plugin {
                session.checkpoint_inventory(Some(&scan_cancel))
            } else {
                session.checkpoint_statuses(&models, Some(&scan_cancel))
            }
        });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |view, cx| {
                if !view.mcp_model_check.as_ref().is_some_and(|active| Arc::ptr_eq(active, &cancel)) {
                    return;
                }
                view.mcp_model_check = None;
                match result {
                    Ok(statuses) => view.model_files = statuses,
                    Err(error) => view.message = format!("Could not check WanGP model files. {error}"),
                }
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    fn download_model_through_mcp(&mut self, port: u16, asynchronous: bool, model: String, cx: &mut Context<Self>) {
        self.busy = true;
        self.downloading_model = Some(model.clone());
        self.message = format!("Downloading {model} on the WanGP server…");
        let requested = model.clone();
        let task = cx.background_spawn(async move {
            Session::connect_http(port, None)?.download_checkpoint(&requested, asynchronous)
        });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |view, cx| {
                view.busy = false;
                view.downloading_model = None;
                view.message = match result {
                    Ok(()) => {
                        view.model_files.insert(model.clone(), true);
                        view.cancel_mcp_model_check();
                        view.refresh_mcp_model_files(cx);
                        format!("{model} is now available on the WanGP server.")
                    }
                    Err(error) => format!("Could not download {model}. {error}"),
                };
                cx.notify();
            });
        }).detach();
        cx.notify();
    }

    fn reference_library(&self, query: &str, cx: &mut Context<Self>) -> Div {
        let mut entries = self
            .model_reference
            .iter()
            .enumerate()
            .filter(|(_, model)| {
                wangp_models::query_matches(
                    query,
                    &[
                        &model.name,
                        &model.family,
                        &model.category,
                        &model.description,
                    ],
                )
            })
            .peekable();
        let empty = entries.peek().is_none();
        div()
            .child(
                div()
                    .px_3()
                    .py_2()
                    .text_color(rgb(0xbcbcbc))
                    .child("WanGP v20.40 reference"),
            )
            .when(empty, |list| {
                list.child(div().px_3().child("No matching entries"))
            })
            .children(entries.map(|(index, model)| {
                let group = if model.family.is_empty() {
                    &model.category
                } else {
                    &model.family
                };
                let selected = self.guide_entry == Some(index);
                div()
                    .id(("reference-model", index))
                    .px_3()
                    .py_2()
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(0x454545)))
                    .when(selected, |row| row.bg(rgb(0x3b3b3b)))
                    .child(model.name.clone())
                    .child(
                        div()
                            .text_size(px(10.0))
                            .text_color(rgb(0xa7a7a7))
                            .child(group.clone()),
                    )
                    .when(selected, |row| {
                        row.child(
                            div()
                                .mt_2()
                                .text_color(rgb(0xd1d1d1))
                                .child(model.description.clone()),
                        )
                    })
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.guide_entry = (view.guide_entry != Some(index)).then_some(index);
                        cx.notify();
                    }))
            }))
    }

    fn socket(&self, index: usize, input: Option<usize>) -> Point<Pixels> {
        let local = match input {
            Some(slot) => point(
                px(0.0),
                px(self.socket_top(index) + slot as f32 * self.socket_gap(index)),
            ),
            None => point(px(self.card_width(index)), px(self.socket_top(index))),
        };
        self.offset + (self.origins[index] + local) * self.zoom
    }

    fn connect(&mut self, from: usize, to: usize, slot: usize) -> bool {
        if self.busy {
            return false;
        }
        if let Err(error) = node_catalog::check_link(&self.nodes, from, to, slot) {
            self.message = error;
            return false;
        }
        let old_sources = self.nodes[to].sources.clone();
        self.nodes[to]
            .sources
            .resize(old_sources.len().max(slot + 1), None);
        self.nodes[to].sources[slot] = Some(from);
        if let Err(error) = dependency_order(&self.nodes, Some(to)) {
            self.nodes[to].sources = old_sources;
            self.message = error;
            return false;
        }
        self.invalidate_downstream(to);
        let removed = if self.nodes[to].tool.name == "wngp.preview" {
            self.prune_links(to)
        } else {
            0
        };
        self.message = format!(
            "Connected {} to {}.",
            self.nodes[from].tool.label(),
            self.input_label(to, slot)
        );
        if removed > 0 {
            self.message.push_str(&format!(
                " Removed {removed} links incompatible with the new media type."
            ));
        }
        true
    }

    fn unlink(&mut self, to: usize, slot: usize) {
        let label = self.input_label(to, slot);
        let sources = &mut self.nodes[to].sources;
        if sources.get_mut(slot).and_then(Option::take).is_some() {
            while sources.last() == Some(&None) {
                sources.pop();
            }
            self.invalidate_downstream(to);
            self.message = format!("Disconnected {label}.");
        }
    }

    fn changed(&mut self) {
        self.dirty = true;
        self.results.fill(None);
    }

    fn invalidate_downstream(&mut self, index: usize) {
        self.dirty = true;
        let mut pending = vec![index];
        let mut visited = vec![false; self.nodes.len()];
        while let Some(from) = pending.pop() {
            if std::mem::replace(&mut visited[from], true) {
                continue;
            }
            self.results[from] = None;
            pending.extend(
                self.nodes
                    .iter()
                    .enumerate()
                    .filter_map(|(to, node)| node.sources.contains(&Some(from)).then_some(to)),
            );
        }
    }

    fn canvas_origin(&self) -> Point<Pixels> {
        point(
            px(RAIL + if self.library_open { SIDEBAR } else { 0.0 }),
            px(HEADER),
        )
    }

    fn canvas_size(&self, window: &Window) -> Point<Pixels> {
        let viewport = window.viewport_size();
        point(
            viewport.width
                - self.canvas_origin().x
                - px(RAIL
                    + if self.right_panel.is_some() {
                        RIGHT_PANEL
                    } else {
                        0.0
                    }),
            viewport.height
                - px(HEADER + STATUS_HEIGHT + if self.terminal_open { TERMINAL } else { 0.0 }),
        )
    }

    fn zoom_at(&mut self, anchor: Point<Pixels>, factor: f32) {
        let zoom = (self.zoom * factor).clamp(0.15, 2.5);
        self.offset = anchor - (anchor - self.offset) * (zoom / self.zoom);
        self.zoom = zoom;
    }

    fn fit(&mut self, window: &Window) {
        let Some(&first) = self.origins.first() else {
            return;
        };
        let mut min = first;
        let mut max = first;
        for (index, origin) in self.origins.iter().enumerate() {
            min = point(min.x.min(origin.x), min.y.min(origin.y));
            max = point(
                max.x.max(origin.x + px(self.card_width(index))),
                max.y.max(origin.y + px(self.card_height(index))),
            );
        }
        let available = self.canvas_size(window);
        let extent = max - min;
        self.zoom = ((available.x - px(72.0)) / extent.x)
            .min((available.y - px(64.0)) / extent.y)
            .clamp(0.15, 1.25);
        self.offset = (available - extent * self.zoom) * 0.5 - min * self.zoom;
    }

    fn arrange(&mut self, window: &Window, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        if let Ok(order) = dependency_order(&self.nodes, None) {
            let mut depth = vec![0; self.nodes.len()];
            let mut next_y = vec![0.0; self.nodes.len()];
            let column_width = (0..self.nodes.len())
                .map(|index| self.card_width(index))
                .fold(CARD, f32::max)
                + 82.0;
            for index in order {
                depth[index] = self.nodes[index]
                    .sources
                    .iter()
                    .flatten()
                    .map(|&source| depth[source] + 1)
                    .max()
                    .unwrap_or(0);
                let y = &mut next_y[depth[index]];
                self.origins[index] = point(px(depth[index] as f32 * column_width), px(*y));
                *y += self.card_height(index) + 32.0;
            }
            self.dirty = true;
            self.fit(window);
            cx.notify();
        }
    }

    fn remove(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.busy || index >= self.nodes.len() {
            return;
        }
        self.nodes.remove(index);
        self.origins.remove(index);
        self.card_sizes.remove(index);
        self.results.remove(index);
        for node in &mut self.nodes {
            for source in node.sources.iter_mut() {
                *source = source.and_then(|source| match source.cmp(&index) {
                    std::cmp::Ordering::Less => Some(source),
                    std::cmp::Ordering::Equal => None,
                    std::cmp::Ordering::Greater => Some(source - 1),
                });
            }
            while node.sources.last() == Some(&None) {
                node.sources.pop();
            }
        }
        self.selected = None;
        self.model_picker = None;
        self.mmgp_picker = None;
        self.editing_field = None;
        self.drag = None;
        self.message = "Node deleted.".into();
        self.changed();
        cx.notify();
    }

    fn apply_document(&mut self, workflow: WorkflowFile, path: Option<PathBuf>) {
        self.editing_field = None;
        self.model_picker = None;
        self.mmgp_picker = None;
        self.card_sizes = if workflow.card_sizes.is_empty() {
            vec![[CARD, 0.0]; workflow.nodes.len()]
        } else {
            workflow.card_sizes
        };
        self.nodes = workflow.nodes;
        self.origins = workflow
            .positions
            .into_iter()
            .map(|[x, y]| point(px(x), px(y)))
            .collect();
        self.results = vec![None; self.nodes.len()];
        self.video_posters.clear();
        self.selected = (!self.nodes.is_empty()).then_some(0);
        self.drag = None;
        self.offset = Point::default();
        self.zoom = 1.0;
        self.document = path;
        self.dirty = false;
    }

    fn change_document(
        &mut self,
        action: DocumentAction,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy {
            return;
        }
        let from_assistant = matches!(&action, DocumentAction::Assistant(_));
        self.busy = true;
        let confirm = self.dirty.then(|| {
            window.prompt(
                PromptLevel::Warning,
                "Discard unsaved workflow changes?",
                None,
                &["Cancel", "Discard"],
                cx,
            )
        });
        cx.spawn_in(window, async move |view, cx| {
            let discard = match confirm {
                Some(answer) => answer.await == Ok(1),
                None => true,
            };
            if !discard {
                let _ = view.update(cx, |view, cx| {
                    view.busy = false;
                    cx.notify();
                });
                return;
            }
            let document = match action {
                DocumentAction::Assistant(workflow) => Ok(Some((workflow, None))),
                DocumentAction::New => Ok(Some((WorkflowFile::new(Vec::new(), Vec::new()), None))),
                DocumentAction::Starter => Ok(Some((WorkflowFile::starter(), None))),
                DocumentAction::Open => {
                    let picker = cx.update(|_, cx| {
                        cx.prompt_for_paths(PathPromptOptions {
                            files: true,
                            directories: false,
                            multiple: false,
                            prompt: Some("Open a WNGP workflow".into()),
                        })
                    });
                    match picker {
                        Ok(picker) => match picker.await {
                            Ok(Ok(paths)) => paths
                                .and_then(|paths| paths.into_iter().next())
                                .map(|path| {
                                    WorkflowFile::open(&path).map(|workflow| (workflow, Some(path)))
                                })
                                .transpose(),
                            _ => Err("Could not open the workflow picker.".into()),
                        },
                        Err(error) => Err(error.to_string()),
                    }
                }
            };
            let _ = view.update_in(cx, |view, window, cx| {
                view.busy = false;
                match document {
                    Ok(Some((workflow, path))) => {
                        view.apply_document(workflow, path);
                        view.dirty = from_assistant;
                        view.fit(window);
                        view.message = if from_assistant {
                            "Assistant workflow applied."
                        } else {
                            "Workflow ready."
                        }
                        .into();
                    }
                    Ok(None) => {}
                    Err(error) => view.message = error,
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn save(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let mut workflow = WorkflowFile::new(
            self.nodes.clone(),
            self.origins
                .iter()
                .map(|point| [point.x.into(), point.y.into()])
                .collect(),
        );
        workflow.card_sizes.clone_from(&self.card_sizes);
        let existing = self.document.clone();
        let directory = std::env::current_dir().unwrap_or_default();
        let picker = existing
            .is_none()
            .then(|| cx.prompt_for_new_path(&directory, Some("workflow.wngp.json")));
        self.busy = true;
        self.drag = None;
        cx.spawn(async move |view, cx| {
            let path = match picker {
                Some(picker) => match picker.await {
                    Ok(Ok(path)) => Ok(path),
                    _ => Err("Could not open the save dialog.".to_owned()),
                },
                None => Ok(existing),
            };
            let saved = path.and_then(|path| {
                path.map(|path| workflow.save(&path).map(|()| path))
                    .transpose()
            });
            let _ = view.update(cx, |view, cx| {
                view.busy = false;
                match saved {
                    Ok(Some(path)) => {
                        view.message = format!("Saved {}", path.display());
                        view.document = Some(path);
                        view.dirty = false;
                    }
                    Ok(None) => {}
                    Err(error) => view.message = error,
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn card_media(&self, index: usize) -> Option<(PathBuf, bool)> {
        let node = &self.nodes[index];
        if node.tool.name == "wngp.upload" {
            let path = PathBuf::from(node.arguments["path"].as_str()?);
            if node_catalog::media_kind(&path) == Some(Kind::Image) && path.is_file() {
                return Some((path, true));
            }
        }
        let value = self.node_result(index)?.as_ref().ok()?;
        media_preview(value, &self.media_folders)
    }

    fn node_result(&self, mut index: usize) -> Option<&Result<Value, String>> {
        // A Preview reflects its source as soon as that source has a result.
        for _ in &self.nodes {
            let node = self.nodes.get(index)?;
            if node.tool.name != "wngp.preview" {
                break;
            }
            let Some(from) = node.sources.first().copied().flatten() else {
                break;
            };
            index = from;
        }
        self.results.get(index)?.as_ref()
    }

    fn load_video_poster(&mut self, index: usize, cx: &mut Context<Self>) {
        let Some((path, false)) = self.card_media(index) else {
            return;
        };
        if node_catalog::media_kind(&path) != Some(Kind::Video)
            || self.video_posters.contains_key(&path)
        {
            return;
        }
        let Some((_, python)) = &self.active_connection else {
            return;
        };
        self.video_posters.insert(path.clone(), None);
        let python = python.clone();
        let video = path.clone();
        let task = cx.background_spawn(async move { crate::wangp::video_poster(&python, &video) });
        cx.spawn(async move |view, cx| {
            let thumbnail = task.await;
            let _ = view.update(cx, |view, cx| {
                if let Some(slot) = view.video_posters.get_mut(&path) {
                    *slot = thumbnail;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn card_text(&self, index: usize) -> Option<&str> {
        let node = &self.nodes[index];
        match node.tool.name.as_str() {
            "wngp.text" | "wngp.llm" => Some(node.arguments["text"].as_str().unwrap_or_default()),
            _ => None,
        }
    }

    fn card_width(&self, index: usize) -> f32 {
        self.card_sizes[index][0].clamp(194.0, 780.0)
    }

    fn socket_top(&self, index: usize) -> f32 {
        if is_generator(&self.nodes[index].tool) {
            83.0 + self.generator_preview_space(index)
        } else {
            SOCKET_Y
        }
    }

    fn generator_preview_space(&self, index: usize) -> f32 {
        PREVIEW_SPACE + self.card_sizes[index][1].min(640.0)
    }

    fn socket_gap(&self, index: usize) -> f32 {
        if self.input_count(index) > 4 {
            19.0
        } else {
            SOCKET_GAP
        }
    }

    fn card_bottom(&self, index: usize) -> f32 {
        (self.socket_top(index)
            + self.input_count(index).saturating_sub(1) as f32 * self.socket_gap(index)
            + 16.0)
            .max(71.0)
    }

    fn card_height(&self, index: usize) -> f32 {
        let node = &self.nodes[index];
        let generator = is_generator(&node.tool);
        let preview = if generator {
            0.0
        } else if node.tool.name == "wngp.preview" || self.card_media(index).is_some() {
            PREVIEW_SPACE
        } else if self.card_text(index).is_some() {
            57.0
        } else {
            0.0
        };
        let controls = if generator {
            108.0
        } else if node.tool.name == "wngp.mmgp" {
            self.mmgp_height(index)
        } else if node.tool.name == "wngp.render" {
            43.0
        } else {
            10.0
        };
        let progress = if self.running_node == Some(index) {
            9.0
        } else {
            0.0
        };
        self.card_bottom(index)
            + preview
            + controls
            + progress
            + if generator {
                0.0
            } else {
                self.card_sizes[index][1].min(640.0)
            }
    }

    fn text_field(
        &self,
        index: usize,
        field: &'static str,
        label: &'static str,
        placeholder: &'static str,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let target = TextField::Node(index, field);
        div().mb_2().child(label).child(
            self.editable_text(
                div()
                    .id((field, index))
                    .bg(rgb(CANVAS))
                    .rounded(px(4.0))
                    .border_1()
                    .border_color(rgb(if self.text_is_focused(target, window) {
                        SELECTED
                    } else {
                        BORDER
                    }))
                    .p_2(),
                target,
                placeholder,
                window,
                cx,
            ),
        )
    }

    fn input_count(&self, index: usize) -> usize {
        let node = &self.nodes[index];
        node_catalog::fixed_inputs(&node.tool.name).map_or(node.sources.len() + 1, <[_]>::len)
    }

    fn input_label(&self, index: usize, slot: usize) -> String {
        node_catalog::input(&self.nodes[index], slot)
            .map(|socket| socket.name)
            .filter(|name| !name.is_empty())
            .map_or_else(|| format!("Input {}", slot + 1), str::to_owned)
    }

    fn prune_links(&mut self, source: usize) -> usize {
        let mut removed = 0;
        let mut pending = vec![source];
        while let Some(from) = pending.pop() {
            for to in 0..self.nodes.len() {
                let links: Vec<_> = self.nodes[to]
                    .sources
                    .iter()
                    .enumerate()
                    .filter_map(|(slot, source)| (*source == Some(from)).then_some(slot))
                    .collect();
                if !links.is_empty() && self.nodes[to].tool.name == "wngp.preview" {
                    pending.push(to);
                }
                for slot in links {
                    if node_catalog::check_link(&self.nodes, from, to, slot).is_err() {
                        self.nodes[to].sources[slot] = None;
                        removed += 1;
                    }
                }
                while self.nodes[to].sources.last() == Some(&None) {
                    self.nodes[to].sources.pop();
                }
            }
        }
        removed
    }

    fn move_pointer(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        match &mut self.drag {
            Some(Drag::Grab(index, start, origin)) => {
                self.origins[*index] = *origin + (event.position - *start) * self.zoom.recip();
            }
            Some(Drag::Node(index, last)) => {
                self.dirty |= event.position != *last;
                self.origins[*index] += (event.position - *last) * (1.0 / self.zoom);
                *last = event.position;
            }
            Some(Drag::Resize(index, last)) => {
                let delta = (event.position - *last) * self.zoom.recip();
                let [width, extra] = &mut self.card_sizes[*index];
                *width = (*width + f32::from(delta.x)).clamp(194.0, 780.0);
                *extra = (*extra + f32::from(delta.y)).clamp(0.0, 640.0);
                self.dirty |= event.position != *last;
                *last = event.position;
            }
            Some(Drag::Pan(last)) => {
                self.offset += event.position - *last;
                *last = event.position;
            }
            Some(Drag::Link(_, cursor, _) | Drag::LazyLink(_, cursor)) => *cursor = event.position,
            Some(Drag::Prompt(..)) => {
                self.drag_text(event, cx);
                return;
            }
            None => return,
        }
        cx.notify();
    }

    fn release_pointer(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        match (&self.drag, event.button) {
            (Some(Drag::Node(..)), MouseButton::Left)
            | (Some(Drag::Resize(..)), MouseButton::Left)
            | (Some(Drag::Prompt(..)), MouseButton::Left)
            | (Some(Drag::Pan(..)), MouseButton::Middle | MouseButton::Left) => self.drag = None,
            (Some(Drag::Link(from, _, original)), MouseButton::Left) => {
                let from = *from;
                let original = *original;
                self.drag = None;
                let cursor = event.position - self.canvas_origin();
                let hit = px((self.zoom * SOCKET_GAP * 0.45).clamp(5.0, 10.0));
                let target = (0..self.nodes.len())
                    .rev()
                    .flat_map(|index| (0..self.input_count(index)).map(move |slot| (index, slot)))
                    .find(|&(index, slot)| {
                        let delta = self.socket(index, Some(slot)) - cursor;
                        delta.x.abs() <= hit && delta.y.abs() <= hit
                    });
                if target != original {
                    let moved = target.is_none_or(|(to, slot)| self.connect(from, to, slot));
                    if let (true, Some((to, slot))) = (moved, original) {
                        self.unlink(to, slot);
                    }
                }
            }
            (Some(Drag::LazyLink(from, _)), MouseButton::Right) => {
                let from = *from;
                self.drag = None;
                let cursor =
                    (event.position - self.canvas_origin() - self.offset) * self.zoom.recip();
                let target = (0..self.nodes.len()).rev().find(|&index| {
                    let delta = cursor - self.origins[index];
                    index != from
                        && delta.x >= px(0.0)
                        && delta.y >= px(0.0)
                        && delta.x <= px(self.card_width(index))
                        && delta.y <= px(self.card_height(index))
                });
                if let Some(to) = target {
                    let slot = (0..self.input_count(to)).find(|&slot| {
                        self.nodes[to].sources.get(slot).is_none_or(Option::is_none)
                            && node_catalog::check_link(&self.nodes, from, to, slot).is_ok()
                    });
                    if let Some(slot) = slot {
                        self.connect(from, to, slot);
                    } else {
                        self.message = "No free compatible input on that node.".into();
                    }
                }
            }
            _ => return,
        }
        cx.notify();
    }

    fn finish_grab(&mut self, commit: bool) -> bool {
        let Some(Drag::Grab(index, _, origin)) = self.drag else {
            return false;
        };
        self.drag = None;
        if commit {
            self.dirty |= self.origins[index] != origin;
        } else {
            self.origins[index] = origin;
        }
        true
    }

    fn canvas_key(&mut self, event: &KeyDownEvent, window: &mut Window, cx: &mut Context<Self>) {
        if self.busy || !self.canvas_focus.is_focused(window) {
            return;
        }
        let key = &event.keystroke;
        let modifiers = key.modifiers;
        if modifiers.control || modifiers.platform || modifiers.alt {
            return;
        }
        if matches!(self.drag, Some(Drag::Grab(..))) {
            match key.key.as_str() {
                "escape" => {
                    self.finish_grab(false);
                }
                "enter" => {
                    self.finish_grab(true);
                }
                _ => return,
            }
        } else {
            match (key.key.as_str(), modifiers.shift, self.selected) {
                ("delete" | "x", false, Some(index)) => self.remove(index, cx),
                ("g", false, Some(index)) if self.drag.is_none() => {
                    self.drag = Some(Drag::Grab(
                        index,
                        window.mouse_position(),
                        self.origins[index],
                    ));
                }
                ("d", true, Some(index)) if self.drag.is_none() => {
                    self.nodes.push(self.nodes[index].clone());
                    self.origins
                        .push(self.origins[index] + point(px(28.0), px(28.0)));
                    self.card_sizes.push(self.card_sizes[index]);
                    self.results.push(None);
                    self.selected = Some(self.nodes.len() - 1);
                    self.dirty = true;
                }
                ("a", true, _) => {
                    self.library_open = true;
                    self.switch_library(Library::Nodes, cx);
                    self.search_focus.focus(window);
                }
                ("home", false, _) => self.fit(window),
                ("escape", false, _) => {
                    self.drag = None;
                    self.model_picker = None;
                    self.mmgp_picker = None;
                    self.selected = None;
                }
                _ => return,
            }
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn preview_node(&mut self, from: usize, cx: &mut Context<Self>) {
        if self.busy
            || !node_catalog::output_in_graph(&self.nodes, from).is_some_and(Kind::is_media)
            || self.nodes[from].tool.name == "wngp.preview"
        {
            return;
        }
        let to = self
            .nodes
            .iter()
            .enumerate()
            .find_map(|(index, node)| {
                (node.tool.name == "wngp.preview"
                    && !self
                        .nodes
                        .iter()
                        .any(|node| node.sources.contains(&Some(index))))
                .then_some(index)
            })
            .unwrap_or_else(|| {
                let tool = local_tools()
                    .into_iter()
                    .find(|tool| tool.name == "wngp.preview")
                    .unwrap();
                self.nodes.push(ToolNode {
                    arguments: tool.default_arguments(),
                    tool,
                    sources: Vec::new(),
                });
                self.origins
                    .push(self.origins[from] + point(px(self.card_width(from) + 58.0), px(0.0)));
                self.card_sizes.push([CARD, 0.0]);
                self.results.push(None);
                self.nodes.len() - 1
            });
        // Changing the terminal preview does not invalidate upstream results.
        let mut previous = self.results.clone();
        if self.connect(from, to, 0) {
            previous[to] = previous[from].clone();
            self.results = previous;
            self.selected = Some(to);
            self.right_panel = Some(RightPanel::Inspector);
            cx.notify();
        }
    }

    fn paste(&mut self, index: usize, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let text = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default();
        match serde_json::from_str::<Value>(&text) {
            Ok(value) if value.is_object() => {
                self.nodes[index].arguments = value;
                let removed = self.prune_links(index);
                self.changed();
                self.message = if removed == 0 {
                    "Arguments updated.".into()
                } else {
                    format!("Arguments updated. Removed {removed} incompatible links.")
                };
            }
            _ => self.message = "Copy a JSON object, then click Paste JSON.".into(),
        }
        cx.notify();
    }

    fn run(&mut self, target: Option<usize>, cx: &mut Context<Self>) {
        if self.busy || self.nodes.is_empty() {
            return;
        }
        let order = match dependency_order(&self.nodes, target) {
            Ok(order) => order,
            Err(error) => {
                self.message = error;
                cx.notify();
                return;
            }
        };
        let mut session = self.session.take();
        self.busy = true;
        for &index in &order {
            self.results[index] = None;
        }
        self.message = "Running workflow…".into();
        let nodes = self.nodes.clone();
        let cancellation = Arc::new(AtomicBool::new(false));
        self.cancellation = Some(cancellation.clone());
        let (events, updates) = async_channel::unbounded();
        let task = cx.background_spawn(async move {
            let results = run_graph(
                &nodes,
                &order,
                |tool, args| {
                    session
                        .as_mut()
                        .ok_or("Connect your WanGP installation to run this node.")?
                        .run_tool(tool, args, &cancellation, |status, percent| {
                            let _ = events.try_send(Err((status.map(str::to_owned), percent)));
                        })
                },
                |index, result| {
                    let _ = events.try_send(Ok((index, result)));
                    !cancellation.load(Ordering::Relaxed)
                },
            );
            let completed = results
                .iter()
                .filter(|result| matches!(result, Some(Ok(_))))
                .count();
            let stopped = cancellation.load(Ordering::Relaxed);
            if stopped {
                session = None;
            }
            (session, completed, order.len() - completed, stopped)
        });
        cx.spawn(async move |view, cx| {
            while let Ok(update) = updates.recv().await {
                let _ = view.update(cx, |view, cx| {
                    match update {
                        Ok((index, None)) => {
                            view.running_node = Some(index);
                            view.running_percent = None;
                            view.message = format!("Running {}…", view.nodes[index].tool.label());
                        }
                        Ok((index, result)) => {
                            view.running_node = None;
                            view.running_percent = None;
                            view.results[index] = result;
                            view.load_video_poster(index, cx);
                        }
                        Err((status, percent)) => {
                            view.running_percent = percent;
                            if let Some(status) = status {
                                view.message = status;
                            }
                        }
                    }
                    cx.notify();
                });
            }
            let (session, completed, failed, stopped) = task.await;
            let _ = view.update(cx, |view, cx| {
                view.session = session;
                view.connected = view.session.is_some();
                view.running_node = None;
                view.running_percent = None;
                view.cancellation = None;
                view.busy = false;
                view.message = if stopped {
                    format!("Stopped after {completed} completed nodes.")
                } else {
                    format!("{completed} completed. {failed} failed or blocked.")
                };
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn card(&self, index: usize, height: f32, window: &Window, cx: &mut Context<Self>) -> Div {
        let node = &self.nodes[index];
        let origin = self.offset + self.origins[index] * self.zoom;
        let dim = |value| px(value * self.zoom);
        let selected = Some(index) == self.selected;
        let running = self.running_node == Some(index);
        let output = node_catalog::output_in_graph(&self.nodes, index);
        let accent = output.map_or(0xd5d5dc, Kind::color);
        let (label, status) = match self.node_result(index) {
            _ if running => ("Running", SELECTED),
            Some(Ok(_)) => ("Complete", 0x7dcc99),
            Some(Err(_)) => ("Failed", 0xef9995),
            None => (output.map_or("Result", Kind::label), MUTED),
        };
        let bottom = self.card_bottom(index);
        let width = self.card_width(index);
        let generator = is_generator(&node.tool);
        let extra = self.card_sizes[index][1].min(640.0);
        let media = self.card_media(index);
        let has_preview = generator || node.tool.name == "wngp.preview";
        let mut card = div()
            .absolute()
            .left(origin.x)
            .top(origin.y)
            .w(dim(width))
            .h(dim(height))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                    view.canvas_focus.focus(window);
                    cx.stop_propagation();
                    if view.finish_grab(true) {
                        cx.notify();
                        return;
                    }
                    view.model_picker = None;
                    view.mmgp_picker = None;
                    if event.modifiers.control && event.modifiers.shift {
                        view.preview_node(index, cx);
                        return;
                    }
                    if view.pan_mode {
                        view.drag = Some(Drag::Pan(event.position));
                    } else {
                        view.selected = Some(index);
                        if event.click_count == 2 {
                            view.right_panel = Some(RightPanel::Inspector);
                        }
                        if !view.busy {
                            view.drag = Some(Drag::Node(index, event.position));
                        }
                    }
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                    if !view.busy
                        && !view.pan_mode
                        && event.modifiers.control
                        && node_catalog::output_in_graph(&view.nodes, index).is_some()
                    {
                        view.canvas_focus.focus(window);
                        view.drag = Some(Drag::LazyLink(index, event.position));
                        cx.stop_propagation();
                        cx.notify();
                    }
                }),
            )
            .child(
                div()
                    .h(dim(24.0))
                    .flex()
                    .items_center()
                    .gap_1()
                    .text_color(rgb(if running { 0xaac2ff } else { 0xd4d4da }))
                    .text_size(dim(11.0))
                    .child(div().size(dim(7.0)).rounded_full().bg(rgb(if running {
                        SELECTED
                    } else {
                        accent
                    })))
                    .child(div().overflow_hidden().child(node.tool.label().to_owned())),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .right_0()
                    .top(dim(25.0))
                    .bottom_0()
                    .rounded(dim(15.0))
                    .border_1()
                    .border_color(rgb(if running {
                        SELECTED
                    } else if selected {
                        0xe9edf9
                    } else {
                        0x333339
                    }))
                    .bg(rgb(if running { 0x1a2338 } else { 0x18181b })),
            )
            .child(
                div()
                    .absolute()
                    .right(dim(12.0))
                    .top(dim(if generator {
                        self.socket_top(index) - 9.0
                    } else {
                        43.0
                    }))
                    .text_color(rgb(status))
                    .text_size(dim(10.0))
                    .child(if running {
                        self.running_percent.map_or_else(
                            || label.to_owned(),
                            |percent| format!("{label} {percent:.0}%"),
                        )
                    } else {
                        label.to_owned()
                    }),
            )
            .children((0..self.input_count(index)).map(|slot| {
                let kind = if node.tool.name == "wngp.preview" {
                    output.unwrap_or(Kind::Media)
                } else {
                    node_catalog::input(node, slot).map_or(Kind::Json, |socket| socket.kind)
                };
                let source = node.sources.get(slot).copied().flatten();
                div()
                    .absolute()
                    .left_0()
                    .top(dim(self.socket_top(index)
                        + slot as f32 * self.socket_gap(index)
                        - 8.0))
                    .child(
                        div()
                            .pl(dim(12.0))
                            .text_size(dim(10.0))
                            .text_color(rgb(MUTED))
                            .child(self.input_label(index, slot)),
                    )
                    .child(
                        port(0.0, 8.0, self.zoom)
                            .bg(rgb(if source.is_some() {
                                kind.color()
                            } else {
                                CANVAS
                            }))
                            .border_color(rgb(kind.color()))
                            .when_some(source, |port, from| {
                                port.cursor_crosshair()
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(
                                            move |view, event: &MouseDownEvent, window, cx| {
                                                if view.busy
                                                    || view.pan_mode
                                                    || matches!(view.drag, Some(Drag::Grab(..)))
                                                {
                                                    return;
                                                }
                                                view.canvas_focus.focus(window);
                                                view.drag = Some(Drag::Link(
                                                    from,
                                                    event.position,
                                                    Some((index, slot)),
                                                ));
                                                cx.stop_propagation();
                                                cx.notify();
                                            },
                                        ),
                                    )
                                    .on_mouse_down(
                                        MouseButton::Right,
                                        cx.listener(
                                            move |view, event: &MouseDownEvent, window, cx| {
                                                if view.busy
                                                    || event.modifiers.control
                                                    || view.drag.is_some()
                                                {
                                                    return;
                                                }
                                                view.canvas_focus.focus(window);
                                                view.unlink(index, slot);
                                                cx.stop_propagation();
                                                cx.notify();
                                            },
                                        ),
                                    )
                            }),
                    )
            }));
        if has_preview || media.is_some() {
            let preview_width = dim(width - 22.0);
            let preview_height = dim(104.0 + extra);
            let preview = div()
                .absolute()
                .left(dim(11.0))
                .right(dim(11.0))
                .top(dim(if generator {
                    GENERATOR_PREVIEW_TOP
                } else {
                    bottom
                }))
                .h(preview_height)
                .rounded(dim(9.0))
                .overflow_hidden()
                .bg(rgb(0x24242a));
            let thumbnail = match media {
                Some((path, true)) => preview
                    .child(
                        gpui::img(path)
                            .absolute()
                            .left(px(0.0))
                            .top(px(0.0))
                            .w(preview_width)
                            .h(preview_height)
                            .object_fit(gpui::ObjectFit::Contain),
                    )
                    .into_any_element(),
                Some((path, false)) => {
                    let poster = self.video_posters.get(&path).and_then(Clone::clone);
                    let glyph = if node_catalog::media_kind(&path) == Some(Kind::Mesh) {
                        symbols::MODELS
                    } else {
                        symbols::PLAY
                    };
                    preview
                        .when_some(poster, |preview, poster| {
                            preview.child(
                                gpui::img(poster)
                                    .absolute()
                                    .left(px(0.0))
                                    .top(px(0.0))
                                    .w(preview_width)
                                    .h(preview_height)
                                    .object_fit(gpui::ObjectFit::Contain),
                            )
                        })
                        .id(("node-media", index))
                        .flex()
                        .items_center()
                        .justify_center()
                        .cursor_pointer()
                        .child(
                            div()
                                .relative()
                                .size(dim(31.0))
                                .rounded_full()
                                .bg(rgb(0x191921))
                                .flex()
                                .items_center()
                                .justify_center()
                                .text_size(dim(20.0))
                                .child(icon(glyph)),
                        )
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|_, _, _, cx| cx.stop_propagation()),
                        )
                        .on_click(move |_, _, cx| cx.open_with_system(&path))
                        .into_any_element()
                }
                None => {
                    use gpui::{linear_color_stop, linear_gradient};
                    let (start, end) = match output {
                        Some(Kind::Video) => (0xff9816, 0xad29e5),
                        Some(Kind::Mesh) => (0x427d52, 0x2e4766),
                        Some(Kind::Audio) => (0xa96438, 0x754998),
                        _ => (0x1baca8, 0x9e49d6),
                    };
                    preview
                        .bg(linear_gradient(
                            130.0,
                            linear_color_stop(rgb(start), 0.0),
                            linear_color_stop(rgb(end), 1.0),
                        ))
                        .when(output == Some(Kind::Video), |preview| {
                            preview.flex().items_center().justify_center().child(
                                div()
                                    .size(dim(29.0))
                                    .rounded_full()
                                    .bg(rgb(0x241632))
                                    .flex()
                                    .items_center()
                                    .justify_center()
                                    .text_size(dim(18.0))
                                    .child(icon(symbols::PLAY)),
                            )
                        })
                        .child(
                            div()
                                .absolute()
                                .bottom(dim(5.0))
                                .left(dim(6.0))
                                .rounded(dim(4.0))
                                .px(dim(5.0))
                                .py(dim(2.0))
                                .bg(rgb(0x29213e))
                                .text_color(rgb(0xf3eff9))
                                .text_size(dim(9.0))
                                .child("No output yet"),
                        )
                        .into_any_element()
                }
            };
            card = card.child(thumbnail);
        } else if self.card_text(index).is_some() {
            let field = TextField::InlinePrompt(index);
            let focused = self.text_is_focused(field, window);
            card = card.child(
                self.editable_text(
                    div()
                        .id(("inline-prompt", index))
                        .absolute()
                        .left(dim(11.0))
                        .right(dim(11.0))
                        .top(dim(bottom))
                        .h(dim(49.0 + extra))
                        .rounded(dim(8.0))
                        .overflow_hidden()
                        .border_1()
                        .border_color(rgb(if focused { SELECTED } else { 0x24242a }))
                        .bg(rgb(0x24242a))
                        .p(dim(7.0))
                        .text_size(dim(10.0))
                        .when(focused, |field| {
                            field
                                .overflow_y_scroll()
                                .track_scroll(&self.inline_prompt_scroll)
                        }),
                    field,
                    "Click to edit prompt",
                    window,
                    cx,
                ),
            );
        }
        if generator {
            card = card.child(self.generator_controls(index, bottom, window, cx));
        }
        if node.tool.name == "wngp.mmgp" {
            card = card.child(
                self.mmgp_controls(index, true, window, cx)
                    .absolute()
                    .left(dim(11.0))
                    .right(dim(11.0))
                    .top(dim(bottom)),
            );
        }
        if generator || node.tool.name == "wngp.render" {
            card = card.child(
                div()
                    .absolute()
                    .left(dim(11.0))
                    .right(dim(25.0))
                    .bottom(dim(if running { 22.0 } else { 12.0 }))
                    .id(("node-run", index))
                    .rounded(dim(12.0))
                    .h(dim(24.0))
                    .flex()
                    .items_center()
                    .justify_center()
                    .bg(rgb(if self.busy { 0x57575e } else { 0xefeff2 }))
                    .text_color(rgb(0x141417))
                    .text_size(dim(10.0))
                    .font_weight(FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .hover(|style| style.bg(rgb(0xc8d7ff)))
                    .child(if generator {
                        match node.tool.name.as_str() {
                            "wngp.video" => "Generate video",
                            "wngp.mesh" => "Generate 3D",
                            _ => "Generate",
                        }
                    } else {
                        "Render Output"
                    })
                    .on_click(cx.listener(move |view, _, _, cx| {
                        view.selected = Some(index);
                        if !generator {
                            view.right_panel = Some(RightPanel::Inspector);
                        }
                        view.run(Some(index), cx);
                    })),
            );
        }
        if running {
            let track_width = width - 32.0;
            let fill = match self.running_percent {
                Some(percent) => div()
                    .h_full()
                    .w(dim(track_width * percent / 100.0))
                    .bg(rgb(SELECTED)),
                None => div()
                    .h_full()
                    .w(dim(track_width * 0.23))
                    .rounded_full()
                    .bg(rgb(0x506daa)),
            };
            card = card.child(
                div()
                    .absolute()
                    .left(dim(11.0))
                    .right(dim(21.0))
                    .bottom(dim(8.0))
                    .h(dim(5.0))
                    .rounded_full()
                    .overflow_hidden()
                    .bg(rgb(0x343f58))
                    .flex()
                    .when(self.running_percent.is_none(), |track| {
                        track.justify_center()
                    })
                    .child(fill),
            );
        }
        let model_menu = (self.model_picker == Some(index)).then(|| {
            div()
                .id(("model-menu", index))
                .absolute()
                .left(dim(11.0))
                .top(dim(68.0 + self.generator_preview_space(index)))
                .w(dim(width - 22.0).max(px(205.0)))
                .h(px(218.0))
                .flex()
                .flex_col()
                .rounded(px(8.0))
                .border_1()
                .border_color(rgb(0x484853))
                .bg(rgb(0x202024))
                .shadow_lg()
                .pt_2()
                .child(self.search_box(
                    TextField::ModelSearch,
                    "Search compatible models",
                    window,
                    cx,
                ))
                .child(
                    div()
                        .id(("card-model-list", index))
                        .flex_1()
                        .min_h_0()
                        .overflow_y_scroll()
                        .child(self.model_library(&self.model_search.to_lowercase(), cx)),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|_, _, _, cx| cx.stop_propagation()),
                )
                .on_scroll_wheel(cx.listener(|_, _, _, cx| cx.stop_propagation()))
        });
        card.child(
            div()
                .id(("resize-node", index))
                .absolute()
                .right(dim(2.0))
                .bottom(dim(2.0))
                .size(dim(19.0).max(px(12.0)))
                .cursor_nwse_resize()
                .child(
                    canvas(
                        |_, _, _| {},
                        |bounds, _, window, _| {
                            let scale = f32::from(bounds.size.width) / 19.0;
                            let inset = px(4.0 * scale);
                            let end = bounds.bottom_right() - point(inset, inset);
                            for length in [4.0, 8.0] {
                                let offset = px(length * scale);
                                let mut path = gpui::PathBuilder::stroke(px(scale.max(0.75)));
                                path.move_to(end - point(offset, px(0.0)));
                                path.line_to(end - point(px(0.0), offset));
                                if let Ok(path) = path.build() {
                                    window.paint_path(path, rgb(0x9b9ba4));
                                }
                            }
                        },
                    )
                    .size_full(),
                )
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                        if view.busy || view.pan_mode || matches!(view.drag, Some(Drag::Grab(..))) {
                            return;
                        }
                        view.canvas_focus.focus(window);
                        view.selected = Some(index);
                        view.drag = Some(Drag::Resize(index, event.position));
                        cx.stop_propagation();
                        cx.notify();
                    }),
                ),
        )
        .children(output.map(|kind| {
            port(width, self.socket_top(index), self.zoom)
                .bg(rgb(CANVAS))
                .border_color(rgb(kind.color()))
                .cursor_crosshair()
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                        if !view.busy
                            && !view.pan_mode
                            && !matches!(view.drag, Some(Drag::Grab(..)))
                        {
                            cx.stop_propagation();
                            view.canvas_focus.focus(window);
                            view.drag = Some(Drag::Link(index, event.position, None));
                            cx.notify();
                        }
                    }),
                )
        }))
        .children(model_menu)
    }

    fn generator_controls(
        &self,
        index: usize,
        top: f32,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let node = &self.nodes[index];
        let settings = &node.arguments["settings"];
        let model_id = settings["model_type"].as_str().filter(|id| !id.is_empty());
        let model = model_id.map_or("Choose model", |id| {
            self.models
                .iter()
                .find(|model| model.id == id)
                .map_or(id, |model| model.name.as_str())
        });
        let dim = |value| px(value * self.zoom);
        let (last_field, last_label) = if node_catalog::output(node) == Some(Kind::Video) {
            ("/settings/video_length", "Frames or seconds")
        } else {
            ("/settings/guidance_scale", "Guidance")
        };
        div()
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .child(
                div()
                    .id(("card-model-picker", index))
                    .absolute()
                    .left(dim(11.0))
                    .right(dim(11.0))
                    .top(dim(
                        GENERATOR_PREVIEW_TOP + self.generator_preview_space(index)
                    ))
                    .h(dim(28.0))
                    .px(dim(8.0))
                    .rounded(dim(6.0))
                    .bg(rgb(0x28282e))
                    .hover(|row| row.bg(rgb(0x35353f)))
                    .flex()
                    .items_center()
                    .gap_1()
                    .cursor_pointer()
                    .text_size(dim(11.0))
                    .child(div().flex_1().min_w_0().truncate().child(model.to_owned()))
                    .child(icon(symbols::DOWN))
                    .on_mouse_down(
                        MouseButton::Left,
                        cx.listener(|_, _, _, cx| cx.stop_propagation()),
                    )
                    .on_click(cx.listener(move |view, _, window, cx| {
                        view.selected = Some(index);
                        view.model_picker = (view.model_picker != Some(index)).then_some(index);
                        view.model_search.clear();
                        if view.model_picker.is_some() {
                            view.model_search_focus.focus(window);
                        }
                        cx.notify();
                    })),
            )
            .child(
                div()
                    .absolute()
                    .left(dim(11.0))
                    .right(dim(11.0))
                    .top(dim(top))
                    .flex()
                    .flex_col()
                    .gap(dim(4.0))
                    .text_size(dim(9.0))
                    .children(
                        [
                            [
                                ("/settings/resolution", "Resolution"),
                                ("/settings/num_inference_steps", "Steps"),
                            ],
                            [("/settings/seed", "Seed"), (last_field, last_label)],
                        ]
                        .into_iter()
                        .map(|row| {
                            div().flex().gap(dim(5.0)).children(row.into_iter().map(
                                |(pointer, label)| {
                                    div()
                                        .flex_1()
                                        .min_w_0()
                                        .child(div().text_color(rgb(MUTED)).child(label))
                                        .child(self.card_setting(index, pointer, window, cx))
                                },
                            ))
                        }),
                    ),
            )
    }

    fn card_setting(
        &self,
        index: usize,
        pointer: &'static str,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let field = TextField::CardSetting(index, pointer);
        let dim = |value| px(value * self.zoom);
        self.editable_text(
            div()
                .id((pointer, index))
                .h(dim(17.0))
                .px(dim(5.0))
                .flex()
                .items_center()
                .overflow_hidden()
                .rounded(dim(4.0))
                .bg(rgb(0x29292f))
                .border_1()
                .border_color(rgb(if self.text_is_focused(field, window) {
                    SELECTED
                } else {
                    0x29292f
                })),
            field,
            "Default",
            window,
            cx,
        )
    }

    fn canvas_controls(&self, cx: &mut Context<Self>) -> Div {
        div()
            .absolute()
            .left_0()
            .right_0()
            .bottom(px(24.0))
            .flex()
            .justify_center()
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded_full()
                    .px_2()
                    .py_1()
                    .border_1()
                    .border_color(rgb(0x44444c))
                    .bg(rgb(BAR))
                    .child(
                        control("zoom-out", icon(symbols::REMOVE)).on_click(cx.listener(
                            |view, _, window, cx| {
                                view.zoom_at(view.canvas_size(window) * 0.5, 1.0 / 1.2);
                                cx.notify();
                            },
                        )),
                    )
                    .child(
                        div()
                            .w(px(41.0))
                            .text_center()
                            .text_color(rgb(0xcacacf))
                            .child(format!("{:.0}%", self.zoom * 100.0)),
                    )
                    .child(control("zoom-in", icon(symbols::ADD)).on_click(cx.listener(
                        |view, _, window, cx| {
                            view.zoom_at(view.canvas_size(window) * 0.5, 1.2);
                            cx.notify();
                        },
                    )))
                    .child(
                        control("zoom-frame", icon(symbols::FRAME)).on_click(cx.listener(
                            |view, _, window, cx| {
                                view.fit(window);
                                cx.notify();
                            },
                        )),
                    ),
            )
    }

    fn minimap(&self, card_heights: &[f32], window: &Window, cx: &mut Context<Self>) -> Div {
        const MAP_WIDTH: f32 = 190.0;
        const MAP_HEIGHT: f32 = 102.0;
        const MARGIN: f32 = 8.0;
        const RIGHT: f32 = 18.0;
        let viewport = self.canvas_size(window);
        let bottom = if viewport.x < px(585.0) { 69.0 } else { 24.0 };
        let start = self.offset * (-1.0 / self.zoom);
        let visible = viewport * (1.0 / self.zoom);
        let mut min = start;
        let mut max = start + visible;
        let nodes: Vec<_> = self
            .origins
            .iter()
            .enumerate()
            .map(|(index, &origin)| {
                let end = origin + point(px(self.card_width(index)), px(card_heights[index]));
                min = point(min.x.min(origin.x), min.y.min(origin.y));
                max = point(max.x.max(end.x), max.y.max(end.y));
                (
                    origin,
                    end,
                    node_catalog::output_in_graph(&self.nodes, index).map_or(0x67717b, Kind::color),
                )
            })
            .collect();
        let extent = max - min;
        let scale = ((MAP_WIDTH - 2.0 * MARGIN) / f32::from(extent.x).max(1.0))
            .min((MAP_HEIGHT - 2.0 * MARGIN) / f32::from(extent.y).max(1.0));
        let margin = (point(px(MAP_WIDTH), px(MAP_HEIGHT)) - extent * scale) * 0.5;
        let place = move |p: Point<Pixels>| margin + (p - min) * scale;
        div()
            .absolute()
            .right(px(RIGHT))
            .bottom(px(bottom))
            .w(px(MAP_WIDTH))
            .h(px(MAP_HEIGHT))
            .rounded(px(7.0))
            .border_1()
            .border_color(rgb(0x48484f))
            .bg(rgb(0x19191c))
            .overflow_hidden()
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| {
                        for (origin, end, tint) in nodes {
                            let origin = place(origin);
                            let dimensions = place(end) - origin;
                            window.paint_quad(fill(
                                Bounds::new(
                                    bounds.origin + origin,
                                    size(dimensions.x, dimensions.y),
                                ),
                                rgb(tint),
                            ));
                        }
                        let top = bounds.origin + place(start);
                        let frame = visible * scale;
                        let color = rgb(SELECTED);
                        window.paint_quad(fill(Bounds::new(top, size(frame.x, px(1.0))), color));
                        window.paint_quad(fill(
                            Bounds::new(top + point(px(0.0), frame.y), size(frame.x, px(1.0))),
                            color,
                        ));
                        window.paint_quad(fill(Bounds::new(top, size(px(1.0), frame.y)), color));
                        window.paint_quad(fill(
                            Bounds::new(top + point(frame.x, px(0.0)), size(px(1.0), frame.y)),
                            color,
                        ));
                    },
                )
                .absolute()
                .size_full(),
            )
            .child(
                div()
                    .absolute()
                    .bottom_1()
                    .left_0()
                    .right_0()
                    .text_center()
                    .text_size(px(9.0))
                    .text_color(rgb(MUTED))
                    .child("Minimap"),
            )
            .cursor_pointer()
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                    let viewport = view.canvas_size(window);
                    let map_origin = view.canvas_origin() + viewport
                        - point(px(MAP_WIDTH + RIGHT), px(MAP_HEIGHT + bottom));
                    let world = min + (event.position - map_origin - margin) * (1.0 / scale);
                    view.offset = viewport * 0.5 - world * view.zoom;
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
    }

    fn canvas(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let offset = self.offset;
        let spacing = (24.0 * self.zoom).max(12.0);
        let grid = self.preferences.grid;
        let viewport_size = self.canvas_size(window);
        let viewport = Bounds::new(Point::default(), size(viewport_size.x, viewport_size.y));
        let edges: Vec<_> = self
            .nodes
            .iter()
            .enumerate()
            .flat_map(|(to, node)| {
                node.sources
                    .iter()
                    .enumerate()
                    .filter_map(move |(slot, source)| {
                        if matches!(self.drag, Some(Drag::Link(_, _, Some(original))) if original == (to, slot)) {
                            return None;
                        }
                        let from = (*source)?;
                        let start = self.socket(from, None);
                        let end = self.socket(to, Some(slot));
                        if !viewport.intersects(&link_bounds(start, end)) {
                            return None;
                        }
                        Some((
                            start,
                            end,
                            node_catalog::output_in_graph(&self.nodes, from)?.color(),
                        ))
                    })
            })
            .collect();
        let preview = match self.drag {
            Some(Drag::Link(from, cursor, _) | Drag::LazyLink(from, cursor)) => {
                Some((self.socket(from, None), cursor - self.canvas_origin()))
            }
            _ => None,
        };
        let mut board = div()
            .track_focus(&self.canvas_focus)
            .on_key_down(cx.listener(Self::canvas_key))
            .relative()
            .flex_1()
            .min_h_0()
            .overflow_hidden()
            .bg(rgb(CANVAS))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|view, event: &MouseDownEvent, window, cx| {
                    view.canvas_focus.focus(window);
                    if view.finish_grab(true) {
                        cx.notify();
                        return;
                    }
                    view.model_picker = None;
                    view.mmgp_picker = None;
                    if view.pan_mode {
                        view.drag = Some(Drag::Pan(event.position));
                    } else {
                        view.selected = None;
                    }
                    cx.notify();
                }),
            )
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|view, event: &MouseDownEvent, _, cx| {
                    view.drag = Some(Drag::Pan(event.position));
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(Self::move_pointer))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::release_pointer))
            .on_mouse_up(MouseButton::Middle, cx.listener(Self::release_pointer))
            .on_mouse_up(MouseButton::Right, cx.listener(Self::release_pointer))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::release_pointer))
            .on_mouse_up_out(MouseButton::Middle, cx.listener(Self::release_pointer))
            .on_mouse_up_out(MouseButton::Right, cx.listener(Self::release_pointer))
            .on_scroll_wheel(cx.listener(|view, event: &ScrollWheelEvent, _, cx| {
                let delta = f32::from(event.delta.pixel_delta(px(28.0)).y);
                let anchor = event.position - view.canvas_origin();
                view.zoom_at(anchor, (delta * 0.005).clamp(-0.5, 0.5).exp());
                cx.notify();
            }))
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, (), window, _| {
                        if grid {
                            paint_grid(window, bounds, offset, spacing);
                        }
                        for (from, to, color) in edges {
                            paint_link(window, bounds.origin + from, bounds.origin + to, color);
                        }
                        if let Some((from, to)) = preview {
                            paint_link(window, bounds.origin + from, bounds.origin + to, SELECTED);
                        }
                    },
                )
                .absolute()
                .size_full(),
            );
        let card_heights: Vec<_> = (0..self.nodes.len())
            .map(|index| self.card_height(index))
            .collect();
        let socket_padding = point(px(12.0), px(12.0));
        for index in (0..self.nodes.len())
            .filter(|&index| Some(index) != self.selected)
            .chain(self.selected)
        {
            let origin = offset + self.origins[index] * self.zoom - socket_padding;
            let dimensions = point(px(self.card_width(index)), px(card_heights[index])) * self.zoom
                + socket_padding * 2.0;
            if Some(index) == self.selected
                || viewport.intersects(&Bounds::new(origin, size(dimensions.x, dimensions.y)))
            {
                board = board.child(self.card(index, card_heights[index], window, cx));
            }
        }
        board
            .child(self.canvas_controls(cx))
            .when(self.preferences.minimap, |board| {
                board.child(self.minimap(&card_heights, window, cx))
            })
    }

    fn inspector(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let panel = div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .border_t_1()
            .border_color(rgb(BORDER));
        let Some(index) = self.selected else {
            return panel
                .p_3()
                .child("Select a node to edit its parameters or inspect its result.");
        };
        let node = &self.nodes[index];
        let schema = node.tool.schema.to_string();
        let result = self.node_result(index);
        let output = result.map(|result| match result {
            Ok(value) => serde_json::to_string_pretty(value).unwrap_or_default(),
            Err(error) => error.clone(),
        });
        let arguments = serde_json::to_string_pretty(&node.arguments).unwrap_or_default();
        let mut actions = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_1()
            .child(control("copy-schema", "Schema").on_click(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(schema.clone()))
            }))
            .child(control("copy-args", "Copy JSON").on_click(move |_, _, cx| {
                cx.write_to_clipboard(ClipboardItem::new_string(arguments.clone()))
            }));
        if !self.busy {
            actions = actions
                .child(
                    control("paste-args", "Paste JSON")
                        .on_click(cx.listener(move |view, _, _, cx| view.paste(index, cx))),
                )
                .child(
                    control("remove-node", "Remove")
                        .on_click(cx.listener(move |view, _, _, cx| view.remove(index, cx))),
                )
                .child(
                    control("run-chain", "Run to Node")
                        .on_click(cx.listener(move |view, _, _, cx| view.run(Some(index), cx))),
                );
        }
        let mut details = div()
            .id(("wangp-details", index))
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_3()
            .py_1();
        match node.tool.name.as_str() {
            "wngp.config" => {
                for (field, label, placeholder) in [
                    ("/settings/resolution", "Resolution", "e.g. 768x768"),
                    (
                        "/settings/video_length",
                        "Video duration",
                        "e.g. 4s or 97 frames as 97",
                    ),
                    ("/settings/force_fps", "Frame rate", "e.g. 24"),
                    (
                        "/settings/sample_solver",
                        "Sampler",
                        "Use a sampler supported by the selected model",
                    ),
                    (
                        "/settings/denoising_strength",
                        "Denoising strength",
                        "Optional, e.g. 0.8",
                    ),
                    ("/settings/flow_shift", "Flow shift", "Optional, e.g. 5"),
                    ("/settings/batch_size", "Batch size", "e.g. 1"),
                    ("/settings/seed", "Seed", "e.g. 42 or -1 for random"),
                    ("/settings/num_inference_steps", "Inference steps", "e.g. 8"),
                    ("/settings/guidance_scale", "Guidance scale", "e.g. 1.5"),
                    ("/settings/negative_prompt", "Negative prompt", "Optional"),
                    (
                        "/settings/video_prompt_type",
                        "Video reference mode",
                        "Use the selected model’s WanGP mode",
                    ),
                ] {
                    details = details.child(self.text_field(
                        index,
                        field,
                        label,
                        placeholder,
                        window,
                        cx,
                    ));
                }
            }
            "wngp.mmgp" => {
                details = details.child(self.mmgp_controls(index, false, window, cx));
            }
            "wngp.upload" => {
                if !self.busy {
                    actions = actions.child(control("select-upload", "Choose Media").on_click(
                        cx.listener(move |view, _, _, cx| view.select_upload(index, cx)),
                    ));
                }
                let path = node.arguments["path"].as_str().unwrap_or_default();
                if path.is_empty() {
                    details = details.child("Choose a local image, video, or audio file.");
                } else {
                    details = details.child(path.to_owned());
                    if node_catalog::media_kind(Path::new(path)) == Some(Kind::Image)
                        && Path::new(path).is_file()
                    {
                        details = details.child(
                            gpui::img(PathBuf::from(path))
                                .h(px(100.0))
                                .max_w(px(240.0))
                                .object_fit(gpui::ObjectFit::Contain),
                        );
                    }
                }
            }
            "wngp.assets" => {
                let kind = node.arguments["media_type"].as_str().unwrap_or("image");
                details = details.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_2()
                        .mb_2()
                        .child("Asset type")
                        .children(
                            [
                                ("asset-image", "Image", "image"),
                                ("asset-video", "Video", "video"),
                                ("asset-audio", "Audio", "audio"),
                            ]
                            .into_iter()
                            .map(|(id, label, value)| {
                                control(id, label)
                                    .when(kind == value, |button| button.bg(rgb(0x735034)))
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        if view.busy {
                                            return;
                                        }
                                        view.nodes[index].arguments["media_type"] =
                                            Value::String(value.into());
                                        view.nodes[index].arguments["media_id"] =
                                            Value::String(String::new());
                                        if value != "image" {
                                            view.nodes[index].arguments["element_name"] =
                                                Value::String(String::new());
                                        }
                                        let removed = view.prune_links(index);
                                        view.changed();
                                        if removed > 0 {
                                            view.message =
                                                format!("Removed {removed} incompatible links.");
                                        }
                                        cx.notify();
                                    }))
                            }),
                        ),
                );
                details = details.child(self.text_field(
                    index,
                    "/media_id",
                    "Gallery ID",
                    "Leave blank to use the selected WanGP asset",
                    window,
                    cx,
                ));
                if kind == "image" {
                    details = details.child(self.text_field(
                        index,
                        "/element_name",
                        "Saved element name",
                        "Optional, e.g. @hero",
                        window,
                        cx,
                    ));
                }
            }
            "wngp.text" | "wngp.llm" => {
                let label = if node.tool.name == "wngp.text" {
                    "Prompt"
                } else {
                    "Input text"
                };
                details = details.child(self.text_field(
                    index,
                    "/text",
                    label,
                    "Click to enter text",
                    window,
                    cx,
                ));
                if node.tool.name == "wngp.llm" {
                    details = details.child(self.text_field(
                        index,
                        "/instructions",
                        "Assistant instructions",
                        "Click to enter instructions",
                        window,
                        cx,
                    ));
                }
            }
            _ => {}
        }
        if node.arguments.pointer("/settings/prompt").is_some() {
            details = details.child(self.text_field(
                index,
                "/settings/prompt",
                "Prompt",
                "Type a prompt or connect a Text Prompt",
                window,
                cx,
            ));
            details = details.child(self.text_field(
                index,
                "/settings/model_type",
                "WanGP model ID",
                "Uses the template’s default model when blank",
                window,
                cx,
            ));
            details = details.child(
                control("choose-model", "Choose Model").on_click(cx.listener(
                    |view, _, window, cx| {
                        view.switch_library(Library::Models, cx);
                        view.library_open = true;
                        view.search_focus.focus(window);
                        cx.notify();
                    },
                )),
            );
        }
        if matches!(node.tool.name.as_str(), "wngp.image" | "wngp.zimage") {
            details = details.child(self.text_field(
                index,
                "/reference_role",
                "Reference role",
                "e.g. Use the image as the character reference",
                window,
                cx,
            ));
        }
        let links = node
            .sources
            .iter()
            .enumerate()
            .filter_map(|(port, source)| source.map(|source| (port, source)));
        details = details.children(links.map(|(port, source)| {
            let label = format!(
                "{}  ·  {}",
                self.input_label(index, port),
                self.nodes[source].tool.label()
            );
            div()
                .id(("unlink", port))
                .mb_1()
                .px_2()
                .py_1()
                .rounded(px(4.0))
                .bg(rgb(0x3b3b3b))
                .cursor_pointer()
                .child(format!("{label}  ×"))
                .on_click(cx.listener(move |view, _, _, cx| {
                    if view.busy {
                        return;
                    }
                    let inputs = &mut view.nodes[index].sources;
                    inputs[port] = None;
                    while inputs.last() == Some(&None) {
                        inputs.pop();
                    }
                    view.changed();
                    cx.notify();
                }))
        }));
        let ready = result.and_then(|result| result.as_ref().ok());
        let media = ready.and_then(|value| media_preview(value, &self.media_folders));
        if node.tool.name == "wngp.render" && !self.busy {
            if let Some(value) = ready {
                let value = value.clone();
                let media = media.as_ref().map(|(path, _)| path.clone());
                actions = actions.child(control("export-render", "Export").on_click(cx.listener(
                    move |view, _, _, cx| view.export_result(value.clone(), media.clone(), cx),
                )));
            }
        }
        if let Some((path, image)) = media {
            if image {
                details = details.child(
                    gpui::img(path.clone())
                        .h(px(100.0))
                        .max_w(px(240.0))
                        .object_fit(gpui::ObjectFit::Contain),
                );
            }
            actions = actions.child(
                control("open-media", "Open Media")
                    .on_click(move |_, _, cx| cx.open_with_system(&path)),
            );
        }
        if let Some(output) = output {
            let copy = output.clone();
            actions = actions.child(control("copy-result", "Copy Result").on_click(
                move |_, _, cx| cx.write_to_clipboard(ClipboardItem::new_string(copy.clone())),
            ));
            details = details.child(div().rounded(px(4.0)).bg(rgb(CANVAS)).p_2().child(output));
        }
        panel.child(div().flex_none().flex().flex_col().gap_2().px_3().py_2()
            .child(div().font_weight(FontWeight::SEMIBOLD).child(node.tool.label().to_owned())).child(actions))
            .child(details
                .child(div().mt_2().text_color(rgb(0xbcbcbc)).child(node.tool.description.clone()))
                .when(node_catalog::fixed_inputs(&node.tool.name).is_none() && self.input_count(index) > 0, |area| area.child(div().mt_1().text_color(rgb(0xbcbcbc))
                    .child(r#"In JSON, use {"$input":"/path","port":2} to read input 2. Omit port for input 1."#)))
                .child(div().mt_2().child(format!("Arguments  {}", node.arguments))))
    }

    fn explain_graph(&mut self, cx: &mut Context<Self>) {
        let result = if self.nodes.is_empty() {
            "The workflow is empty. Open the node library to add your first node.".to_owned()
        } else {
            self.graph_description()
        };
        self.assistant_history[self.assistant_provider as usize].push((false, result));
        cx.notify();
    }

    fn graph_description(&self) -> String {
        self.nodes
            .iter()
            .enumerate()
            .map(|(index, node)| {
                let inputs = node
                    .sources
                    .iter()
                    .enumerate()
                    .filter_map(|(slot, source)| {
                        source.map(|source| {
                            format!(
                                "{} from {}",
                                self.input_label(index, slot),
                                self.nodes[source].tool.label()
                            )
                        })
                    })
                    .collect::<Vec<_>>();
                let label = node.arguments["settings"]["model_type"]
                    .as_str()
                    .map_or_else(
                        || node.tool.label().to_owned(),
                        |model| format!("{} ({model})", node.tool.label()),
                    );
                if inputs.is_empty() {
                    label
                } else {
                    format!("{label} receives {}", inputs.join(", "))
                }
            })
            .collect::<Vec<_>>()
            .join("\n")
    }

    fn ask_assistant(&mut self, cx: &mut Context<Self>) {
        let question = self.assistant_text.trim().to_owned();
        if self.busy || question.is_empty() {
            return;
        }
        let provider = self.assistant_provider;
        let history = &mut self.assistant_history[provider as usize];
        let connection = self.active_connection.clone().or_else(|| {
            let script = self.preferences.wangp.script.clone()?;
            let python = self
                .preferences
                .wangp
                .python
                .clone()
                .unwrap_or_else(|| python_for(&script));
            Some((script, python))
        });
        let Some((script, python)) = connection else {
            history.push((
                false,
                "Choose your WanGP installation in Settings → WanGP to start the agent bridge."
                    .into(),
            ));
            cx.notify();
            return;
        };
        let previous = history[history.len().saturating_sub(8)..]
            .iter()
            .map(|(user, text)| format!("{}: {text}", if *user { "User" } else { "Assistant" }))
            .collect::<Vec<_>>()
            .join("\n\n");
        history.push((true, question.clone()));
        let graph = self.graph_description();
        let node_types = node_catalog::tools()
            .into_iter()
            .chain(local_tools())
            .map(|tool| {
                let inputs = {
                    node_catalog::fixed_inputs(&tool.name)
                        .unwrap_or_default()
                        .iter()
                        .map(|socket| format!("{} ({})", socket.name, socket.kind.label()))
                        .collect::<Vec<_>>()
                        .join(", ")
                };
                format!("{} — {} Inputs: {inputs}", tool.name, tool.description)
            })
            .collect::<Vec<_>>()
            .join("\n");
        let mut models = self.agent_models.clone();
        if models.is_empty() {
            models = self
                .models
                .iter()
                .map(|model| format!("{} | {} | {}", model.id, model.name, model.output))
                .collect::<Vec<_>>()
                .join("\n");
        }
        if provider != AgentProvider::Codex {
            let query = format!("{question} {graph}").to_lowercase();
            let terms: std::collections::HashSet<_> = query
                .split(|c: char| !c.is_alphanumeric() && c != '_')
                .filter(|term| {
                    term.len() >= 3
                        && ![
                            "the", "and", "for", "with", "into", "from", "make", "model",
                            "workflow",
                        ]
                        .contains(term)
                })
                .collect();
            let mut rows: Vec<_> = models
                .lines()
                .map(|row| {
                    let mut fields = row.split(" | ");
                    let id = fields.next().unwrap_or_default().to_lowercase();
                    let name = fields.next().unwrap_or_default().to_lowercase();
                    let output = fields.next().unwrap_or_default();
                    let local = fields.next() == Some("local");
                    let flags = fields.next().unwrap_or_default();
                    let score = terms
                        .iter()
                        .map(|term| {
                            if id == *term {
                                24
                            } else if id.contains(*term) || name.contains(*term) {
                                4
                            } else if output.contains(*term) || flags.contains(*term) {
                                2
                            } else {
                                0
                            }
                        })
                        .sum::<usize>()
                        + usize::from(local);
                    (score, row)
                })
                .collect();
            rows.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
            let count = if provider == AgentProvider::Deepy {
                52
            } else {
                30
            };
            models = rows
                .into_iter()
                .take(count)
                .map(|(_, row)| row)
                .collect::<Vec<_>>()
                .join("\n");
        }
        let skill = include_str!("assistant_workflow.md");
        let prompt = format!("{skill}\n\nStudio node catalog:\n{node_types}\n\nWanGP model catalog:\n{models}\n\nCurrent workflow:\n{graph}\n\nConversation so far:\n{previous}\n\nUser question:\n{question}");
        let deepy_model = self.deepy_model.clone();
        let quantization = self.deepy_quantization.clone();
        self.deepy_picker = false;
        self.deepy_quantization_picker = false;
        self.assistant_plans[provider as usize] = None;
        self.assistant_text.clear();
        self.assistant_working = true;
        self.busy = true;
        let task = cx.background_spawn(async move {
            Session::ask_agent(
                &script,
                &python,
                provider.id(),
                prompt,
                deepy_model,
                quantization,
            )
        });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |view, cx| {
                view.assistant_working = false;
                view.busy = false;
                let answer = match result {
                    Ok(reply) => match WorkflowFile::assistant_proposal(&reply, &view.models) {
                        Ok(Some(plan)) => {
                            let labels = plan
                                .nodes
                                .iter()
                                .map(|node| node.tool.label())
                                .collect::<Vec<_>>()
                                .join(", ");
                            view.assistant_plans[provider as usize] = Some(plan);
                            format!("Workflow proposal\n{labels}")
                        }
                        Ok(None) => reply,
                        Err(error) => {
                            format!("The workflow proposal could not be applied. {error}")
                        }
                    },
                    Err(error) => error,
                };
                view.assistant_history[provider as usize].push((false, answer));
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn assistant(&self, title: &str, window: &Window, cx: &mut Context<Self>) -> Div {
        let engine_label = |id: &str| {
            self.deepy_models
                .iter()
                .find(|(engine, _)| engine == id)
                .map(|(_, label)| label.split(" (").next().unwrap_or(label).to_owned())
        };
        let model_label = if self.deepy_model.is_empty() {
            engine_label(&self.deepy_default).map_or_else(
                || "WanGP default".into(),
                |label| format!("Default · {label}"),
            )
        } else {
            engine_label(&self.deepy_model).unwrap_or_else(|| self.deepy_model.clone())
        };
        let history = self.assistant_history[self.assistant_provider as usize]
            .iter()
            .map(|(user, content)| {
                div()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .when(*user, |row| row.items_end())
                    .when(!*user, |row| {
                        row.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_2()
                                .text_size(px(10.0))
                                .text_color(rgb(0xc9d6f9))
                                .child(div().size(px(13.0)).rounded_full().bg(rgb(0x405aa1)))
                                .child(self.assistant_provider.label()),
                        )
                    })
                    .child(
                        div()
                            .max_w(px(254.0))
                            .rounded(px(11.0))
                            .px_3()
                            .py_2()
                            .bg(rgb(if *user { 0x2d4677 } else { 0x26262a }))
                            .text_color(rgb(0xe0e0e5))
                            .child(content.clone()),
                    )
            });
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div().px_3().pt_2().flex().gap_1().children(
                    [
                        AgentProvider::Deepy,
                        AgentProvider::Codex,
                        AgentProvider::Antigravity,
                    ]
                    .into_iter()
                    .map(|provider| {
                        control(provider.id(), provider.label())
                            .when(self.assistant_provider == provider, |button| {
                                button.bg(rgb(0x435894))
                            })
                            .on_click(cx.listener(move |view, _, _, cx| {
                                if !view.assistant_working {
                                    view.assistant_provider = provider;
                                    view.deepy_picker = false;
                                    view.deepy_quantization_picker = false;
                                    cx.notify();
                                }
                            }))
                    }),
                ),
            )
            .when(self.assistant_provider == AgentProvider::Deepy, |panel| {
                panel.child(
                    div()
                        .px_3()
                        .pt_2()
                        .flex()
                        .flex_col()
                        .gap_1()
                        .child(
                            control("deepy-model-picker", format!("{model_label}  ▾")).on_click(
                                cx.listener(|view, _, _, cx| {
                                    if !view.assistant_working {
                                        view.deepy_picker = !view.deepy_picker;
                                        view.deepy_quantization_picker = false;
                                        cx.notify();
                                    }
                                }),
                            ),
                        )
                        .when(self.deepy_picker, |picker| {
                            picker.child(
                                div()
                                    .id("deepy-model-list")
                                    .max_h(px(156.0))
                                    .overflow_y_scroll()
                                    .flex()
                                    .flex_col()
                                    .gap_1()
                                    .children(
                                        std::iter::once((
                                            String::new(),
                                            "WanGP default".to_owned(),
                                        ))
                                        .chain(self.deepy_models.iter().map(|(id, label)| {
                                            (
                                                id.clone(),
                                                label
                                                    .split(" (")
                                                    .next()
                                                    .unwrap_or(label)
                                                    .to_owned(),
                                            )
                                        }))
                                        .enumerate()
                                        .map(
                                            |(index, (id, label))| {
                                                control(("deepy-model-choice", index), label)
                                                    .when(self.deepy_model == id, |row| {
                                                        row.bg(rgb(0x435894))
                                                    })
                                                    .on_click(cx.listener(move |view, _, _, cx| {
                                                        if view.deepy_model != id {
                                                            view.deepy_quantization.clear();
                                                        }
                                                        view.deepy_model = id.clone();
                                                        view.deepy_picker = false;
                                                        cx.notify();
                                                    }))
                                            },
                                        ),
                                    )
                                    .when(self.deepy_models.is_empty(), |list| {
                                        list.child(div().text_color(rgb(MUTED)).child(
                                            if self.checking_model_files {
                                                "Loading WanGP models…"
                                            } else {
                                                "Connect WanGP to load its models."
                                            },
                                        ))
                                    }),
                            )
                        })
                        .children(self.deepy_quantization_control(cx)),
                )
            })
            .child(
                div().px_3().py_2().child(
                    div()
                        .rounded_full()
                        .px_2()
                        .py_1()
                        .bg(rgb(0x27272b))
                        .text_size(px(10.0))
                        .text_color(rgb(MUTED))
                        .child(format!("Context · {title}")),
                ),
            )
            .child(
                div()
                    .id("assistant-history")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_3()
                    .py_2()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .children(history)
                    .when(self.assistant_working, |area| {
                        area.child(div().text_color(rgb(MUTED)).child(format!(
                            "{} is responding…",
                            self.assistant_provider.label()
                        )))
                    }),
            )
            .child(
                div()
                    .px_3()
                    .py_2()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .border_t_1()
                    .border_color(rgb(BORDER))
                    .when(
                        self.assistant_plans[self.assistant_provider as usize].is_some(),
                        |footer| {
                            footer.child(
                                control("assistant-apply", "Apply proposed workflow").on_click(
                                    cx.listener(|view, _, window, cx| {
                                        if let Some(plan) = view.assistant_plans
                                            [view.assistant_provider as usize]
                                            .clone()
                                        {
                                            view.change_document(
                                                DocumentAction::Assistant(plan),
                                                window,
                                                cx,
                                            );
                                        }
                                    }),
                                ),
                            )
                        },
                    )
                    .child(
                        div()
                            .flex()
                            .gap_1()
                            .flex_wrap()
                            .child(
                                control("explain-graph", "Explain graph")
                                    .on_click(cx.listener(|view, _, _, cx| view.explain_graph(cx))),
                            )
                            .child(control("assistant-arrange", "Arrange").on_click(
                                cx.listener(|view, _, window, cx| view.arrange(window, cx)),
                            ))
                            .child(control("assistant-inspect", "Inspector").on_click(
                                cx.listener(|view, _, _, cx| {
                                    view.right_panel = Some(RightPanel::Inspector);
                                    cx.notify();
                                }),
                            )),
                    )
                    .child(
                        div()
                            .rounded(px(10.0))
                            .border_1()
                            .border_color(rgb(0x38383e))
                            .bg(rgb(0x212123))
                            .p_2()
                            .flex()
                            .flex_col()
                            .gap_2()
                            .child(self.editable_text(
                                div().id("assistant-input").min_h(px(32.0)),
                                TextField::Assistant,
                                "Ask about your workflow…",
                                window,
                                cx,
                            ))
                            .child(
                                div().flex().justify_end().child(
                                    control("send-assistant", icon(symbols::SEND))
                                        .bg(rgb(PRIMARY))
                                        .rounded_full()
                                        .on_click(
                                            cx.listener(|view, _, _, cx| view.ask_assistant(cx)),
                                        ),
                                ),
                            ),
                    ),
            )
    }
}

fn field_text(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        Value::Number(number) => number.to_string(),
        _ => String::new(),
    }
}

fn media_preview(value: &Value, folders: &MediaFolders) -> Option<(PathBuf, bool)> {
    let mut values = vec![value];
    while let Some(value) = values.pop() {
        match value {
            Value::Array(items) => values.extend(items.iter().rev()),
            Value::Object(items) => values.extend(items.values().rev()),
            Value::String(path) => {
                let Some((alias, relative)) = path.split_once('/') else {
                    continue;
                };
                let folder = match alias {
                    "@outputs" => folders.outputs.as_deref(),
                    "@documents" => folders.documents.as_deref(),
                    _ => None,
                };
                let Some(folder) = folder else {
                    continue;
                };
                let relative = Path::new(relative);
                if !relative
                    .components()
                    .all(|component| matches!(component, Component::Normal(_)))
                {
                    continue;
                }
                let Some(kind) = node_catalog::media_kind(relative) else {
                    continue;
                };
                let image = kind == Kind::Image;
                let Ok(root) = folder.canonicalize() else {
                    continue;
                };
                if let Ok(file) = root.join(relative).canonicalize() {
                    if file.starts_with(&root) && file.is_file() {
                        return Some((folder.join(relative), image));
                    }
                }
            }
            _ => {}
        }
    }
    None
}
