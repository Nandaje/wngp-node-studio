"""Local MCP bridge for the three Agent Assistant providers."""

import contextlib
import os
from pathlib import Path
import subprocess
import sys

from mcp.server.fastmcp import FastMCP

provider, script, studio_root = sys.argv[1:]
mcp = FastMCP("WNGP Node Studio Agent")


def ask_deepy(prompt, model, quantization):
    with contextlib.redirect_stdout(sys.stderr):
        from shared.api import init
        from shared.deepy import chat, cli, config
        from shared.remote_llm import config as engines

        runtime = init(root=Path(script).parent, console_output=False)._ensure_runtime()
        deps = runtime.module._deepy_runtime_deps()
        settings = deps.get_server_config()
        original_engine = engines.resolve_role_engine(settings, "deepy")
        if model:
            choices = {engine for _, engine in engines.DEEPY_ENGINE_CHOICES}
            choices.add(original_engine)
            if model not in choices:
                raise ValueError(f"WanGP does not offer the selected Deepy model: {model}")
            settings[engines.LLM_CONFIG_KEY] = {
                **engines.normalize_llm_config(settings), "deepy": model,
            }
        engine = model or original_engine
        if quantization or (engine != original_engine and not engines.is_remote_engine(engine)):
            from plugins.configuration import plugin
            from shared.prompt_enhancer import config as enhancer_config

            enhancer = engines.local_enhancer_id(engine, 0)
            previous = engines.local_enhancer_id(original_engine, 0)
            quant_key = "prompt_enhancer_quantization"
            current = plugin.quantization_after_engine_switch(previous, enhancer, settings.get(quant_key, ""))
            choices, default, visible = plugin.prompt_enhancer_quantization_ui_state(enhancer, current)
            if quantization and (not visible or quantization not in {value for _, value in choices}):
                raise ValueError("This quantization is unavailable for the selected WanGP Deepy model.")
            settings["enhancer_enabled"] = enhancer
            if visible:
                settings[quant_key] = quantization or default
                key = enhancer_config.PROMPT_ENHANCER_SPECULATIVE_DECODING_KEY
                _, method, _, tokens = enhancer_config.speculative_decoding_ui_state(enhancer, settings[quant_key], settings.get(key))
                settings[key] = enhancer_config.speculative_decoding_config(method, tokens)
        if (settings.get(config.DEEPY_TYPE_KEY) == config.DEEPY_TYPE_PRIME
                and settings.get(config.DEEPY_COMPACTION_TYPE_KEY) == config.DEEPY_COMPACTION_TYPE_DISCARD):
            # This process is dedicated to the Studio turn. Reconcile old Prime
            # preferences in memory and let WanGP validate the remaining settings.
            settings[config.DEEPY_COMPACTION_TYPE_KEY] = config.DEEPY_COMPACTION_TYPE_SUMMARIZE
            settings[config.DEEPY_CONTEXT_TOKENS_KEY] = max(
                config.normalize_deepy_context_tokens(settings.get(config.DEEPY_CONTEXT_TOKENS_KEY)),
                config.deepy_compaction_min_tokens(
                    config.DEEPY_COMPACTION_TYPE_SUMMARIZE,
                    settings.get(config.DEEPY_COMPACTION_THINKING_KEY),
                ),
            )
        config.set_deepy_runtime_config(settings)
        if not deps.controller.is_available():
            raise RuntimeError(deps.controller.requirement_error_text())
        assistant = cli.DeepyCliSession(deps)
        create_tools = deps.controller.create_tools

        def planning_tools(*args, **kwargs):
            tools = create_tools(*args, **kwargs)
            tools.get_tool_schemas = lambda: []
            tools.call = lambda *_args, **_kwargs: {"error": "Use the Studio workflow proposal format."}
            return tools

        deps.controller.create_tools = planning_tools
        assistant.ask(prompt)
        answers = [
            chat.get_message_content(assistant._session, message["id"]).strip()
            for message in assistant._session.chat_transcript
            if message.get("role") == "assistant" and message.get("id")
        ]
    if not any(answers):
        raise RuntimeError("Deepy returned no answer. Check the Deepy model settings in WanGP.")
    return "\n\n".join(filter(None, answers))


@mcp.tool()
def ask_agent(prompt: str, model: str = "", quantization: str = "") -> str:
    """Ask the selected assistant about the WNGP Node Studio workflow."""
    if provider == "deepy":
        return ask_deepy(prompt, model, quantization)

    if provider == "codex":
        command = ["codex", "-a", "never", "exec", "--sandbox", "read-only",
                   "--skip-git-repo-check", "--ephemeral", "-"]
        input_text = prompt
    elif provider == "antigravity":
        command = ["agy", "--mode", "plan", "-p", prompt]
        input_text = ""
    else:
        raise ValueError(f"Unknown provider: {provider}")

    try:
        result = subprocess.run(
            command, cwd=studio_root, input=input_text, capture_output=True,
            encoding="utf-8", errors="replace", timeout=540,
            creationflags=subprocess.CREATE_NO_WINDOW if os.name == "nt" else 0,
        )
    except FileNotFoundError as error:
        raise RuntimeError(f"Install and sign in to the {command[0]} CLI, then make it available on PATH.") from error
    if result.returncode:
        raise RuntimeError(result.stderr.strip()[-1500:] or f"{command[0]} exited with status {result.returncode}.")
    answer = result.stdout.strip()
    if not answer:
        raise RuntimeError(f"{command[0]} returned no answer.")
    return answer


if __name__ == "__main__":
    sys.path.insert(0, str(Path(script).parent))
    mcp.run(transport="stdio")
