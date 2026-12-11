use std::path::Path;

use serde_json::{json, Value};

use crate::wangp::{Tool, ToolNode};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Json,
    Text,
    Image,
    Video,
    Audio,
    Mesh,
    Media,
    Element,
    Settings,
    Memory,
    Any,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Json => "JSON",
            Self::Text => "Text",
            Self::Image => "Image",
            Self::Video => "Video",
            Self::Audio => "Audio",
            Self::Mesh => "3D model",
            Self::Media => "Media",
            Self::Element => "Saved element",
            Self::Settings => "Settings",
            Self::Memory => "MMGP settings",
            Self::Any => "Any value",
        }
    }

    pub fn color(self) -> u32 {
        match self {
            Self::Text => 0xc1abf9,
            Self::Image => 0x78d4f5,
            Self::Video => 0xec91c4,
            Self::Audio => 0xe5be80,
            Self::Mesh => 0xbbd78e,
            Self::Element => 0xe0a674,
            Self::Settings => 0x98c6ba,
            Self::Memory => 0xdab276,
            _ => 0xa8bec7,
        }
    }

    pub fn accepts(self, source: Self) -> bool {
        self == source
            || self == Self::Any
            || (self.is_media()
                && source.is_media()
                && (self == Self::Media || source == Self::Media))
    }

    pub fn is_media(self) -> bool {
        matches!(
            self,
            Self::Media | Self::Image | Self::Video | Self::Audio | Self::Mesh
        )
    }

    fn media_name(self) -> &'static str {
        match self {
            Self::Video => "video",
            Self::Audio => "audio",
            _ => "image",
        }
    }
}

#[derive(Clone, Copy)]
pub struct Socket {
    pub name: &'static str,
    pub kind: Kind,
}

const fn socket(name: &'static str, kind: Kind) -> Socket {
    Socket { name, kind }
}
const PROMPT: Socket = socket("Prompt", Kind::Text);
const STYLE: Socket = socket("Style / Motion", Kind::Settings);
const CONFIG: Socket = socket("WanGP Config", Kind::Settings);
const REFERENCE: Socket = socket("Reference image", Kind::Image);
const START: Socket = socket("Start frame", Kind::Image);
const END: Socket = socket("Last frame", Kind::Image);
const VIDEO_REFERENCE: Socket = socket("Video reference", Kind::Video);
const MMGP: Socket = socket("MMGP", Kind::Memory);
const AUDIO: Socket = socket("Audio reference", Kind::Audio);
const CHARACTER: Socket = socket("Saved character", Kind::Element);
const RESULT: Socket = socket("Result", Kind::Any);
const MEDIA: Socket = socket("Media", Kind::Media);

const CATALOG: &[(&str, &str, &str, &str)] = &[
    ("wngp.upload", "Upload", "References", "Choose a local image, video, or audio file to upload to WanGP."),
    ("wngp.assets", "Assets", "References", "Use a WanGP Gallery ID or a selected asset. Give an image a saved @element-name to use it as a character reference."),
    ("wngp.text", "Text Prompt", "Text & Logic", "Pass text to a downstream prompt socket."),
    ("wngp.llm", "LLM Assistant", "Text & Logic", "Rewrite text with the prompt-enhancer model configured in WanGP."),
    ("wngp.image", "Image Generator", "Generation", "Generate images with WanGP. Start the prompt with the role of any connected reference."),
    ("wngp.video", "Video Generator", "Generation", "Generate video from a prompt, an optional start frame, and an optional soundtrack."),
    ("wngp.mesh", "3D Generator", "Generation", "Generate a 3D asset from a prompt or reference image with a compatible WanGP model."),
    ("wngp.voice", "Voice / Audio Generator", "Generation", "Generate speech. Connect a reference voice to use WanGP’s speech-from-sample template."),
    ("wngp.style", "Style / Motion", "Control & Output", "Share a settings object across generation nodes."),
    ("wngp.config", "WanGP Config", "Control & Output", "Share WanGP generation settings. Connect Settings to the WanGP Config input on a generator. Blank fields leave the generator’s settings in place."),
    ("wngp.mmgp", "MMGP · Memory Management", "Control & Output", "Memory Management for the GPU Poor. Override WanGP memory profile, compilation, attention and quantization for connected generators. Blank fields inherit the current settings."),
    ("wngp.render", "Render Output", "Control & Output", "Collect a result for inspection and export."),
    ("wngp.zimage", "Z Image", "Generation", "Route a connected image as a reference. Start the prompt with its role. WanGP checks whether the selected Z Image variant accepts it."),
    ("wngp.ltx25", "LTX 2.5", "Generation", "A direct image becomes the start frame. Connect a named Assets node for a character and put its @element-name in the prompt."),
];

pub fn tools() -> Vec<Tool> {
    catalog_tools()
        .filter(|tool| !matches!(tool.name.as_str(), "wngp.zimage" | "wngp.ltx25"))
        .collect()
}

fn catalog_tools() -> impl Iterator<Item = Tool> {
    CATALOG.iter().map(|&(id, _, _, description)| Tool {
        name: id.into(),
        action: None,
        description: description.into(),
        schema: json!({"type":"object"}),
        preset: None,
    })
}

pub fn migrate_generator(node: &mut ToolNode) {
    let (id, model) = match node.tool.name.as_str() {
        "wngp.zimage" => ("wngp.image", "z_image"),
        "wngp.ltx25" => ("wngp.video", "ltx2_25_22B"),
        _ => return,
    };
    let new = fixed_inputs(id).unwrap();
    let old = fixed_inputs(&node.tool.name).unwrap();
    let mut sources = vec![None; new.len()];
    for (slot, source) in node.sources.iter().enumerate() {
        if let Some(target) = old
            .get(slot)
            .and_then(|socket| new.iter().position(|input| input.name == socket.name))
        {
            sources[target] = *source;
        }
    }
    while sources.last() == Some(&None) {
        sources.pop();
    }
    node.sources = sources;
    if let Some(settings) = node.arguments["settings"].as_object_mut() {
        settings.entry("model_type").or_insert_with(|| json!(model));
    }
    node.tool = catalog_tools().find(|tool| tool.name == id).unwrap();
}

pub fn label(id: &str) -> Option<&'static str> {
    CATALOG
        .iter()
        .find(|entry| entry.0 == id)
        .map(|entry| entry.1)
}
pub fn category(id: &str) -> Option<&'static str> {
    CATALOG
        .iter()
        .find(|entry| entry.0 == id)
        .map(|entry| entry.2)
}

pub fn fixed_inputs(id: &str) -> Option<&'static [Socket]> {
    Some(match id {
        "wngp.upload" | "wngp.assets" | "wngp.text" | "wngp.style" | "wngp.config"
        | "wngp.mmgp" | "wngp.input" => &[],
        "wngp.llm" => &[PROMPT],
        "wngp.image" | "wngp.zimage" | "wngp.mesh" => &[PROMPT, REFERENCE, STYLE, CONFIG, MMGP],
        "wngp.video" => &[
            PROMPT,
            START,
            AUDIO,
            STYLE,
            CONFIG,
            END,
            VIDEO_REFERENCE,
            MMGP,
            CHARACTER,
        ],
        "wngp.ltx25" => &[
            PROMPT,
            START,
            CHARACTER,
            AUDIO,
            STYLE,
            CONFIG,
            END,
            VIDEO_REFERENCE,
            MMGP,
        ],
        "wngp.voice" => &[PROMPT, AUDIO, STYLE, CONFIG, MMGP],
        "wngp.preview" => &[MEDIA],
        "wngp.render" => &[RESULT],
        _ => return None,
    })
}

pub fn input(node: &ToolNode, slot: usize) -> Option<Socket> {
    if let Some(sockets) = fixed_inputs(&node.tool.name) {
        return sockets.get(slot).copied();
    }
    Some(socket(
        "",
        if node.tool.name == "wngp.value_preview" {
            Kind::Any
        } else {
            Kind::Json
        },
    ))
}

pub fn media_kind(path: &Path) -> Option<Kind> {
    Some(
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "tiff" => Kind::Image,
            "mp4" | "mov" | "webm" | "mkv" | "avi" => Kind::Video,
            "wav" | "mp3" | "flac" | "ogg" | "m4a" | "aac" => Kind::Audio,
            "glb" | "gltf" | "obj" | "ply" | "stl" => Kind::Mesh,
            _ => return None,
        },
    )
}

pub fn output(node: &ToolNode) -> Option<Kind> {
    Some(match node.tool.name.as_str() {
        "wngp.upload" => media_kind(Path::new(node.arguments["path"].as_str()?))?,
        "wngp.assets" if element_tag(&node.arguments).is_some() => Kind::Element,
        "wngp.assets" => match node.arguments["media_type"].as_str() {
            Some("audio") => Kind::Audio,
            Some("video") => Kind::Video,
            _ => Kind::Image,
        },
        "wngp.text" | "wngp.llm" => Kind::Text,
        "wngp.image" | "wngp.zimage" => Kind::Image,
        "wngp.video" | "wngp.ltx25" => Kind::Video,
        "wngp.voice" => Kind::Audio,
        "wngp.mesh" => Kind::Mesh,
        "wngp.style" | "wngp.config" => Kind::Settings,
        "wngp.mmgp" => Kind::Memory,
        "wngp.preview" => Kind::Media,
        "wngp.render" => return None,
        _ => Kind::Json,
    })
}

pub fn output_in_graph(nodes: &[ToolNode], mut index: usize) -> Option<Kind> {
    for _ in nodes {
        let node = nodes.get(index)?;
        if node.tool.name != "wngp.preview" {
            return output(node);
        }
        match node.sources.first().copied().flatten() {
            Some(source) => index = source,
            None => return Some(Kind::Media),
        }
    }
    None
}

pub fn check_link(nodes: &[ToolNode], from: usize, to: usize, slot: usize) -> Result<(), String> {
    let target = nodes
        .get(to)
        .ok_or("The connected destination node is missing.")?;
    let out = output_in_graph(nodes, from)
        .ok_or("Choose a media source first so the output type is known.")?;
    let input = input(target, slot).ok_or("That input socket does not exist.")?;
    if input.kind.accepts(out) {
        Ok(())
    } else {
        Err(format!(
            "{} accepts {}. The output is {}.",
            input.name,
            input.kind.label(),
            out.label()
        ))
    }
}

pub fn defaults(id: &str) -> Option<Value> {
    Some(match id {
        "wngp.upload" => json!({"path":""}),
        "wngp.assets" => json!({"media_type":"image", "media_id":"", "element_name":""}),
        "wngp.text" => json!({"text":""}),
        "wngp.llm" => {
            json!({"text":"", "instructions":"Rewrite the input as a concise generation prompt. Return only the prompt.", "max_tokens":512})
        }
        "wngp.image" => {
            json!({"reference_role":"", "settings":{"template":"gen_image", "prompt":""}})
        }
        "wngp.zimage" => {
            json!({"reference_role":"", "settings":{"model_type":"z_image", "prompt":""}})
        }
        "wngp.mesh" => json!({"settings":{"template":"gen_3d","prompt":""}}),
        "wngp.video" => json!({"settings":{"template":"gen_video", "prompt":""}}),
        "wngp.ltx25" => json!({"settings":{"model_type":"ltx2_25_22B", "prompt":""}}),
        "wngp.voice" => json!({"settings":{"prompt":""}}),
        "wngp.style" | "wngp.config" => json!({"settings":{}}),
        "wngp.mmgp" => json!({"overrides":{}}),
        "wngp.render" => json!({}),
        _ => return None,
    })
}

type InputValues<'a> = [Option<&'a Result<Value, String>>];

pub fn execute(
    id: &str,
    args: Value,
    inputs: &InputValues<'_>,
    call: &mut impl FnMut(&str, Value) -> Result<Value, String>,
) -> Result<Value, String> {
    let value = |index| input_value(inputs, index);
    match id {
        "wngp.text" => Ok(Value::String(
            string(&args["text"], "Enter a prompt.")?.into(),
        )),
        "wngp.style" => Ok(Value::Object(
            args["settings"]
                .as_object()
                .ok_or("Style / Motion needs a settings object.")?
                .clone(),
        )),
        "wngp.config" => Ok(Value::Object(normalize_settings(&args["settings"])?)),
        "wngp.mmgp" => memory_overrides(&args),
        "wngp.render" => value(0)
            .cloned()
            .ok_or("Connect a result to Render Output.".into()),
        "wngp.llm" => {
            let mut request = args;
            let text = value(0).unwrap_or(&request["text"]);
            request["text"] =
                Value::String(string(text, "Connect a Text Prompt or enter text.")?.into());
            call("wngp.enhance_prompt", request)
        }
        "wngp.upload" => {
            let path = string(&args["path"], "Choose a file to upload.")?;
            media_kind(Path::new(path)).ok_or("Choose an image, video, or audio file.")?;
            call("wngp.upload_file", json!({"path":path}))
        }
        "wngp.assets" => {
            let media_type = args["media_type"].as_str().unwrap_or("image");
            if !matches!(media_type, "image" | "video" | "audio") {
                return Err("Assets media_type must be image, video, or audio.".into());
            }
            let tag = element_tag(&args);
            if args["element_name"]
                .as_str()
                .is_some_and(|name| !name.trim().is_empty())
                && (tag.is_none() || media_type != "image")
            {
                return Err("A saved element needs an image and a name made of letters, numbers, hyphens, or underscores.".into());
            }
            if tag.is_some()
                && args["media_id"]
                    .as_str()
                    .is_none_or(|id| id.trim().is_empty())
            {
                return Err("Enter a specific WanGP Gallery ID to save this element. An unnamed Assets node can show the selected asset’s ID.".into());
            }
            let mut result = if let Some(id) = args["media_id"].as_str().filter(|id| !id.is_empty())
            {
                if !gallery_id_matches(id, media_type) {
                    return Err(format!("Choose a WanGP {media_type} Gallery ID."));
                }
                json!({"media_id":id,"media_type":media_type})
            } else {
                let result = call(
                    "wangp_list_gallery",
                    json!({"media_type":media_type,"selected_only":true,"limit":1}),
                )?;
                media_record(&result, media_type).ok_or_else(|| format!("No selected {media_type} asset. Select one in WanGP or enter a Gallery ID."))?
            };
            if let Some(tag) = tag {
                result["element_name"] = Value::String(tag);
            }
            Ok(result)
        }
        "wngp.image" | "wngp.video" | "wngp.voice" | "wngp.zimage" | "wngp.ltx25" | "wngp.mesh" => {
            generate(id, args, inputs, call)
        }
        _ => Err(format!("Unknown node: {id}")),
    }
}

fn normalize_settings(value: &Value) -> Result<serde_json::Map<String, Value>, String> {
    let mut settings = value
        .as_object()
        .ok_or("WanGP needs a settings object.")?
        .clone();
    for key in [
        "resolution",
        "seed",
        "num_inference_steps",
        "guidance_scale",
        "video_length",
        "force_fps",
        "batch_size",
        "sample_solver",
        "denoising_strength",
        "flow_shift",
        "video_prompt_type",
        "negative_prompt",
    ] {
        let Some(text) = settings.get(key).and_then(Value::as_str).map(str::trim) else {
            continue;
        };
        if text.is_empty() {
            settings.remove(key);
            continue;
        }
        if matches!(
            key,
            "resolution" | "video_prompt_type" | "negative_prompt" | "sample_solver"
        ) || (key == "video_length" && text.ends_with('s'))
        {
            settings.insert(key.into(), json!(text));
            continue;
        }
        let number = match key {
            "seed" => text.parse::<i64>().ok().map(serde_json::Number::from),
            "num_inference_steps" | "video_length" | "batch_size" | "force_fps" => text
                .parse::<u64>()
                .ok()
                .filter(|steps| *steps > 0)
                .map(serde_json::Number::from),
            _ => text
                .parse::<f64>()
                .ok()
                .and_then(serde_json::Number::from_f64),
        }
        .ok_or_else(|| format!("WanGP Config has an invalid {key}."))?;
        settings.insert(key.into(), Value::Number(number));
    }
    Ok(settings)
}

fn generate(
    id: &str,
    args: Value,
    inputs: &InputValues<'_>,
    call: &mut impl FnMut(&str, Value) -> Result<Value, String>,
) -> Result<Value, String> {
    let value = |index| input_value(inputs, index);
    let sockets = fixed_inputs(id).unwrap();
    let named = |socket: Socket| {
        sockets
            .iter()
            .position(|input| input.name == socket.name)
            .and_then(value)
    };
    let mut settings = normalize_settings(&args["settings"])?;
    for setting in [CONFIG, STYLE] {
        if let Some(shared) = sockets
            .iter()
            .position(|socket| socket.name == setting.name)
            .and_then(value)
        {
            let shared = shared
                .as_object()
                .ok_or("A connected settings input must provide a settings object.")?;
            settings.extend(shared.clone());
        }
    }
    if let Some(memory) = named(MMGP).and_then(Value::as_object) {
        let is_setting = |key: &str| matches!(key, "config" | "attention_sparsity" | "sol3_tau");
        for key in ["attention_sparsity", "sol3_tau"] {
            if let Some(value) = memory.get(key) {
                settings.insert(key.into(), value.clone());
            }
        }
        if let Some(selection) = memory.get("config").and_then(Value::as_str) {
            let current = settings
                .get("config")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let mut groups: Vec<_> = current.split(',').collect();
            for (slot, value) in selection.split(',').enumerate() {
                if !value.is_empty() {
                    groups.resize(groups.len().max(slot + 1), "");
                    groups[slot] = value;
                }
            }
            settings.insert(
                "config".into(),
                json!(groups.join(",").trim_end_matches(',')),
            );
        }
        if memory.keys().any(|key| !is_setting(key)) {
            let previous = settings
                .get("overrides")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let mut entries: Vec<String> = previous
                .split(',')
                .map(str::trim)
                .filter(|part| {
                    !part.is_empty()
                        && !part
                            .split_once('=')
                            .is_some_and(|(key, _)| memory.contains_key(key.trim()))
                })
                .map(str::to_owned)
                .collect();
            entries.extend(
                memory
                    .iter()
                    .filter(|(key, _)| !is_setting(key))
                    .map(|(key, value)| format!("{key}={value}")),
            );
            for (key, legacy) in [
                ("memory_profile", "override_profile"),
                ("compilation", "override_compile"),
                ("attention_mode", "override_attention"),
            ] {
                if memory.contains_key(key) {
                    settings.remove(legacy);
                }
            }
            settings.insert("overrides".into(), json!(entries.join(", ")));
        }
    }
    if settings
        .get("model_type")
        .and_then(Value::as_str)
        .is_some_and(|value| value.trim().is_empty())
    {
        settings.remove("model_type");
    }
    let prompt = value(0)
        .or_else(|| settings.get("prompt"))
        .ok_or("Connect a Text Prompt or enter a prompt.")?;
    let mut prompt = if id == "wngp.mesh"
        && named(REFERENCE).is_some()
        && prompt.as_str().is_some_and(|text| text.trim().is_empty())
    {
        "Create a 3D asset from the supplied image.".into()
    } else {
        string(prompt, "Connect a Text Prompt or enter a prompt.")?.to_owned()
    };
    let mut has_conditioning = false;
    let mut required_modes = Vec::new();
    match id {
        "wngp.mesh" => {
            if let Some(reference) = named(REFERENCE) {
                settings.insert(
                    "image_refs".into(),
                    json!([media_reference(reference, Kind::Image)?]),
                );
                has_conditioning = true;
            }
        }
        "wngp.image" | "wngp.zimage" => {
            if let Some(reference) = value(1) {
                if let Some(role) = args["reference_role"]
                    .as_str()
                    .map(str::trim)
                    .filter(|role| !role.is_empty())
                {
                    prompt = format!("Reference image role: {role}. {prompt}");
                } else {
                    let beginning = prompt.trim_start().to_ascii_lowercase();
                    if ![
                        "character reference",
                        "product reference",
                        "environment reference",
                        "reference image role",
                    ]
                    .iter()
                    .any(|role| beginning.starts_with(role))
                    {
                        return Err("Enter a reference role or begin the prompt with Character reference, Product reference, or Environment reference.".into());
                    }
                }
                settings.insert(
                    "image_refs".into(),
                    json!([media_reference(reference, Kind::Image)?]),
                );
                required_modes.push(("video_prompt_type", 'I', "reference images"));
                has_conditioning = true;
            }
        }
        "wngp.video" | "wngp.ltx25" => {
            if let Some(start) = value(1) {
                settings.insert(
                    "image_start".into(),
                    json!(media_reference(start, Kind::Image)?),
                );
                required_modes.push(("image_prompt_type", 'S', "a start frame"));
                has_conditioning = true;
            }
            if let Some(end) = named(END) {
                settings.insert(
                    "image_end".into(),
                    json!(media_reference(end, Kind::Image)?),
                );
                required_modes.push(("image_prompt_type", 'E', "a last frame"));
                has_conditioning = true;
            }
            if let Some(reference) = named(VIDEO_REFERENCE) {
                settings.insert(
                    "video_guide".into(),
                    json!(media_reference(reference, Kind::Video)?),
                );
                let mode = settings
                    .get("video_prompt_type")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if !mode.contains('V') {
                    let default = if id == "wngp.ltx25"
                        || settings["model_type"]
                            .as_str()
                            .is_some_and(|model| model.starts_with("ltx2_"))
                    {
                        "VG"
                    } else {
                        "V"
                    };
                    settings.insert(
                        "video_prompt_type".into(),
                        json!(format!("{mode}{default}")),
                    );
                }
                required_modes.push(("video_prompt_type", 'V', "a video reference"));
                has_conditioning = true;
            }
            let character = named(CHARACTER);
            let ltx25 = id == "wngp.ltx25"
                || settings["model_type"]
                    .as_str()
                    .is_some_and(|model| model.starts_with("ltx2_25_"));
            if character.is_some() && !ltx25 {
                return Err("Choose an LTX 2.5 model to use a saved character.".into());
            }
            if ltx25 {
                let tags: Vec<_> = prompt
                    .split(|character: char| {
                        !(character.is_ascii_alphanumeric() || matches!(character, '@' | '-' | '_'))
                    })
                    .filter(|word| word.starts_with('@') && word.len() > 1)
                    .collect();
                if let Some(character) = character {
                    let tag = string(
                        &character["element_name"],
                        "Save a name on the character’s Assets node.",
                    )?;
                    if tags.is_empty() || tags.iter().any(|name| *name != tag) {
                        return Err(format!("The prompt must use the saved element tag {tag}."));
                    }
                    if settings.contains_key("image_start") || settings.contains_key("image_end") {
                        return Err("LTX 2.5’s character-reference mode uses the saved subject instead of a start frame. Disconnect the start frame for this run.".into());
                    }
                    prompt = prompt.replace(
                        tag,
                        &format!("the referenced character {}", tag.trim_start_matches('@')),
                    );
                    settings.remove("template");
                    settings.insert("model_type".into(), json!("ltx2_25_22B_msr"));
                    let mode = if settings.contains_key("video_guide") {
                        let mode = settings["video_prompt_type"].as_str().unwrap_or_default();
                        if mode.contains('I') {
                            mode.to_owned()
                        } else {
                            format!("{mode}I")
                        }
                    } else {
                        "I".into()
                    };
                    settings.insert("video_prompt_type".into(), json!(mode));
                    settings.insert(
                        "image_refs".into(),
                        json!([media_reference(character, Kind::Image)?]),
                    );
                    has_conditioning = true;
                } else if !tags.is_empty() {
                    return Err(
                        "Connect the named Assets node for the @element tag in the prompt.".into(),
                    );
                } else if settings.contains_key("image_refs") {
                    return Err("Use a named Assets node and an @element tag for an LTX 2.5 character reference.".into());
                }
            }
            if let Some(audio) = named(AUDIO) {
                settings.insert(
                    "audio_guide".into(),
                    json!(media_reference(audio, Kind::Audio)?),
                );
                has_conditioning = true;
            }
        }
        "wngp.voice" => {
            let sample = value(1);
            if let Some(sample) = sample {
                settings.insert(
                    "audio_guide".into(),
                    json!(media_reference(sample, Kind::Audio)?),
                );
                has_conditioning = true;
            }
            if !settings.contains_key("model_type") && !settings.contains_key("template") {
                settings.insert(
                    "template".into(),
                    json!(if sample.is_some() {
                        "gen_speech_from_sample"
                    } else {
                        "gen_speech_from_description"
                    }),
                );
            }
        }
        _ => unreachable!(),
    }
    settings.insert("prompt".into(), json!(prompt));
    let request = json!({"settings": settings});
    if has_conditioning {
        let check = call("wangp_validate", request.clone())?;
        if check["valid"] == false {
            return Err(format!("WanGP rejected these inputs. {check}"));
        }
        if let Some(active) = check.pointer("/tasks/0/active_modes") {
            for (key, flag, role) in required_modes {
                if !active[key].as_str().is_some_and(|mode| mode.contains(flag)) {
                    return Err(format!("The selected WanGP model did not enable {role}. Choose a model variant that supports that input."));
                }
            }
        }
    }
    call("wangp_generate", request)
}

fn memory_overrides(args: &Value) -> Result<Value, String> {
    let values = args["overrides"]
        .as_object()
        .ok_or("MMGP needs an overrides object.")?;
    let mut overrides = serde_json::Map::new();
    for key in [
        "memory_profile",
        "compilation",
        "attention_mode",
        "transformer_quantization",
        "text_encoder_quantization",
    ] {
        let Some(value) = values.get(key) else {
            continue;
        };
        let text = value.as_str().map(str::trim).unwrap_or_default();
        if text.is_empty() && !value.is_number() {
            continue;
        }
        if key == "memory_profile" {
            let profile = value.as_f64().or_else(|| text.parse().ok());
            match profile {
                Some(-1.0) => {}
                Some(profile) if [0.0, 1.0, 2.0, 3.0, 3.5, 4.0, 4.5, 5.0].contains(&profile) => {
                    overrides.insert(key.into(), json!(profile));
                }
                _ => {
                    return Err(
                        "Choose an MMGP memory profile from 0, 1, 2, 3, 3.5, 4, 4.5 or 5.".into(),
                    )
                }
            }
        } else if text
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.'))
        {
            overrides.insert(key.into(), json!(text));
        } else {
            return Err(format!("MMGP {key} must be a WanGP setting name."));
        }
    }
    for key in ["attention_sparsity", "sol3_tau"] {
        let Some(value) = values.get(key) else {
            continue;
        };
        let text = value.as_str().map(str::trim);
        if text == Some("") || value.is_null() {
            continue;
        }
        let number = value
            .as_f64()
            .or_else(|| text?.parse().ok())
            .filter(|value| value.is_finite() && (key != "sol3_tau" || (0.0..=4.0).contains(value)))
            .ok_or_else(|| format!("MMGP {key} has an invalid value."))?;
        overrides.insert(key.into(), json!(number));
    }
    if let Some(config) = args["config"].as_str() {
        if config.split(',').count() > 4 || config.chars().any(char::is_control) {
            return Err("MMGP has an invalid WanGP model configuration.".into());
        }
        if !config.trim_matches(',').is_empty() {
            overrides.insert("config".into(), json!(config));
        }
    }
    Ok(Value::Object(overrides))
}

fn input_value<'a>(inputs: &InputValues<'a>, index: usize) -> Option<&'a Value> {
    inputs.get(index).copied().flatten()?.as_ref().ok()
}

fn string<'a>(value: &'a Value, error: &str) -> Result<&'a str, String> {
    value
        .as_str()
        .filter(|text| !text.trim().is_empty())
        .ok_or_else(|| error.into())
}

fn element_tag(value: &Value) -> Option<String> {
    let name = value["element_name"]
        .as_str()?
        .trim()
        .trim_start_matches('@');
    (!name.is_empty()
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_')))
    .then(|| format!("@{name}"))
}

pub(crate) fn media_reference(value: &Value, kind: Kind) -> Result<String, String> {
    media_record(value, kind.media_name())
        .and_then(|value| {
            let path = value["path"].as_str();
            let id = value["media_id"].as_str();
            if id.is_some_and(|id| id.starts_with("visual:")) {
                path.or(id)
            } else {
                id.or(path)
            }
            .map(str::to_owned)
        })
        .ok_or_else(|| format!("The connected result contains no usable {}.", kind.label()))
}

fn gallery_id_matches(id: &str, kind: &str) -> bool {
    id.split_once(':').is_some_and(|(prefix, name)| {
        !name.is_empty()
            && (prefix == kind || (prefix == "visual" && matches!(kind, "image" | "video")))
    })
}

fn media_record(value: &Value, kind: &str) -> Option<Value> {
    if let Some(path) = value.as_str() {
        if gallery_id_matches(path, kind) {
            return Some(json!({"media_id":path,"media_type":kind}));
        }
        if path.starts_with('@')
            && media_kind(Path::new(path)).is_some_and(|media| media.media_name() == kind)
        {
            return Some(json!({"path":path,"media_type":kind}));
        }
    }
    if value["media_type"]
        .as_str()
        .is_some_and(|media_type| media_type != kind)
    {
        return None;
    }
    let id = value["media_id"]
        .as_str()
        .filter(|id| gallery_id_matches(id, kind));
    let path = value["path"].as_str().filter(|path| {
        path.starts_with('@')
            && media_kind(Path::new(path)).is_some_and(|media| media.media_name() == kind)
    });
    if id.is_some() || path.is_some() {
        return Some(json!({"media_id":id,"path":path,"media_type":kind}));
    }
    if let Some(items) = value.as_array() {
        return items.iter().find_map(|item| media_record(item, kind));
    }
    [
        "gallery_items",
        "media",
        "items",
        "artifacts",
        "result",
        "generated_files",
        "output_file",
    ]
    .iter()
    .filter_map(|key| value.get(*key))
    .find_map(|value| media_record(value, kind))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn node(id: &str) -> ToolNode {
        let tool = catalog_tools().find(|tool| tool.name == id).unwrap();
        ToolNode {
            arguments: tool.default_arguments(),
            tool,
            sources: vec![],
        }
    }

    #[test]
    fn catalog_exposes_workbook_nodes_and_rejects_mismatched_links() {
        let labels: Vec<_> = tools().iter().map(|tool| tool.label().to_owned()).collect();
        for label in [
            "Upload",
            "Assets",
            "Text Prompt",
            "LLM Assistant",
            "Image Generator",
            "Video Generator",
            "Voice / Audio Generator",
            "Style / Motion",
            "Render Output",
        ] {
            assert!(labels.iter().any(|entry| entry == label));
        }
        let mut assets = node("wngp.assets");
        assets.arguments["element_name"] = json!("@actor");
        let mut upload = node("wngp.upload");
        upload.arguments["path"] = json!("image.png");
        let nodes = [node("wngp.text"), upload, assets, node("wngp.ltx25")];
        assert!(check_link(&nodes, 0, 3, 0).is_ok());
        assert!(check_link(&nodes, 0, 3, 1).is_err());
        assert!(check_link(&nodes, 1, 3, 1).is_ok());
        assert!(check_link(&nodes, 1, 3, 2).is_err());
        assert!(check_link(&nodes, 2, 3, 2).is_ok());
    }

    #[test]
    fn config_uses_typed_settings_and_preserves_the_style_socket() {
        let nodes = [node("wngp.config"), node("wngp.zimage")];
        assert!(check_link(&nodes, 0, 1, 3).is_ok());
        assert!(check_link(&nodes, 0, 1, 0).is_err());
        assert_eq!(input(&nodes[1], 2).unwrap().name, "Style / Motion");
        let result = execute(
            "wngp.config",
            json!({"settings":{"seed":"42","resolution":" ","guidance_scale":"1.5","num_inference_steps":"8","batch_size":2}}),
            &[],
            &mut |_, _| panic!("Config should only process local settings"),
        ).unwrap();
        assert_eq!(
            result,
            json!({"seed":42,"guidance_scale":1.5,"num_inference_steps":8,"batch_size":2})
        );
    }

    #[test]
    fn universal_3d_node_sends_a_reference_image_to_wangp() {
        let image = Ok(json!("image:object"));
        let mut generated = false;
        execute(
            "wngp.mesh",
            defaults("wngp.mesh").unwrap(),
            &[None, Some(&image)],
            &mut |tool, args| {
                assert_eq!(args["settings"]["template"], "gen_3d");
                assert_eq!(args["settings"]["image_refs"], json!(["image:object"]));
                assert!(args["settings"]["prompt"]
                    .as_str()
                    .is_some_and(|prompt| !prompt.is_empty()));
                generated |= tool == "wangp_generate";
                Ok(json!({"valid":true}))
            },
        )
        .unwrap();
        assert!(generated);
        assert_eq!(output(&node("wngp.mesh")).unwrap().label(), "3D model");
    }

    #[test]
    fn video_routing_preserves_existing_sockets_and_applies_shared_settings() {
        let nodes = [node("wngp.mmgp"), node("wngp.config"), node("wngp.ltx25")];
        assert!(check_link(&nodes, 0, 2, 8).is_ok());
        assert!(check_link(&nodes, 0, 2, 5).is_err());
        assert!(check_link(&nodes, 1, 2, 5).is_ok());
        assert_eq!(input(&nodes[2], 1).unwrap().name, "Start frame");
        assert_eq!(input(&nodes[2], 6).unwrap().kind.label(), "Image");
        assert_eq!(input(&nodes[2], 7).unwrap().kind.label(), "Video");
        let memory = memory_overrides(
            &json!({"overrides":{"memory_profile":"4.5","attention_mode":"sol3","sol3_tau":"0.8"},"config":"PrunaAI VAE"}),
        );
        let config = execute(
            "wngp.config",
            json!({"settings":{"resolution":"768x512","video_length":"4s","num_inference_steps":"12","video_prompt_type":"PVG"}}),
            &[],
            &mut |_, _| unreachable!(),
        );
        let prompt = Ok(json!("A smooth camera pan."));
        let start = Ok(json!("image:start"));
        let end = Ok(json!("image:end"));
        let reference = Ok(json!("video:reference"));
        let mut settings = defaults("wngp.ltx25").unwrap();
        settings["settings"]["overrides"] = json!("memory_profile=1, compilation='cudagraph'");
        settings["settings"]["resolution"] = json!("1280x704");
        settings["settings"]["config"] = json!("Old VAE,,Other variation");
        execute("wngp.ltx25", settings, &[
            Some(&prompt), Some(&start), None, None, None, Some(&config),
            Some(&end), Some(&reference), Some(&memory)
        ], &mut |tool, args| {
            assert_eq!(args["settings"]["resolution"], "768x512");
            assert_eq!(args["settings"]["video_length"], "4s");
            assert_eq!(args["settings"]["num_inference_steps"], 12);
            assert_eq!(args["settings"]["image_start"], "image:start");
            assert_eq!(args["settings"]["image_end"], "image:end");
            assert_eq!(args["settings"]["video_guide"], "video:reference");
            assert_eq!(args["settings"]["video_prompt_type"], "PVG");
            assert_eq!(args["settings"]["config"], "PrunaAI VAE,,Other variation");
            assert_eq!(args["settings"]["sol3_tau"], 0.8);
            let overrides = args["settings"]["overrides"].as_str().unwrap();
            let mut entries: Vec<_> = overrides.split(", ").collect();
            entries.sort_unstable();
            assert_eq!(entries, ["attention_mode=\"sol3\"", "compilation='cudagraph'", "memory_profile=4.5"]);
            if tool == "wangp_validate" {
                Ok(json!({"valid":true,"tasks":[{"active_modes":{"image_prompt_type":"SE","video_prompt_type":"PVG"}}]}))
            } else {
                Ok(json!({"accepted":true}))
            }
        }).unwrap();
    }

    #[test]
    fn generation_routes_z_image_references_and_ltx_start_frames_to_distinct_settings() {
        let description = Ok(json!("A person walks toward the camera"));
        let image = Ok(json!({"path":"@documents/hero.png"}));
        let inputs = [Some(&description), Some(&image)];
        let mut image_args = defaults("wngp.zimage").unwrap();
        image_args["reference_role"] = json!("main character");
        execute(
            "wngp.zimage",
            image_args.clone(),
            &inputs,
            &mut |tool, args| {
                assert_eq!(
                    args["settings"]["image_refs"],
                    json!(["@documents/hero.png"])
                );
                assert!(args["settings"]["prompt"]
                    .as_str()
                    .unwrap()
                    .starts_with("Reference image role: main character."));
                Ok(if tool == "wangp_validate" {
                    json!({"valid":true,"tasks":[{"active_modes":{"video_prompt_type":"I"}}]})
                } else {
                    json!({"status":"done"})
                })
            },
        )
        .unwrap();
        assert!(execute("wngp.zimage", image_args, &inputs, &mut |tool, _| {
            assert_eq!(tool, "wangp_validate");
            Ok(json!({"valid":true,"tasks":[{"active_modes":{}}]}))
        })
        .is_err());
        execute(
            "wngp.ltx25",
            defaults("wngp.ltx25").unwrap(),
            &inputs,
            &mut |tool, args| {
                assert_eq!(args["settings"]["image_start"], "@documents/hero.png");
                assert!(args["settings"].get("image_refs").is_none());
                Ok(if tool == "wangp_validate" {
                    json!({"valid":true,"tasks":[{"active_modes":{"image_prompt_type":"S"}}]})
                } else {
                    json!({"status":"done"})
                })
            },
        )
        .unwrap();
    }

    #[test]
    fn gallery_assets_accept_shared_visual_ids_and_respect_media_type() {
        let image = execute(
            "wngp.assets",
            json!({"media_type":"image","media_id":"visual:robot"}),
            &[],
            &mut |_, _| unreachable!(),
        )
        .unwrap();
        assert_eq!(
            media_reference(&image, Kind::Image).unwrap(),
            "visual:robot"
        );
        assert!(media_reference(&image, Kind::Video).is_err());
        let generated = json!({"result":{"gallery_items":[
            {"media_type":"image","media_id":"visual:robot","path":"@outputs/robot.jpg"}
        ]}});
        assert_eq!(
            media_reference(&generated, Kind::Image).unwrap(),
            "@outputs/robot.jpg"
        );
        let selected = execute(
            "wngp.assets",
            json!({"media_type":"video"}),
            &[],
            &mut |_, _| {
                Ok(json!({"media":[
                    {"media_type":"image","media_id":"visual:robot"},
                    {"media_type":"video","media_id":"visual:clip"},
                ]}))
            },
        )
        .unwrap();
        assert_eq!(
            media_reference(&selected, Kind::Video).unwrap(),
            "visual:clip"
        );
    }

    #[test]
    fn ltx_character_requires_a_matching_saved_tag_and_uses_subject_mode() {
        let named = Ok(json!({"media_id":"image:1234","element_name":"@hero"}));
        let unknown = Ok(json!("@other enters the room"));
        let matching = Ok(json!("@hero enters the room"));
        let args = defaults("wngp.ltx25").unwrap();
        assert!(execute(
            "wngp.ltx25",
            args.clone(),
            &[Some(&unknown), None, Some(&named)],
            &mut |_, _| panic!("A bad tag must not submit a job")
        )
        .is_err());
        execute(
            "wngp.ltx25",
            args,
            &[Some(&matching), None, Some(&named)],
            &mut |_, args| {
                assert_eq!(args["settings"]["image_refs"], json!(["image:1234"]));
                assert_eq!(args["settings"]["video_prompt_type"], "I");
                assert_eq!(args["settings"]["model_type"], "ltx2_25_22B_msr");
                Ok(json!({"valid":true}))
            },
        )
        .unwrap();
    }
}
