use gpui::prelude::*;
use gpui::{
    canvas, div, point, px, rgb, Context, Div, FontWeight, MouseButton, MouseMoveEvent,
    MouseUpEvent, Pixels, Point, Window,
};

use crate::canvas_style::{control, paint_grid, paint_link, port};
use crate::graph::{Node, ProjectGraph};
use crate::pipeline::{self, Output, RunResults, WorkflowPlan, SAMPLE_PLAN};

const HEADER_HEIGHT: f32 = 40.0;
const FOOTER_HEIGHT: f32 = 36.0;
const INSPECTOR_HEIGHT: f32 = 162.0;
const NODE_WIDTH: f32 = 204.0;
const NODE_HEIGHT: f32 = 122.0;
const INPUT_Y: f32 = 75.0;
const OUTPUT_Y: f32 = 49.0;
const MIN_ZOOM: f32 = 0.35;
const MAX_ZOOM: f32 = 2.5;

const BOARD: u32 = 0x242424;
const BAR: u32 = 0x303030;
const BODY: u32 = 0x373737;
const BORDER: u32 = 0x171717;
const TEXT: u32 = 0xe8e8e8;
const MUTED: u32 = 0xb3b3b3;
const SELECTED: u32 = 0xe99348;
const SOCKET: u32 = 0xa8bec7;
const SUCCESS: u32 = 0xa4cca0;
const ERROR: u32 = 0xf3aaa0;

enum Drag {
    Node { index: usize, last: Point<Pixels> },
    Pan { last: Point<Pixels> },
    Link { from: usize, cursor: Point<Pixels> },
}

pub struct WorkflowView {
    graph: ProjectGraph,
    origins: [Point<Pixels>; 3],
    selected: usize,
    offset: Point<Pixels>,
    zoom: f32,
    fitted: bool,
    drag: Option<Drag>,
    source: String,
    results: RunResults,
    running: bool,
    notice: Option<String>,
}

impl WorkflowView {
    pub fn new() -> Self {
        Self {
            graph: ProjectGraph::starter_workflow(),
            origins: [
                point(px(0.0), px(58.0)),
                point(px(284.0), px(0.0)),
                point(px(568.0), px(103.0)),
            ],
            selected: 0,
            offset: Point::default(),
            zoom: 1.0,
            fitted: false,
            drag: None,
            source: SAMPLE_PLAN.into(),
            results: Default::default(),
            running: false,
            notice: None,
        }
    }

    fn viewport(window: &Window) -> Point<Pixels> {
        let viewport = window.viewport_size();
        point(
            viewport.width,
            viewport.height - px(HEADER_HEIGHT + FOOTER_HEIGHT + INSPECTOR_HEIGHT),
        )
    }

    fn fit(&mut self, viewport: Point<Pixels>) {
        let mut min = self.origins[0];
        let mut max = min;
        for origin in self.origins {
            min = point(min.x.min(origin.x), min.y.min(origin.y));
            max = point(max.x.max(origin.x), max.y.max(origin.y));
        }
        let extent = max - min + point(px(NODE_WIDTH), px(NODE_HEIGHT));
        self.zoom = ((viewport.x - px(96.0)) / extent.x)
            .min((viewport.y - px(80.0)) / extent.y)
            .clamp(MIN_ZOOM, 1.25);
        self.offset = (viewport - extent * self.zoom) * 0.5 - min * self.zoom;
    }

    fn zoom_at(&mut self, anchor: Point<Pixels>, factor: f32) {
        let zoom = (self.zoom * factor).clamp(MIN_ZOOM, MAX_ZOOM);
        self.offset = anchor - (anchor - self.offset) * (zoom / self.zoom);
        self.zoom = zoom;
    }

    fn socket(&self, index: usize, output: bool) -> Point<Pixels> {
        let location = if output {
            point(px(NODE_WIDTH), px(OUTPUT_Y))
        } else {
            point(px(0.0), px(INPUT_Y))
        };
        self.offset + (self.origins[index] + location) * self.zoom
    }

    fn move_pointer(&mut self, event: &MouseMoveEvent, _: &mut Window, cx: &mut Context<Self>) {
        match &mut self.drag {
            Some(Drag::Node { index, last }) => {
                self.origins[*index] += (event.position - *last) * (1.0 / self.zoom);
                *last = event.position;
            }
            Some(Drag::Pan { last }) => {
                self.offset += event.position - *last;
                *last = event.position;
            }
            Some(Drag::Link { cursor, .. }) => *cursor = event.position,
            None => return,
        }
        cx.notify();
    }

    fn release_pointer(&mut self, event: &MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        match (&self.drag, event.button) {
            (Some(Drag::Pan { .. }), MouseButton::Middle)
            | (Some(Drag::Node { .. }), MouseButton::Left) => self.drag = None,
            (Some(Drag::Link { from, .. }), MouseButton::Left) => {
                let from = *from;
                self.drag = None;
                self.link_at(from, event.position - point(px(0.0), px(HEADER_HEIGHT)));
            }
            _ => return,
        }
        cx.notify();
    }

    fn link_at(&mut self, from: usize, cursor: Point<Pixels>) {
        if self.running {
            return;
        }
        let target = std::iter::once(self.selected)
            .chain(
                (0..self.origins.len())
                    .rev()
                    .filter(|&index| index != self.selected),
            )
            .find(|&index| {
                let delta = self.socket(index, false) - cursor;
                self.graph.nodes[index].input().is_some()
                    && delta.x.abs() <= px(10.0)
                    && delta.y.abs() <= px(10.0)
            });
        if let Some(to) = target {
            match self.graph.connect(from, to) {
                Ok(changed) => {
                    if changed {
                        pipeline::invalidate(&self.graph, &mut self.results, to);
                    }
                    self.notice = None;
                }
                Err(error) => self.notice = Some(error),
            }
        }
    }

    fn run_to(&mut self, target: usize, full: bool, cx: &mut Context<Self>) {
        if self.running {
            return;
        }
        if full {
            self.results = Default::default();
        } else {
            pipeline::invalidate(&self.graph, &mut self.results, target);
        }
        self.running = true;
        self.notice = None;
        self.selected = target;
        let graph = self.graph.clone();
        let source = self.source.clone();
        let results = self.results.clone();
        let task = cx.background_spawn(async move {
            pipeline::run(
                &graph,
                &source,
                results,
                target,
                &pipeline::build_directory(),
            )
        });
        cx.spawn(async move |view, cx| {
            let results = task.await;
            let _ = view.update(cx, |view, cx| {
                view.running = false;
                view.results = results;
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn paste_plan(&mut self, cx: &mut Context<Self>) {
        if self.running {
            return;
        }
        let text = cx
            .read_from_clipboard()
            .and_then(|item| item.text())
            .unwrap_or_default();
        match WorkflowPlan::parse(&text) {
            Ok(_) => {
                self.source = text;
                self.results = Default::default();
                self.notice = None;
            }
            Err(error) => self.notice = Some(error),
        }
        cx.notify();
    }

    fn inspector(&self, cx: &mut Context<Self>) -> Div {
        let index = self.selected;
        let node = self.graph.nodes[index];
        let output = self.results[index].as_ref();
        let mut actions = div().flex().items_center().gap_2();
        if !self.running {
            if node == Node::BuildWorkflow {
                actions = actions.child(
                    control("paste-plan", "Paste Plan")
                        .on_click(cx.listener(|view, _, _, cx| view.paste_plan(cx))),
                );
            }
            if self.graph.input_source(index).is_some() {
                actions = actions.child(control("disconnect-input", "Disconnect Input").on_click(
                    cx.listener(move |view, _, _, cx| {
                        if !view.running {
                            view.graph.disconnect_input(index);
                            pipeline::invalidate(&view.graph, &mut view.results, index);
                            view.notice = None;
                            cx.notify();
                        }
                    }),
                ));
            }
            actions =
                actions
                    .child(control("run-node", "Run Node").on_click(
                        cx.listener(move |view, _, _, cx| view.run_to(index, false, cx)),
                    ));
        }

        let mut details = div()
            .id("node-result")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .px_3()
            .py_1()
            .text_color(rgb(MUTED));
        if let Some(error) = self
            .notice
            .as_ref()
            .or_else(|| output.and_then(|output| output.as_ref().err()))
        {
            details = details.child(div().pb_1().text_color(rgb(ERROR)).child(error.clone()));
        }
        match output.and_then(|result| result.as_ref().ok()) {
            Some(Output::Preview { app, bytes }) => {
                let path = app.path.clone();
                actions = actions.child(control("open-app", "Open App").on_click(cx.listener(
                    move |view, _, _, cx| {
                        if path.is_file() {
                            cx.open_with_system(&path);
                        } else {
                            view.notice =
                                Some("The app file is missing. Run the pipeline again.".into());
                            cx.notify();
                        }
                    },
                )));
                details = details.child(plan_details(&app.plan, true)).child(
                    div()
                        .mt_1()
                        .child(format!("{}  ·  {bytes} bytes", app.path.display())),
                );
            }
            Some(Output::App(app)) => {
                details = details
                    .child(format!(
                        "Built {} with {} tasks",
                        app.plan.title,
                        app.plan.tasks.len()
                    ))
                    .child(div().mt_1().child(app.path.display().to_string()));
            }
            _ if node == Node::BuildWorkflow => {
                if let Ok(plan) = WorkflowPlan::parse(&self.source) {
                    details = details
                        .child(plan_details(&plan, false))
                        .child(div().mt_1().child(
                        "Paste plain text with a title on the first line and one task per line.",
                    ));
                }
            }
            _ if output.is_none() => {
                let hint = if node == Node::BuildApp {
                    "Builds a standalone HTML checklist from the connected plan."
                } else {
                    "Run the pipeline to preview the built app."
                };
                details = details.child(hint);
            }
            _ => {}
        }

        div()
            .h(px(INSPECTOR_HEIGHT))
            .flex_none()
            .flex()
            .flex_col()
            .border_t_1()
            .border_color(rgb(BORDER))
            .bg(rgb(BAR))
            .child(
                div()
                    .h(px(38.0))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .child(div().font_weight(FontWeight::SEMIBOLD).child(node.name()))
                    .child(actions),
            )
            .child(details)
    }

    fn node_card(&self, index: usize, cx: &mut Context<Self>) -> Div {
        let node = self.graph.nodes[index];
        let origin = self.offset + self.origins[index] * self.zoom;
        let zoom = self.zoom;
        let dim = |value| px(value * zoom);
        let selected = index == self.selected;
        let header = [0x36596a, 0x4c6344, 0x644967][index];
        let (status, status_color) = match &self.results[index] {
            Some(Ok(_)) => ("Complete", SUCCESS),
            Some(Err(_)) => ("Needs attention", ERROR),
            None => ("Ready", MUTED),
        };

        div()
            .absolute()
            .left(origin.x)
            .top(origin.y)
            .w(dim(NODE_WIDTH))
            .h(dim(NODE_HEIGHT))
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, event: &gpui::MouseDownEvent, _, cx| {
                    view.selected = index;
                    view.drag = Some(Drag::Node {
                        index,
                        last: event.position,
                    });
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .child(
                div()
                    .size_full()
                    .rounded(dim(8.0))
                    .border_1()
                    .border_color(rgb(if selected { SELECTED } else { BORDER }))
                    .overflow_hidden()
                    .shadow_md()
                    .bg(rgb(BODY))
                    .child(
                        div()
                            .h(dim(32.0))
                            .px(dim(12.0))
                            .flex()
                            .items_center()
                            .bg(rgb(header))
                            .text_size(dim(13.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(node.name()),
                    )
                    .child(
                        div()
                            .h(dim(29.0))
                            .px(dim(13.0))
                            .flex()
                            .items_center()
                            .justify_end()
                            .text_size(dim(12.0))
                            .children(node.output().map(|port| port.label())),
                    )
                    .child(
                        div()
                            .h(dim(23.0))
                            .px(dim(13.0))
                            .flex()
                            .items_center()
                            .text_size(dim(12.0))
                            .children(node.input().map(|port| port.label())),
                    )
                    .child(
                        div()
                            .mx(dim(9.0))
                            .h(dim(25.0))
                            .px(dim(6.0))
                            .flex()
                            .items_center()
                            .rounded(dim(4.0))
                            .bg(rgb(0x2c2c2c))
                            .text_color(rgb(status_color))
                            .text_size(dim(11.0))
                            .child(status),
                    ),
            )
            .when(node.input().is_some(), |card| {
                card.child(port(0.0, INPUT_Y, zoom))
            })
            .when(node.output().is_some(), |card| {
                card.child(
                    port(NODE_WIDTH, OUTPUT_Y, zoom)
                        .cursor_crosshair()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(move |view, event: &gpui::MouseDownEvent, _, cx| {
                                if view.running {
                                    return;
                                }
                                view.selected = index;
                                view.drag = Some(Drag::Link {
                                    from: index,
                                    cursor: event.position,
                                });
                                cx.stop_propagation();
                                cx.notify();
                            }),
                        ),
                )
            })
    }
}

impl Render for WorkflowView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if !self.fitted {
            self.fit(Self::viewport(window));
            self.fitted = true;
        }

        let edges: Vec<_> = self
            .graph
            .edges()
            .iter()
            .map(|&(from, to)| (self.socket(from, true), self.socket(to, false)))
            .collect();
        let preview = match self.drag {
            Some(Drag::Link { from, cursor }) => Some((
                self.socket(from, true),
                cursor - point(px(0.0), px(HEADER_HEIGHT)),
            )),
            _ => None,
        };
        let offset = self.offset;
        let spacing = (24.0 * self.zoom).max(12.0);
        let board = canvas(
            |_, _, _| (),
            move |bounds, (), window, _| {
                paint_grid(window, bounds, offset, spacing);
                for (from, to) in edges {
                    paint_link(window, bounds.origin + from, bounds.origin + to, SOCKET);
                }
                if let Some((from, to)) = preview {
                    paint_link(window, bounds.origin + from, bounds.origin + to, SELECTED);
                }
            },
        )
        .absolute()
        .size_full();

        let mut editor = div()
            .relative()
            .flex_1()
            .overflow_hidden()
            .bg(rgb(BOARD))
            .on_mouse_down(
                MouseButton::Middle,
                cx.listener(|view, event: &gpui::MouseDownEvent, _, cx| {
                    view.drag = Some(Drag::Pan {
                        last: event.position,
                    });
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(Self::move_pointer))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::release_pointer))
            .on_mouse_up(MouseButton::Middle, cx.listener(Self::release_pointer))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::release_pointer))
            .on_mouse_up_out(MouseButton::Middle, cx.listener(Self::release_pointer))
            .on_scroll_wheel(cx.listener(|view, event: &gpui::ScrollWheelEvent, _, cx| {
                let delta = f32::from(event.delta.pixel_delta(px(28.0)).y);
                let anchor = event.position - point(px(0.0), px(HEADER_HEIGHT));
                view.zoom_at(anchor, (delta * 0.005).clamp(-0.5, 0.5).exp());
                cx.notify();
            }))
            .child(board);

        for index in (0..self.origins.len()).filter(|&index| index != self.selected) {
            editor = editor.child(self.node_card(index, cx));
        }
        editor = editor.child(self.node_card(self.selected, cx));

        div()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(BAR))
            .text_color(rgb(TEXT))
            .text_size(px(12.0))
            .child(
                div()
                    .h(px(HEADER_HEIGHT))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .px_3()
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_3()
                            .child(div().font_weight(FontWeight::SEMIBOLD).child("Node Editor"))
                            .child(div().text_color(rgb(MUTED)).child("WNGP Workflow"))
                            .child(control("open-wangp", "WanGP Nodes").on_click(|_, _, cx| {
                                crate::wangp_view::open(cx, None);
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(control("zoom-out", "−").on_click(cx.listener(
                                |view, _, window, cx| {
                                    view.zoom_at(Self::viewport(window) * 0.5, 1.0 / 1.2);
                                    cx.notify();
                                },
                            )))
                            .child(
                                div()
                                    .w(px(49.0))
                                    .text_center()
                                    .child(format!("{:.0}%", self.zoom * 100.0)),
                            )
                            .child(control("zoom-in", "+").on_click(cx.listener(
                                |view, _, window, cx| {
                                    view.zoom_at(Self::viewport(window) * 0.5, 1.2);
                                    cx.notify();
                                },
                            )))
                            .child(control("frame-all", "Frame All").on_click(cx.listener(
                                |view, _, window, cx| {
                                    view.fit(Self::viewport(window));
                                    cx.notify();
                                },
                            )))
                            .when_else(
                                self.running,
                                |row| {
                                    row.child(
                                        div().px_2().text_color(rgb(SELECTED)).child("Running…"),
                                    )
                                },
                                |row| {
                                    row.child(
                                        control("run-pipeline", "Run Pipeline")
                                            .bg(rgb(0x735034))
                                            .on_click(cx.listener(|view, _, _, cx| {
                                                view.run_to(view.graph.nodes.len() - 1, true, cx)
                                            })),
                                    )
                                },
                            ),
                    ),
            )
            .child(editor)
            .child(self.inspector(cx))
            .child(
                div()
                    .h(px(FOOTER_HEIGHT))
                    .flex_none()
                    .flex()
                    .items_center()
                    .justify_between()
                    .gap_3()
                    .px_3()
                    .border_t_1()
                    .border_color(rgb(BORDER))
                    .child(div().flex().items_center().gap_2().child(
                        div().text_color(rgb(MUTED)).child(format!(
                            "{} nodes  ·  {} links",
                            self.graph.nodes.len(),
                            self.graph.edges().len()
                        )),
                    ))
                    .child(
                        div().text_color(rgb(MUTED)).child(
                            "Middle drag to pan  ·  Scroll to zoom  ·  Drag sockets to link",
                        ),
                    ),
            )
    }
}

fn plan_details(plan: &WorkflowPlan, preview: bool) -> Div {
    div()
        .flex()
        .flex_col()
        .gap_1()
        .child(
            div()
                .text_color(rgb(TEXT))
                .font_weight(FontWeight::SEMIBOLD)
                .child(plan.title.clone()),
        )
        .children(plan.tasks.iter().map(|task| {
            let marker = if preview { "□" } else { "•" };
            div().child(format!("{marker}  {task}"))
        }))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_keeps_the_canvas_point_under_the_cursor() {
        let mut view = WorkflowView::new();
        view.fit(point(px(1040.0), px(560.0)));
        let anchor = view.socket(1, false);

        view.zoom_at(anchor, 1.2);

        let movement = view.socket(1, false) - anchor;
        assert!(movement.x.abs() < px(0.01));
        assert!(movement.y.abs() < px(0.01));
    }

    #[test]
    fn linking_after_pan_and_zoom_rejects_a_mismatch_and_reconnects_the_right_port() {
        let mut view = WorkflowView::new();
        view.fit(point(px(1040.0), px(560.0)));
        view.zoom_at(point(px(500.0), px(250.0)), 0.75);
        view.offset += point(px(40.0), px(-30.0));

        view.link_at(0, view.socket(2, false));
        assert_eq!(view.graph.edges(), [(0, 1), (1, 2)]);
        assert!(view.notice.is_some());
        view.graph.disconnect_input(2);
        view.link_at(1, view.socket(2, false));
        assert_eq!(view.graph.edges(), [(0, 1), (1, 2)]);
        assert!(view.notice.is_none());
    }
}
