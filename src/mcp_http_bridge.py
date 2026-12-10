"""Relay Studio's line-delimited MCP transport to a local WanGP HTTP server."""

import json
import sys

import anyio
import httpx
from mcp.client.streamable_http import streamable_http_client
from mcp.shared.message import SessionMessage
from mcp.types import JSONRPCMessage


async def run(port):
    url = f"http://127.0.0.1:{port}/mcp"
    pending = set()
    async with httpx.AsyncClient(timeout=httpx.Timeout(600.0, connect=5.0), trust_env=False) as client:
        async with streamable_http_client(url, http_client=client) as (responses, requests, _):
            async with anyio.create_task_group() as tasks:
                async def read_stdin():
                    while line := await anyio.to_thread.run_sync(sys.stdin.buffer.readline, abandon_on_cancel=True):
                        payload = json.loads(line)
                        if "method" in payload and "id" in payload:
                            pending.add(payload["id"])
                        await requests.send(SessionMessage(JSONRPCMessage.model_validate(payload)))
                    tasks.cancel_scope.cancel()

                tasks.start_soon(read_stdin)
                async for item in responses:
                    if isinstance(item, Exception):
                        for request_id in pending:
                            print(json.dumps({"jsonrpc": "2.0", "id": request_id,
                                              "error": {"code": -32000, "message": str(item)}}), flush=True)
                        break
                    payload = item.message.model_dump(by_alias=True, exclude_none=True)
                    if "method" not in payload:
                        pending.discard(payload.get("id"))
                    print(json.dumps(payload), flush=True)
                tasks.cancel_scope.cancel()


anyio.run(run, int(sys.argv[1]))
