use super::*;
use serde::Deserialize;
use std::collections::HashMap;

const ROW: f32 = 36.0;
const MENU: f32 = 146.0;
type Choice = (String, String);

#[derive(Default, Deserialize)]
pub(super) struct MemoryMenu {
    fields: HashMap<String, Vec<Choice>>,
    models: HashMap<String, ModelMemoryMenu>,
}

impl MemoryMenu {
    fn choices(&self, field: &str) -> &[Choice] {
        self.fields.get(field).map_or(&[], Vec::as_slice)
    }

    fn attention<'a>(&'a self, model: &'a ModelMemoryMenu) -> &'a [Choice] {
        if model.attention.is_empty() {
            self.choices("attention_mode")
        } else {
            &model.attention
        }
    }
}

#[derive(Deserialize)]
struct ModelMemoryMenu {
    attention: Vec<Choice>,
    default_attention: String,
    sparsity: Vec<String>,
    quantization: [bool; 2],
    groups: Vec<ConfigGroup>,
}

#[derive(Deserialize)]
struct ConfigGroup {
    slot: usize,
    label: String,
    choices: Vec<Choice>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum MemoryField {
    Override(&'static str),
    Config(usize),
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) struct MemoryPicker {
    node: usize,
    field: MemoryField,
    inline: bool,
}

struct Dropdown<'a> {
    field: MemoryField,
    label: &'a str,
    choices: Vec<&'a Choice>,
    enabled: bool,
}

struct MemoryControls<'a> {
    dropdowns: Vec<Dropdown<'a>>,
    numeric: Vec<(&'static str, &'static str)>,
    has_config: bool,
}

impl WanGpView {
    fn memory_controls(&self, index: usize) -> MemoryControls<'_> {
        let models: Vec<_> = self
            .nodes
            .iter()
            .filter_map(|node| {
                let slot = node_catalog::fixed_inputs(&node.tool.name)?
                    .iter()
                    .position(|socket| socket.kind == Kind::Memory)?;
                if node.sources.get(slot).copied().flatten() != Some(index) {
                    return None;
                }
                self.mmgp_menu
                    .models
                    .get(node.arguments["settings"]["model_type"].as_str()?)
            })
            .collect();
        let base = |key| self.mmgp_menu.choices(key);
        let attention = |model| self.mmgp_menu.attention(model);
        let dropdowns = [
            ("memory_profile", "Override Memory Profile"),
            ("compilation", "Override Compilation"),
            ("attention_mode", "Override Attention Mode"),
            (
                "transformer_quantization",
                "Override Transformer Quantization",
            ),
            (
                "text_encoder_quantization",
                "Override Text Encoder Quantization",
            ),
        ]
        .into_iter()
        .map(|(key, label)| {
            let mut choices: Vec<_> = if key == "attention_mode" {
                models
                    .first()
                    .map_or_else(|| base(key), |model| attention(model))
                    .iter()
                    .filter(|(_, value)| {
                        models
                            .iter()
                            .all(|model| attention(model).iter().any(|(_, item)| item == value))
                    })
                    .collect()
            } else {
                base(key).iter().collect()
            };
            // Always allow a previously stored override to be cleared.
            let enabled = match key {
                "transformer_quantization" => models.iter().all(|model| model.quantization[0]),
                "text_encoder_quantization" => models.iter().all(|model| model.quantization[1]),
                _ => true,
            };
            if !enabled {
                choices.retain(|(_, value)| value.is_empty());
            }
            Dropdown {
                field: MemoryField::Override(key),
                label,
                choices,
                enabled,
            }
        });
        let groups = models
            .first()
            .into_iter()
            .flat_map(|model| &model.groups)
            .filter_map(|group| {
                let choices: Vec<_> = group
                    .choices
                    .iter()
                    .filter(|(_, value)| {
                        models.iter().all(|model| {
                            model.groups.iter().any(|other| {
                                other.slot == group.slot
                                    && other.choices.iter().any(|(_, item)| item == value)
                            })
                        })
                    })
                    .collect();
                (choices.len() > 1).then_some(Dropdown {
                    field: MemoryField::Config(group.slot),
                    label: &group.label,
                    choices,
                    enabled: true,
                })
            });
        let mut numeric = Vec::new();
        let overrides = &self.nodes[index].arguments["overrides"];
        let mode = overrides["attention_mode"]
            .as_str()
            .filter(|mode| !mode.is_empty());
        if mode == Some("sol3")
            || (mode.is_none() && models.iter().any(|model| model.default_attention == "sol3"))
            || !overrides["sol3_tau"].is_null()
        {
            numeric.push(("/overrides/sol3_tau", "Sol3 Tau"));
        }
        if models.iter().any(|model| {
            model
                .sparsity
                .iter()
                .any(|name| name == mode.unwrap_or(&model.default_attention))
        }) || !overrides["attention_sparsity"].is_null()
        {
            numeric.push(("/overrides/attention_sparsity", "Attention Sparsity"));
        }
        let mut dropdowns: Vec<_> = dropdowns.chain(groups).collect();
        if let Some(config) = self.nodes[index].arguments["config"].as_str() {
            for (slot, value) in config.split(',').take(4).enumerate() {
                let field = MemoryField::Config(slot);
                if !value.is_empty() && !dropdowns.iter().any(|row| row.field == field) {
                    dropdowns.push(Dropdown {
                        field,
                        label: "Stored Model Config",
                        choices: Vec::new(),
                        enabled: true,
                    });
                }
            }
        }
        let has_config = dropdowns
            .iter()
            .any(|row| matches!(row.field, MemoryField::Config(_)));
        MemoryControls {
            dropdowns,
            numeric,
            has_config,
        }
    }

    pub(super) fn mmgp_height(&self, index: usize) -> f32 {
        let controls = self.memory_controls(index);
        let expanded = self.mmgp_picker.is_some_and(|picker| {
            picker.node == index
                && picker.inline
                && controls
                    .dropdowns
                    .iter()
                    .any(|row| row.field == picker.field)
        });
        ROW * (controls.dropdowns.len()
            + controls.numeric.len()
            + usize::from(!controls.has_config)) as f32
            + if expanded { MENU } else { 0.0 }
            + 12.0
    }

    pub(super) fn mmgp_controls(
        &self,
        index: usize,
        inline: bool,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Div {
        let scale = if inline { self.zoom } else { 1.0 };
        let dim = |value| px(value * scale);
        let controls = self.memory_controls(index);
        let arguments = &self.nodes[index].arguments;
        let config = arguments["config"].as_str().unwrap_or_default();
        let mut panel = div().flex().flex_col().text_size(dim(11.0));
        for (row, item) in controls.dropdowns.into_iter().enumerate() {
            let value = match item.field {
                MemoryField::Override(key) => arguments["overrides"]
                    .get(key)
                    .map_or_else(String::new, field_text),
                MemoryField::Config(slot) => config.split(',').nth(slot).unwrap_or_default().into(),
            };
            let selected_label = item
                .choices
                .iter()
                .find(|(_, id)| id == &value)
                .map_or_else(
                    || {
                        if !value.is_empty() {
                            value.clone()
                        } else if !item.enabled {
                            "Uses model default".into()
                        } else if self.mmgp_menu.fields.is_empty() {
                            "Connect WanGP to load choices".into()
                        } else {
                            "Default".into()
                        }
                    },
                    |(label, _)| {
                        label
                            .split_once(": ")
                            .map_or(label.as_str(), |(short, _)| short)
                            .to_owned()
                    },
                );
            let picker = MemoryPicker {
                node: index,
                field: item.field,
                inline,
            };
            let expanded = self.mmgp_picker == Some(picker);
            let can_edit = !self.busy && (!item.choices.is_empty() || !value.is_empty());
            panel = panel.child(
                div()
                    .h(dim(ROW))
                    .flex()
                    .flex_col()
                    .gap(dim(2.0))
                    .child(
                        div()
                            .text_size(dim(9.0))
                            .text_color(rgb(MUTED))
                            .truncate()
                            .child(item.label.to_owned()),
                    )
                    .child(
                        div()
                            .id((
                                if inline {
                                    "mmgp-card"
                                } else {
                                    "mmgp-inspector"
                                },
                                row,
                            ))
                            .h(dim(20.0))
                            .px(dim(6.0))
                            .rounded(dim(4.0))
                            .bg(rgb(0x28282e))
                            .flex()
                            .items_center()
                            .gap(dim(4.0))
                            .child(div().flex_1().min_w_0().truncate().child(selected_label))
                            .child(icon(symbols::DOWN))
                            .when(can_edit, |button| {
                                button
                                    .cursor_pointer()
                                    .hover(|style| style.bg(rgb(0x35353f)))
                                    .on_mouse_down(
                                        MouseButton::Left,
                                        cx.listener(|_, _, _, cx| cx.stop_propagation()),
                                    )
                                    .on_click(cx.listener(move |view, _, window, cx| {
                                        if !view.busy {
                                            view.canvas_focus.focus(window);
                                            view.selected = Some(index);
                                            view.mmgp_picker = (view.mmgp_picker != Some(picker))
                                                .then_some(picker);
                                            cx.notify();
                                        }
                                    }))
                            }),
                    ),
            );
            if expanded {
                let mut choices: Vec<_> = item.choices.into_iter().cloned().collect();
                if choices.iter().all(|(_, value)| !value.is_empty()) && !value.is_empty() {
                    choices.insert(0, ("Inherit WanGP default".into(), String::new()));
                }
                panel = panel.child(
                    div()
                        .id((
                            if inline {
                                "mmgp-card-options"
                            } else {
                                "mmgp-inspector-options"
                            },
                            row,
                        ))
                        .h(dim(MENU))
                        .overflow_y_scroll()
                        .px(dim(4.0))
                        .bg(rgb(0x222229))
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|_, _, _, cx| cx.stop_propagation()),
                        )
                        .on_scroll_wheel(cx.listener(|_, _, _, cx| cx.stop_propagation()))
                        .children(choices.into_iter().enumerate().map(
                            |(ordinal, (label, choice))| {
                                div()
                                    .id(("mmgp-option", ordinal))
                                    .p(dim(4.0))
                                    .min_h(dim(20.0))
                                    .rounded(dim(4.0))
                                    .cursor_pointer()
                                    .when(value == choice, |row| row.bg(rgb(0x435894)))
                                    .hover(|row| row.bg(rgb(0x35353f)))
                                    .child(label)
                                    .on_click(cx.listener(move |view, _, _, cx| {
                                        view.set_memory_choice(picker, &choice, cx)
                                    }))
                            },
                        )),
                );
            }
        }
        for (pointer, label) in controls.numeric {
            panel = panel.child(
                div()
                    .h(dim(ROW))
                    .child(
                        div()
                            .text_size(dim(9.0))
                            .text_color(rgb(MUTED))
                            .child(label),
                    )
                    .child(if inline {
                        self.card_setting(index, pointer, window, cx)
                    } else {
                        self.editable_text(
                            div()
                                .id((pointer, index))
                                .px_2()
                                .rounded(px(4.0))
                                .bg(rgb(CANVAS)),
                            TextField::Node(index, pointer),
                            "Default",
                            window,
                            cx,
                        )
                    }),
            );
        }
        panel.when(!controls.has_config, |panel| {
            panel.child(
                div()
                    .h(dim(ROW))
                    .text_size(dim(9.0))
                    .text_color(rgb(MUTED))
                    .child("Model Config · Connect a compatible model"),
            )
        })
    }

    fn set_memory_choice(&mut self, picker: MemoryPicker, choice: &str, cx: &mut Context<Self>) {
        if self.busy || self.mmgp_picker != Some(picker) {
            return;
        }
        let arguments = &mut self.nodes[picker.node].arguments;
        match picker.field {
            MemoryField::Override(key) => {
                if !arguments["overrides"].is_object() {
                    arguments["overrides"] = Value::Object(Default::default());
                }
                arguments["overrides"][key] = Value::String(choice.into());
            }
            MemoryField::Config(slot) => {
                let mut values: Vec<_> = arguments["config"]
                    .as_str()
                    .unwrap_or_default()
                    .split(',')
                    .collect();
                values.resize(values.len().max(slot + 1), "");
                values[slot] = choice;
                arguments["config"] = Value::String(values.join(",").trim_end_matches(',').into());
            }
        }
        self.mmgp_picker = None;
        self.changed();
        cx.notify();
    }
}
