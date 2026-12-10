use super::*;

pub(super) fn is_generator(tool: &Tool) -> bool {
    matches!(
        tool.name.as_str(),
        "wngp.image"
            | "wngp.mesh"
            | "wngp.zimage"
            | "wngp.video"
            | "wngp.ltx25"
            | "wngp.voice"
            | "wangp_generate"
    )
}

fn chrome_button(id: &'static str, label: impl IntoElement, active: bool) -> gpui::Stateful<Div> {
    div()
        .id(id)
        .flex()
        .items_center()
        .justify_center()
        .h(px(29.0))
        .min_w(px(29.0))
        .px_2()
        .rounded(px(5.0))
        .cursor_pointer()
        .text_color(rgb(if active { 0xf0f3ff } else { 0xbfbfc7 }))
        .bg(rgb(if active { 0x34343a } else { BAR }))
        .hover(|style| style.bg(rgb(0x3e3e45)))
        .child(label)
}

fn rail_button(id: &'static str, glyph: char, active: bool) -> gpui::Stateful<Div> {
    chrome_button(id, icon(glyph), active)
        .w(px(35.0))
        .h(px(35.0))
        .text_size(px(19.0))
}

impl WanGpView {
    fn document_title(&self) -> String {
        self.document
            .as_ref()
            .and_then(|path| path.file_name())
            .map(|name| name.to_string_lossy().into_owned())
            .unwrap_or_else(|| "Untitled Workflow".into())
    }

    fn toolbar(&self, title: &str, cx: &mut Context<Self>) -> Div {
        let can_run = !self.nodes.is_empty() && (!self.busy || self.cancellation.is_some());
        div()
            .h(px(HEADER))
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .gap_2()
            .px_2()
            .bg(rgb(BAR))
            .border_b_1()
            .border_color(rgb(0x1b1b1e))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .min_w_0()
                    .overflow_hidden()
                    .children(
                        [
                            ("workflow-menu", "Workflow", Menu::Workflow),
                            ("edit-menu", "Edit", Menu::Edit),
                            ("view-menu", "View", Menu::View),
                            ("help-menu", "Help", Menu::Help),
                        ]
                        .into_iter()
                        .map(|(id, label, menu)| {
                            chrome_button(id, label, self.menu == Some(menu)).on_click(cx.listener(
                                move |view, _, _, cx| {
                                    view.menu = if view.menu == Some(menu) {
                                        None
                                    } else {
                                        Some(menu)
                                    };
                                    cx.notify();
                                },
                            ))
                        }),
                    )
                    .child(div().h(px(22.0)).w(px(1.0)).mx_2().bg(rgb(BORDER)))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap_2()
                            .rounded(px(5.0))
                            .bg(rgb(PANEL))
                            .px_3()
                            .h(px(31.0))
                            .min_w_0()
                            .max_w(px(360.0))
                            .child(div().size(px(5.0)).rounded_full().bg(rgb(if self.dirty {
                                0xe8be71
                            } else {
                                0x757581
                            })))
                            .child(div().overflow_hidden().child(title.to_owned())),
                    )
                    .child(
                        chrome_button("new-tab", icon(symbols::ADD), false).on_click(cx.listener(
                            |view, _, window, cx| {
                                view.change_document(DocumentAction::New, window, cx)
                            },
                        )),
                    ),
            )
            .child(
                div()
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(
                        div()
                            .id("run-workflow")
                            .h(px(28.0))
                            .min_w(px(86.0))
                            .rounded(px(5.0))
                            .flex()
                            .items_center()
                            .justify_center()
                            .bg(rgb(if can_run { PRIMARY } else { 0x354669 }))
                            .text_color(rgb(0xf4f6ff))
                            .cursor_pointer()
                            .hover(|style| style.bg(rgb(0x4d79da)))
                            .gap_1()
                            .child(icon(if self.cancellation.is_some() {
                                symbols::STOP
                            } else {
                                symbols::PLAY
                            }))
                            .child(if self.cancellation.is_some() {
                                "Stop"
                            } else {
                                "Run"
                            })
                            .on_click(cx.listener(|view, _, _, cx| {
                                if let Some(flag) = &view.cancellation {
                                    flag.store(true, Ordering::Relaxed);
                                    view.message = "Stopping…".into();
                                    cx.notify();
                                } else {
                                    view.run(None, cx);
                                }
                            })),
                    )
                    .child(
                        chrome_button(
                            "backend",
                            if self.connected {
                                "●  WanGP"
                            } else {
                                "Connect WanGP"
                            },
                            false,
                        )
                        .text_color(rgb(if self.connected { 0xa5dcae } else { 0xc1c9d9 }))
                        .on_click(cx.listener(|view, _, _, cx| {
                            view.show_settings(SettingsSection::WanGp, cx)
                        })),
                    )
                    .child(
                        chrome_button("toolbar-settings", icon(symbols::SETTINGS), false)
                            .text_size(px(17.0))
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.show_settings(SettingsSection::General, cx)
                            })),
                    ),
            )
    }

    pub(super) fn show_settings(&mut self, section: SettingsSection, cx: &mut Context<Self>) {
        self.menu = None;
        self.settings_query.clear();
        self.mcp_port_text = self
            .preferences
            .wangp
            .mcp_port
            .map_or_else(String::new, |port| port.to_string());
        self.settings_error = None;
        self.settings = Some((section, self.preferences.clone()));
        self.deepy_config_draft.clear();
        self.deepy_config_dropdown = None;
        if section == SettingsSection::Deepy {
            self.deepy_config_tab = "Engine";
            self.request_deepy_configuration(false, cx);
        }
        cx.notify();
    }

    fn apply_preferences(&mut self, connect: bool, cx: &mut Context<Self>) {
        let Some((section, draft)) = &self.settings else {
            return;
        };
        let section = *section;
        if section == SettingsSection::Deepy {
            self.request_deepy_configuration(true, cx);
            return;
        }
        let mut draft = draft.clone();
        draft.wangp.mcp_port = match crate::studio_preferences::parse_mcp_port(&self.mcp_port_text) {
            Ok(port) => port,
            Err(error) => {
                self.settings_error = Some(error.into());
                cx.notify();
                return;
            }
        };
        let connection_changed = draft.wangp != self.preferences.wangp;
        if self.busy && (connect || connection_changed) {
            return;
        }
        if connect && draft.wangp.script.is_none() && draft.wangp.mcp_port.is_none() {
            self.settings_error = Some("Enter an MCP port or choose WanGP's wgp.py.".into());
            cx.notify();
            return;
        }
        if let Err(error) = draft.save() {
            self.settings_error = Some(format!("Could not save settings. {error}"));
            cx.notify();
            return;
        }
        self.settings_error = None;
        if self.preferences.terminal != draft.terminal {
            self.terminal_open = draft.terminal;
        }
        if self.preferences.assistant != draft.assistant {
            self.right_panel = draft.assistant.then_some(RightPanel::Assistant);
        }
        let automatic_updates_changed = self.preferences.automatic_updates != draft.automatic_updates;
        self.preferences = draft.clone();
        if automatic_updates_changed {
            self.automatic_updates_changed(cx);
        }
        if connect || connection_changed {
            if draft.wangp.script.is_some() || draft.wangp.mcp_port.is_some() {
                self.settings = Some((SettingsSection::WanGp, self.preferences.clone()));
                self.load_tools(draft.wangp.script, draft.wangp.python, draft.wangp.mcp_port, cx);
                return;
            }
            self.disconnect_wangp();
        }
        self.settings = if section == SettingsSection::WanGp && connection_changed {
            Some((SettingsSection::WanGp, self.preferences.clone()))
        } else {
            None
        };
        cx.notify();
    }

    fn menu_panel(&self, menu: Menu, cx: &mut Context<Self>) -> Div {
        let left = match menu {
            Menu::Workflow => 8.0,
            Menu::Edit => 73.0,
            Menu::View => 112.0,
            Menu::Help => 160.0,
        };
        let mut contents = div()
            .absolute()
            .left(px(left))
            .top(px(HEADER - 4.0))
            .w(px(174.0))
            .p_1()
            .rounded(px(7.0))
            .border_1()
            .border_color(rgb(0x45454a))
            .bg(rgb(0x242427))
            .shadow_lg();
        macro_rules! item {
            ($id:literal,$label:literal,$view:ident,$window:ident,$context:ident,$body:block) => {
                div().id($id).px_2().py_2().rounded(px(4.0)).cursor_pointer().hover(|style|style.bg(rgb(0x3a3a42)))
                    .child($label).on_click(cx.listener(|$view,_,$window,$context|{
                        $view.menu=None; $body $context.notify();
                    }))
            };
        }
        match menu {
            Menu::Workflow => {
                contents = contents
                    .child(item!("menu-new", "New workflow", view, window, cx, {
                        view.change_document(DocumentAction::New, window, cx);
                    }))
                    .child(item!("menu-open", "Open workflow", view, window, cx, {
                        view.change_document(DocumentAction::Open, window, cx);
                    }))
                    .child(item!(
                        "menu-starter",
                        "Load starter workflow",
                        view,
                        window,
                        cx,
                        {
                            view.change_document(DocumentAction::Starter, window, cx);
                        }
                    ))
                    .child(item!("menu-save", "Save workflow", view, _window, cx, {
                        view.save(cx);
                    }));
            }
            Menu::Edit => {
                contents = contents
                    .child(item!("menu-arrange", "Arrange nodes", view, window, cx, {
                        view.arrange(window, cx);
                    }))
                    .child(item!(
                        "menu-remove",
                        "Remove selected node",
                        view,
                        _window,
                        cx,
                        {
                            if let Some(index) = view.selected {
                                view.remove(index, cx);
                            }
                        }
                    ))
                    .child(item!("menu-settings", "Settings", view, _window, cx, {
                        view.show_settings(SettingsSection::General, cx);
                    }));
            }
            Menu::View => {
                contents = contents
                    .child(item!("menu-frame", "Frame all", view, window, cx, {
                        view.fit(window);
                    }))
                    .child(item!(
                        "menu-minimap",
                        "Toggle minimap",
                        view,
                        _window,
                        cx,
                        {
                            view.preferences.minimap = !view.preferences.minimap;
                        }
                    ))
                    .child(item!(
                        "menu-terminal",
                        "Toggle terminal",
                        view,
                        _window,
                        cx,
                        {
                            view.terminal_open = !view.terminal_open;
                        }
                    ))
                    .child(item!(
                        "menu-inspector",
                        "Show inspector",
                        view,
                        _window,
                        cx,
                        {
                            view.right_panel = Some(RightPanel::Inspector);
                        }
                    ));
            }
            Menu::Help => {
                contents = contents
                    .child(item!(
                        "menu-shortcuts",
                        "Canvas controls",
                        view,
                        _window,
                        cx,
                        {
                            view.show_settings(SettingsSection::Shortcuts, cx);
                        }
                    ))
                    .child(item!(
                        "menu-about",
                        "About WNGP Node Studio",
                        view,
                        _window,
                        cx,
                        {
                            view.show_settings(SettingsSection::About, cx);
                        }
                    ));
            }
        }
        contents
    }

    fn library_panel(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let query = self.search.to_lowercase();
        let entries = match self.library {
            Library::Nodes => {
                let mut tools = self
                    .tools
                    .iter()
                    .enumerate()
                    .filter(|(_, tool)| {
                        tool.name != "wangp_generate"
                            && (tool.label().to_lowercase().contains(&query)
                                || tool.name.to_lowercase().contains(&query)
                                || node_catalog::category(&tool.name).is_some_and(|category| {
                                    category.to_lowercase().contains(&query)
                                }))
                    })
                    .peekable();
                let empty = tools.peek().is_none();
                div()
                    .when(empty, |list| {
                        list.child(div().px_3().py_2().child("No matching nodes"))
                    })
                    .children(tools.map(|(index, tool)| {
                        let tool = tool.clone();
                        div()
                            .id(("wangp-tool", index))
                            .px_3()
                            .py_2()
                            .rounded(px(4.0))
                            .cursor_pointer()
                            .hover(|style| style.bg(rgb(0x323238)))
                            .child(tool.label().to_owned())
                            .children(node_catalog::category(&tool.name).map(|category| {
                                div()
                                    .text_color(rgb(MUTED))
                                    .text_size(px(10.0))
                                    .child(category)
                            }))
                            .on_click(cx.listener(move |view, _, window, cx| {
                                view.add(tool.clone(), window, cx)
                            }))
                    }))
            }
            Library::Models => self.model_library(&query, cx),
            Library::Guide => self.reference_library(&query, cx),
        };
        div()
            .w(px(SIDEBAR))
            .flex_none()
            .flex()
            .flex_col()
            .bg(rgb(PANEL))
            .border_r_1()
            .border_color(rgb(BORDER))
            .child(
                div().px_2().py_2().flex().gap_1().children(
                    [
                        ("library-nodes", "Nodes", Library::Nodes),
                        ("library-models", "Models", Library::Models),
                        ("library-guide", "Guide", Library::Guide),
                    ]
                    .into_iter()
                    .map(|(id, label, library)| {
                        chrome_button(id, label, self.library == library)
                            .flex_1()
                            .on_click(
                                cx.listener(move |view, _, _, cx| view.switch_library(library, cx)),
                            )
                    }),
                ),
            )
            .child(self.search_box(
                TextField::Search,
                match self.library {
                    Library::Nodes => "Search nodes",
                    Library::Models => "Search WanGP models",
                    Library::Guide => "Search model guide",
                },
                window,
                cx,
            ))
            .child(
                div()
                    .id("wangp-palette")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .child(entries),
            )
    }

    pub(super) fn search_box(
        &self,
        field: TextField,
        placeholder: &str,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        self.editable_text(
            div()
                .id("search-input")
                .mx_2()
                .mb_2()
                .p_2()
                .rounded(px(6.0))
                .border_1()
                .border_color(rgb(if self.text_is_focused(field, window) {
                    SELECTED
                } else {
                    BORDER
                }))
                .bg(rgb(0x29292d)),
            field,
            placeholder,
            window,
            cx,
        )
    }

    fn left_rail(&self, cx: &mut Context<Self>) -> Div {
        div()
            .w(px(RAIL))
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .py_3()
            .bg(rgb(BAR))
            .border_r_1()
            .border_color(rgb(BORDER))
            .child(
                rail_button(
                    "rail-library",
                    symbols::NODES,
                    self.library_open && self.library == Library::Nodes,
                )
                .on_click(cx.listener(|view, _, _, cx| {
                    view.library_open = !view.library_open || view.library != Library::Nodes;
                    view.switch_library(Library::Nodes, cx);
                    cx.notify();
                })),
            )
            .child(
                rail_button(
                    "rail-models",
                    symbols::MODELS,
                    self.library_open && self.library == Library::Models,
                )
                .on_click(cx.listener(|view, _, _, cx| {
                    view.library_open = !view.library_open || view.library != Library::Models;
                    view.switch_library(Library::Models, cx);
                    cx.notify();
                })),
            )
            .child(
                rail_button(
                    "rail-guide",
                    symbols::GUIDE,
                    self.library_open && self.library == Library::Guide,
                )
                .on_click(cx.listener(|view, _, _, cx| {
                    view.library_open = !view.library_open || view.library != Library::Guide;
                    view.switch_library(Library::Guide, cx);
                    cx.notify();
                })),
            )
            .child(
                rail_button("rail-terminal", symbols::TERMINAL, self.terminal_open).on_click(
                    cx.listener(|view, _, _, cx| {
                        view.terminal_open = !view.terminal_open;
                        cx.notify();
                    }),
                ),
            )
            .child(div().flex_1())
            .child(
                rail_button("rail-settings", symbols::SETTINGS, false).on_click(
                    cx.listener(|view, _, _, cx| view.show_settings(SettingsSection::General, cx)),
                ),
            )
    }

    fn right_rail(&self, cx: &mut Context<Self>) -> Div {
        div()
            .w(px(RAIL))
            .flex_none()
            .flex()
            .flex_col()
            .items_center()
            .gap_2()
            .py_3()
            .bg(rgb(BAR))
            .border_l_1()
            .border_color(rgb(BORDER))
            .child(
                rail_button("rail-select", symbols::SELECT, !self.pan_mode).on_click(cx.listener(
                    |view, _, _, cx| {
                        view.pan_mode = false;
                        cx.notify();
                    },
                )),
            )
            .child(
                rail_button("rail-pan", symbols::PAN, self.pan_mode).on_click(cx.listener(
                    |view, _, _, cx| {
                        view.pan_mode = true;
                        cx.notify();
                    },
                )),
            )
            .child(
                rail_button(
                    "rail-inspector",
                    symbols::INSPECTOR,
                    self.right_panel == Some(RightPanel::Inspector),
                )
                .on_click(cx.listener(|view, _, _, cx| {
                    view.right_panel = if view.right_panel == Some(RightPanel::Inspector) {
                        None
                    } else {
                        Some(RightPanel::Inspector)
                    };
                    cx.notify();
                })),
            )
            .child(
                rail_button("rail-frame", symbols::FRAME, false).on_click(cx.listener(
                    |view, _, window, cx| {
                        view.fit(window);
                        cx.notify();
                    },
                )),
            )
            .child(div().flex_1())
            .child(
                rail_button(
                    "rail-assistant",
                    symbols::AGENT,
                    self.right_panel == Some(RightPanel::Assistant),
                )
                .on_click(cx.listener(|view, _, _, cx| {
                    view.right_panel = if view.right_panel == Some(RightPanel::Assistant) {
                        None
                    } else {
                        Some(RightPanel::Assistant)
                    };
                    cx.notify();
                })),
            )
    }

    fn side_panel(
        &self,
        panel: RightPanel,
        title: &str,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        div()
            .w(px(RIGHT_PANEL))
            .flex_none()
            .flex()
            .flex_col()
            .min_h_0()
            .bg(rgb(PANEL))
            .border_l_1()
            .border_color(rgb(BORDER))
            .child(
                div()
                    .h(px(43.0))
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap_2()
                    .px_3()
                    .bg(rgb(0x202022))
                    .border_b_1()
                    .border_color(rgb(BORDER))
                    .child(
                        div()
                            .size(px(23.0))
                            .rounded_full()
                            .bg(rgb(0x405aa1))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(icon(if panel == RightPanel::Assistant {
                                symbols::AGENT
                            } else {
                                symbols::INSPECTOR
                            })),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .child(div().font_weight(FontWeight::SEMIBOLD).child(
                                if panel == RightPanel::Assistant {
                                    "Agent Assistant"
                                } else {
                                    "Node Inspector"
                                },
                            ))
                            .when(panel == RightPanel::Assistant, |info| {
                                info.child(div().text_size(px(9.0)).text_color(rgb(MUTED)).child(
                                    if self.connected {
                                        "●  WanGP MCP connected"
                                    } else {
                                        "●  WanGP offline"
                                    },
                                ))
                            }),
                    )
                    .when(panel == RightPanel::Assistant, |header| {
                        header.child(
                            chrome_button("new-agent-chat", icon(symbols::ADD), false).on_click(
                                cx.listener(|view, _, _, cx| {
                                    if !view.assistant_working {
                                        view.assistant_history[view.assistant_provider as usize]
                                            .clear();
                                        view.assistant_plans[view.assistant_provider as usize] =
                                            None;
                                        view.assistant_text.clear();
                                        cx.notify();
                                    }
                                }),
                            ),
                        )
                    })
                    .when(
                        panel == RightPanel::Assistant
                            && self.assistant_provider == AgentProvider::Deepy,
                        |header| {
                            header.child(
                                chrome_button("deepy-settings", icon(symbols::SETTINGS), false)
                                    .on_click(cx.listener(|view, _, _, cx| {
                                        view.show_settings(SettingsSection::Deepy, cx)
                                    })),
                            )
                        },
                    )
                    .child(
                        chrome_button(
                            "switch-right-panel",
                            icon(if panel == RightPanel::Assistant {
                                symbols::INSPECTOR
                            } else {
                                symbols::AGENT
                            }),
                            false,
                        )
                        .on_click(cx.listener(move |view, _, _, cx| {
                            view.right_panel = Some(if panel == RightPanel::Assistant {
                                RightPanel::Inspector
                            } else {
                                RightPanel::Assistant
                            });
                            cx.notify();
                        })),
                    )
                    .child(
                        chrome_button("close-side-panel", icon(symbols::CLOSE), false).on_click(
                            cx.listener(|view, _, _, cx| {
                                view.right_panel = None;
                                cx.notify();
                            }),
                        ),
                    ),
            )
            .child(match panel {
                RightPanel::Assistant => self.assistant(title, window, cx),
                RightPanel::Inspector => self.inspector(window, cx),
            })
    }

    fn terminal(&self, cx: &mut Context<Self>) -> Div {
        let console = self
            .selected
            .and_then(|index| self.results[index].as_ref())
            .map(|result| match result {
                Ok(value) => value.to_string(),
                Err(error) => error.clone(),
            });
        let lines = match self.terminal_tab {
            TerminalTab::Terminal => vec![self.message.clone()],
            TerminalTab::Console => {
                vec![console.unwrap_or_else(|| "Select and run a node to see its output.".into())]
            }
            TerminalTab::Logs => {
                let logs: Vec<_> = self
                    .results
                    .iter()
                    .enumerate()
                    .filter_map(|(index, result)| {
                        result.as_ref().map(|result| match result {
                            Ok(_) => format!("{}  ·  Complete", self.nodes[index].tool.label()),
                            Err(error) => format!("{}  ·  {error}", self.nodes[index].tool.label()),
                        })
                    })
                    .collect();
                if logs.is_empty() {
                    vec!["No workflow run recorded.".into()]
                } else {
                    logs
                }
            }
        };
        div()
            .h(px(TERMINAL))
            .flex_none()
            .flex()
            .flex_col()
            .border_t_1()
            .border_color(rgb(BORDER))
            .bg(rgb(0x141416))
            .child(
                div()
                    .h(px(28.0))
                    .flex_none()
                    .flex()
                    .items_center()
                    .px_2()
                    .gap_1()
                    .bg(rgb(BAR))
                    .children(
                        [
                            ("terminal", "Terminal", TerminalTab::Terminal),
                            ("logs", "Logs", TerminalTab::Logs),
                            ("console", "Console", TerminalTab::Console),
                        ]
                        .into_iter()
                        .map(|(id, label, tab)| {
                            chrome_button(id, label, self.terminal_tab == tab)
                                .h(px(25.0))
                                .text_size(px(10.0))
                                .on_click(cx.listener(move |view, _, _, cx| {
                                    view.terminal_tab = tab;
                                    cx.notify();
                                }))
                        }),
                    )
                    .child(div().flex_1())
                    .child(
                        chrome_button("terminal-fold", icon(symbols::DOWN), false)
                            .h(px(25.0))
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.terminal_open = false;
                                cx.notify();
                            })),
                    ),
            )
            .child(
                div()
                    .id("terminal-lines")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .px_3()
                    .py_1()
                    .text_size(px(10.0))
                    .text_color(rgb(0xaeb9b3))
                    .children(lines.into_iter().map(|line| div().child(line))),
            )
    }

    fn status_bar(&self, cx: &mut Context<Self>) -> Div {
        div()
            .h(px(STATUS_HEIGHT))
            .flex_none()
            .px_3()
            .flex()
            .items_center()
            .gap_3()
            .bg(rgb(0x111113))
            .text_size(px(10.0))
            .text_color(rgb(MUTED))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_1()
                    .child(
                        div()
                            .size(px(6.0))
                            .rounded_full()
                            .bg(rgb(if self.connected { 0x55d386 } else { 0x82828b })),
                    )
                    .child(if self.connected {
                        "Connected"
                    } else {
                        "WanGP offline"
                    }),
            )
            .when(self.connected, |row| {
                row.child(format!("{} models", self.models.len()))
            })
            .when(!self.terminal_open, |row| {
                row.child(div().overflow_hidden().child(self.message.clone()))
                    .child(
                        chrome_button("terminal-expand", "Terminal", false)
                            .h(px(20.0))
                            .text_size(px(10.0))
                            .on_click(cx.listener(|view, _, _, cx| {
                                view.terminal_open = true;
                                cx.notify();
                            })),
                    )
            })
            .child(div().flex_1())
            .child(crate::APP_NAME)
    }

    fn wangp_settings(
        &self,
        content: Div,
        config: &WanGpConnection,
        auto_connect: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let active = self.active_connection.as_ref().filter(|_| self.connected);
        let status = if self.connecting {
            "Connecting to WanGP MCP…"
        } else if self.connected {
            "WanGP MCP connected"
        } else {
            "WanGP MCP offline"
        };
        let script = config.script.as_deref().map_or_else(
            || "Optional for HTTP MCP. Needed for local WanGP helpers.".into(),
            |path| path.display().to_string(),
        );
        let python = config.python.as_deref().map_or_else(
            || "Automatic · use WanGP’s environment when available".into(),
            |path| path.display().to_string(),
        );
        let entered_port = crate::studio_preferences::parse_mcp_port(&self.mcp_port_text);
        content
            .child(div().font_weight(FontWeight::SEMIBOLD).child(status))
            .when(self.connected, |panel| {
                panel.child(div().text_color(rgb(MUTED)).child(
                    self.active_mcp_port.map_or_else(|| "Active transport  Automatic (stdio)".into(),
                        |port| format!("Active endpoint  http://127.0.0.1:{port}/mcp")),
                ))
            })
            .child(div().flex().flex_col().gap_1()
                .child("MCP endpoint or port")
                .child(self.editable_text(div().id("wangp-mcp-port").w(px(310.0)).px_2().py_1()
                    .rounded(px(5.0)).border_1().border_color(rgb(if self.text_is_focused(TextField::McpPort, window) { SELECTED } else { BORDER })).bg(rgb(CANVAS)),
                    TextField::McpPort, "Automatic", window, cx))
                .child(div().text_color(rgb(MUTED)).child("Enter a running local port such as 8000. Leave blank to launch a selected WanGP installation over stdio.")))
            .when_some(active, |panel, (script, python)| {
                panel.child(
                    div()
                        .text_color(rgb(MUTED))
                        .child(format!("Active installation  {}", script.display()))
                        .child(div().child(format!("Active Python  {}", python.display()))),
                )
            })
            .child(
                connection_path("WanGP script", script)
                    .child(
                        control("wangp-browse-script", "Browse…")
                            .on_click(cx.listener(|view, _, _, cx| view.pick_path(false, cx))),
                    )
                    .when(config.script.is_some(), |row| {
                        row.child(control("wangp-clear-script", "Clear").on_click(cx.listener(
                            |view, _, _, cx| {
                                if let Some((_, draft)) = &mut view.settings {
                                    draft.wangp.script = None;
                                }
                                cx.notify();
                            },
                        )))
                    }),
            )
            .child(
                connection_path("Python executable", python)
                    .child(
                        control("wangp-browse-python", "Browse…")
                            .on_click(cx.listener(|view, _, _, cx| view.pick_path(true, cx))),
                    )
                    .when(config.python.is_some(), |row| {
                        row.child(control("wangp-auto-python", "Use automatic").on_click(
                            cx.listener(|view, _, _, cx| {
                                if let Some((_, draft)) = &mut view.settings {
                                    draft.wangp.python = None;
                                }
                                cx.notify();
                            }),
                        ))
                    }),
            )
            .child(preference_row(
                "wangp-connect-on-startup",
                "Connect on startup",
                auto_connect,
                cx,
                |prefs| prefs.wangp_auto_connect = !prefs.wangp_auto_connect,
            ))
            .child(
                div().flex().items_center().gap_3().child(
                    control(
                        "wangp-save-and-connect",
                        if config == &self.preferences.wangp && entered_port == Ok(config.mcp_port) && self.connected {
                            "Reconnect"
                        } else {
                            "Save and connect"
                        },
                    )
                    .when(self.busy || (config.script.is_none() && !matches!(entered_port, Ok(Some(_)))), |button| {
                        button.opacity(0.5)
                    })
                    .on_click(cx.listener(|view, _, _, cx| {
                        view.apply_preferences(true, cx);
                    })),
                ),
            )
            .when_some(self.connection_status.as_ref(), |panel, result| {
                let (message, color) = match result {
                    Ok(message) => (message, 0xa5dcae),
                    Err(message) => (message, 0xf4a0a0),
                };
                panel.child(div().text_color(rgb(color)).child(message.clone()))
            })
    }

    fn settings_panel(
        &self,
        section: SettingsSection,
        draft: &StudioPreferences,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let mut content = div().flex().flex_col().gap_3();
        match section {
            SettingsSection::General => {
                content = content
                    .child(preference_row(
                        "pref-assistant",
                        "Show Assistant on startup",
                        draft.assistant,
                        cx,
                        |prefs| prefs.assistant = !prefs.assistant,
                    ))
                    .child(preference_row(
                        "pref-terminal",
                        "Show Terminal on startup",
                        draft.terminal,
                        cx,
                        |prefs| prefs.terminal = !prefs.terminal,
                    ));
            }
            SettingsSection::Appearance => {
                content =
                    content
                        .child(
                            div()
                                .font_weight(FontWeight::SEMIBOLD)
                                .child("Dark workspace"),
                        )
                        .child(div().text_color(rgb(MUTED)).child(
                            "The canvas, panels, and tool rails use the studio’s dark theme.",
                        ))
                        .child(preference_row(
                            "pref-grid-look",
                            "Show dotted canvas grid",
                            draft.grid,
                            cx,
                            |prefs| prefs.grid = !prefs.grid,
                        ));
            }
            SettingsSection::WanGp => {
                content = self.wangp_settings(
                    content,
                    &draft.wangp,
                    draft.wangp_auto_connect,
                    window,
                    cx,
                );
            }
            SettingsSection::Deepy => {
                content = content.child(self.deepy_settings_panel(window, cx))
            }
            SettingsSection::Models => {
                content = content
                    .child(
                        div()
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(if self.connected {
                                "WanGP MCP connected"
                            } else {
                                "WanGP MCP offline"
                            }),
                    )
                    .child(
                        div()
                            .text_color(rgb(MUTED))
                            .child(format!("{} models loaded", self.models.len())),
                    )
                    .child(
                        control("open-wangp-settings", "Open WanGP settings").on_click(
                            cx.listener(|view, _, _, cx| {
                                if let Some((section, _)) = &mut view.settings {
                                    *section = SettingsSection::WanGp;
                                    view.settings_query.clear();
                                    cx.notify();
                                }
                            }),
                        ),
                    );
            }
            SettingsSection::Canvas => {
                content = content
                    .child(preference_row(
                        "pref-grid",
                        "Dotted grid",
                        draft.grid,
                        cx,
                        |prefs| prefs.grid = !prefs.grid,
                    ))
                    .child(preference_row(
                        "pref-minimap",
                        "Minimap",
                        draft.minimap,
                        cx,
                        |prefs| prefs.minimap = !prefs.minimap,
                    ));
            }
            SettingsSection::Shortcuts => {
                for (gesture, action) in [
                    ("Middle-drag", "Pan the canvas"),
                    ("Mouse wheel", "Zoom toward the pointer"),
                    ("Drag a node", "Move the node"),
                    ("Double-click a node", "Open the inspector"),
                    ("Drag an output socket", "Connect to a compatible input"),
                    (
                        "Drag or right-click a wired input",
                        "Move or disconnect its wire",
                    ),
                    ("X / Delete", "Delete the selected node"),
                    ("G, then click / Esc", "Move the selected node or cancel"),
                    ("Shift+D", "Duplicate the selected node"),
                    ("Shift+A", "Open the node library"),
                    ("Home", "Frame all nodes"),
                    ("Ctrl+right-drag", "Connect to a free compatible socket"),
                    ("Ctrl+Shift+click", "Send a node output to Preview"),
                ] {
                    content = content.child(
                        div()
                            .flex()
                            .gap_3()
                            .justify_between()
                            .border_b_1()
                            .border_color(rgb(BORDER))
                            .pb_2()
                            .child(div().text_color(rgb(MUTED)).child(gesture))
                            .child(action),
                    );
                }
            }
            SettingsSection::Extensions => {
                content=content.child(div().font_weight(FontWeight::SEMIBOLD).child("WanGP tools"))
                    .child(div().text_color(rgb(MUTED)).child("Additional nodes appear in the library when WanGP advertises them over MCP."))
                    .child(div().child(format!("{} node and tool entries",self.tools.len())));
            }
            SettingsSection::About => {
                content = content
                    .child(
                        div()
                            .text_size(px(18.0))
                            .font_weight(FontWeight::SEMIBOLD)
                            .child(crate::APP_NAME),
                    )
                    .child(format!("Version {}", env!("CARGO_PKG_VERSION")))
                    .child(div().text_color(rgb(MUTED)).child(
                        "A native node workflow editor for WanGP. Built with Rust and GPUI.",
                    ))
                    .child(self.update_settings(draft.automatic_updates, cx));
            }
        }
        let query = self.settings_query.to_lowercase();
        let sections = [
            SettingsSection::General,
            SettingsSection::Appearance,
            SettingsSection::WanGp,
            SettingsSection::Deepy,
            SettingsSection::Models,
            SettingsSection::Canvas,
            SettingsSection::Shortcuts,
            SettingsSection::Extensions,
            SettingsSection::About,
        ];
        div()
            .size_full()
            .flex()
            .bg(rgb(0x1c1d20))
            .text_color(rgb(0xe8e8ed))
            .text_size(px(12.0))
            .child(
                div()
                    .w(px(236.0))
                    .flex_none()
                    .flex()
                    .flex_col()
                    .pt_4()
                    .bg(rgb(0x212226))
                    .border_r_1()
                    .border_color(rgb(0x33343a))
                    .child(self.search_box(
                        TextField::SettingsSearch,
                        "Search settings",
                        window,
                        cx,
                    ))
                    .children(
                        sections
                            .into_iter()
                            .enumerate()
                            .filter(|(_, item)| item.label().to_lowercase().contains(&query))
                            .map(|(index, item)| {
                                div()
                                    .id(("settings-section", index))
                                    .mx_2()
                                    .my_1()
                                    .px_3()
                                    .h(px(36.0))
                                    .flex()
                                    .gap_2()
                                    .items_center()
                                    .rounded(px(5.0))
                                    .cursor_pointer()
                                    .bg(rgb(if item == section { 0x34353c } else { 0x212226 }))
                                    .text_color(rgb(if item == section { 0xf1f1f4 } else { MUTED }))
                                    .hover(|style| style.bg(rgb(0x363741)))
                                    .child(icon(item.glyph()))
                                    .child(item.label())
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        if let Some((section, _)) = &mut view.settings {
                                            *section = item;
                                        }
                                        if item == SettingsSection::Deepy
                                            && view.deepy_configuration.is_none()
                                        {
                                            view.request_deepy_configuration(false, cx);
                                        }
                                        cx.notify();
                                    }))
                            }),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .child(
                        div()
                            .h(px(74.0))
                            .flex_none()
                            .px_6()
                            .flex()
                            .items_center()
                            .gap_2()
                            .border_b_1()
                            .border_color(rgb(0x303137))
                            .child(div().text_size(px(21.0)).child(icon(section.glyph())))
                            .child(
                                div()
                                    .text_size(px(23.0))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(section.label()),
                            ),
                    )
                    .child(
                        div()
                            .id("settings-content")
                            .flex_1()
                            .min_h_0()
                            .overflow_y_scroll()
                            .m_6()
                            .p_5()
                            .rounded(px(10.0))
                            .border_1()
                            .border_color(rgb(0x2d2e33))
                            .bg(rgb(0x202124))
                            .child(content)
                            .when_some(self.settings_error.as_ref(), |panel, error| {
                                panel.child(
                                    div().mt_3().text_color(rgb(0xf4a0a0)).child(error.clone()),
                                )
                            }),
                    )
                    .child(
                        div()
                            .h(px(51.0))
                            .flex_none()
                            .px_6()
                            .flex()
                            .items_center()
                            .justify_between()
                            .bg(rgb(0x212226))
                            .border_t_1()
                            .border_color(rgb(0x33343a))
                            .child(
                                control(
                                    "settings-reset",
                                    if section == SettingsSection::Deepy {
                                        "Discard edits"
                                    } else {
                                        "Reset to defaults"
                                    },
                                )
                                .on_click(cx.listener(
                                    |view, _, _, cx| {
                                        if let Some((section, draft)) = &mut view.settings {
                                            let defaults = StudioPreferences::default();
                                            if *section == SettingsSection::Deepy {
                                                view.deepy_config_draft.clear();
                                                view.deepy_config_dropdown = None;
                                                view.settings_error = None;
                                            } else if *section == SettingsSection::WanGp {
                                                draft.wangp = defaults.wangp;
                                                view.mcp_port_text.clear();
                                                draft.wangp_auto_connect =
                                                    defaults.wangp_auto_connect;
                                            } else {
                                                draft.assistant = defaults.assistant;
                                                draft.terminal = defaults.terminal;
                                                draft.grid = defaults.grid;
                                                draft.minimap = defaults.minimap;
                                            }
                                        }
                                        cx.notify();
                                    },
                                )),
                            )
                            .child(
                                div()
                                    .flex()
                                    .items_center()
                                    .gap_3()
                                    .child(
                                        control("settings-cancel", "Cancel").w(px(107.0)).on_click(
                                            cx.listener(|view, _, _, cx| {
                                                view.settings = None;
                                                cx.notify();
                                            }),
                                        ),
                                    )
                                    .child(
                                        control("settings-apply", "Apply")
                                            .w(px(107.0))
                                            .bg(rgb(0x7858ec))
                                            .text_color(rgb(0xffffff))
                                            .on_click(cx.listener(|view, _, _, cx| {
                                                view.apply_preferences(false, cx);
                                            })),
                                    ),
                            ),
                    ),
            )
    }
}

fn connection_path(label: &'static str, path: String) -> Div {
    div()
        .flex()
        .items_center()
        .gap_2()
        .border_b_1()
        .border_color(rgb(0x303137))
        .pb_2()
        .child(
            div()
                .flex_1()
                .min_w_0()
                .child(div().font_weight(FontWeight::SEMIBOLD).child(label))
                .child(div().text_color(rgb(MUTED)).child(path)),
        )
}

pub(super) fn preference_row(
    id: &'static str,
    label: &'static str,
    selected: bool,
    cx: &mut Context<WanGpView>,
    toggle: fn(&mut StudioPreferences),
) -> Div {
    div()
        .flex()
        .items_center()
        .justify_between()
        .gap_2()
        .border_b_1()
        .border_color(rgb(0x303137))
        .pb_2()
        .child(label)
        .child(
            control(id, if selected { "On" } else { "Off" })
                .w(px(53.0))
                .when(selected, |button| button.bg(rgb(0x5945a9)))
                .on_click(cx.listener(move |view, _, _, cx| {
                    if let Some((_, preferences)) = &mut view.settings {
                        toggle(preferences);
                    }
                    cx.notify();
                })),
        )
}

impl Render for WanGpView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if let Some((section, draft)) = &self.settings {
            return self
                .settings_panel(*section, draft, window, cx)
                .into_any_element();
        }
        let title = self.document_title();
        div()
            .relative()
            .size_full()
            .flex()
            .flex_col()
            .bg(rgb(BAR))
            .text_color(rgb(0xe8e8ef))
            .text_size(px(12.0))
            .child(self.toolbar(&title, cx))
            .child(
                div()
                    .flex_1()
                    .min_h_0()
                    .flex()
                    .child(self.left_rail(cx))
                    .when(self.library_open, |row| {
                        row.child(self.library_panel(window, cx))
                    })
                    .child(self.canvas(window, cx))
                    .children(
                        self.right_panel
                            .map(|panel| self.side_panel(panel, &title, window, cx)),
                    )
                    .child(self.right_rail(cx)),
            )
            .when(self.terminal_open, |root| root.child(self.terminal(cx)))
            .child(self.status_bar(cx))
            .children(self.menu.map(|menu| self.menu_panel(menu, cx)))
            .into_any_element()
    }
}
