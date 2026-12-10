use serde::{Deserialize, Serialize};
use std::{collections::HashMap, fs::File, path::Path};

use crate::wangp::{dependency_order, local_tools, ToolNode};

#[derive(Clone, Serialize, Deserialize)]
pub struct WorkflowFile {
    version: u32,
    pub nodes: Vec<ToolNode>,
    pub positions: Vec<[f32; 2]>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub card_sizes: Vec<[f32; 2]>,
}

impl WorkflowFile {
    pub fn new(nodes: Vec<ToolNode>, positions: Vec<[f32; 2]>) -> Self {
        Self {
            version: 1,
            nodes,
            positions,
            card_sizes: Vec::new(),
        }
    }

    pub fn starter() -> Self {
        use serde_json::json;

        let tools = crate::node_catalog::tools()
            .into_iter()
            .chain(local_tools());
        let tools: std::collections::HashMap<_, _> =
            tools.map(|tool| (tool.name.clone(), tool)).collect();
        let nodes = [
            ("wngp.text", json!({"text":"A small orange robot watering a bonsai in a glass greenhouse at blue hour. Warm lantern light, realistic miniature diorama, cinematic composition."}), vec![]),
            ("wngp.image", json!({"settings":{"model_type":"z_image","resolution":"768x512","num_inference_steps":8,"seed":42,"prompt":""}}), vec![Some(0)]),
            ("wngp.text", json!({"text":"The camera slowly pushes in as the robot tilts the watering can. A thin stream of water falls onto the bonsai and its leaves sway gently. Keep the same robot, greenhouse, and lighting."}), vec![]),
            ("wngp.video", json!({"settings":{"model_type":"ltx2_25_22B","resolution":"768x512","video_length":49,"prompt":""}}), vec![Some(2), Some(1)]),
            ("wngp.preview", json!({}), vec![Some(3)]),
        ].into_iter().map(|(name, arguments, sources)| ToolNode {
            tool: tools.get(name).expect("starter node is in the catalog").clone(),
            arguments,
            sources,
        }).collect();
        Self::new(
            nodes,
            vec![
                [0.0, 160.0],
                [300.0, 160.0],
                [300.0, 0.0],
                [600.0, 90.0],
                [900.0, 90.0],
            ],
        )
    }

    pub fn open(path: &Path) -> Result<Self, String> {
        let file = File::open(path).map_err(|error| error.to_string())?;
        let mut workflow: Self = serde_json::from_reader(std::io::BufReader::new(file))
            .map_err(|error| error.to_string())?;
        if workflow.version != 1 {
            return Err(format!(
                "Unsupported WNGP workflow version {}.",
                workflow.version
            ));
        }
        if workflow.nodes.len() != workflow.positions.len()
            || (!workflow.card_sizes.is_empty()
                && workflow.card_sizes.len() != workflow.nodes.len())
            || workflow
                .card_sizes
                .iter()
                .flatten()
                .any(|value| !value.is_finite() || *value < 0.0)
            || workflow
                .positions
                .iter()
                .flatten()
                .any(|value| !value.is_finite())
            || workflow
                .nodes
                .iter()
                .any(|node| !node.arguments.is_object())
        {
            return Err("This workflow has invalid node data.".into());
        }
        for node in &mut workflow.nodes {
            crate::node_catalog::migrate_generator(node);
        }
        for index in dependency_order(&workflow.nodes, None)? {
            let node = &workflow.nodes[index];
            if node.tool.name != "wngp.preview" || node.arguments.get("value").is_none() {
                continue;
            }
            let raw_value = serde_json::json!({"$input":""});
            let compatible = node.sources.first().copied().flatten().is_none_or(|from| {
                crate::node_catalog::output_in_graph(&workflow.nodes, from)
                    .is_some_and(crate::node_catalog::Kind::is_media)
            });
            let node = &mut workflow.nodes[index];
            if node.arguments["value"] == raw_value
                && compatible
                && node.sources.iter().skip(1).all(Option::is_none)
            {
                node.sources.truncate(1);
                node.arguments = serde_json::json!({});
            } else {
                node.tool.name = "wngp.value_preview".into();
            }
        }
        workflow.validate_links()?;
        Ok(workflow)
    }

    fn validate_links(&self) -> Result<(), String> {
        dependency_order(&self.nodes, None)?;
        for (to, node) in self.nodes.iter().enumerate() {
            for (slot, source) in node.sources.iter().enumerate() {
                if let Some(from) = source {
                    crate::node_catalog::check_link(&self.nodes, *from, to, slot)?;
                }
            }
        }
        Ok(())
    }

    pub fn assistant_proposal(
        reply: &str,
        models: &[crate::wangp_models::Model],
    ) -> Result<Option<Self>, String> {
        let json = reply
            .split("```")
            .skip(1)
            .step_by(2)
            .find_map(|block| {
                block
                    .trim()
                    .strip_prefix("json")
                    .or_else(|| block.trim().starts_with('{').then_some(block))
            })
            .unwrap_or(reply)
            .trim();
        if !json.starts_with('{') || !json.contains("\"workflow\"") {
            return Ok(None);
        }
        let proposal: AssistantProposal =
            serde_json::from_str(json).map_err(|error| error.to_string())?;
        if !(1..=32).contains(&proposal.workflow.len()) {
            return Err("A workflow proposal needs 1 to 32 nodes.".into());
        }
        let tools: HashMap<_, _> = crate::node_catalog::tools()
            .into_iter()
            .chain(local_tools())
            .map(|tool| (tool.name.clone(), tool))
            .collect();
        let mut ids = HashMap::new();
        let mut nodes = Vec::with_capacity(proposal.workflow.len());
        for (index, node) in proposal.workflow.iter().enumerate() {
            if node.id.is_empty() || ids.insert(node.id.as_str(), index).is_some() {
                return Err(format!("Invalid or duplicate node ID: {}", node.id));
            }
            let tool = tools
                .get(&node.kind)
                .ok_or_else(|| format!("Unknown Studio node: {}", node.kind))?
                .clone();
            let mut arguments = tool.default_arguments();
            merge_arguments(&mut arguments, &node.arguments);
            let output = match node.kind.as_str() {
                "wngp.image" => Some("image"),
                "wngp.video" => Some("video"),
                "wngp.mesh" => Some("3d"),
                "wngp.voice" => Some("audio"),
                _ => None,
            };
            if let (Some(output), Some(model)) =
                (output, arguments["settings"]["model_type"].as_str())
            {
                if !models.is_empty()
                    && !models.iter().any(|entry| {
                        entry.id == model && entry.output.split('/').any(|kind| kind == output)
                    })
                {
                    return Err(format!("WanGP does not list {model} as a {output} model."));
                }
                if let Some(settings) = arguments["settings"].as_object_mut() {
                    settings.remove("template");
                }
            }
            nodes.push(ToolNode {
                tool,
                arguments,
                sources: Vec::new(),
            });
        }
        for (to, node) in proposal.workflow.iter().enumerate() {
            let inputs =
                crate::node_catalog::fixed_inputs(&nodes[to].tool.name).unwrap_or_default();
            for (socket, source) in &node.inputs {
                let slot = if node.kind == "wngp.preview" && socket == "Result" {
                    Some(0)
                } else {
                    inputs.iter().position(|input| input.name == socket)
                }
                .ok_or_else(|| format!("{} has no input named {socket}.", node.id))?;
                let from = *ids
                    .get(source.as_str())
                    .ok_or_else(|| format!("Unknown source node: {source}"))?;
                let sources = &mut nodes[to].sources;
                sources.resize(sources.len().max(slot + 1), None);
                sources[slot] = Some(from);
            }
        }
        let mut workflow = Self::new(nodes, vec![[0.0, 0.0]; proposal.workflow.len()]);
        workflow.validate_links()?;
        let mut depths = vec![0; workflow.nodes.len()];
        let mut rows = vec![0; workflow.nodes.len()];
        for index in dependency_order(&workflow.nodes, None)? {
            let column = workflow.nodes[index]
                .sources
                .iter()
                .flatten()
                .map(|from| depths[*from] + 1)
                .max()
                .unwrap_or(0);
            depths[index] = column;
            workflow.positions[index] = [column as f32 * 320.0, rows[column] as f32 * 440.0];
            rows[column] += 1;
        }
        Ok(Some(workflow))
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let parent = path
            .parent()
            .filter(|path| !path.as_os_str().is_empty())
            .unwrap_or_else(|| Path::new("."));
        let mut file =
            tempfile::NamedTempFile::new_in(parent).map_err(|error| error.to_string())?;
        serde_json::to_writer_pretty(file.as_file_mut(), self)
            .map_err(|error| error.to_string())?;
        file.as_file()
            .sync_all()
            .map_err(|error| error.to_string())?;
        file.persist(path)
            .map_err(|error| error.error.to_string())?;
        Ok(())
    }
}

#[derive(Deserialize)]
struct AssistantProposal {
    workflow: Vec<AssistantNode>,
}

#[derive(Deserialize)]
struct AssistantNode {
    id: String,
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    arguments: serde_json::Map<String, serde_json::Value>,
    #[serde(default)]
    inputs: HashMap<String, String>,
}

fn merge_arguments(
    target: &mut serde_json::Value,
    arguments: &serde_json::Map<String, serde_json::Value>,
) {
    for (key, value) in arguments {
        let existing = &mut target[key];
        match (existing.is_object(), value.as_object()) {
            (true, Some(nested)) => merge_arguments(existing, nested),
            _ => *existing = value.clone(),
        }
    }
}

#[cfg(test)]
mod assistant_tests {
    use super::*;

    #[test]
    fn stages_typed_image_to_video_workflow() {
        let reply = r#"```json
        {"workflow":[
          {"id":"preview","type":"wngp.preview","inputs":{"Result":"video"}},
          {"id":"prompt","type":"wngp.text","arguments":{"text":"A lake"}},
          {"id":"image","type":"wngp.image","arguments":{"settings":{"model_type":"z_image"}},"inputs":{"Prompt":"prompt"}},
          {"id":"video","type":"wngp.video","arguments":{"settings":{"model_type":"ltx2_25_22B"}},"inputs":{"Prompt":"prompt","Start frame":"image"}}
        ]}
        ```"#;
        let plan = WorkflowFile::assistant_proposal(reply, &[])
            .unwrap()
            .unwrap();
        assert_eq!(plan.nodes[3].sources, vec![Some(1), Some(2)]);
        assert_eq!(plan.nodes[0].sources, vec![Some(3)]);
        assert!(plan.nodes[2].arguments["settings"]["template"].is_null());
        assert!(plan.positions[0][0] > plan.positions[3][0]);
    }

    #[test]
    fn rejects_wrong_socket_type_cycles_and_unknown_tools() {
        for reply in [
            r#"{"workflow":[{"id":"a","type":"wngp.text"},{"id":"b","type":"wngp.video","inputs":{"Start frame":"a"}}]}"#,
            r#"{"workflow":[{"id":"a","type":"wngp.llm","inputs":{"Prompt":"b"}},{"id":"b","type":"wngp.llm","inputs":{"Prompt":"a"}}]}"#,
            r#"{"workflow":[{"id":"a","type":"wangp_settings"}]}"#,
        ] {
            assert!(WorkflowFile::assistant_proposal(reply, &[]).is_err());
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::wangp::local_tools;

    #[test]
    fn starter_routes_the_image_to_the_video_start_frame() {
        let workflow = WorkflowFile::starter();
        assert_eq!(workflow.nodes.len(), workflow.positions.len());
        assert_eq!(workflow.nodes[3].sources, [Some(2), Some(1)]);
        assert_eq!(
            crate::node_catalog::input(&workflow.nodes[3], 1)
                .unwrap()
                .name,
            "Start frame"
        );
        for (target, node) in workflow.nodes.iter().enumerate() {
            for (slot, source) in node.sources.iter().enumerate() {
                if let Some(source) = source {
                    crate::node_catalog::check_link(&workflow.nodes, *source, target, slot)
                        .unwrap();
                }
            }
        }
        assert!(dependency_order(&workflow.nodes, Some(4)).is_ok());
    }

    #[test]
    fn older_model_cards_migrate_and_card_size_round_trips() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("old.wngp.json");
        let mut workflow = WorkflowFile::starter();
        workflow.nodes[1].tool.name = "wngp.zimage".into();
        workflow.nodes[3].tool.name = "wngp.ltx25".into();
        workflow.nodes[3].sources = vec![Some(2), Some(1), None, None, None, None, Some(1)];
        workflow.card_sizes = vec![[222.0, 0.0]; workflow.nodes.len()];
        workflow.card_sizes[1] = [302.0, 61.0];
        workflow.save(&path).unwrap();
        let loaded = WorkflowFile::open(&path).unwrap();
        assert_eq!(loaded.nodes[1].tool.name, "wngp.image");
        assert_eq!(loaded.nodes[3].tool.name, "wngp.video");
        assert_eq!(loaded.nodes[3].sources[5], Some(1));
        assert_eq!(
            loaded.nodes[3].arguments["settings"]["model_type"],
            "ltx2_25_22B"
        );
        assert_eq!(loaded.card_sizes[1], [302.0, 61.0]);
    }

    #[test]
    fn saved_workflow_preserves_links_arguments_and_layout_and_rejects_cycles() {
        let folder = tempfile::tempdir().unwrap();
        let path = folder.path().join("demo.wngp.json");
        let mut tools = local_tools().into_iter();
        let mut workflow = WorkflowFile::new(
            vec![
                ToolNode {
                    tool: tools.next().unwrap(),
                    arguments: serde_json::json!({"prompt":"blue hour"}),
                    sources: vec![],
                },
                ToolNode {
                    tool: tools.next().unwrap(),
                    arguments: serde_json::json!({"value":{"$input":"/prompt"}}),
                    sources: vec![Some(0)],
                },
            ],
            vec![[10.0, 30.0], [320.0, -20.0]],
        );
        workflow.save(&path).unwrap();
        let reopened = WorkflowFile::open(&path).unwrap();
        assert_eq!(reopened.positions, workflow.positions);
        assert_eq!(reopened.nodes[1].sources, [Some(0)]);
        assert_eq!(reopened.nodes[0].arguments, workflow.nodes[0].arguments);
        workflow.nodes[0].sources = vec![Some(1)];
        workflow.save(&path).unwrap();
        assert!(matches!(WorkflowFile::open(&path), Err(error) if error.contains("cycle")));
    }
}
