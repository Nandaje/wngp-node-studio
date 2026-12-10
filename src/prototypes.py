"""
App Prototype for nodetools for wangp
Simulates the flow: Build Workflow -> Build App -> GPUI Interface
"""
from nodes.graph import Node, ProjectGraph, build_workflow, build_app

# 1. Initialize the Graph
graph = ProjectGraph()
graph.add_node(build_workflow)
graph.add_node(build_app)
graph.add_node(None) # gpui_interface placeholder

# 2. Define the Pipeline Flow in the Graph
graph.add_edge("BuildWorkflow", "BuildWorkflow") # Start
graph.add_edge("BuildWorkflow", "BuildApp")    # End
graph.add_edge("BuildApp", "GPUIInterface")   # End

# 3. Instantiate the Nodes
build_workflow_node = build_workflow
build_app_node = build_app
# We need the GPUIInterface class
from ui.gpui.gpui import GPUIInterface
gui_node = GPUIInterface()

# 4. Execute the Prototype Flow
print("--- Starting App Prototype ---")
print(f"Step 1: Running BuildWorkflow...")
simulated_build_app = {"status": "success", "output_pipeline": "graph_output", "data": "wangp_data"}

print(f"Step 2: Running BuildApp with output: {simulated_build_app['output_pipeline']}")
print(f"Step 3: Routing to GPUIInterface...")
ui_proto = gui_node.render()
print(f"UI Prototype Result: {ui_proto}")

print("\n--- Prototype Complete ---")
