"""
Node Graph for nodetools for wangp
Initial Pipeline: Build Workflow -> Build App -> GPUI Interface
"""
from typing import Dict

class Node:
    def __init__(self, name: str, input_port: str, output_port: str):
        self.name = name
        self.input_port = input_port
        self.output_port = output_port
        self.actions: list = []

class ProjectGraph:
    def __init__(self):
        self.nodes = {}
        self.edges = []

    def add_node(self, node: Node):
        self.nodes[node.name] = node

    def add_edge(self, from_node: str, to_node: str):
        self.edges.append((from_node, to_node))

# Define Initial Nodes
build_workflow = Node("BuildWorkflow", "input_pipeline", "graph_output")
build_app = Node("BuildApp", "output_pipeline", "graph_output")
gpui_interface = Node("GPUIInterface", "build_app_output", "user_interface")

# Define Pipeline Flow
graph = ProjectGraph()
graph.add_node(build_workflow)
graph.add_node(build_app)
graph.add_node(gpui_interface)

graph.add_edge("BuildWorkflow", "BuildWorkflow") # Start
graph.add_edge("BuildWorkflow", "BuildApp")    # End
graph.add_edge("BuildApp", "GPUIInterface")   # End

print(f"Initial Graph Created with {len(graph.nodes)} nodes")
