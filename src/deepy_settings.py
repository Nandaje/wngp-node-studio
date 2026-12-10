"""Expose the installed WanGP Deepy preferences to Studio."""

import json
import os
import sys

from shared.api import init
from shared.deepy import config as d
from shared.prompt_enhancer import config as p
from shared.remote_llm import config as llm
from plugins.configuration import plugin as native
from shared.mcp.skills import SkillStore, USER_SKILLS_DIR
from shared.utils.config_store import read_config, update_config


def text(value):
    if isinstance(value, bool):
        return "true" if value else "false"
    return "" if value is None else str(value)


def field(tab, key, label, value, *, choices=(), kind="text", help=""):
    return {"tab": tab, "key": key, "label": label, "value": text(value), "kind": kind,
            "choices": [(label, text(value)) for label, value in choices], "help": help}


def engine_fields(config, engine, quantization=None, spec=None):
    enhancer = llm.local_enhancer_id(engine, 0)
    if enhancer not in d.DEEPY_QWEN_ENHANCER_IDS:
        return []
    quantizations, quantization, _ = native.prompt_enhancer_quantization_ui_state(
        enhancer, quantization if quantization is not None else config.get("prompt_enhancer_quantization", ""))
    methods, method, counts, count = p.speculative_decoding_ui_state(
        enhancer, quantization, spec if spec is not None else config.get(p.PROMPT_ENHANCER_SPECULATIVE_DECODING_KEY, p.PROMPT_ENHANCER_SPECULATIVE_DECODING_DEFAULT))
    fields = [field("Engine", "prompt_enhancer_quantization", native.prompt_enhancer_quantization_label(enhancer), quantization,
                    choices=quantizations, help="Lower precision saves VRAM and RAM at some cost to quality. Use the highest precision that fits comfortably."),
              field("Engine", "draft_method", "Speculative Decoding", method, choices=methods,
                    help=p.speculative_decoding_info(enhancer)),
              field("Engine", "draft_tokens", "Number of Tokens", count, choices=counts,
                    kind="choice", help="Select a decoding method that supports a draft token count.")]
    if enhancer == getattr(native, "QWEN4_35B_A3B_PROMPT_ENHANCER_ID", None):
        fields.append(field("Engine", d.DEEPY_QWEN4_UNCENSORED_KEY, "Uncensored", config.get(d.DEEPY_QWEN4_UNCENSORED_KEY, True), kind="toggle"))
    if enhancer in getattr(native, "EXPERT_STREAMING_PROMPT_ENHANCER_IDS", ()):
        fields += [field("Engine", key, label, config.get(key, False), kind="toggle") for key, label in [
            (d.DEEPY_ROUTE_TAIL_SKIP_KEY, "Skip Low-Ranked Experts"), (d.DEEPY_FAST_CPU_EXPERTS_KEY, "Faster CPU Experts")]]
    return fields


def snapshot(runtime, config):
    current = llm.resolve_role_engine(config, "deepy")
    engines = list(llm.DEEPY_ENGINE_CHOICES)
    if not any(value == current for _, value in engines):
        label = "Qwen3.8 VL Uncensored 9B (local)" if current == getattr(llm, "ENGINE_QWEN38_9B", None) else current
        engines.insert(0, (label, current))
    mode = d.deepy_mode_from_config(config.get(d.DEEPY_ENABLED_KEY, 0), config.get(d.DEEPY_TYPE_KEY, d.DEEPY_TYPE_DEFAULT))
    compaction = d.normalize_deepy_compaction_type(config.get(d.DEEPY_COMPACTION_TYPE_KEY))
    thinking = d.normalize_deepy_compaction_thinking(config.get(d.DEEPY_COMPACTION_THINKING_KEY))
    context = d.normalize_deepy_context_tokens(config.get(d.DEEPY_CONTEXT_TOKENS_KEY, d.DEEPY_CONTEXT_TOKENS_DEFAULT))
    if mode == d.DEEPY_TYPE_PRIME and not llm.is_remote_engine(current):
        compaction = d.DEEPY_COMPACTION_TYPE_SUMMARIZE
        context = max(context, d.deepy_compaction_min_tokens(compaction, thinking))
    if compaction == d.DEEPY_COMPACTION_TYPE_SUMMARIZE and thinking:
        compaction = d.DEEPY_COMPACTION_CHOICE_THINKING
    cache, exact = d.split_deepy_kv_cache_quantization(d.normalize_deepy_kv_cache_quantization(
        config.get(d.DEEPY_KV_CACHE_QUANTIZATION_KEY, d.DEEPY_KV_CACHE_QUANTIZATION_DEFAULT)))
    access, everywhere = native.deepy_filesystem_ui_state(mode)
    add = lambda key, label, value, **kwargs: field("Engine", key, label, value, **kwargs)
    rows = [
        add("engine", "Deepy / Prompt Enhancer LLM Engine", current, choices=engines),
        add("enhancer_mode", "Prompt Enhancer Usage", config.get("enhancer_mode", 1),
            choices=[("Manual Button Only", 1), ("Manual Button + Automatic on Generation", 0)]),
        add("prompt_enhancer_temperature", "Sampling Temperature", config.get("prompt_enhancer_temperature", 0.6), kind="number", help="0.1–1.5. Higher values increase creativity."),
        add("prompt_enhancer_top_p", "Sampling Top-p", config.get("prompt_enhancer_top_p", 0.9), kind="number", help="0.1–1.0. Higher values increase variety."),
        add("prompt_enhancer_randomize_seed", "Randomize Prompt Enhancer Seed", config.get("prompt_enhancer_randomize_seed", True), kind="toggle"),
        add(d.DEEPY_KV_CACHE_QUANTIZATION_KEY, "KV Cache Quantization", cache, choices=[
            ("Auto", d.DEEPY_KV_CACHE_QUANTIZATION_AUTO), ("Disabled (BF16)", ""), ("INT8", "int8"),
            ("INT8 keys, Q4 values", "int8_q4"), ("Q6 keys and values", "q6"), ("Q6 keys, Q4 values", "q6_q4"),
            ("Q4.1 keys and values", "q4_1"), ("Q4 keys and values", "q4")]),
        add("kv_exact", "Exact Sink and Recent Tokens", exact, choices=[("First page + last 1024", "s1r1024"),
            ("First page + last 256", "s1r256"), ("Last 1024, no first page", "s0r1024"), ("Uniform quantization", "s0r0")]),
        add(d.DEEPY_REPETITION_PENALTY_KEY, "Repetition Penalty", d.normalize_deepy_repetition_penalty(config.get(d.DEEPY_REPETITION_PENALTY_KEY, d.DEEPY_REPETITION_PENALTY_DEFAULT)), choices=[("Disabled", False), ("Enabled", True)]),
        add(d.DEEPY_KEPT_KV_CACHES_KEY, "KV Caches Kept in RAM", d.normalize_deepy_kept_kv_caches(config.get(d.DEEPY_KEPT_KV_CACHES_KEY, d.DEEPY_KEPT_KV_CACHES_DEFAULT)), choices=[("Disabled", 0), ("1", 1), ("2 (recommended)", 2), ("3", 3), ("4", 4)]),
        add("mode", "Deepy", mode, choices=[("Disabled", d.DEEPY_TYPE_DISABLED), ("Deepy Zero", d.DEEPY_TYPE_ZERO), ("Deepy Prime", d.DEEPY_TYPE_PRIME)],
            help="Prime supports multi-step tasks, skills and external tools. Zero uses a compatible local model."),
        add(d.DEEPY_VRAM_MODE_KEY, "Deepy VRAM Loading Mode", d.normalize_deepy_vram_mode(config.get(d.DEEPY_VRAM_MODE_KEY)), choices=[
            ("Unload as soon as possible", d.DEEPY_VRAM_MODE_UNLOAD), ("Unload when WanGP needs VRAM", d.DEEPY_VRAM_MODE_UNLOAD_ON_REQUEST), ("Always loaded in VRAM", d.DEEPY_VRAM_MODE_ALWAYS_LOADED)]),
        add(d.DEEPY_CONTEXT_TOKENS_KEY, "Context Window Tokens", context, kind="number", help=f"{d.DEEPY_CONTEXT_TOKENS_MIN:,}–256,000 tokens. Larger contexts use more VRAM."),
        add(d.DEEPY_COMPACTION_TYPE_KEY, "Compaction Type When Context is Full", compaction, choices=[
            ("Discard Oldest Entries", d.DEEPY_COMPACTION_TYPE_DISCARD),
            (f"Summarize ({d.DEEPY_COMPACTION_SUMMARIZE_MIN_TOKENS:,}+ tokens)", d.DEEPY_COMPACTION_TYPE_SUMMARIZE),
            (f"Summarize with Thinking ({d.DEEPY_COMPACTION_THINKING_MIN_TOKENS:,}+ tokens)", d.DEEPY_COMPACTION_CHOICE_THINKING)]),
        add(d.DEEPY_FAST_CONTEXT_READING_KEY, "Faster Context Reading", config.get(d.DEEPY_FAST_CONTEXT_READING_KEY, False), kind="toggle"),
        field("Filesystem", d.DEEPY_ALLOW_READ_FILE_SYSTEM_KEY, access["label"], d.normalize_deepy_file_system_access(config.get(d.DEEPY_ALLOW_READ_FILE_SYSTEM_KEY)), choices=access["choices"], help=access["info"]),
        field("Filesystem", d.DEEPY_FILE_SYSTEM_PATHS_KEY, "Additional Filesystem Folders", "\n".join(d.normalize_deepy_file_system_paths(config.get(d.DEEPY_FILE_SYSTEM_PATHS_KEY))), kind="multiline", help="One folder per line. Quote paths with spaces. An alias can follow the path."),
        field("Filesystem", d.DEEPY_READ_EVERYWHERE_KEY, everywhere["label"], d.normalize_deepy_read_everywhere(config.get(d.DEEPY_READ_EVERYWHERE_KEY)), kind="toggle", help=everywhere["info"]),
        field("Guidance", d.DEEPY_PRIME_CUSTOM_SYSTEM_PROMPT_KEY, "Deepy Prime User Guidance", d.normalize_deepy_prime_guidance(config.get(d.DEEPY_PRIME_CUSTOM_SYSTEM_PROMPT_KEY, d.DEEPY_PRIME_GUIDANCE_DEFAULT)), kind="multiline"),
        field("Guidance", d.DEEPY_ZERO_CUSTOM_SYSTEM_PROMPT_KEY, "Deepy Zero Custom System Prompt", config.get(d.DEEPY_ZERO_CUSTOM_SYSTEM_PROMPT_KEY, ""), kind="multiline"),
        field("MCP Servers", d.DEEPY_PRIME_MCP_SERVERS_KEY, "External MCP Servers (JSON)",
              json.dumps(config.get(d.DEEPY_PRIME_MCP_SERVERS_KEY, {}), indent=2), kind="multiline",
              help="Enter servers keyed by name. WanGP accepts stdio, SSE and streamable HTTP transports."),
        field("MCP Servers", d.DEEPY_MCP_AUTO_DISCOVER_PATHS_KEY, "Allow Searching for Changed MCP Executable Paths", d.normalize_deepy_mcp_auto_discover_paths(config.get(d.DEEPY_MCP_AUTO_DISCOVER_PATHS_KEY)), kind="toggle"),
        field("Python", d.DEEPY_PYTHON_SANDBOX_KEY, "Enable Python Sandbox", d.normalize_deepy_python_sandbox(config.get(d.DEEPY_PYTHON_SANDBOX_KEY, d.DEEPY_PYTHON_SANDBOX_DEFAULT)) == "enabled", kind="toggle"),
        field("Python", "app_development", "App Development (Advanced)", d.normalize_python_apps(config.get(d.PYTHON_APPS_KEY))["development"], choices=[("Off", "off"), ("Web Apps", "apps")]),
        field("Internet Access", d.DEEPY_WEB_SEARCH_KEY, "Enable Web Search", d.normalize_deepy_web_search(config.get(d.DEEPY_WEB_SEARCH_KEY, d.DEEPY_WEB_SEARCH_DEFAULT)) == "enabled", kind="toggle"),
        field("Transcription", d.DEEPY_ADVANCED_TRANSCRIPTION_KEY, "Transcription Model", d.normalize_deepy_advanced_transcription(config.get(d.DEEPY_ADVANCED_TRANSCRIPTION_KEY)), choices=d.DEEPY_ADVANCED_TRANSCRIPTION_CHOICES),
        field("Transcription", d.DEEPY_TRANSCRIPTION_TERMS_KEY, "Names and Jargon (optional)", config.get(d.DEEPY_TRANSCRIPTION_TERMS_KEY, ""), kind="multiline"),
    ]
    variants = {engine: engine_fields(config, engine) for _, engine in engines}
    for engine, fields in variants.items():
        quant = next((item for item in fields if item["key"] == "prompt_enhancer_quantization"), None)
        if quant:
            quant["dependent"] = {value: engine_fields(config, engine, quantization=value)[1:] for _, value in quant["choices"]}
            for quant_value, option in quant["dependent"].items():
                method = option[0]
                method["dependent"] = {value: engine_fields(config, engine, quantization=quant_value, spec=value)[2:3]
                                       for _, value in method["choices"]}
    skills = [{"name": entry["name"], "detail": entry.get("problem", entry.get("description", ""))}
              for entry in SkillStore(USER_SKILLS_DIR).scan()]
    servers = [{"name": name, "detail": server.get("transport", "stdio")}
               for name, server in config.get(d.DEEPY_PRIME_MCP_SERVERS_KEY, {}).items() if isinstance(server, dict)]
    port = int(runtime.args.server_port or 0) or int(os.environ.get("SERVER_PORT", "7860"))
    return {"fields": rows, "variants": variants, "skills": skills, "servers": servers,
            "url": f"http://127.0.0.1:{port}", "can_save": not runtime.args.lock_config}


def config_updates(runtime, config, draft):
    form = snapshot(runtime, config)
    fields = {row["key"]: row for row in form["fields"]}
    engine = draft.get("engine", fields["engine"]["value"])
    if engine not in form["variants"]:
        raise ValueError("Choose a WanGP Deepy engine.")
    mode = draft.get("mode", fields["mode"]["value"])
    if mode not in (d.DEEPY_TYPE_DISABLED, d.DEEPY_TYPE_ZERO, d.DEEPY_TYPE_PRIME):
        raise ValueError("Choose a Deepy mode.")
    enhancer = llm.local_enhancer_id(engine, 0)
    remote = llm.is_remote_engine(engine)
    updates = {}
    if "engine" in draft:
        updates[llm.LLM_CONFIG_KEY] = {**llm.normalize_llm_config(config), "deepy": engine}
        if not remote:
            updates["enhancer_enabled"] = enhancer
    if "mode" in draft:
        updates.update({d.DEEPY_ENABLED_KEY: int(mode != d.DEEPY_TYPE_DISABLED), d.DEEPY_TYPE_KEY: mode if mode != d.DEEPY_TYPE_DISABLED else d.normalize_deepy_type(config.get(d.DEEPY_TYPE_KEY))})
    if mode != d.DEEPY_TYPE_DISABLED:
        if remote and mode != d.DEEPY_TYPE_PRIME:
            raise ValueError("External engines require Deepy Prime.")
        if not remote and enhancer not in d.DEEPY_QWEN_ENHANCER_IDS:
            raise ValueError("Choose a compatible local model for Deepy.")
        if not remote:
            compact = draft.get(d.DEEPY_COMPACTION_TYPE_KEY, fields[d.DEEPY_COMPACTION_TYPE_KEY]["value"])
            thinking = compact == d.DEEPY_COMPACTION_CHOICE_THINKING
            context = int(draft.get(d.DEEPY_CONTEXT_TOKENS_KEY, fields[d.DEEPY_CONTEXT_TOKENS_KEY]["value"]))
            if not d.DEEPY_CONTEXT_TOKENS_MIN <= context <= 256000:
                raise ValueError("Context Window Tokens is outside WanGP’s supported range.")
            _, compact, context = d.validate_deepy_version_config(mode, compact, context, enhancer, compaction_thinking=thinking)
            if any(key in draft for key in ("mode", "engine", d.DEEPY_CONTEXT_TOKENS_KEY, d.DEEPY_COMPACTION_TYPE_KEY)):
                updates.update({d.DEEPY_CONTEXT_TOKENS_KEY: context, d.DEEPY_COMPACTION_TYPE_KEY: compact, d.DEEPY_COMPACTION_THINKING_KEY: thinking})
    quant, method, tokens = "prompt_enhancer_quantization", "draft_method", "draft_tokens"
    variants = engine_fields(config, engine, draft.get(quant), draft.get(method))
    if variants:
        fields.update({item["key"]: item for item in variants})
        if "engine" in draft or quant in draft:
            updates[quant] = fields[quant]["value"]
        if any(key in draft for key in ("engine", quant, method, tokens)):
            _, selected, _, count = p.speculative_decoding_ui_state(enhancer, fields[quant]["value"], fields[method]["value"], draft.get(tokens))
            updates[p.PROMPT_ENHANCER_SPECULATIVE_DECODING_KEY] = p.validate_prompt_enhancer_speculative_decoding(enhancer, p.speculative_decoding_config(selected, count))
    if d.DEEPY_KV_CACHE_QUANTIZATION_KEY in draft or "kv_exact" in draft:
        updates[d.DEEPY_KV_CACHE_QUANTIZATION_KEY] = d.join_deepy_kv_cache_quantization(
            draft.get(d.DEEPY_KV_CACHE_QUANTIZATION_KEY, fields[d.DEEPY_KV_CACHE_QUANTIZATION_KEY]["value"]), draft.get("kv_exact", fields["kv_exact"]["value"]))
    special = {"engine", "mode", quant, method, tokens, "kv_exact", d.DEEPY_KV_CACHE_QUANTIZATION_KEY, d.DEEPY_CONTEXT_TOKENS_KEY, d.DEEPY_COMPACTION_TYPE_KEY}
    for key, value in draft.items():
        item = fields.get(key)
        if key in special or item is None:
            continue
        if item["choices"] and value not in {choice for _, choice in item["choices"]}:
            raise ValueError(f"Select a valid value for {item['label']}.")
        if key in ("prompt_enhancer_temperature", "prompt_enhancer_top_p"):
            value = float(value)
            if not 0.1 <= value <= (1.5 if key.endswith("temperature") else 1.0):
                raise ValueError(f"{item['label']} is outside WanGP’s supported range.")
        elif key == d.DEEPY_FILE_SYSTEM_PATHS_KEY:
            value = d.normalize_deepy_file_system_paths(value)
            d.parse_deepy_file_system_paths(value)
        elif key == d.DEEPY_PRIME_CUSTOM_SYSTEM_PROMPT_KEY:
            value = d.normalize_deepy_prime_guidance(value)
        elif key == d.DEEPY_PRIME_MCP_SERVERS_KEY:
            value = d.normalize_deepy_prime_mcp_servers(value)
        elif key == "app_development":
            updates[d.PYTHON_APPS_KEY] = {**d.normalize_python_apps(config.get(d.PYTHON_APPS_KEY)), "development": value}
            continue
        elif key in (d.DEEPY_PYTHON_SANDBOX_KEY, d.DEEPY_WEB_SEARCH_KEY):
            value = "enabled" if value == "true" else "disabled"
        elif item["kind"] == "toggle" or key == d.DEEPY_REPETITION_PENALTY_KEY:
            value = value == "true"
        elif key in ("enhancer_mode", d.DEEPY_KEPT_KV_CACHES_KEY):
            value = int(value)
        updates[key] = value
    return updates


if __name__ == "__main__":
    request = json.load(sys.stdin)
    session = init(console_output=False)
    try:
        runtime = session._ensure_runtime().module
        try:
            if request.get("draft"):
                if runtime.args.lock_config:
                    raise ValueError("Configuration is locked in WanGP.")
                persisted = read_config(runtime.server_config_filename)
                updates = config_updates(runtime, {**runtime.server_config, **persisted}, request["draft"])
                if not request.get("validate_only"):
                    update_config(persisted, runtime.server_config_filename, updates)
                    runtime.server_config.update(persisted)
            result = snapshot(runtime, runtime.server_config)
            if request.get("validate_only"):
                result["validated"] = updates
        except (TypeError, ValueError, OSError) as exc:
            result = {"error": str(exc)}
    finally:
        session.close()
    print("WNGP_RESULT=" + json.dumps(result))
