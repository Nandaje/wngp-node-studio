"""Check and download the checkpoint files selected by the local WanGP install."""

import json
import sys

from shared.api import init


def mmgp_menu(runtime, model_ids):
    from shared import config_groups

    def choices(rows):
        return [(label, str(value)) for label, value in rows]

    base_attention = runtime.get_attention_override_choices({}, "")[1]
    fields = {
        "memory_profile": choices([("Default Memory Profile", "")] + runtime.memory_profile_choices),
        "compilation": choices([("Default", "")] + runtime.compile_choices),
        "attention_mode": choices(base_attention),
        "transformer_quantization": choices([("Default Transformer Quantization", "")] + runtime.transformer_quantization_choices),
        "text_encoder_quantization": choices([("Default Text Encoder Quantization", "")] + runtime.text_encoder_quantization_choices),
    }
    models = {}
    for model_id in model_ids:
        definition = runtime.get_model_def(model_id)
        if definition is None:
            continue
        attention = runtime.get_attention_override_choices(definition, "")[1]
        quantization = runtime.get_quantization_overridable(model_id, definition)
        groups = []
        for slot, group in enumerate(runtime.get_model_config_groups(model_id, definition)):
            items = config_groups.get_config_items(group)
            if items:
                groups.append({"slot": slot, "label": config_groups.get_config_name(group),
                               "choices": choices([(config_groups.get_default_label(group), "")] +
                                                  [(item.get("name", key), key) for key, item in items])})
        models[model_id] = {
            "attention": choices(attention) if attention != base_attention else [],
            "default_attention": runtime.get_overridden_attention(model_id) or runtime.attention_mode,
            "sparsity": [mode for mode, flags in definition.get("custom_attention_modes", {}).items()
                         if flags.get("supports_sparsity")],
            "quantization": quantization,
            "groups": groups,
        }
    return {"fields": fields, "models": models}


def agent_catalog(session, statuses):
    from shared.deepy import config as deepy
    from shared.remote_llm import config

    runtime = session._ensure_runtime().module
    default = config.resolve_role_engine(runtime.server_config, "deepy")
    prime = deepy.normalize_deepy_type(runtime.server_config.get(deepy.DEEPY_TYPE_KEY)) == deepy.DEEPY_TYPE_PRIME
    eligible = config.PRIME_ENHANCER_IDS if prime else deepy.DEEPY_QWEN_ENHANCER_IDS
    choices = [(engine, label) for label, engine in config.DEEPY_ENGINE_CHOICES
               if config.LOCAL_ENGINE_TO_ENHANCER_ID.get(engine) in eligible
               or (prime and config.is_remote_engine(engine))]
    qwen_9b = getattr(config, "ENGINE_QWEN38_9B", None)
    if default == qwen_9b and default not in dict(choices):
        choices.insert(0, (default, "Qwen3.8 VL Uncensored 9B (local)"))

    rows = []
    for model in session.list_model_metadata():
        model_id = model["model_type"]
        output = ",".join(model.get("main_output", ()))
        capabilities = [key for key, enabled in model.get("capabilities", {}).items() if enabled is True]
        media = model.get("media_inputs", {})
        routes = [f"{kind}.{role}" for kind in ("image", "video", "audio")
                  for role, enabled in media.get(kind, {}).items() if enabled is True and role != "output"]
        local = "local" if statuses.get(model_id) else "files needed"
        rows.append(f"{model_id} | {model['name']} | {output} | {local} | {','.join(capabilities + routes)}")
    return choices, default, "\n".join(rows)


def deepy_quantization_menu(settings, engines, default):
    from plugins.configuration import plugin
    from shared.remote_llm import config

    current = settings.get("prompt_enhancer_quantization", "")
    previous = config.local_enhancer_id(default, 0)
    menu = {}
    for engine in dict.fromkeys([default, *(key for key, _ in engines)]):
        enhancer = config.local_enhancer_id(engine, 0)
        value = plugin.quantization_after_engine_switch(previous, enhancer, current)
        choices, value, visible = plugin.prompt_enhancer_quantization_ui_state(enhancer, value)
        if visible:
            menu[engine] = {"label": plugin.prompt_enhancer_quantization_label(enhancer),
                            "default": value, "choices": choices}
    return menu


args = json.load(sys.stdin)
session = init(console_output=False)
try:
    error = None
    model = args.get("download")
    if model:
        try:
            if not session.get_model_availability(model)["available"]:
                download(session._ensure_runtime().module, model)
            if not session.get_model_availability(model)["available"]:
                error = "WanGP still reports missing files for this model."
        except Exception as exc:
            error = str(exc)
    records = session.list_model_availability()
    statuses = {entry["model_type"]: entry["available"] for entry in records}
    try:
        choices, default, catalog = agent_catalog(session, statuses)
    except (ImportError, AttributeError) as exc:
        print(f"WanGP agent metadata unavailable: {exc}", file=sys.stderr)
        choices, default, catalog = [], "", ""
    try:
        quantization = deepy_quantization_menu(session._ensure_runtime().module.server_config, choices, default)
    except (ImportError, AttributeError) as exc:
        print(f"WanGP Deepy quantization unavailable: {exc}", file=sys.stderr)
        quantization = {}
    try:
        memory_menu = mmgp_menu(session._ensure_runtime().module, statuses)
    except (ImportError, AttributeError) as exc:
        print(f"WanGP MMGP menu unavailable: {exc}", file=sys.stderr)
        memory_menu = None
finally:
    session.close()
print("WNGP_RESULT=" + json.dumps({"statuses": statuses, "error": error, "deepy_models": choices,
                                  "deepy_default": default, "agent_models": catalog,
                                  "mmgp_menu": memory_menu, "deepy_quantization": quantization}))
