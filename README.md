<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="assets/parachute/logo-dark.png">
    <img src="assets/parachute/logo-light.png" alt="Parachute" width="360">
  </picture>
</p>

<p align="center"><b>A voice and screen agent for Windows, with any model.</b></p>

Parachute sees your screen, understands what you ask and does it in your apps: it clicks, types, scrolls and shows you where things are. You pick the model, in the cloud or running on your own PC. It asks before anything you cannot undo, and pressing **Esc twice** stops everything.

> **In development.** The terminal client works today in dry-run, guide and background mode. The Windows app (tray, consent screens, drawing on screen, drive mode) is being built now: the [plan](docs/windows-phase1-plan.md) and the [progress log](docs/windows-progress.md) are public.

## What it does

- **Any model.** OpenAI, Anthropic, Google Gemini, OpenRouter, DeepSeek, or a local one through Ollama, LM Studio or vLLM. A scripted demo model runs with no key at all.
- **Works beside you.** In background mode it acts inside one app while your pointer stays where it is.
- **Shows as well as does.** Guide mode answers "how do I...?" and never clicks or types.
- **Fast.** Each command runs as soon as the model has written its line. "Scroll down" or "next tab" need no model at all.
- **Private by choice.** Share the whole screen or one app only. Password managers are blacked out. There is no telemetry.
- **Open to other agents.** An MCP server lets Claude Code, Codex or Cursor use it through the same safety gate.

## Build it on Windows

There is no Parachute download yet. You need Rust 1.98.1, the Visual Studio Build Tools, Python 3.12 and [uv](https://docs.astral.sh/uv/). From the project folder:

```powershell
uv venv --python 3.12 .venv
uv pip install --python .venv\Scripts\python.exe -e ".[dev]"
cargo build --locked --manifest-path clients/Cargo.toml -p freefall-windows

# a dry run with the demo model: no key, nothing leaves this PC
.venv\Scripts\parachute.exe run --provider fake:demo --decider local --text hi
```

> **Security:** Parachute has no official downloads yet. When it does, the only official downloads will be the assets on [this repository's releases page](https://github.com/villgass77888/parachute/releases), each listed in a `SHA256SUMS` file. Anything else that offers a Parachute installer is not ours: please report a look-alike in the [issues](https://github.com/villgass77888/parachute/issues).

## How it is built

```mermaid
flowchart LR
    A[Windows client, Rust<br/>capture, input, consent] -->|frames, text| B[Brain, local<br/>planner and safety gate]
    B -->|one command per line| A
    B <--> M[The model you pick]
    U[You: Esc twice] -.->|stops everything| A
```

| Part | Where | What it does |
|---|---|---|
| Windows client | `clients/windows` | captures the screen, reads and acts through UI Automation, watches for Esc twice |
| Shared client core | `clients/core`, `clients/protocol` | the session, consent, privacy masks and the last safety checks before input |
| Brain | `src/freefall` | plans with the model and passes every command through the safety gate |
| Protocol | `protocol` | the messages between them, as a schema both sides are tested against |

The client and the brain talk over a WebSocket on your own PC.

## Four modes

| Mode | What it does | Your pointer |
|---|---|---|
| Dry-run (default) | says what it would do and posts nothing | untouched |
| Guide | explains and points, never acts | untouched |
| Background | acts inside the one app you pick | untouched |
| Drive | uses the real mouse and keyboard; not switched on yet on Windows | moves; touch it to take over |

## Safety

- **Consent first.** Before the first frame, the client names every hosted service that would get your screen and sends nothing until you agree. A new service asks again.
- **It asks before what you cannot undo.** Sending, deleting, buying, paying and entering credentials ask first. No answer means no.
- **Esc twice stops everything** within one second and lets go of any key or button it holds.
- **Passwords stay out.** Password field values are never read or sent, and typed text is never written to a log, only its length.
- **Keys stay with you.** They are read from the environment and never written to files or logs.

What is sent, to whom and how often: [What leaves your computer](docs/guide.md#what-leaves-your-computer). To report a vulnerability, see [SECURITY.md](SECURITY.md).

## More

- [Guide](docs/guide.md): the [command line](docs/guide.md#command-line), [models](docs/guide.md#use-any-model), [Live mode](docs/guide.md#live-mode-preview), [other agents (MCP)](docs/guide.md#use-it-from-other-agents-mcp) and the [command grammar](docs/guide.md#command-grammar).
- [Voice that stays on your Mac](docs/guide.md#voice-that-stays-on-your-mac) or PC, with a local Whisper server.
- [Benchmarks](BENCHMARKS.md) and how to [contribute](CONTRIBUTING.md).
- The look: emerald, white and a little ember, in [assets/parachute](assets/parachute).

## License and credit

MIT, see [LICENSE](LICENSE). Parachute is an independent project that began from [Freefall](https://github.com/walidboulanouar/freefall), also MIT. Thanks to its contributors.
