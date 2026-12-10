use super::*;
use serde::Deserialize;
use std::collections::HashMap;

const TABS: [&str; 8] = [
    "Engine",
    "Filesystem",
    "Guidance",
    "Skills",
    "MCP Servers",
    "Python",
    "Internet Access",
    "Transcription",
];

#[derive(Deserialize)]
pub(super) struct DeepyConfiguration {
    fields: Vec<Field>,
    variants: HashMap<String, Vec<Field>>,
    skills: Vec<Entry>,
    servers: Vec<Entry>,
    url: String,
    can_save: bool,
}

#[derive(Deserialize)]
pub(super) struct DeepyQuantization {
    label: String,
    default: String,
    choices: Vec<(String, String)>,
}

#[derive(Deserialize)]
struct Field {
    tab: String,
    key: String,
    label: String,
    value: String,
    kind: String,
    help: String,
    choices: Vec<(String, String)>,
    #[serde(default)]
    dependent: HashMap<String, Vec<Field>>,
}

#[derive(Deserialize)]
struct Entry {
    name: String,
    detail: String,
}

impl WanGpView {
    pub(super) fn deepy_quantization_control(&self, cx: &mut Context<Self>) -> Option<Div> {
        let engine = if self.deepy_model.is_empty() {
            &self.deepy_default
        } else {
            &self.deepy_model
        };
        let menu = self.deepy_quantization_menu.get(engine)?;
        let selected = if self.deepy_quantization.is_empty() {
            &menu.default
        } else {
            &self.deepy_quantization
        };
        let label = menu
            .choices
            .iter()
            .find(|(_, value)| value == selected)
            .map_or("WanGP default", |(label, _)| {
                label
                    .split_once(" (")
                    .map_or(label.as_str(), |(short, _)| short)
            });
        let items = std::iter::once(("Use WanGP default".to_owned(), String::new()))
            .chain(menu.choices.iter().cloned());
        Some(
            div()
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .text_size(px(10.0))
                        .text_color(rgb(MUTED))
                        .child(menu.label.clone()),
                )
                .child(
                    control(
                        "deepy-quantization-picker",
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_center()
                            .child(format!("{label}  ▾")),
                    )
                    .on_click(cx.listener(|view, _, _, cx| {
                        if !view.assistant_working {
                            view.deepy_quantization_picker = !view.deepy_quantization_picker;
                            view.deepy_picker = false;
                            cx.notify();
                        }
                    })),
                )
                .when(self.deepy_quantization_picker, |picker| {
                    picker
                        .when(menu.label == "Qwen LLM Quantization", |picker| {
                            picker.child(div().text_size(px(10.0)).text_color(rgb(MUTED)).child(
                                "Lower precision saves VRAM and RAM at some cost to quality.",
                            ))
                        })
                        .child(
                            div()
                                .id("deepy-quantization-options")
                                .max_h(px(184.0))
                                .overflow_y_scroll()
                                .p_1()
                                .bg(rgb(0x222229))
                                .rounded(px(5.0))
                                .text_size(px(11.0))
                                .children(items.enumerate().map(|(ordinal, (label, value))| {
                                    div()
                                        .id(("deepy-quantization-option", ordinal))
                                        .p_2()
                                        .rounded(px(4.0))
                                        .cursor_pointer()
                                        .when(self.deepy_quantization == value, |row| {
                                            row.bg(rgb(0x435894))
                                        })
                                        .hover(|row| row.bg(rgb(0x35353f)))
                                        .child(label)
                                        .on_click(cx.listener(move |view, _, _, cx| {
                                            if !view.assistant_working {
                                                view.deepy_quantization = value.clone();
                                                view.deepy_quantization_picker = false;
                                                cx.notify();
                                            }
                                        }))
                                })),
                        )
                }),
        )
    }

    pub(super) fn request_deepy_configuration(&mut self, save: bool, cx: &mut Context<Self>) {
        if self.deepy_config_loading
            || (save
                && (self.deepy_config_draft.is_empty()
                    || self
                        .deepy_configuration
                        .as_ref()
                        .is_none_or(|form| !form.can_save)))
        {
            return;
        }
        let Some((script, python)) = self.active_connection.clone().or_else(|| {
            let script = self.preferences.wangp.script.clone()?;
            let python = self
                .preferences
                .wangp
                .python
                .clone()
                .unwrap_or_else(|| python_for(&script));
            Some((script, python))
        }) else {
            self.settings_error =
                Some("Choose your WanGP installation in Settings → WanGP.".into());
            cx.notify();
            return;
        };
        let draft = if save {
            serde_json::json!(self.deepy_config_draft)
        } else {
            Value::Null
        };
        let changed_engine = save && self.deepy_config_draft.contains_key("engine");
        self.deepy_config_loading = true;
        self.settings_error = None;
        self.deepy_config_status.clear();
        self.deepy_config_dropdown = None;
        let task = cx.background_spawn(async move {
            let response = Session::deepy_configuration(&script, &python, draft)?;
            serde_json::from_value::<DeepyConfiguration>(response)
                .map_err(|error| error.to_string())
        });
        cx.spawn(async move |view, cx| {
            let result = task.await;
            let _ = view.update(cx, |view, cx| {
                view.deepy_config_loading = false;
                match result {
                    Ok(form) => {
                        if save {
                            view.deepy_config_draft.clear();
                            view.deepy_quantization.clear();
                            view.deepy_quantization_picker = false;
                            if changed_engine {
                                view.deepy_model.clear();
                            }
                            if let Some(engine) =
                                form.fields.iter().find(|field| field.key == "engine")
                            {
                                view.deepy_default.clone_from(&engine.value);
                            }
                            view.deepy_config_status =
                                "Saved to WanGP. New Deepy turns use these settings.".into();
                            view.update_model_files(None, cx);
                        }
                        view.deepy_configuration = Some(form);
                    }
                    Err(error) => view.settings_error = Some(error),
                }
                cx.notify();
            });
        })
        .detach();
        cx.notify();
    }

    fn deepy_value<'a>(&'a self, field: &'a Field) -> &'a str {
        self.deepy_config_draft
            .get(&field.key)
            .map_or(&field.value, String::as_str)
    }

    fn deepy_config_fields(&self) -> Vec<&Field> {
        let Some(form) = &self.deepy_configuration else {
            return Vec::new();
        };
        let mut rows: Vec<_> = form
            .fields
            .iter()
            .filter(|field| field.tab == self.deepy_config_tab)
            .collect();
        if self.deepy_config_tab != "Engine" {
            return rows;
        }
        let Some(engine) = rows.first().map(|field| self.deepy_value(field)) else {
            return rows;
        };
        if matches!(engine, "codex" | "claude" | "opencode") {
            rows.retain(|field| matches!(field.key.as_str(), "engine" | "mode" | "enhancer_mode"));
            return rows;
        }
        if let Some(variant) = form.variants.get(engine) {
            if let Some(quant) = variant.first() {
                rows.insert(1, quant);
                let quality = self.deepy_value(quant);
                let choices = quant
                    .dependent
                    .get(quality)
                    .map_or(&variant[1..], Vec::as_slice);
                let at = rows
                    .iter()
                    .position(|field| field.key == "deepy_kv_cache_quantization")
                    .unwrap_or(rows.len());
                if let Some(method) = choices.first() {
                    rows.insert(at, method);
                    let options = self
                        .deepy_config_draft
                        .get("draft_method")
                        .and_then(|method_id| method.dependent.get(method_id));
                    if let Some(tokens) = options
                        .and_then(|options| options.first())
                        .or_else(|| choices.get(1))
                    {
                        rows.insert(at + 1, tokens);
                    }
                    rows.extend(choices.iter().skip(2));
                }
            } else {
                rows.retain(|field| {
                    matches!(
                        field.key.as_str(),
                        "engine"
                            | "mode"
                            | "enhancer_mode"
                            | "prompt_enhancer_temperature"
                            | "prompt_enhancer_top_p"
                            | "prompt_enhancer_randomize_seed"
                    )
                });
            }
        }
        let cache = rows
            .iter()
            .find(|field| field.key == "deepy_kv_cache_quantization")
            .map(|field| self.deepy_value(field));
        if matches!(cache, None | Some("" | "auto" | "int8")) {
            rows.retain(|field| field.key != "kv_exact");
        }
        rows
    }

    pub(super) fn deepy_setting_value(&self, index: usize) -> String {
        self.deepy_config_fields()
            .get(index)
            .map_or_else(String::new, |field| self.deepy_value(field).to_owned())
    }

    pub(super) fn set_deepy_setting_value(&mut self, index: usize, value: String) {
        if self.deepy_config_loading
            || self
                .deepy_configuration
                .as_ref()
                .is_none_or(|form| !form.can_save)
        {
            return;
        }
        let Some(field) = self.deepy_config_fields().get(index).copied() else {
            return;
        };
        let key = field.key.clone();
        if field.value == value {
            self.deepy_config_draft.remove(&key);
        } else {
            self.deepy_config_draft.insert(key.clone(), value);
        }
        if matches!(key.as_str(), "engine" | "prompt_enhancer_quantization") {
            if key == "engine" {
                self.deepy_config_draft
                    .remove("prompt_enhancer_quantization");
            }
            self.deepy_config_draft.remove("draft_method");
        }
        if matches!(
            key.as_str(),
            "engine" | "prompt_enhancer_quantization" | "draft_method"
        ) {
            self.deepy_config_draft.remove("draft_tokens");
        }
        self.settings_error = None;
        self.deepy_config_status.clear();
    }

    pub(super) fn deepy_settings_panel(&self, window: &Window, cx: &mut Context<Self>) -> Div {
        let status = if self.deepy_config_loading {
            "Reading WanGP configuration…"
        } else {
            &self.deepy_config_status
        };
        let panel = div().flex().flex_col().gap_3();
        let Some(form) = &self.deepy_configuration else {
            return panel.child(status.to_owned()).child(
                control("load-deepy-settings", "Load WanGP settings").on_click(
                    cx.listener(|view, _, _, cx| view.request_deepy_configuration(false, cx)),
                ),
            );
        };
        let editable = form.can_save && !self.deepy_config_loading;
        let url = form.url.clone();
        let mut panel = panel.child(div().flex().flex_wrap().gap_1().children(
            TABS.into_iter().enumerate().map(|(index, tab)| {
                control(("deepy-settings-tab", index), tab)
                    .when(tab == self.deepy_config_tab, |button| {
                        button.bg(rgb(0x435894))
                    })
                    .on_click(cx.listener(move |view, _, window, cx| {
                        window.blur();
                        view.editing_field = None;
                        view.deepy_config_tab = tab;
                        view.deepy_config_dropdown = None;
                        cx.notify();
                    }))
            }),
        ));
        if !status.is_empty() {
            panel = panel.child(div().text_color(rgb(MUTED)).child(status.to_owned()));
        }
        if !form.can_save {
            panel = panel.child("WanGP configuration is locked.");
        }
        for (index, field) in self.deepy_config_fields().into_iter().enumerate() {
            let value = self.deepy_value(field);
            let mut row = div()
                .p_3()
                .rounded(px(6.0))
                .bg(rgb(0x282a30))
                .flex()
                .flex_col()
                .gap_1()
                .child(
                    div()
                        .font_weight(FontWeight::SEMIBOLD)
                        .child(field.label.clone()),
                );
            if !field.help.is_empty() {
                row = row.child(div().text_color(rgb(MUTED)).child(field.help.clone()));
            }
            if field.kind == "toggle" {
                let next = (value != "true").to_string();
                row = row.child(
                    control(
                        ("deepy-config-toggle", index),
                        if value == "true" { "On" } else { "Off" },
                    )
                    .when(editable, |button| {
                        button.on_click(cx.listener(move |view, _, _, cx| {
                            view.set_deepy_setting_value(index, next.clone());
                            cx.notify();
                        }))
                    }),
                );
            } else if !field.choices.is_empty() {
                let label = field
                    .choices
                    .iter()
                    .find(|(_, choice)| choice == value)
                    .map_or(value, |(label, _)| label);
                let open = self.deepy_config_dropdown.as_deref() == Some(&field.key);
                let key = field.key.clone();
                row = row.child(
                    control(("deepy-config-dropdown", index), format!("{label}  ▾")).when(
                        editable,
                        |button| {
                            button.on_click(cx.listener(move |view, _, window, cx| {
                                window.blur();
                                view.editing_field = None;
                                view.deepy_config_dropdown = (view.deepy_config_dropdown.as_ref()
                                    != Some(&key))
                                .then(|| key.clone());
                                cx.notify();
                            }))
                        },
                    ),
                );
                if open {
                    row = row.child(
                        div().flex().flex_wrap().gap_1().children(
                            field
                                .choices
                                .iter()
                                .enumerate()
                                .map(|(ordinal, (label, choice))| {
                                    let chosen = choice.clone();
                                    control(("deepy-config-option", ordinal), label.clone())
                                        .when(value == choice, |option| option.bg(rgb(0x435894)))
                                        .on_click(cx.listener(move |view, _, _, cx| {
                                            view.set_deepy_setting_value(index, chosen.clone());
                                            view.deepy_config_dropdown = None;
                                            cx.notify();
                                        }))
                                }),
                        ),
                    );
                }
            } else if field.kind == "choice" {
                row = row.child(div().text_color(rgb(MUTED)).child("Automatic"));
            } else if editable {
                row = row.child(
                    self.editable_text(
                        div()
                            .id(("deepy-config-input", index))
                            .min_h(px(if field.kind == "multiline" {
                                74.0
                            } else {
                                28.0
                            }))
                            .p_2()
                            .rounded(px(4.0))
                            .bg(rgb(CANVAS)),
                        TextField::DeepySetting(index, field.kind != "multiline"),
                        "WanGP default",
                        window,
                        cx,
                    ),
                );
            } else {
                row = row.child(value.to_owned());
            }
            panel = panel.child(row);
        }
        let entries = match self.deepy_config_tab {
            "Skills" => Some((
                &form.skills,
                "Installed WanGP skills",
                "No WanGP skills installed.",
            )),
            "MCP Servers" => Some((
                &form.servers,
                "External MCP servers",
                "No external MCP servers configured.",
            )),
            _ => None,
        };
        if let Some((entries, title, empty)) = entries {
            panel = panel.child(
                div()
                    .p_3()
                    .rounded(px(6.0))
                    .bg(rgb(0x282a30))
                    .flex()
                    .flex_col()
                    .gap_2()
                    .child(title)
                    .when(entries.is_empty(), |list| list.child(empty))
                    .children(entries.iter().map(|entry| {
                        div()
                            .child(entry.name.clone())
                            .child(div().text_color(rgb(MUTED)).child(entry.detail.clone()))
                    })),
            );
        }
        if self.deepy_config_tab == "Internet Access" {
            panel = panel.child(
                div()
                    .text_color(rgb(MUTED))
                    .child("Manage Civitai and Hugging Face credentials in WanGP."),
            );
        }
        panel.child(
            div().flex().gap_2().child(
                control("open-native-deepy-settings", "Open WanGP Configuration")
                    .on_click(move |_, _, cx| cx.open_url(&url)),
            ),
        )
    }
}
