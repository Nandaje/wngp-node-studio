use std::{
    env, fs, io,
    path::{Path, PathBuf},
};

use crate::graph::{Node, ProjectGraph};

pub const SAMPLE_PLAN: &str =
    "Release checklist\nConfirm the workflow inputs\nBuild the app\nReview the result";

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WorkflowPlan {
    pub title: String,
    pub tasks: Vec<String>,
}

impl WorkflowPlan {
    pub fn parse(text: &str) -> Result<Self, String> {
        let mut lines = text.lines().map(str::trim).filter(|line| !line.is_empty());
        let title = lines
            .next()
            .ok_or("Paste a title followed by at least one task.")?;
        let tasks: Vec<_> = lines.map(str::to_owned).collect();
        if tasks.is_empty() {
            return Err("Add at least one task on a line after the title.".into());
        }
        Ok(Self {
            title: title.into(),
            tasks,
        })
    }
}

#[derive(Clone, Debug)]
pub struct BuiltApp {
    pub plan: WorkflowPlan,
    pub path: PathBuf,
}

#[derive(Clone, Debug)]
pub enum Output {
    Plan(WorkflowPlan),
    App(BuiltApp),
    Preview { app: BuiltApp, bytes: u64 },
}

pub type RunResults = [Option<Result<Output, String>>; 3];

pub fn build_directory() -> PathBuf {
    env::var_os("LOCALAPPDATA")
        .map_or_else(env::temp_dir, PathBuf::from)
        .join("WNGP")
        .join("builds")
}

pub fn invalidate(graph: &ProjectGraph, results: &mut RunResults, index: usize) {
    results[index] = None;
    for &(source, target) in graph.edges() {
        if source == index {
            invalidate(graph, results, target);
        }
    }
}

pub fn run(
    graph: &ProjectGraph,
    source: &str,
    mut results: RunResults,
    target: usize,
    destination: &Path,
) -> RunResults {
    evaluate(graph, source, &mut results, target, destination);
    results
}

fn evaluate(
    graph: &ProjectGraph,
    source: &str,
    results: &mut RunResults,
    index: usize,
    destination: &Path,
) {
    if matches!(results[index], Some(Ok(_))) {
        return;
    }
    let node = graph.nodes[index];
    let input = if let Some(port) = node.input() {
        let Some(upstream) = graph.input_source(index) else {
            results[index] = Some(Err(format!(
                "Connect the {} input on {}.",
                port.label(),
                node.name()
            )));
            return;
        };
        evaluate(graph, source, results, upstream, destination);
        match results[upstream].as_ref() {
            Some(Ok(output)) => Some(output),
            Some(Err(error)) => {
                results[index] = Some(Err(error.clone()));
                return;
            }
            None => unreachable!("Evaluating an upstream node always records its result"),
        }
    } else {
        None
    };

    results[index] = Some(match (node, input) {
        (Node::BuildWorkflow, None) => WorkflowPlan::parse(source).map(Output::Plan),
        (Node::BuildApp, Some(Output::Plan(plan))) => build_app(plan, destination)
            .map(Output::App)
            .map_err(|error| format!("Build App could not write the artifact. {error}")),
        (Node::Preview, Some(Output::App(app))) => fs::metadata(&app.path)
            .map(|file| Output::Preview {
                app: app.clone(),
                bytes: file.len(),
            })
            .map_err(|error| {
                format!("Preview could not read the artifact. Run Build App again. {error}")
            }),
        _ => Err(format!("{} received an incompatible input.", node.name())),
    });
}

fn build_app(plan: &WorkflowPlan, destination: &Path) -> io::Result<BuiltApp> {
    fs::create_dir_all(destination)?;
    let build = tempfile::Builder::new()
        .prefix("checklist-")
        .tempdir_in(destination)?;
    let filename = "index.html";
    let title = escape_html(&plan.title);
    let tasks: String = plan
        .tasks
        .iter()
        .map(|task| {
            format!(
                "<li><label><input type=\"checkbox\"> <span>{}</span></label></li>\n",
                escape_html(task)
            )
        })
        .collect();
    let html = format!(
        r#"<!doctype html>
<html lang="en">
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title>
<style>
html {{ color-scheme: dark; font: 1rem system-ui, sans-serif; background: #242424; color: #e8e8e8; }}
main {{ max-width: 38rem; margin: 4rem auto; padding: 0 1.5rem; }}
ul {{ list-style: none; padding: 0; }}
li {{ border-bottom: 1px solid #555; }}
label {{ display: flex; gap: .75rem; padding: .75rem 0; cursor: pointer; align-items: baseline; }}
input {{ accent-color: #e99348; }}
input:checked + span {{ text-decoration: line-through; color: #aaa; }}
</style>
<main><h1>{title}</h1><ul>
{tasks}</ul></main>
</html>"#
    );
    fs::write(build.path().join(filename), html)?;
    Ok(BuiltApp {
        plan: plan.clone(),
        path: build.keep().join(filename),
    })
}

fn escape_html(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pipeline_writes_the_input_tasks_and_passes_the_artifact_to_preview() {
        let folder = tempfile::tempdir().unwrap();
        let graph = ProjectGraph::starter_workflow();
        let results = run(
            &graph,
            "Ship & review\r\nContact design\r\nCheck <title>",
            Default::default(),
            2,
            folder.path(),
        );
        let Some(Ok(Output::Preview { app, bytes })) = &results[2] else {
            panic!("Expected a preview: {results:?}")
        };
        let html = fs::read_to_string(&app.path).unwrap();
        assert_eq!(*bytes, html.len() as u64);
        assert!(html.contains("<h1>Ship &amp; review</h1>"));
        assert!(html.contains("Check &lt;title&gt;"));
        assert_eq!(html.matches("type=\"checkbox\"").count(), 2);
    }

    #[test]
    fn disconnect_invalidates_the_preview_and_reconnecting_allows_a_fresh_build() {
        let folder = tempfile::tempdir().unwrap();
        let mut graph = ProjectGraph::starter_workflow();
        let mut results = run(&graph, SAMPLE_PLAN, Default::default(), 2, folder.path());
        graph.disconnect_input(1);
        invalidate(&graph, &mut results, 1);
        let results = run(&graph, SAMPLE_PLAN, results, 2, folder.path());
        assert!(matches!(&results[2], Some(Err(error)) if error.contains("Build App")));
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 1);
        assert_eq!(graph.connect(0, 1), Ok(true));
        let results = run(&graph, SAMPLE_PLAN, results, 2, folder.path());
        assert!(matches!(&results[2], Some(Ok(Output::Preview { .. }))));
        assert_eq!(fs::read_dir(folder.path()).unwrap().count(), 2);
    }
}
