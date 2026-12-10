//! App Prototype for nodetools for wangp (Rust)
use std::collections::HashMap;

#[derive(Debug)]
struct Node {
    name: String,
    input_port: String,
    output_port: String,
    actions: Vec<String>,
}

struct Graph {
    nodes: HashMap<String, Node>,
    edges: Vec<(String, String)>,
}

impl Graph {
    fn new() -> Self {
        Graph {
            nodes: HashMap::new(),
            edges: Vec::new(),
        }
    }

    fn add_node(&mut self, node: Node) {
        self.nodes.insert(node.name.clone(), node);
    }

    fn add_edge(&mut self, from_name: &str, to_name: &str) {
        self.edges.push((from_name.to_string(), to_name.to_string()));
    }
}

fn build_workflow() -> Node {
    Node {
        name: "BuildWorkflow".to_string(),
        input_port: "input_pipeline".to_string(),
        output_port: "graph_output".to_string(),
        actions: vec!["Run Build Logic".to_string()],
    }
}

fn build_app() -> Node {
    Node {
        name: "BuildApp".to_string(),
        input_port: "output_pipeline".to_string(),
        output_port: "graph_output".to_string(),
        actions: vec!["Generate Output".to_string()],
    }
}

fn gpui_interface() -> Node {
    Node {
        name: "GPUIInterface".to_string(),
        input_port: "build_app_output".to_string(),
        output_port: "user_interface".to_string(),
        actions: vec!["Render UI".to_string()],
    }
}

fn main() {
    let mut graph = Graph::new();

    graph.add_node(build_workflow());
    graph.add_node(build_app());
    graph.add_node(gpui_interface());

    graph.add_edge(&build_workflow().name, &build_app().name);
    graph.add_edge(&build_workflow().name, &build_app().name);
    graph.add_edge(&build_app().name, &gpui_interface().name);

    println!("Initial Graph Created with {} nodes", graph.nodes.len());
}
