//! GPUI Interface for nodetools for wangp (Rust)
use std::io::Write;

#[derive(Debug)]
struct GPUIInterface {
    name: String,
    input_port: String,
    output_port: String,
}

impl GPUIInterface {
    fn new() -> Self {
        GPUIInterface {
            name: "GPUIInterface".to_string(),
            input_port: "build_app_output".to_string(),
            output_port: "user_interface".to_string(),
        }
    }

    fn render(&self) -> String {
        format!("<div id='{self.name}'>0 UI elements defined</div>", self.name)
    }
}

fn main() {
    let gui = GPUIInterface::new();
    println!("GPUI Interface Node Created: {}", gui.render());
}
