# Use Bruhs from an MCP client

In Bruhs desktop on macOS or Linux, open **Agent workflows → MCP workspace connection**. Choose **Enable for this session** or **Enable and reconnect on launch**, then **Copy MCP config**. Paste the config into a trusted local MCP client and restart its server. Keep Bruhs running.

A connected client lists 31 tools. To check access, call `bruhs_read_desktop` with `{"read":{"section":"access"}}`. If you see only 14 tools, the client started a standalone preview without the workspace config. Starting with an invalid connection file fails closed. If the app is closed when the client starts, launch Bruhs and retry.

The copied config points to a private file. Keep it private. Every launch creates a new socket and token. A remembered config can find the new token without copying the config again. **Disable connection** revokes access for all clients using that connection. Re-enabling creates a different config. Desktop session permissions, request IDs, pending desktop actions and desktop undo history reset on disconnect. Local records you already changed stay in the workspace.

## Permissions and review

All clients on the connection share the same permissions. Review the domain grants before enabling access. Local Inbox reads include saved draft text. Chat reads exclude unsent input. Finance and Health require separate Life consent, and Finance changes to existing records require exact amounts to be enabled.

Under **Session permissions**, enable only the extra access you need. Read access shares data immediately. Review access lets a client ask for a change. The user approves each action in Bruhs. The client cannot grant itself access or approve its own requests.

| Goal | How to do it |
| --- | --- |
| Find or create records | Use the domain's read and write tools. Submit an ordered set of creates with `bruhs_propose_workflow`. Check `bruhs_workflow_status` and request review of undo with `bruhs_request_workflow_rollback`. |
| Edit an existing record | Give `bruhs_propose_action` an `update_record` with the exact `target_id` and a `replacement` matching the corresponding creation payload. This replaces editable fields while preserving identity. Requires both domain Read and Write. |
| Delete a record | Use `delete_record` with a domain and ID. Supported targets include tasks, local events, unlinked captures, documents without attachments, meeting notes, standalone local drafts, reminder items, manual USD transactions and workouts. |
| Finish or reopen work | Use `complete` with `completed` true or false for tasks and reminder items. For chat this settles or reopens the thread and preserves its history. |
| Start a conversation | Enable Chat Write and Start chats review. Approving `start_chat` sends a prompt to the current model in a fresh Plan-mode thread. A started turn has a `thread_id`. Read the result with Chat Read after generation finishes. |
| Manage Crew | Read the `crew` section. Use `set_crew_running` with the agent ID to stop or resume an existing agent. |
| Manage settings and integrations | Read `settings` or `integrations`. Use `set_notifications` for in-app thread alerts, `test_integration` for an account check, or `open_connections` to manage credentials in Bruhs. A test can contact the provider. |
| Read connected mail | Enable Inbox Read and Connected mail Read. Use `mailboxes`, then `mail_threads`, then `mail_messages` to read synced Gmail or Outlook mail. Thread search filters the current page by sender and subject. Follow `next_page` even on empty matches. Message pages use `next_offset`. |
| Draft connected mail | Enable Inbox Write and Connected mail review. Select the account in Connected Inbox. Approve `draft_mail` to open a device draft. Send it yourself in Bruhs. |

## Example

Call `bruhs_propose_action` to preview completing a task. Replace the example ID with one returned by `bruhs_read_tasks`.

```json
{
  "action": {
    "type": "complete",
    "domain": "tasks",
    "target_id": "task-1",
    "completed": true
  }
}
```

Submit the same arguments with the additional top-level fields `"dry_run": false` and `"request_id": "finish-task-1"`. Check `bruhs_action_status` with `{"request_id":"finish-task-1"}`. A pending review has changed nothing. For local edits, check both the status and `local_save_confirmed`. Use **Undo** on the review card before dismissing it or disconnecting. If the record has changed, review a fresh proposal. Provider actions cannot be undone.

A request ID identifies a single action in one session. Reuse it only for an identical retry. If a request times out or is cancelled, check its status before trying again. After reconnecting, inspect the workspace first. A cancellation cannot retract an action that already reached Bruhs.

## Development

Build with `cargo build --locked -p bruhs-mcp -p bruhs-desktop`. The desktop app prefers the sibling executable and otherwise uses `bruhs-mcp` on PATH. The server uses newline-delimited stdio and an opt-in private Unix socket. Requests must fit in 64 KiB including framing.

The server implements the [2026-07-28 per-request protocol](https://modelcontextprotocol.io/specification/2026-07-28/basic/versioning) and the older initialize handshake. Use `cargo test --locked -p bruhs-mcp` for transport tests. To validate the built server against the [published protocol schema](https://github.com/modelcontextprotocol/modelcontextprotocol/blob/main/schema/2026-07-28/schema.json), run `python3 scripts/verify-mcp-schema.py /path/to/schema.json` with the Python jsonschema package installed. The probe uses a temporary offline descriptor and never accesses your account.
