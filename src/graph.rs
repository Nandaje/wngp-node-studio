#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Port {
    Plan,
    App,
}

impl Port {
    pub fn label(self) -> &'static str {
        match self {
            Self::Plan => "Workflow plan",
            Self::App => "Built app",
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Node {
    BuildWorkflow,
    BuildApp,
    Preview,
}

impl Node {
    pub fn name(self) -> &'static str {
        match self {
            Self::BuildWorkflow => "Build Workflow",
            Self::BuildApp => "Build App",
            Self::Preview => "Preview",
        }
    }

    pub fn input(self) -> Option<Port> {
        match self {
            Self::BuildWorkflow => None,
            Self::BuildApp => Some(Port::Plan),
            Self::Preview => Some(Port::App),
        }
    }

    pub fn output(self) -> Option<Port> {
        match self {
            Self::BuildWorkflow => Some(Port::Plan),
            Self::BuildApp => Some(Port::App),
            Self::Preview => None,
        }
    }
}

#[derive(Clone)]
pub struct ProjectGraph {
    pub nodes: [Node; 3],
    edges: Vec<(usize, usize)>,
}

impl ProjectGraph {
    pub fn edges(&self) -> &[(usize, usize)] {
        &self.edges
    }

    pub fn input_source(&self, to: usize) -> Option<usize> {
        self.edges
            .iter()
            .find(|&&(_, target)| target == to)
            .map(|&(source, _)| source)
    }

    pub fn disconnect_input(&mut self, to: usize) {
        self.edges.retain(|&(_, target)| target != to);
    }

    pub fn connect(&mut self, from: usize, to: usize) -> Result<bool, String> {
        let source = self.nodes[from];
        let target = self.nodes[to];
        if source.output().is_none() || source.output() != target.input() {
            return Err(format!(
                "{} cannot connect to {}. The port types must match.",
                source.name(),
                target.name()
            ));
        }

        let mut upstream = Some(from);
        while let Some(node) = upstream {
            if node == to {
                return Err("That connection would create a cycle.".into());
            }
            upstream = self.input_source(node);
        }
        if self.input_source(to) == Some(from) {
            return Ok(false);
        }
        self.disconnect_input(to);
        self.edges.push((from, to));
        Ok(true)
    }

    pub fn starter_workflow() -> Self {
        Self {
            nodes: [Node::BuildWorkflow, Node::BuildApp, Node::Preview],
            edges: vec![(0, 1), (1, 2)],
        }
    }
}
