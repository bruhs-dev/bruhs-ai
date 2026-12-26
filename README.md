# bruhs

bruhs is your digital brain: AI agents for your code and everything else, on
macOS, Windows, and Linux. Coding threads, tasks, notes, calendar, mail, people,
and meetings share one local-first, keyboard-native desktop app backed by a local
Rust server.

Agents run through the CLIs you already use — Claude Code, Codex, Cursor,
Antigravity, Grok, or OpenCode — with your own logins and configuration. Your
data stays on your machine.

## Install

Download the latest build from [bruhs.ai/download](https://bruhs.ai/download)
(or [GitHub Releases](https://github.com/bruhs-dev/bruhs-ai/releases/latest)):

- **macOS (Apple silicon, macOS 13+)** — Open the signed `.dmg` and drag Bruhs to Applications. Updates automatically from Settings.
- **Windows (x64)** — Run `Bruhs-Windows-x64-Setup.exe`. Install the [WebView2 Runtime](https://developer.microsoft.com/microsoft-edge/webview2/) and [Visual C++ x64 runtime](https://aka.ms/vc14/vc_redist.x64.exe) if needed.
- **Ubuntu 24.04 (x64)** — Run `sudo apt install ./Bruhs-Linux-x64.deb`.

Or copy this prompt into your AI agent to download and verify it for you:

```text
Install bruhs from https://github.com/bruhs-dev/bruhs-ai/releases/latest. Detect my OS and CPU architecture, download the matching release package and SHA256SUMS (macOS arm64 DMG, Windows x64 Setup EXE, or Ubuntu 24.04 x64 .deb), verify the SHA-256 checksum, and walk me through installing it. If no prebuilt package matches my machine, offer to build from source instead.
```

Sign in to Claude Code (`claude auth login`) or Codex (`codex login`) first —
bruhs runs the CLIs you have.

## What it does

- **Agent threads & workbench.** Chat to implementation with diffs, terminal (`⌘J`), preview pane (`⌘⇧J`), worktrees, background runs, handoffs, and [MCP](crates/bruhs-mcp/README.md).
- **Today, tasks & calendar.** `⌘⇧Y` combines your schedule, focus blocks, triage, and follow-ups; optional read-only Google Calendar sync.
- **Meetings.** Local mic and macOS call audio recording, on-device Whisper transcription, speaker matching, summaries, and transcript chat.
- **People, knowledge & capture.** Profiles, notes, quick capture (`⌘⇧Space`), global search (`⌘⇧F`), and command bar (`⌘K`).
- **Life.** Local finance ledger and health journal, excluded from agents unless you opt in.
- **Workflows & reactive agents.** Reviewed cross-domain plans with undo and per-domain read/write permissions.
- **Local-first & private.** Data stays in your app data directory, the server only listens on loopback, secrets live in the OS keychain, and update checks are optional.

## Run from source

Requires the Rust toolchain in `rust-toolchain.toml` and a signed-in agent CLI
(`claude` or `codex`).

```sh
git clone https://github.com/bruhs-dev/bruhs-ai && cd bruhs-ai
scripts/dev.sh
```

`scripts/dev.sh` starts the capture daemon (`:3002`), API server (`:3001`), and
desktop app with unified logs; `Ctrl-C` stops all three. See
[CONTRIBUTING.md](CONTRIBUTING.md#layout) for individual client commands (Peel
default and GPUI fallback).

## Architecture

| Crate | What it does |
|---|---|
| [`crates/bruhs-server/`](crates/bruhs-server/) | Axum API; proxies the capture daemon |
| [`crates/bruhs-models/`](crates/bruhs-models/) | Types, wire formats and pure logic shared across crates (WASM-safe) |
| [`crates/bruhs-connect/`](crates/bruhs-connect/) | Private QUIC streams and an [optional authenticated relay](deploy/relay/README.md) for paired mobile clients |
| [`crates/bruhs-sync/`](crates/bruhs-sync/) | Bounded snapshots, UTF-8 changes, reconnect checkpoints and live response validation |
| [`crates/bruhs-terminal/`](crates/bruhs-terminal/) | Read-only text projection of the active terminal |
| [`crates/bruhs-core/`](crates/bruhs-core/) | Native app logic: [agent providers](crates/bruhs-core/src/agent/providers.rs), threads, tasks, meetings, git, and terminal |
| [`crates/bruhs-capture/`](crates/bruhs-capture/) | Capture daemon: audio, transcription, diarization |
| [`crates/bruhs-sherpa/`](crates/bruhs-sherpa/) | Speaker embeddings for the capture daemon, from sherpa-onnx's C API (macOS) |
| [`crates/peel/`](crates/peel/README.md) | Rust UI framework with a portable core and native desktop and iOS backends |
| [`crates/bruhs-peel/`](crates/bruhs-peel/README.md) | Peel desktop chat and offline workspace views, companion views and desktop reference checks |
| [`crates/bruhs-ui/`](crates/bruhs-ui/) | Shared design tokens, Peel controls, documents and composer logic, plus optional GPUI controls |
| [`crates/bruhs-desktop/`](crates/bruhs-desktop/) | [Peel desktop](crates/bruhs-peel/README.md#desktop-chat) with shared provider transport and GPUI fallback |
| [`crates/bruhs-mobile/`](crates/bruhs-mobile/README.md) | Peel iOS companion for paired threads with GPUI fallback |
| [`crates/bruhs-mobile-client/`](crates/bruhs-mobile-client/) | Shared pairing, transport, command recovery and secure-storage protocol |
| [`crates/bruhs-device/`](crates/bruhs-device/) | Mobile platform services for Keychain, camera, attachments and offline speech |
| [`crates/bruhs-mcp/`](crates/bruhs-mcp/) | MCP server over stdio |
| [`site/`](site/) | The bruhs.ai landing page |
| [`bench/`](bench/) | Task benchmark across agent harnesses; see [results](bench/RESULTS.md) |

Styled with the [bruhs design system](https://design.bruhs.dev/llms.txt).

## Contributing

See [CONTRIBUTING.md](CONTRIBUTING.md) for checks, code rules, and how releases
are cut.

## License

[MIT](LICENSE). Third-party components keep their own licenses; the app ships
them in `THIRD_PARTY_LICENSES`.
