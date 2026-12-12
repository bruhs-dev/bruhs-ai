"""Probe the real stdio binary against the upstream 2026-07-28 schema.

Usage: python3 scripts/verify-mcp-schema.py /path/to/schema.json
Requires jsonschema and a debug build of bruhs-mcp. Download schema.json from
https://github.com/modelcontextprotocol/modelcontextprotocol/tree/main/schema/2026-07-28
"""
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

from jsonschema import Draft202012Validator as Schema


def check_desktop_inputs(tools):
    schemas = {t["name"]: Schema(t["inputSchema"]) for t in tools}
    actions = schemas["bruhs_propose_action"]
    reads = schemas["bruhs_read_desktop"]
    examples = {
        "update_record": {"target_id": "a", "replacement": {"type": "create_task", "title": "Title"}},
        "delete_record": {"domain": "calendar", "target_id": "a"},
        "complete": {"domain": "tasks", "target_id": "a", "completed": True},
        "set_crew_running": {"agent_id": "a", "running": False},
        "start_chat": {"title": "Hello", "prompt": "Hi"},
        "draft_mail": {"mailbox_id": "a", "to": "a@example.test", "subject": "Hello", "body": "Hi"},
        "test_integration": {"account_id": "a"},
        "open_connections": {"mail": False},
        "set_notifications": {"in_app": True},
    }
    for kind, fields in examples.items():
        action = {"type": kind, **fields}
        actions.validate({"action": action})
        assert not actions.is_valid({"action": {**action, "approved": True}})
    for name in ("crew", "settings", "access", "integrations", "mailboxes", "mail_threads", "mail_messages"):
        read = {"section": name}
        if name in ("mail_threads", "mail_messages"):
            read["mailbox_id"] = "a"
        if name == "mail_messages":
            read["thread_id"] = "b"
        reads.validate({"read": read})
        assert not reads.is_valid({"read": {**read, "include_private": True}})


def main(schema_path):
    defs = json.loads(Path(schema_path).read_text())["$defs"]

    def check(kind, value):
        Schema({"$defs": defs, "$ref": f"#/$defs/{kind}"}).validate(value)

    meta = {"io.modelcontextprotocol/protocolVersion": "2026-07-28",
            "io.modelcontextprotocol/clientCapabilities": {},
            "io.modelcontextprotocol/clientInfo": {"name": "probe", "version": "1"}}
    binary = Path(os.environ.get("CARGO_TARGET_DIR", "target")) / "debug/bruhs-mcp"
    with tempfile.TemporaryDirectory() as root:
        # A private descriptor pointing to no listener exercises bridge discovery
        # without connecting to a real workspace or sending a proposal.
        file = Path(root) / "connection.json"
        file.write_text(json.dumps({"token": "0" * 64, "socket": str(Path(root) / "offline")}))
        file.chmod(0o600)
        for connected in (False, True):
            env = os.environ.copy()
            env.pop("BRUHS_WORKSPACE_BRIDGE", None)
            if connected:
                env["BRUHS_WORKSPACE_BRIDGE"] = str(file)
            tool = "bruhs_read_desktop" if connected else "bruhs_list_threads"
            requests = [
                ("server/discover", {}, "DiscoverResult"),
                ("tools/list", {}, "ListToolsResult"),
                ("tools/call", {"name": tool, "arguments": {}}, "CallToolResult"),
                ("tools/list", {"_meta": {**meta, "io.modelcontextprotocol/protocolVersion": "2099-01-01"}}, "UnsupportedProtocolVersionError"),
            ]
            lines = [json.dumps({"jsonrpc": "2.0", "id": i, "method": method,
                                 "params": {"_meta": meta, **params}})
                     for i, (method, params, _) in enumerate(requests)]
            run = subprocess.run([binary], input="\n".join(lines) + "\n", text=True,
                                 capture_output=True, env=env, check=True, timeout=15)
            responses = [json.loads(line) for line in run.stdout.splitlines()]
            for i, ((_, _, kind), response) in enumerate(zip(requests, responses, strict=True)):
                assert response["id"] == i
                check("JSONRPCResponse", response)
                check(kind, response.get("result", response))
            tools = responses[1]["result"]["tools"]
            for entry in tools:
                Schema.check_schema(entry["inputSchema"])
            if connected:
                check_desktop_inputs(tools)
            assert bool(responses[2]["result"].get("isError")) == connected
            print(f"{'bridge' if connected else 'standalone'} passed, {len(tools)} tool schemas")


if __name__ == "__main__":
    main(sys.argv[1])
