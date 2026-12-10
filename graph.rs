//! Node and Project Graph for nodetools for wangp (Rust)
use std::collections::HashMap;

#[derive(Debug)]
pub struct GraphNode {
    pub name: String,
    pub input_port: String,
    pub output_port: String,
    pub actions: Vec<String>,
}

pub struct ProjectGraph {
    pub nodes: HashMap<String, GraphNode>,
    pub edges: Vec<(String, String)>,
}

impl ProjectGraph {
    pub fn new() -> Self {
        ProjectGraph {
            nodes: HashMap::new(),
            edges: Vec::new(),
        }
    }

    pub fn add_node(&mut self, node: GraphNode) {
        self.nodes.insert(node.name.clone(), node);
    }

    pub fn add_edge(&mut self, from_name: &str, to_name: &str) {
        self.edges.push((from_name.to_string(), to_string()));
    }
}

fn build_workflow() -> GraphNode {
    GraphNode {
        name: "BuildWorkflow".to_string(),
        input_port: "input_pipeline".to_string(),
        output_port: "graph_output".to_string(),
        actions: vec!["Run Build Logic".to_string()],
    }
}

fn build_app() -> GraphNode {
    GraphNode {
        name: "BuildApp".to_string(),
        input_port: "output_pipeline".to_string(),
        output_port: "graph_output".to_string(),
        actions: vec!["Generate Output".to_string()],
    }
}

fn gpui_interface() -> GraphNode {
    GraphNode {
        name: "GPUIInterface".to_string(),
        input_port: "build_app_output".to_string(),
        output_port: "user_interface".to_string(),
        actions: vec!["Render UI".to_string()],
    }
}

fn main() {
    let mut graph = ProjectGraph::new();

    graph.add_node(build_workflow());
    graph.add_node(build_app());
    graph.add_node(gpui_interface());

    graph.add_edge(&build_workflow().name, &build_app().name);
    graph.add_edge(&build_workflow().name, &build_app().name);
    graph.add_edge(&build_app().name, &gpui_interface().name);

    println!("Initial Graph Created with {} nodes", graph.nodes.len());
}
