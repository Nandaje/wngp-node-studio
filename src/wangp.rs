//! Runs models and media operations through the locally installed WanGP MCP API.
//! See https://github.com/deepbeepmeep/WanGP/blob/main/docs/API.md for tool contracts.

use crate::node_catalog;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    fs::File,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{Child, ChildStdin, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, RecvTimeoutError},
        Arc,
    },
    thread,
    time::Duration,
};

#[derive(Clone, Serialize, Deserialize)]
pub struct Tool {
    pub name: String,
    pub action: Option<String>,
    pub description: String,
    pub schema: Value,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub preset: Option<String>,
}

impl Tool {
    pub fn label(&self) -> &str {
        if let Some(label) = node_catalog::label(&self.name) {
            return label;
        }
        match self.preset.as_deref().unwrap_or(&self.name) {
            "gen_image" => return "Generate Image",
            "gen_video" => return "Generate Video",
            "gen_3d" => return "Generate 3D Asset",
            "wngp.input" => return "JSON Input",
            "wngp.preview" => return "Preview",
            "wngp.value_preview" => return "Value Preview",
            _ => {}
        }
        self.action.as_deref().unwrap_or(&self.name)
    }

    fn request_arguments(&self, args: Value) -> Value {
        match &self.action {
            Some(action) => json!({"action": action, "arguments": args}),
            None => args,
        }
    }

    pub fn default_arguments(&self) -> Value {
        if let Some(args) = node_catalog::defaults(&self.name) {
            return args;
        }
        if let Some(preset) = &self.preset {
            return json!({"settings": {"template":preset, "prompt":""}});
        }
        json!({})
    }
}

pub fn local_tools() -> Vec<Tool> {
    [
        (
            "wngp.input",
            "Provides a JSON object to the rest of the graph.",
        ),
        (
            "wngp.preview",
            "Shows incoming media and passes it through unchanged.",
        ),
    ]
    .into_iter()
    .map(|(name, description)| Tool {
        name: name.into(),
        action: None,
        description: description.into(),
        schema: json!({"type":"object"}),
        preset: None,
    })
    .collect()
}

#[derive(Clone, Serialize, Deserialize)]
pub struct ToolNode {
    pub tool: Tool,
    pub arguments: Value,
    pub sources: Vec<Option<usize>>,
}

pub type Results = Vec<Option<Result<Value, String>>>;

#[derive(Default)]
pub struct MediaFolders {
    pub outputs: Option<PathBuf>,
    pub documents: Option<PathBuf>,
}

enum Transport {
    Stdio { child: Child, input: ChildStdin },
    Http(mpsc::Sender<Value>),
}

pub struct Session {
    transport: Transport,
    responses: Receiver<Value>,
    next_id: u64,
    local: Option<(PathBuf, PathBuf)>,
}

impl Session {
    pub fn start(script: &Path, python: &Path) -> Result<Self, String> {
        if script.file_name().and_then(|name| name.to_str()) != Some("wgp.py") || !script.is_file()
        {
            return Err("Select the wgp.py file in your WanGP installation.".into());
        }
        let root = script.parent().unwrap_or_else(|| Path::new("."));
        let mut command = python_command(python, Some(root));
        command.arg(script).args([
            "--mcp",
            "--mcp-transport",
            "stdio",
            "--mcp-api-version",
            "2.1",
            "--mcp-async",
        ]);
        Self::start_stdio(command, root, python)
    }

    pub fn connect_http(port: u16, local: Option<&(PathBuf, PathBuf)>) -> Result<Self, String> {
        let (input, responses) = crate::mcp_http::connect(port);
        Self {
            transport: Transport::Http(input),
            responses,
            next_id: 0,
            local: local.and_then(|(script, python)| Some((script.parent()?.to_path_buf(), python.clone()))),
        }
        .initialize()
        .map_err(|error| {
            format!("Could not connect to WanGP MCP at http://127.0.0.1:{port}/mcp. {error}")
        })
    }

    #[cfg(target_os = "android")]
    pub fn connect_lan(endpoint: &crate::lan::Endpoint) -> Result<Self, String> {
        let url = endpoint.mcp_url();
        let (input, responses) = crate::mcp_http::connect_url(url.clone());
        Self {
            transport: Transport::Http(input),
            responses,
            next_id: 0,
            local: None,
        }
        .initialize()
        .map_err(|error| format!("Could not connect to WanGP MCP at {url}. {error}"))
    }

    #[cfg(target_os = "android")]
    pub fn read_resource(&mut self, uri: &str) -> Result<Value, String> {
        self.request("resources/read", json!({"uri": uri}))
    }

    pub fn ask_agent(
        script: &Path,
        python: &Path,
        provider: &str,
        prompt: String,
        model: String,
        quantization: String,
    ) -> Result<String, String> {
        let root = script.parent().unwrap_or_else(|| Path::new("."));
        let studio_root = std::env::current_dir().map_err(|error| error.to_string())?;
        let mut command = python_command(python, Some(root));
        command
            .args(["-c", include_str!("agent_bridge.py"), provider])
            .arg(script)
            .arg(studio_root);
        let mut session = Self::start_stdio(command, root, python)?;
        let response = tool_output(session.request_with_cancel(
            "tools/call",
            json!({"name":"ask_agent","arguments":{"prompt":prompt,"model":model,"quantization":quantization}}),
            Some(Duration::from_secs(600)),
            None,
        )?)?;
        response
            .as_str()
            .or_else(|| response["result"].as_str())
            .map(str::to_owned)
            .ok_or_else(|| "The agent did not return a text reply.".into())
    }

    fn start_stdio(mut command: Command, root: &Path, python: &Path) -> Result<Self, String> {
        command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::inherit());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000); // CREATE_NO_WINDOW
        }
        let mut child = command.spawn().map_err(|error| {
            format!(
                "Could not start the MCP server with {}. {error}",
                python.display()
            )
        })?;
        let input = child.stdin.take().expect("piped stdin");
        let output = child.stdout.take().expect("piped stdout");
        let (sender, responses) = mpsc::sync_channel(16);
        thread::spawn(move || {
            for line in BufReader::new(output).lines().map_while(Result::ok) {
                if let Ok(message) = serde_json::from_str::<Value>(&line) {
                    if sender.send(message).is_err() {
                        break;
                    }
                }
            }
        });
        Self {
            transport: Transport::Stdio { child, input },
            responses,
            next_id: 0,
            local: Some((root.to_path_buf(), python.to_path_buf())),
        }.initialize()
    }

    fn initialize(mut self) -> Result<Self, String> {
        let initialized = self.request(
            "initialize",
            json!({
                "protocolVersion": "2025-03-26", "capabilities": {},
                "clientInfo": {"name": crate::APP_NAME, "version": env!("CARGO_PKG_VERSION")}
            }),
        )?;
        if initialized.get("protocolVersion").is_none() {
            return Err("The selected backend did not return an MCP protocol version.".into());
        }
        self.send(&json!({"jsonrpc":"2.0", "method":"notifications/initialized"}))?;
        Ok(self)
    }

    fn send(&mut self, message: &Value) -> Result<(), String> {
        match &mut self.transport {
            Transport::Stdio { input, .. } => writeln!(input, "{message}")
                .and_then(|()| input.flush())
                .map_err(|error| format!("Could not send a request to WanGP. {error}")),
            Transport::Http(input) => input.send(message.clone())
                .map_err(|_| "The WanGP HTTP connection closed. Reconnect in Settings → WanGP.".into()),
        }
    }

    fn request(&mut self, method: &str, params: Value) -> Result<Value, String> {
        self.request_with_cancel(method, params, Some(Duration::from_secs(60)), None)
    }

    fn request_with_cancel(
        &mut self,
        method: &str,
        params: Value,
        timeout: Option<Duration>,
        cancellation: Option<&AtomicBool>,
    ) -> Result<Value, String> {
        self.next_id += 1;
        let id = self.next_id;
        self.send(&json!({"jsonrpc":"2.0", "id":id, "method":method, "params":params}))?;
        let deadline = timeout.map(|timeout| std::time::Instant::now() + timeout);
        loop {
            if cancellation.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
                return Err("Run stopped.".into());
            }
            let now = std::time::Instant::now();
            if deadline.is_some_and(|deadline| now >= deadline) {
                return Err("WanGP did not respond before the request timed out.".into());
            }
            let interval = Duration::from_millis(200);
            let wait = deadline.map_or(interval, |deadline| (deadline - now).min(interval));
            let response = match self.responses.recv_timeout(wait) {
                Ok(response) => response,
                Err(RecvTimeoutError::Timeout) => continue,
                Err(RecvTimeoutError::Disconnected) => {
                    return Err("WanGP stopped responding. Reconnect to your installation.".into())
                }
            };
            if response["id"].as_u64() == Some(id) {
                return response.get("result").cloned().ok_or_else(|| {
                    response
                        .pointer("/error/message")
                        .and_then(Value::as_str)
                        .unwrap_or("WanGP returned an invalid response.")
                        .to_owned()
                });
            }
            if response.get("method").is_some() {
                if let Some(request_id) = response.get("id") {
                    let reply = if response["method"] == "ping" {
                        json!({"jsonrpc":"2.0", "id":request_id, "result":{}})
                    } else {
                        json!({"jsonrpc":"2.0", "id":request_id, "error":{"code":-32601,"message":"Method not supported"}})
                    };
                    self.send(&reply)?;
                }
            }
        }
    }

    pub fn discover(&mut self) -> Result<Vec<Tool>, String> {
        let mut tools = Vec::new();
        let mut params = json!({});
        let mut seen = std::collections::HashSet::new();
        loop {
            let response = self.request("tools/list", params)?;
            let page = response["tools"]
                .as_array()
                .ok_or("WanGP returned an invalid tool list.")?;
            tools.extend(page.iter().filter_map(|tool| {
                Some(Tool {
                    name: tool["name"].as_str()?.to_owned(),
                    action: None,
                    description: tool["description"].as_str().unwrap_or_default().to_owned(),
                    schema: tool["inputSchema"].clone(),
                    preset: None,
                })
            }));
            let Some(cursor) = response["nextCursor"].as_str() else {
                break;
            };
            if !seen.insert(cursor.to_owned()) {
                return Err("WanGP repeated a tool-list cursor.".into());
            }
            params = json!({"cursor":cursor});
        }
        tools.sort_by(|a, b| a.name.cmp(&b.name));
        tools.dedup_by(|a, b| a.name == b.name);
        // The no-argument form of these specific APIs only lists their available actions.
        for name in ["wangp_toolbox", "wangp_io", "wangp_session", "wangp_models"] {
            if !tools.iter().any(|tool| tool.name == name) {
                continue;
            }
            let Ok(response) = self.request("tools/call", json!({"name": name, "arguments": {}}))
            else {
                continue;
            };
            let Ok(result) = tool_output(response) else {
                continue;
            };
            if let Some(actions) = result["actions"].as_object() {
                tools.extend(actions.iter().map(|(action, description)| {
                    Tool {
                        name: name.into(),
                        action: Some(action.clone()),
                        description: description
                            .as_str()
                            .map(str::to_owned)
                            .unwrap_or_else(|| description.to_string()),
                        schema: json!({"action": action, "arguments": null}),
                        preset: None,
                    }
                }));
            }
        }
        if let Some(generate) = tools
            .iter()
            .find(|tool| tool.name == "wangp_generate")
            .cloned()
        {
            for preset in ["gen_image", "gen_video", "gen_3d"] {
                tools.push(Tool {
                    preset: Some(preset.into()),
                    ..generate.clone()
                });
            }
        }
        tools.sort_by(|a, b| a.label().cmp(b.label()).then_with(|| a.name.cmp(&b.name)));
        Ok(tools)
    }

    pub fn call(
        &mut self,
        tool: &str,
        args: Value,
        cancellation: Option<&AtomicBool>,
    ) -> Result<Value, String> {
        match tool {
            "wngp.upload_file" => {
                return self.upload_file(
                    Path::new(args["path"].as_str().ok_or("Choose a file to upload.")?),
                    cancellation,
                )
            }
            "wngp.enhance_prompt" => return self.enhance_prompt(args, cancellation),
            _ => {}
        }
        let response = self.request_with_cancel(
            "tools/call",
            json!({"name":tool, "arguments":args}),
            None,
            cancellation,
        )?;
        let output = tool_output(response)?;
        if matches!(
            output["status"].as_str(),
            Some("error" | "failed" | "cancelled")
        ) {
            return Err(output["error"]
                .as_str()
                .or_else(|| output["message"].as_str())
                .map(str::to_owned)
                .unwrap_or_else(|| output.to_string()));
        }
        Ok(output)
    }

    pub fn run_tool(
        &mut self,
        tool: &str,
        mut args: Value,
        cancellation: &AtomicBool,
        mut progress: impl FnMut(Option<&str>, Option<f32>),
    ) -> Result<Value, String> {
        if tool != "wangp_generate" || args.get("settings").is_none() {
            return self.call(tool, args, Some(cancellation));
        }
        args["wait"] = json!(false);
        // Read the submission receipt even if Stop is pressed while it is in flight.
        let job = tool_output(self.request("tools/call", json!({"name":tool,"arguments":args}))?)?;
        self.wait_for_job(job, cancellation, &mut progress)
    }

    fn wait_for_job(
        &mut self,
        mut job: Value,
        cancellation: &AtomicBool,
        mut progress: impl FnMut(Option<&str>, Option<f32>),
    ) -> Result<Value, String> {
        let request = |name: &str, arguments: Value| json!({"name":name,"arguments":arguments});
        let id = job["job_id"]
            .as_str()
            .ok_or_else(|| format!("WanGP did not return a job. {job}"))?
            .to_owned();
        loop {
            if cancellation.load(Ordering::Relaxed) {
                let _ = self.request(
                    "tools/call",
                    request(
                        "wangp_session",
                        json!({"action":"cancel_job","arguments":{"job_id":id}}),
                    ),
                );
                return Err("Run stopped.".into());
            }
            match job["status"].as_str() {
                Some("error" | "failed" | "cancelled" | "interrupted") => {
                    return Err(job
                        .pointer("/result/error")
                        .or_else(|| job.get("error"))
                        .and_then(Value::as_str)
                        .map(str::to_owned)
                        .unwrap_or_else(|| format!("WanGP job failed. {job}")));
                }
                _ if job["done"] == true => {
                    if job.pointer("/result/success") == Some(&Value::Bool(false)) {
                        return Err(format!("WanGP generation failed. {job}"));
                    }
                    return Ok(job);
                }
                _ => {}
            }
            if let Some(update) = job["progress"].as_object() {
                let status = update.get("status").and_then(Value::as_str);
                let percent = update
                    .get("progress")
                    .and_then(Value::as_f64)
                    .map(|percent| percent.clamp(0.0, 100.0) as f32);
                progress(status, percent);
            }
            job = tool_output(self.request(
                "tools/call",
                request(
                    "wangp_session",
                    json!({"action":"get_job","arguments":{"job_id":id,"wait_s":2}}),
                ),
            )?)?;
            if job["job_id"].as_str() != Some(id.as_str()) {
                return Err(format!("WanGP returned an invalid job update. {job}"));
            }
        }
    }

    pub fn media_folders(&mut self) -> MediaFolders {
        let output = self
            .request(
                "tools/call",
                json!({"name":"wangp_workspace", "arguments":{}}),
            )
            .and_then(tool_output)
            .unwrap_or_default();
        let folder = |key: &str| {
            output["folders"][key]
                .as_str()
                .map(PathBuf::from)
                .filter(|path| path.is_absolute())
        };
        let configured_outputs = || {
            let (root, _) = self.local.as_ref()?;
            let config: Value =
                serde_json::from_reader(File::open(root.join("wgp_config.json")).ok()?)
                    .ok()?;
            Some(
                root.join(
                    config["save_path"]
                        .as_str()
                        .filter(|p| !p.is_empty())
                        .unwrap_or("outputs"),
                ),
            )
        };
        MediaFolders {
            outputs: folder("@outputs").or_else(configured_outputs),
            documents: folder("@documents"),
        }
    }

    pub fn models(&mut self) -> Result<Vec<crate::wangp_models::Model>, String> {
        crate::wangp_models::read_catalog(|args| {
            self.request(
                "tools/call",
                json!({"name":"wangp_models","arguments":{"action":"lookup","arguments":args}}),
            )
            .and_then(tool_output)
        })
    }

    pub fn checkpoint_statuses(
        &mut self,
        models: &[crate::wangp_models::Model],
        cancellation: Option<&AtomicBool>,
    ) -> Result<std::collections::HashMap<String, bool>, String> {
        crate::wangp_models::checkpoint_statuses(models, |args| self.call("wangp_validate", args, cancellation))
    }

    pub fn has_checkpoint_plugin(&mut self) -> bool {
        self.call_checkpoint_plugin(json!({"plugin":"wngp_node_studio"}), None)
            .is_ok_and(|reply| {
                reply["actions"].get("inventory").is_some()
                    && reply["actions"].get("download_model").is_some()
            })
    }

    pub fn checkpoint_inventory(&mut self, cancellation: Option<&AtomicBool>)
        -> Result<std::collections::HashMap<String, bool>, String> {
        let output = self.call_checkpoint_plugin(json!({
            "plugin":"wngp_node_studio","action":"inventory","arguments":{}
        }), cancellation)?;
        serde_json::from_value(output["statuses"].clone())
            .map_err(|_| "WanGP returned an invalid checkpoint inventory.".into())
    }

    pub fn download_checkpoint(&mut self, model: &str, asynchronous: bool) -> Result<(), String> {
        let mut args = json!({
            "plugin":"wngp_node_studio","action":"download_model","arguments":{"model_type":model}
        });
        if asynchronous {
            args["wait"] = json!(false);
        }
        let output = self.call_checkpoint_plugin(args, None)?;
        let result = if asynchronous {
            let cancellation = AtomicBool::new(false);
            self.wait_for_job(output, &cancellation, |_, _| {})?["result"].clone()
        } else {
            output
        };
        if result["available"] != true || result["model_type"] != model {
            return Err(format!("WanGP did not confirm the download of {model}."));
        }
        Ok(())
    }

    fn call_checkpoint_plugin(&mut self, args: Value, cancellation: Option<&AtomicBool>) -> Result<Value, String> {
        let output = self.call("wangp_plugins", args, cancellation)?;
        // FastMCP wraps tools without a return schema in a result field.
        Ok(if output.get("status").is_none() && output["result"].is_object() {
            output["result"].clone()
        } else {
            output
        })
    }

    fn upload_file(
        &mut self,
        path: &Path,
        cancellation: Option<&AtomicBool>,
    ) -> Result<Value, String> {
        let name = path
            .file_name()
            .and_then(|name| name.to_str())
            .ok_or("Choose a valid file name.")?;
        let mut file =
            File::open(path).map_err(|error| format!("Could not read the upload. {error}"))?;
        let size = file.metadata().map_err(|error| error.to_string())?.len();
        let receipt = self.call(
            "wangp_session",
            json!({"action":"create_file_upload","arguments":{"filename":name,"size_bytes":size}}),
            cancellation,
        )?;
        let token = receipt["token"]
            .as_str()
            .ok_or("WanGP did not return an upload token.")?;
        let mut bytes = vec![0; 1024 * 1024];
        let mut offset = 0;
        loop {
            let count = file.read(&mut bytes).map_err(|error| error.to_string())?;
            if count == 0 {
                break;
            }
            let response = self.call("wangp_session", json!({"action":"upload_chunk","arguments":{"token":token,"offset":offset,"data_base64":STANDARD.encode(&bytes[..count])}}), cancellation)?;
            offset += count as u64;
            if response["offset"].as_u64() != Some(offset) {
                return Err("WanGP returned an unexpected upload offset.".into());
            }
        }
        self.call(
            "wangp_session",
            json!({"action":"finish_upload","arguments":{"token":token}}),
            cancellation,
        )
    }

    fn enhance_prompt(
        &self,
        args: Value,
        cancellation: Option<&AtomicBool>,
    ) -> Result<Value, String> {
        // Load WanGP's configured prompt enhancer and return only the rewritten prompt.
        const SCRIPT: &str = r#"
import json, sys
from shared.api import init
from shared.prompt_enhancer import in_process
args = json.load(sys.stdin)
session = init(console_output=False)
try:
    if not in_process.available():
        raise RuntimeError('Enable the prompt enhancer in WanGP first.')
    result = in_process.enhance([args['text']], args.get('instructions', 'Rewrite the prompt.'),
                                args.get('max_tokens', 512), args.get('seed', 0))
finally:
    session.close()
print('WNGP_RESULT=' + json.dumps(result[0] if isinstance(result, (list, tuple)) else result))
"#;
        let (root, python) = self.local.as_ref()
            .ok_or("The LLM Assistant needs a local WanGP installation. Choose wgp.py in Settings → WanGP.")?;
        Self::run_python(root, python, SCRIPT, args, cancellation)
    }

    pub fn model_files(
        script: &Path,
        python: &Path,
        download: Option<&str>,
    ) -> Result<Value, String> {
        Self::run_python(
            script.parent().unwrap_or_else(|| Path::new(".")),
            python,
            concat!(
                include_str!("../installer/wangp/wngp_node_studio/checkpoints.py"),
                "\n",
                include_str!("model_files.py")
            ),
            json!({"download": download}),
            None,
        )
    }

    pub fn deepy_configuration(
        script: &Path,
        python: &Path,
        draft: Value,
    ) -> Result<Value, String> {
        let result = Self::run_python(
            script.parent().unwrap_or_else(|| Path::new(".")),
            python,
            include_str!("deepy_settings.py"),
            json!({"draft": draft}),
            None,
        )?;
        match result["error"].as_str() {
            Some(error) => Err(error.into()),
            None => Ok(result),
        }
    }

    fn run_python(
        root: &Path,
        python: &Path,
        script: &str,
        args: Value,
        cancellation: Option<&AtomicBool>,
    ) -> Result<Value, String> {
        let mut output = tempfile::tempfile().map_err(|error| error.to_string())?;
        let mut command = python_command(python, Some(root));
        command
            .args(["-c", script])
            .env("PYTHONIOENCODING", "utf-8")
            .stdin(Stdio::piped())
            .stdout(output.try_clone().map_err(|error| error.to_string())?)
            .stderr(output.try_clone().map_err(|error| error.to_string())?);
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            command.creation_flags(0x08000000);
        }
        let mut child = command
            .spawn()
            .map_err(|error| format!("Could not start the WanGP helper. {error}"))?;
        let write = child
            .stdin
            .take()
            .expect("piped stdin")
            .write_all(args.to_string().as_bytes());
        if let Err(error) = write {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error.to_string());
        }
        let status = loop {
            if cancellation.is_some_and(|flag| flag.load(Ordering::Relaxed)) {
                let _ = child.kill();
                let _ = child.wait();
                return Err("Run stopped.".into());
            }
            if let Some(status) = child.try_wait().map_err(|error| error.to_string())? {
                break status;
            }
            thread::sleep(Duration::from_millis(120));
        };
        use std::io::{Seek, SeekFrom};
        output
            .seek(SeekFrom::Start(0))
            .map_err(|error| error.to_string())?;
        let mut log = Vec::new();
        output
            .read_to_end(&mut log)
            .map_err(|error| error.to_string())?;
        let log = String::from_utf8_lossy(&log);
        if !status.success() {
            return Err(format!(
                "WanGP helper failed. {}",
                log.lines()
                    .rev()
                    .find(|line| !line.trim().is_empty())
                    .unwrap_or_default()
            ));
        }
        let result = log
            .lines()
            .rev()
            .find_map(|line| line.strip_prefix("WNGP_RESULT="))
            .ok_or("WanGP did not return a result.")?;
        serde_json::from_str(result).map_err(|_| "WanGP returned an invalid result.".into())
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        if let Transport::Stdio { child, .. } = &mut self.transport {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

fn tool_output(response: Value) -> Result<Value, String> {
    let text = response.pointer("/content/0/text").and_then(Value::as_str);
    if response["isError"] == true {
        return Err(text.unwrap_or("WanGP rejected the tool call.").to_owned());
    }
    Ok(response
        .get("structuredContent")
        .cloned()
        .or_else(|| {
            let text = text?;
            (response["content"].as_array()?.len() == 1)
                .then(|| serde_json::from_str(text).unwrap_or_else(|_| Value::String(text.into())))
        })
        .unwrap_or(response))
}

pub fn dependency_order(nodes: &[ToolNode], target: Option<usize>) -> Result<Vec<usize>, String> {
    let mut included = vec![target.is_none(); nodes.len()];
    if let Some(target) = target {
        let mut pending = vec![target];
        while let Some(index) = pending.pop() {
            let visited = included
                .get_mut(index)
                .ok_or("A connection refers to a missing node.")?;
            if !*visited {
                *visited = true;
                pending.extend(nodes[index].sources.iter().flatten().copied());
            }
        }
    }
    let mut degrees = vec![0; nodes.len()];
    let mut downstream = vec![Vec::new(); nodes.len()];
    let mut ready = std::collections::VecDeque::new();
    for (index, node) in nodes
        .iter()
        .enumerate()
        .filter(|(index, _)| included[*index])
    {
        for &source in node.sources.iter().flatten() {
            downstream
                .get_mut(source)
                .ok_or("A connection refers to a missing node.")?
                .push(index);
            degrees[index] += 1;
        }
        if degrees[index] == 0 {
            ready.push_back(index);
        }
    }
    let mut order = Vec::new();
    while let Some(index) = ready.pop_front() {
        order.push(index);
        for &child in &downstream[index] {
            degrees[child] -= 1;
            if degrees[child] == 0 {
                ready.push_back(child);
            }
        }
    }
    if order.len() != included.into_iter().filter(|&value| value).count() {
        return Err("This workflow contains a cycle.".into());
    }
    Ok(order)
}

pub fn run_graph(
    nodes: &[ToolNode],
    order: &[usize],
    mut call: impl FnMut(&str, Value) -> Result<Value, String>,
    mut progress: impl FnMut(usize, Option<Result<Value, String>>) -> bool,
) -> Results {
    let mut outputs: Results = vec![None; nodes.len()];
    for &index in order {
        let node = &nodes[index];
        if !progress(index, None) {
            break;
        }
        let inputs: Vec<_> = node
            .sources
            .iter()
            .map(|source| source.and_then(|source| outputs[source].as_ref()))
            .collect();
        let link_error = node.sources.iter().enumerate().find_map(|(slot, source)| {
            node_catalog::check_link(nodes, (*source)?, index, slot).err()
        });
        let result = if let Some(error) = link_error {
            Err(error)
        } else if let Some((slot, _)) = inputs
            .iter()
            .enumerate()
            .find(|(_, result)| matches!(result, Some(Err(_))))
        {
            Err(format!("Input {} did not complete.", slot + 1))
        } else if node.tool.name == "wngp.preview" {
            inputs
                .first()
                .copied()
                .flatten()
                .and_then(|value| value.as_ref().ok())
                .cloned()
                .ok_or("Connect media to Preview.".into())
        } else {
            resolve_input(&node.arguments, &inputs).and_then(|args| match node.tool.name.as_str() {
                "wngp.input" => Ok(args),
                "wngp.value_preview" => args
                    .get("value")
                    .cloned()
                    .ok_or("Preview needs a value.".into()),
                tool if node_catalog::label(tool).is_some() => {
                    node_catalog::execute(tool, args, &inputs, &mut call)
                }
                tool => call(tool, node.tool.request_arguments(args)),
            })
        };
        let next = progress(index, Some(result.clone()));
        outputs[index] = Some(result);
        if !next {
            break;
        }
    }
    outputs
}

fn resolve_input(
    value: &Value,
    inputs: &[Option<&Result<Value, String>>],
) -> Result<Value, String> {
    match value {
        Value::Object(values)
            if values.contains_key("$input")
                && (values.len() == 1 || (values.len() == 2 && values.contains_key("port"))) =>
        {
            let pointer = values["$input"]
                .as_str()
                .ok_or("$input must contain a JSON Pointer string.")?;
            let port = match values.get("port") {
                None => 1,
                Some(value) => value
                    .as_u64()
                    .filter(|&n| n > 0)
                    .and_then(|n| usize::try_from(n).ok())
                    .ok_or("An input port must be a positive integer.")?,
            };
            inputs
                .get(port - 1)
                .and_then(|value| *value)
                .and_then(|value| value.as_ref().ok())
                .and_then(|value| value.pointer(pointer))
                .cloned()
                .ok_or_else(|| format!("Input {port} does not contain {pointer:?}."))
        }
        Value::Object(values) => values
            .iter()
            .map(|(key, value)| Ok((key.clone(), resolve_input(value, inputs)?)))
            .collect::<Result<_, _>>()
            .map(Value::Object),
        Value::Array(values) => values
            .iter()
            .map(|value| resolve_input(value, inputs))
            .collect::<Result<_, _>>()
            .map(Value::Array),
        _ => Ok(value.clone()),
    }
}

fn python_command(python: &Path, root: Option<&Path>) -> Command {
    #[cfg(target_os = "linux")]
    if std::env::var_os("FLATPAK_ID").is_some() {
        let mut command = Command::new("/usr/bin/flatpak-spawn");
        command.args(["--host", "--watch-bus"]);
        if let Some(root) = root {
            let mut directory = std::ffi::OsString::from("--directory=");
            directory.push(root);
            command.arg(directory);
        }
        command.arg(python);
        return command;
    }
    let mut command = Command::new(python);
    if let Some(root) = root {
        command.current_dir(root);
    }
    command
}

pub fn video_poster(python: &Path, video: &Path) -> Option<Arc<gpui::RenderImage>> {
    const SCRIPT: &str = r#"
import shutil, subprocess, sys
ffmpeg = shutil.which('ffmpeg')
if not ffmpeg:
    from imageio_ffmpeg import get_ffmpeg_exe
    ffmpeg = get_ffmpeg_exe()
result = subprocess.run([ffmpeg, '-nostdin', '-v', 'error', '-i', sys.argv[1], '-map', '0:v:0',
    '-frames:v', '1', '-vf', 'scale=640:360:force_original_aspect_ratio=decrease', '-c:v', 'png',
    '-f', 'image2pipe', 'pipe:1'], capture_output=True, timeout=12, check=True,
    creationflags=getattr(subprocess, 'CREATE_NO_WINDOW', 0))
sys.stdout.buffer.write(result.stdout)
"#;
    let mut command = python_command(python, None);
    command.args(["-c", SCRIPT]).arg(video).stdin(Stdio::null());
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        command.creation_flags(0x08000000);
    }
    let output = command.output().ok()?;
    if !output.status.success() {
        return None;
    }
    let mut image = image::load_from_memory(&output.stdout).ok()?.into_rgba8();
    for pixel in image.pixels_mut() {
        pixel.0.swap(0, 2);
    }
    Some(Arc::new(gpui::RenderImage::new([image::Frame::new(image)])))
}

pub fn python_for(script: &Path) -> PathBuf {
    let root = script.parent().unwrap_or_else(|| Path::new("."));
    [
        "env_uv/Scripts/python.exe",
        ".venv/Scripts/python.exe",
        "venv/Scripts/python.exe",
        "python_embeded/python.exe",
        "env_uv/bin/python",
        ".venv/bin/python",
        "venv/bin/python",
    ]
    .into_iter()
    .map(|path| root.join(path))
    .find(|path| path.is_file())
    .unwrap_or_else(|| PathBuf::from("python"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    #[ignore = "Requires a running local WanGP HTTP MCP server."]
    fn connects_to_live_http_endpoint() {
        let endpoint = std::env::var("WNGP_AUDIT_ENDPOINT").unwrap();
        let port = crate::studio_preferences::parse_mcp_port(&endpoint).unwrap().unwrap();
        let mut session = Session::connect_http(port, None).unwrap();
        let tools = session.discover().unwrap();
        assert!(tools.iter().any(|tool| tool.name == "wangp_generate"));
        let models = session.models().unwrap();
        assert!(!models.is_empty());
        assert!(session.media_folders().outputs.is_some());
        let statuses = if session.has_checkpoint_plugin() {
            let statuses = session.checkpoint_inventory(None).unwrap();
            assert!(models.iter().all(|model| statuses.contains_key(&model.id)));
            println!("WanGP checkpoint download plugin is available.");
            statuses
        } else {
            session.checkpoint_statuses(&models, None).unwrap()
        };
        assert!(statuses.len() > models.len() / 2);
        assert_eq!(statuses.get("z_image"), Some(&true));
        assert_eq!(statuses.get("ltx2_25_22B_distilled"), Some(&true));
        println!("Checkpoint status: {} checked, {} local, {} weights missing, {} unknown.",
            statuses.len(), statuses.values().filter(|available| **available).count(),
            statuses.values().filter(|available| !**available).count(), models.len() - statuses.len());
        println!("Connected to {endpoint}. {} tool entries, {} models.", tools.len(), models.len());
    }

    #[test]
    #[ignore = "Runs real WanGP speech generation with the installed audio weights."]
    fn live_voice_and_assets_audit() {
        let script = PathBuf::from(
            std::env::var_os("WNGP_AUDIT_SCRIPT").expect("Set WNGP_AUDIT_SCRIPT to wgp.py"),
        );
        let mut session = Session::start(&script, &python_for(&script)).unwrap();
        let folders = session.media_folders();
        let audit_image = std::env::var("WNGP_AUDIT_IMAGE")
            .expect("Set WNGP_AUDIT_IMAGE to the generated @outputs image alias");
        let registered = session
            .call(
                "wangp_toolbox",
                json!({"action":"add_to_gallery","arguments":{"path":audit_image}}),
                None,
            )
            .unwrap();
        println!("AUDIT Gallery registration: {registered}");
        let gallery = session
            .call(
                "wangp_list_gallery",
                json!({"media_type":"image","limit":4}),
                None,
            )
            .unwrap();
        let image_id = gallery["media"]
            .as_array()
            .into_iter()
            .flatten()
            .find_map(|asset| asset["media_id"].as_str());
        let assets = if let Some(id) = image_id {
            node_catalog::execute(
                "wngp.assets",
                json!({"media_type":"image","media_id":id}),
                &[],
                &mut |_, _| unreachable!(),
            )
        } else {
            Err("MCP Gallery did not return an image ID".into())
        };
        println!("AUDIT Assets: {assets:?}");
        if let Ok(asset) = &assets {
            let validation = session
                .call(
                    "wangp_validate",
                    json!({"settings":{
                        "model_type":"trellis2_shape", "prompt":"Robot",
                        "resolution":"512x512", "image_refs":[asset["media_id"]],
                    }}),
                    None,
                )
                .unwrap();
            println!("AUDIT Assets downstream validation: {validation}");
            assert_eq!(validation["valid"], true);
        }
        let cancellation = AtomicBool::new(false);
        let voice = node_catalog::execute(
            "wngp.voice",
            json!({"settings":{
                "model_type":"qwen3_tts_voicedesign","prompt":"The node test is complete.",
                "alt_prompt":"A clear, neutral English narrator.","duration_seconds":3,"seed":420504,
            }}),
            &[],
            &mut |tool, args| {
                let validation = session.call("wangp_validate", args.clone(), None)?;
                if validation["valid"] == false {
                    return Err(format!("Voice validation failed: {validation}"));
                }
                session.run_tool(tool, args, &cancellation, |status, percent| {
                    if let Some(status) = status {
                        println!("AUDIT {status} {percent:?}");
                    }
                })
            },
        );
        println!("AUDIT output directory {:?}", folders.outputs);
        println!("AUDIT Voice: {voice:?}");
        assert!(assets.is_ok() && voice.is_ok());
    }

    #[test]
    #[ignore = "Runs real jobs and writes generated media to the configured WanGP outputs."]
    fn low_resolution_media_audit() {
        let script = PathBuf::from(
            std::env::var_os("WNGP_AUDIT_SCRIPT").expect("Set WNGP_AUDIT_SCRIPT to wgp.py"),
        );
        let mut session = Session::start(&script, &python_for(&script)).unwrap();
        let folders = session.media_folders();
        let output_dir = folders.outputs.expect("WanGP must expose an output folder");
        let fixture = tempfile::tempdir().unwrap();
        let path = fixture.path().join("studio-node-audit.png");
        image::RgbImage::from_pixel(64, 64, image::Rgb([88, 120, 175]))
            .save(&path)
            .unwrap();
        let tools: Vec<_> = node_catalog::tools()
            .into_iter()
            .chain(local_tools())
            .collect();
        let make = |id: &str, arguments: Value, sources: Vec<Option<usize>>| ToolNode {
            tool: tools.iter().find(|tool| tool.name == id).unwrap().clone(),
            arguments,
            sources,
        };
        let nodes = [
            make(
                "wngp.text",
                json!({"text":"An isolated simple orange toy robot with round feet, a neutral light backdrop, centered product photo."}),
                vec![],
            ),
            make(
                "wngp.config",
                json!({"settings":{"resolution":"384x384","num_inference_steps":"4"}}),
                vec![],
            ),
            make("wngp.style", json!({"settings":{"seed":420502}}), vec![]),
            make(
                "wngp.mmgp",
                json!({"overrides":{"memory_profile":"4","attention_mode":"sdpa"}}),
                vec![],
            ),
            make(
                "wngp.image",
                json!({"settings":{"model_type":"z_image"}}),
                vec![Some(0), None, Some(2), Some(1), Some(3)],
            ),
            make("wngp.preview", json!({}), vec![Some(4)]),
            make(
                "wngp.video",
                json!({"settings":{"model_type":"ltx2_25_22B_distilled","resolution":"384x384","video_length":25,"num_inference_steps":4,"seed":420503}}),
                vec![Some(0), Some(5), None, None, None, None, None, Some(3)],
            ),
            make(
                "wngp.mesh",
                json!({"settings":{"model_type":"trellis2_shape","resolution":"512x512","num_inference_steps":4}}),
                vec![Some(0), Some(5), None, None, Some(3)],
            ),
            make("wngp.upload", json!({"path":path}), vec![]),
            make("wngp.render", json!({}), vec![Some(5)]),
            make("wngp.input", json!({"verified":true}), vec![]),
        ];
        let cancellation = AtomicBool::new(false);
        let order = dependency_order(&nodes, None).unwrap();
        let results = run_graph(
            &nodes,
            &order,
            |tool, args| {
                if tool == "wangp_generate" {
                    println!("AUDIT request {}", args["settings"]);
                    let validation =
                        session.call("wangp_validate", args.clone(), Some(&cancellation))?;
                    if validation["valid"] == false {
                        return Err(format!("Low-resolution request was rejected: {validation}"));
                    }
                }
                session.run_tool(tool, args, &cancellation, |status, progress| {
                    if let Some(status) = status {
                        println!("AUDIT {status} {progress:?}");
                    }
                })
            },
            |index, result| {
                match result {
                    None => println!("AUDIT starting {}", nodes[index].tool.label()),
                    Some(Ok(_)) => println!("AUDIT passed {}", nodes[index].tool.label()),
                    Some(Err(error)) => {
                        println!("AUDIT failed {}: {error}", nodes[index].tool.label())
                    }
                }
                true
            },
        );
        println!("AUDIT output directory {}", output_dir.display());
        for index in [4, 6, 7, 8] {
            println!(
                "AUDIT result {}: {}",
                nodes[index].tool.label(),
                results[index].as_ref().map_or_else(
                    || "missing".into(),
                    |result| result
                        .as_ref()
                        .map_or_else(|error| error.clone(), Value::to_string)
                )
            );
        }
        assert_eq!(results[4], results[5]);
        assert_eq!(results[5], results[9]);
        assert!(
            results.iter().all(|result| matches!(result, Some(Ok(_)))),
            "A live node check failed"
        );
    }

    #[test]
    fn discovers_paginated_tools_and_runs_advertised_actions_over_stdio() {
        let python = std::env::var_os("WNGP_TEST_PYTHON").unwrap_or_else(|| "python".into());
        let temp = tempfile::tempdir().unwrap();
        let script = temp.path().join("wgp.py");
        std::fs::write(
            &script,
            r#"
import json, sys
for line in sys.stdin:
    message = json.loads(line)
    if 'id' not in message:
        continue
    method, params = message['method'], message['params']
    if method == 'initialize':
        result = {'protocolVersion': '2025-03-26'}
    elif method == 'tools/list' and 'cursor' not in params:
        result = {'tools': [{'name': 'wangp_toolbox', 'inputSchema': {}}], 'nextCursor': '2'}
    elif method == 'tools/list':
        assert params['cursor'] == '2'
        result = {'tools': [{'name': 'generate', 'inputSchema': {}}]}
    elif params['name'] == 'generate':
        result = {'structuredContent': {'items': [{'media_id': 'image:demo'}]}}
    elif params['name'] == 'wangp_generate':
        assert params['arguments']['wait'] is False
        result = {'structuredContent': {'job_id': 'demo', 'done': False, 'progress': {'status': 'Denoising', 'progress': 42}}}
    elif params['name'] == 'wangp_session':
        assert params['arguments']['arguments']['job_id'] == 'demo'
        result = {'structuredContent': {'job_id': 'demo', 'done': True, 'status': 'done'}}
    elif params['arguments'] == {}:
        result = {'structuredContent': {'actions': {'resize': 'Resize a media item'}}}
    else:
        assert params['arguments'] == {'action': 'resize', 'arguments': {'media_id': 'image:demo'}}
        result = {'structuredContent': {'resized': True}}
    print(json.dumps({'jsonrpc': '2.0', 'id': message['id'], 'result': result}), flush=True)
"#,
        )
        .unwrap();
        let mut session = Session::start(&script, Path::new(&python)).unwrap();
        let mut updates = Vec::new();
        let job = session
            .run_tool(
                "wangp_generate",
                json!({"settings":{}}),
                &AtomicBool::new(false),
                |status, percent| updates.push((status.map(str::to_owned), percent)),
            )
            .unwrap();
        assert_eq!(job["done"], true);
        assert_eq!(updates, [(Some("Denoising".into()), Some(42.0))]);
        let tools = session.discover().unwrap();
        assert_eq!(
            tools.iter().map(Tool::label).collect::<Vec<_>>(),
            ["generate", "resize", "wangp_toolbox"]
        );
        let nodes = [
            ToolNode {
                tool: tools[0].clone(),
                arguments: json!({}),
                sources: Vec::new(),
            },
            ToolNode {
                tool: tools[1].clone(),
                arguments: json!({"media_id":{"$input":"/items/0/media_id"}}),
                sources: vec![Some(0)],
            },
        ];
        let order = dependency_order(&nodes, None).unwrap();
        let results = run_graph(
            &nodes,
            &order,
            |tool, args| session.call(tool, args, None),
            |_, _| true,
        );
        assert_eq!(results[1], Some(Ok(json!({"resized":true}))));
    }

    #[test]
    fn studio_nodes_route_text_uploads_gallery_and_voice_to_render() {
        let tools: Vec<_> = node_catalog::tools()
            .into_iter()
            .chain(local_tools())
            .collect();
        let make = |id: &str, arguments: Value, sources: Vec<Option<usize>>| ToolNode {
            tool: tools.iter().find(|tool| tool.name == id).unwrap().clone(),
            arguments,
            sources,
        };
        let nodes = [
            make("wngp.text", json!({"text":"Read this slowly."}), vec![]),
            make(
                "wngp.llm",
                json!({"text":"fallback","max_tokens":32}),
                vec![Some(0)],
            ),
            make("wngp.upload", json!({"path":"sample.wav"}), vec![]),
            make("wngp.assets", json!({"media_type":"image"}), vec![]),
            make("wngp.style", json!({"settings":{"seed":24}}), vec![]),
            make(
                "wngp.voice",
                json!({"settings":{}}),
                vec![Some(1), Some(2), Some(4)],
            ),
            make("wngp.render", json!({}), vec![Some(5)]),
            make("wngp.input", json!({"ready":true}), vec![]),
        ];
        let audio = json!({"path":"@outputs/voice.wav"});
        let order = dependency_order(&nodes, None).unwrap();
        let results = run_graph(
            &nodes,
            &order,
            |tool, args| match tool {
                "wngp.enhance_prompt" => {
                    assert_eq!(args["text"], "Read this slowly.");
                    Ok(json!("Speak at a measured pace."))
                }
                "wngp.upload_file" => {
                    assert_eq!(args["path"], "sample.wav");
                    Ok(json!({"path":"@documents/sample.wav"}))
                }
                "wangp_list_gallery" => {
                    assert_eq!(args["selected_only"], true);
                    Ok(json!({"items":[{"media_id":"image:hero"}]}))
                }
                "wangp_validate" | "wangp_generate" => {
                    assert_eq!(args["settings"]["template"], "gen_speech_from_sample");
                    assert_eq!(args["settings"]["audio_guide"], "@documents/sample.wav");
                    assert_eq!(args["settings"]["prompt"], "Speak at a measured pace.");
                    assert_eq!(args["settings"]["seed"], 24);
                    if tool == "wangp_validate" {
                        Ok(json!({"valid":true}))
                    } else {
                        Ok(audio.clone())
                    }
                }
                _ => panic!("Unexpected call to {tool}"),
            },
            |_, _| true,
        );
        assert!(
            results.iter().all(|value| matches!(value, Some(Ok(_)))),
            "{results:?}"
        );
        assert_eq!(
            results[3].as_ref().unwrap().as_ref().unwrap()["media_id"],
            "image:hero"
        );
        assert_eq!(results[6], Some(Ok(audio)));
        assert_eq!(results[7], Some(Ok(json!({"ready":true}))));
    }

    #[test]
    fn preview_passes_the_generated_image_to_a_video_generator() {
        let mut nodes = crate::workflow_file::WorkflowFile::starter().nodes;
        nodes[4].sources = vec![Some(1)];
        nodes[3].sources[1] = Some(4);
        assert_eq!(
            node_catalog::output_in_graph(&nodes, 4).map(|kind| kind.label()),
            Some("Image")
        );
        assert!(node_catalog::check_link(&nodes, 4, 3, 6).is_err());
        assert!(node_catalog::check_link(&nodes, 1, 4, 1).is_err());
        let image = json!({"path":"@outputs/mock-image.png","metadata":{"seed":42}});
        let order = dependency_order(&nodes, Some(3)).unwrap();
        let outputs = run_graph(
            &nodes,
            &order,
            |tool, args| {
                if args["settings"]["model_type"] == "z_image" {
                    return Ok(image.clone());
                }
                assert_eq!(args["settings"]["image_start"], "@outputs/mock-image.png");
                if tool == "wangp_validate" {
                    Ok(json!({"valid":true,"tasks":[{"active_modes":{"image_prompt_type":"S"}}]}))
                } else {
                    Ok(json!({"path":"@outputs/mock-video.mp4"}))
                }
            },
            |_, _| true,
        );
        assert_eq!(outputs[4], Some(Ok(image)));
        assert_eq!(
            outputs[3],
            Some(Ok(json!({"path":"@outputs/mock-video.mp4"})))
        );
    }

    #[test]
    fn linked_tools_receive_actual_upstream_values_and_stop_on_bad_pointers() {
        let tool = |name: &str| Tool {
            name: name.into(),
            action: None,
            description: String::new(),
            schema: json!({}),
            preset: None,
        };
        let mut nodes = [
            ToolNode {
                tool: tool("generate"),
                arguments: json!({"prompt":"demo"}),
                sources: Vec::new(),
            },
            ToolNode {
                tool: tool("postprocess"),
                arguments: json!({"media":{"$input":"/files/0"},"second":{"port":2,"$input":"/files/0"}}),
                sources: vec![Some(0), Some(0)],
            },
        ];
        let order = dependency_order(&nodes, Some(1)).unwrap();
        assert_eq!(order, [0, 1]);
        let outputs = run_graph(
            &nodes,
            &order,
            |name, args| match name {
                "generate" => Ok(json!({"files":["image:demo"]})),
                "postprocess" => {
                    assert_eq!(args, json!({"media":"image:demo", "second":"image:demo"}));
                    Ok(json!({"done":true}))
                }
                _ => panic!("Unexpected call"),
            },
            |_, _| true,
        );
        assert_eq!(outputs[1], Some(Ok(json!({"done":true}))));
        nodes[1].arguments = json!({"media":{"$input":"/missing"}});
        let outputs = run_graph(
            &nodes,
            &order,
            |name, _| {
                assert_eq!(name, "generate");
                Ok(json!({}))
            },
            |_, _| true,
        );
        assert!(matches!(&outputs[1], Some(Err(error)) if error.contains("/missing")));
    }
}
