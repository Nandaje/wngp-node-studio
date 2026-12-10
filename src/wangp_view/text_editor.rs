use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum TextField {
    Node(usize, &'static str),
    CardSetting(usize, &'static str),
    InlinePrompt(usize),
    Search,
    SettingsSearch,
    McpPort,
    ModelSearch,
    Assistant,
    DeepySetting(usize, bool),
}

impl TextField {
    fn single_line(self) -> bool {
        matches!(
            self,
            Self::Search
                | Self::SettingsSearch
                | Self::McpPort
                | Self::ModelSearch
                | Self::CardSetting(..)
                | Self::DeepySetting(_, true)
        )
    }
}

impl WanGpView {
    fn text_focus(&self, field: TextField) -> &FocusHandle {
        match field {
            TextField::Search | TextField::SettingsSearch => &self.search_focus,
            TextField::ModelSearch => &self.model_search_focus,
            TextField::Assistant => &self.assistant_focus,
            _ => &self.prompt_focus,
        }
    }

    pub(super) fn text_is_focused(&self, field: TextField, window: &Window) -> bool {
        self.text_focus(field).is_focused(window)
            && (self.editing_field == Some(field)
                || matches!(
                    field,
                    TextField::Search | TextField::SettingsSearch | TextField::ModelSearch
                ))
    }

    fn field_value(&self, field: TextField) -> String {
        match field {
            TextField::Search => self.search.clone(),
            TextField::SettingsSearch => self.settings_query.clone(),
            TextField::McpPort => self.mcp_port_text.clone(),
            TextField::ModelSearch => self.model_search.clone(),
            TextField::Assistant => self.assistant_text.clone(),
            TextField::DeepySetting(index, _) => self.deepy_setting_value(index),
            TextField::Node(index, pointer) | TextField::CardSetting(index, pointer) => self.nodes
                [index]
                .arguments
                .pointer(pointer)
                .map_or_else(String::new, field_text),
            TextField::InlinePrompt(index) => self.card_text(index).unwrap_or_default().to_owned(),
        }
    }

    fn set_field_value(&mut self, field: TextField, text: String) {
        match field {
            TextField::Search => self.search = text,
            TextField::SettingsSearch => self.settings_query = text,
            TextField::McpPort => {
                self.mcp_port_text = text;
                self.settings_error = None;
            }
            TextField::ModelSearch => self.model_search = text,
            TextField::Assistant => self.assistant_text = text,
            TextField::DeepySetting(index, _) => self.set_deepy_setting_value(index, text),
            TextField::Node(index, pointer) | TextField::CardSetting(index, pointer) => {
                let (parent, key) = pointer.rsplit_once('/').expect("JSON field pointer");
                let node = &mut self.nodes[index];
                if parent == "/overrides"
                    && node.tool.name == "wngp.mmgp"
                    && !node.arguments["overrides"].is_object()
                {
                    node.arguments["overrides"] = Value::Object(Default::default());
                }
                if let Some(object) = node
                    .arguments
                    .pointer_mut(parent)
                    .and_then(Value::as_object_mut)
                {
                    object.insert(key.into(), Value::String(text));
                    let removed = self.prune_links(index);
                    if removed > 0 {
                        self.message = format!("Removed {removed} incompatible links.");
                    }
                    self.changed();
                }
            }
            TextField::InlinePrompt(index) => {
                self.nodes[index].arguments["text"] = Value::String(text);
                self.changed();
            }
        }
    }

    fn text_key(
        &mut self,
        field: TextField,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.busy
            && matches!(
                field,
                TextField::Node(..) | TextField::InlinePrompt(_) | TextField::CardSetting(..)
            )
        {
            return;
        }
        let mut text = self.field_value(field);
        let (anchor, cursor) = self.text_offsets(field, &text);
        let mut range = anchor.min(cursor)..anchor.max(cursor);
        let key = &event.keystroke;
        let shortcut = key.modifiers.control || key.modifiers.platform;
        self.editing_field = Some(field);
        if key.key == "escape"
            && matches!(
                field,
                TextField::Search | TextField::SettingsSearch | TextField::ModelSearch
            )
        {
            if field == TextField::ModelSearch {
                self.model_picker = None;
            }
            self.set_field_value(field, String::new());
            self.prompt_anchor = 0;
            self.prompt_cursor = 0;
            window.blur();
            cx.stop_propagation();
            cx.notify();
            return;
        }
        if key.key == "enter" && field == TextField::Assistant && !key.modifiers.shift {
            self.ask_assistant(cx);
            cx.stop_propagation();
            return;
        }
        let previous = || {
            text[..cursor]
                .char_indices()
                .next_back()
                .map_or(0, |(i, _)| i)
        };
        let next = || cursor + text[cursor..].chars().next().map_or(0, char::len_utf8);
        let move_to = match key.key.as_str() {
            "left" if !key.modifiers.shift && !range.is_empty() => Some(range.start),
            "right" if !key.modifiers.shift && !range.is_empty() => Some(range.end),
            "left" => Some(previous()),
            "right" => Some(next()),
            "home" if shortcut => Some(0),
            "end" if shortcut => Some(text.len()),
            "home" => Some(text[..cursor].rfind('\n').map_or(0, |i| i + 1)),
            "end" => Some(text[cursor..].find('\n').map_or(text.len(), |i| cursor + i)),
            _ => None,
        };
        if let Some(position) = move_to {
            self.prompt_cursor = position;
            self.prompt_anchor = if key.modifiers.shift {
                anchor
            } else {
                position
            };
        } else if shortcut && key.key == "a" {
            self.prompt_anchor = 0;
            self.prompt_cursor = text.len();
        } else {
            let replacement = match key.key.as_str() {
                "c" | "x" if shortcut => {
                    if !range.is_empty() {
                        cx.write_to_clipboard(ClipboardItem::new_string(
                            text[range.clone()].to_owned(),
                        ));
                    }
                    (key.key == "x").then(String::new)
                }
                "v" if shortcut => {
                    cx.read_from_clipboard()
                        .and_then(|item| item.text())
                        .map(|paste| {
                            if field.single_line() {
                                paste.lines().next().unwrap_or_default().to_owned()
                            } else {
                                paste
                            }
                        })
                }
                "backspace" => {
                    if range.is_empty() {
                        range.start = previous();
                    }
                    Some(String::new())
                }
                "delete" => {
                    if range.is_empty() {
                        range.end = next();
                    }
                    Some(String::new())
                }
                "enter" if !field.single_line() => Some("\n".to_owned()),
                _ => key
                    .key_char
                    .clone()
                    .filter(|_| !shortcut && (!field.single_line() || key.key != "enter")),
            };
            if let Some(replacement) = replacement {
                self.prompt_cursor = range.start + replacement.len();
                self.prompt_anchor = self.prompt_cursor;
                if !range.is_empty() || !replacement.is_empty() {
                    text.replace_range(range, &replacement);
                    if matches!(field, TextField::InlinePrompt(_))
                        && self.prompt_cursor == text.len()
                    {
                        self.inline_prompt_scroll.scroll_to_bottom();
                    }
                    self.set_field_value(field, text);
                }
            }
        }
        cx.stop_propagation();
        cx.notify();
    }

    fn text_offsets(&self, field: TextField, value: &str) -> (usize, usize) {
        if self.editing_field != Some(field) {
            return (value.len(), value.len());
        }
        let clamp = |offset: usize| value.floor_char_boundary(offset.min(value.len()));
        (clamp(self.prompt_anchor), clamp(self.prompt_cursor))
    }

    pub(super) fn drag_text(&mut self, event: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(Drag::Prompt(layout, caret)) = &self.drag else {
            return;
        };
        if event.pressed_button != Some(MouseButton::Left) {
            self.drag = None;
            return;
        }
        if let Some(field) = self.editing_field {
            self.prompt_cursor =
                prompt_offset(&self.field_value(field), layout, *caret, event.position);
            cx.notify();
        }
    }

    pub(super) fn editable_text(
        &self,
        container: gpui::Stateful<Div>,
        field: TextField,
        placeholder: &str,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<Div> {
        let value = self.field_value(field);
        let focused = self.text_is_focused(field, window);
        let (anchor, cursor) = self.text_offsets(field, &value);
        let selected = focused && cursor != anchor;
        let caret = (focused && !selected).then_some(cursor);
        let mut display = if value.is_empty() {
            placeholder.to_owned()
        } else {
            value.clone()
        };
        if let Some(caret) = caret {
            display.insert_str(caret, CARET);
        }
        let mut text = gpui::StyledText::new(display);
        if selected {
            text = text.with_highlights([(
                cursor.min(anchor)..cursor.max(anchor),
                gpui::HighlightStyle {
                    background_color: Some(rgb(0x4566ae).into()),
                    color: Some(rgb(0xffffff).into()),
                    ..Default::default()
                },
            )]);
        } else if let Some(caret) = caret {
            text = text.with_highlights([(
                caret..caret + CARET.len(),
                gpui::HighlightStyle {
                    color: Some(rgb(0xc2d4ff).into()),
                    ..Default::default()
                },
            )]);
        }
        let layout = text.layout().clone();
        container
            .cursor_text()
            .text_color(rgb(if value.is_empty() { MUTED } else { 0xe8e8ef }))
            .when(
                matches!(
                    field,
                    TextField::Search | TextField::SettingsSearch | TextField::ModelSearch
                ) || field == TextField::Assistant
                    || self.editing_field == Some(field),
                |area| area.track_focus(self.text_focus(field)),
            )
            .child(text)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |view, event: &MouseDownEvent, window, cx| {
                    if let TextField::InlinePrompt(index) | TextField::CardSetting(index, _) = field
                    {
                        if view.busy || view.pan_mode {
                            return;
                        }
                        view.selected = Some(index);
                    }
                    let position =
                        prompt_offset(&view.field_value(field), &layout, caret, event.position);
                    if !event.modifiers.shift || !focused || view.editing_field != Some(field) {
                        view.prompt_anchor = position;
                    }
                    view.prompt_cursor = position;
                    view.editing_field = Some(field);
                    view.text_focus(field).focus(window);
                    view.drag = Some(Drag::Prompt(layout.clone(), caret));
                    cx.stop_propagation();
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(|view, event, _, cx| {
                if matches!(view.drag, Some(Drag::Prompt(..))) {
                    view.drag_text(event, cx);
                    cx.stop_propagation();
                }
            }))
            .on_mouse_up(
                MouseButton::Left,
                cx.listener(|view, _, _, _| {
                    if matches!(view.drag, Some(Drag::Prompt(..))) {
                        view.drag = None;
                    }
                }),
            )
            .on_mouse_up_out(
                MouseButton::Left,
                cx.listener(|view, _, _, _| {
                    if matches!(view.drag, Some(Drag::Prompt(..))) {
                        view.drag = None;
                    }
                }),
            )
            .on_key_down(cx.listener(move |view, event, window, cx| {
                view.text_key(field, event, window, cx);
            }))
    }
}

fn prompt_offset(
    value: &str,
    layout: &gpui::TextLayout,
    caret: Option<usize>,
    position: Point<Pixels>,
) -> usize {
    let mut offset = layout
        .index_for_position(position)
        .unwrap_or_else(|nearest| nearest);
    if let Some(caret) = caret {
        offset -= offset.saturating_sub(caret).min(CARET.len());
    }
    value.floor_char_boundary(offset.min(value.len()))
}
