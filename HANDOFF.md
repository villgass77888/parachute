> **Read this first (added 24 December 2026, after Phase 0).** The text below is
> the original handoff; only the owner's name was taken out. Phase 0 checked it against the tree and
> found corrections: see "Corrections to HANDOFF.md" in
> `docs/windows-progress.md`. Where the two disagree, `docs/windows-progress.md`
> and `docs/windows-phase1-plan.md` are right.

# Freefall for Windows, Rust-first: handoff for Claude Code

This file gives a new Claude Code session everything it needs to continue the work. Put it in the root of your Freefall fork and keep it there. You can also rename it to `CLAUDE.md` so Claude Code loads it automatically.

---

## 1. Goal

Make Freefall (https://github.com/walidboulanouar/freefall, MIT, v0.3.0, analysed at commit `9c4912d`, 23 Dec 2026) work on Windows as fully as it does on macOS:

- **Feature parity with the Mac app:** tray app, voice, the drive, background, guide and dry-run modes, on-screen pointing and drawing, live mode, and the MCP server.
- **Windows-native architecture:** Windows.Graphics.Capture, UI Automation, SendInput, WASAPI, Credential Manager, Direct2D/DirectComposition overlays.
- **Rust nearly everywhere:** move the Python brain to Rust so the installer ships without Python and stays small.
- **Accuracy close to the Mac version** across real Windows apps, proven with benchmarks on real PCs rather than assumed.

Owner: the project owner (Windows PC). He will run models through **Claude, OpenAI, Gemini, and a local model** (Ollama / LM Studio through the OpenAI-compatible API). All four must work.

---

## 2. What already exists (don't rebuild it)

The repo is a monorepo. **The Windows client is already Rust** and uses the correct native APIs.

| Part | Language | Size | Status |
|---|---|---|---|
| `app/`: macOS client (Swift menu-bar app) | Swift | ~38k lines incl. tests | Complete. This is the reference for parity |
| `src/freefall/`: the brain (planner, providers, safety, server) | Python | ~31k lines (+ ~50k in tests) | Complete. Ships inside every installer |
| `clients/protocol`: wire contract + `protocol/freefall-protocol.v1.json` | Rust + JSON Schema | — | Complete |
| `clients/core`: session, safety, privacy, consent, fakes | Rust | ~8k | Complete, shared by Windows and Linux |
| `clients/windows`: Windows backends + `freefall-windows` CLI | Rust | ~7.2k | Works headless. Gaps below |
| `clients/linux` | Rust | ~7.5k | Preview |
| `clients/brain/gate`: safety gate deny/key rules (phase 1 of the Rust brain) | Rust | ~5k | Done |
| `clients/brain/lines`: command-line grammar, keys, draw lines (phase 2a) | Rust | ~4k | Done |
| `clients/brain/pycompat`: Python `str`/`re` semantics for parity | Rust | ~0.7k | Done |

What the Windows client already does (`clients/windows/README.md` has the full table):
- **Capture:** Windows.Graphics.Capture (monitor + per-window), D3D11 staging readback, WIC JPEG, password-manager windows blacked out, Private mode (binding to one pid + creation time, failing closed).
- **Accessibility:** `IUIAutomation` with cached subtree requests, secure fields never read.
- **Background acting:** UIA patterns (Invoke, Toggle, SelectionItem, ExpandCollapse, Value) and posted messages. The pointer never moves.
- **Drive acting:** `SendInput` tagged with `EVENT_TAG`, paced typing, modifier guard, held-key tracking. **Built and fake-tested, but refused at runtime** (`clients/core/src/runner.rs`, `TODO(drive)`).
- **Kill switch:** `WH_KEYBOARD_LL` / `WH_MOUSE_LL` on their own thread, Esc twice, takeover.
- **DPI:** per-monitor v2. **Only the primary monitor** in full-screen mode, and a session sticks to one monitor.
- **Packaging:** `packaging/build-msi.ps1` (WiX 5), unsigned, bundles python.org Python for the brain.

### Gaps compared with macOS (the actual work)
1. No desktop app: no tray, hotkey, settings, consent UI or overlay. CLI only.
2. Drive mode disabled. It needs a consent flow, then must be run on a real desktop.
3. Drawing and pointing overlay not built on Windows (`TODO(draw)` in `clients/core/src/lines.rs`).
4. No voice in the Windows client (microphone, VAD, STT).
5. Multi-monitor: primary only.
6. Keys live in the macOS Keychain. Windows needs Credential Manager.
7. Never run on real PCs, only on GitHub's `windows-latest` runner.
8. The installer ships Python, so it's heavy, and the MSI is unsigned, so SmartScreen warns.
9. Esc twice can't reach Freefall while an elevated (admin) window has focus.

---

## 3. Facts to keep straight

- **Rust won't make the agent itself much faster.** Step latency is dominated by model round trips (often 1 to 8 s). Rust gains: no bundled Python (installer drops from roughly 100+ MB to an estimated ~15–30 MB), lower idle RAM, faster startup, one binary, and memory safety in code that posts input.
- **Accuracy depends on perception, not language.** It depends on (a) the model, (b) how much UIA each app exposes, and (c) the fallbacks when UIA is missing. Spend the effort on §5.3 and on benchmarks.
- **Keep the safety design.** Every rule in `clients/MONOREPO.md` ("Rules every client keeps") and the brain's safety gate must survive the port unchanged or get stricter: dry-run by default, confirmation before sends, deletes, purchases, payments and credentials, password fields never read, Esc twice, takeover, Private-mode fail-closed, egress and redaction.

---

## 4. Target architecture (Windows)

```
┌──────────────────────────── freefall.exe (one Rust process) ─────────────────────────────┐
│                                                                                        │
│  UI layer                          Brain (Rust, in-process)          Client (existing)   │
│  ─────────                         ────────────────────────          ─────────────────   │
│  Tray (Shell_NotifyIconW)          planner loop  ◄── providers        capture  (WGC)      │
│  Global hotkey (RegisterHotKey)    decision model    Anthropic        UIA tree (uia.rs)   │
│  Consent / settings (Slint)        safety gate ✔     OpenAI Responses act: background     │
│  Overlay: pointer, draw, guide     lines ✔           Gemini           act: drive (SendIn) │
│   (layered topmost window,         redact / egress   OpenAI-compat    hooks / kill switch │
│    Direct2D + DirectComposition)   task list         (Ollama, LM      OCR fallback (new)  │
│  Voice: WASAPI → VAD → STT         routines           Studio, OpenRouter)                 │
│                                    live mode (realtime WS)                                │
│                                                                                        │
│      in-process channel (same protocol types as freefall-protocol)                      │
└──────────────┬─────────────────────────────────────────────────────────────────────────┘
               │ optional: ws://127.0.0.1:8765/v1/session  (kept for MCP + external clients)
               ▼
        freefall mcp  (rmcp, stdio / HTTP + bearer token) → Claude Code, Codex, Cursor
```

Key decisions (change any of them only with a written reason):

| Concern | Choice | Why |
|---|---|---|
| Async runtime | `tokio` | Needed for streaming HTTP, WebSocket and audio |
| HTTP / SSE | `reqwest` with `rustls` (no OpenSSL), `eventsource-stream` | Lightweight, no system TLS dependency |
| WebSocket server | `tokio-tungstenite` (repo already pins `tungstenite`) | Keeps today's protocol |
| Brain ↔ client | **In-process channel by default**, loopback WS optional | One exe, less latency, nothing listening by default |
| Tray, hotkey, overlay | Raw Win32 through `windows-rs` (already a dependency) | Smallest, fully native, no webview |
| Settings / consent windows | `Slint` (native style, ~1–2 MB) | Avoids WebView2 and Electron weight. WinUI 3 from Rust is too immature |
| Audio | `wasapi` crate (or `cpal` WASAPI backend), shared-mode 16 kHz mono | Native and low-latency |
| VAD | Silero VAD on `ort` (ONNX Runtime), or `webrtc-vad` for the lightest build | Matches the Python VAD quality |
| Local STT | `whisper-rs` (whisper.cpp); model downloaded on first use, not bundled | Keeps the installer small |
| Cloud STT | Same providers as the Python brain, over HTTP | Parity |
| Secrets | Windows Credential Manager (`keyring` crate or `CredWriteW`), DPAPI for local files | Counterpart of the Keychain |
| OCR fallback | **`Windows.Media.Ocr`** (built into Windows, free, offline) | Finds text targets where UIA is blind |
| MCP | `rmcp` (official Rust MCP SDK) | Parity with `freefall mcp` |
| Config | `serde` + TOML in `%APPDATA%\Freefall` | — |
| Logging | `tracing`, redacted, rotating, under `%LOCALAPPDATA%\Freefall\logs` | — |
| Packaging | MSIX (preferred) or WiX MSI, **signed** (Azure Trusted Signing or an OV/EV cert) | Removes the SmartScreen warning; needed for uiAccess |
| Elevated windows | Optional signed **`uiAccess="true"`** build installed under Program Files | Lets hooks, UIA and input reach admin windows (fixes gap 9) |

Keep the existing dependency policy: exact pins (`=x.y.z`), `Cargo.lock` checksums, `--locked`, `cargo deny`. Every new crate gets the same check-and-note comment as in `clients/windows/Cargo.toml`.

---

## 5. Phases

Work in small PRs on a branch per phase. Each phase ends with tests passing (`make test-clients`, `make test-protocol`, `make check-windows`) plus a short note in `docs/windows-progress.md`.

### Phase 0: baseline (1–2 days)
- Fork, clone to a **short path** (`C:\ff`, to avoid the 260-character `LNK1104` linker error) and set `CARGO_TARGET_DIR=C:\ft`.
- Build and run `make test-clients`. Run `tests/e2e_windows.rs` on the real PC with `FREEFALL_WINDOWS_E2E=1`.
- Run the Python brain + `freefall-windows` in dry-run and background mode against Notepad, Explorer and Edge with each of the 4 providers.
- **Record the baseline with `benchmarks/`:** task success rate, steps per task, latency per step, installer size, idle and peak RAM. Everything later is compared against this.

### Phase 1: Windows desktop app (≈1–2 weeks)
New crate `clients/windows-app` producing `freefall.exe` (GUI subsystem). It reuses `freefall-windows` as a library.
1. Tray icon + menu (Start / Stop / Mode / Settings / Quit), global hotkey (default `Ctrl+Alt+Space`), single-instance mutex.
2. **Consent flow**, as in macOS: first-run screens explaining capture, input and what leaves the computer; per-session mode choice; the drive-mode warning. Wire it into `clients/core/src/consent.rs`, then **remove the drive refusal** in `runner.rs`.
3. **Real-desktop drive checks:** run every item listed under `TODO(drive)` in `runner.rs` on the owner's PC and record the results.
4. **Overlay:** a click-through, topmost, layered window per monitor (`WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE`), Direct2D + DirectComposition, excluded from capture with `SetWindowDisplayAffinity(WDA_EXCLUDEFROMCAPTURE)`. Implement the draw lines (box, circle, arrow, step, label, card, pen) and close `TODO(draw)`.
5. **Multi-monitor:** capture all monitors (or the one under the active window), map coordinates per monitor with mixed DPI, and follow the target app when it moves between monitors.
6. Settings: provider + model per role (planner, decision, STT), API keys stored in Credential Manager, mode defaults, private-app list.

### Phase 2: voice (≈1 week)
WASAPI capture → VAD → STT (local whisper or cloud) → request text. Push-to-talk on the hotkey plus an optional always-listening mode. A level meter and "listening" state in the tray and overlay. Port the behaviour of `src/freefall/audio/` (`early.py`, `utterance.py`, `vad.py`).

### Phase 3: accuracy on Windows (ongoing, ≈1–2 weeks first pass)
1. **Test matrix:** Windows 10 22H2, Windows 11 23H2/24H2 · 100/125/150/200% scaling · single and mixed-DPI dual monitor · light and dark themes.
2. **App set:** Notepad, File Explorer, Settings, Edge, Chrome, Word, Excel, Outlook, Teams, Slack/WhatsApp desktop (Electron), VS Code, Tally Prime, a legacy Win32/MMC app, and one Java app.
3. **Fallbacks where UIA is thin:**
   - Chromium and Electron: detect them and turn on renderer accessibility so UIA trees appear.
   - Java: support the Java Access Bridge where it's installed.
   - Any app: `Windows.Media.Ocr` text boxes merged into the element list as numbered marks (set-of-marks), so the model can target text by ID instead of raw pixels.
   - Pixel clicks: re-check the target after a click (fresh frame or UIA read) before the next step.
4. Tune `uia.rs` (cache depth, re-locating elements after a re-render), `keys.rs` typing pace, and focus handling for UWP/Store apps (`ApplicationFrameHost`).
5. Track success rate per app in `benchmarks/` and target **Mac parity ±5 points** on the shared everyday tasks.
6. Tell the model about surfaces it can't see: UAC secure desktop, the lock screen, DRM video (WGC returns black for these).

### Phase 4: brain in Rust (≈4–6 weeks)
New crate `clients/brain/core` (lib) + `freefall-brain` (bin, for external use). Port in this order, with parity tests at every step:

| Order | Python source | Notes |
|---|---|---|
| 1 | `providers/` (anthropic, openai_responses, gemini, openai_compatible, openrouter) | Streaming, tool calls, images, retries, timeouts. Ollama and LM Studio go through openai_compatible |
| 2 | `brain/prompt.py`, `commands.py`, `elements.py`, `typed_text.py` | Use the already-ported `brain/lines` |
| 3 | `decide/` (decision model) | Fast yes/no judgements |
| 4 | `brain/loop.py` (3.2k lines), `brain/stream_guard.py` | The core planner. Split it into modules |
| 5 | `server/session.py`, `dispatch.py`, `routines.py` | Behind the in-process channel + optional WS |
| 6 | `safety/acting.py`, `egress.py`, `killswitch.py`, `terminal.py`, `redact.py`, `privacy.py` | `gate` is already done. Keep the pycompat regex semantics |
| 7 | `tasks/`, `config.py`, `accounts.py`, `update.py` (signature checks against `update_keys.json`) | — |
| 8 | `mcp/` → `rmcp` | stdio + HTTP with a bearer token |
| 9 | `live/` + `providers/gemini_live.py`, `openai_realtime.py` | Realtime WebSocket, last |
| 10 | `point/`, `draw.py`, `instant.py` | — |

**How to prove parity:** run the Python brain with the scripted fake model (`clients/scripts/fake_brain.py`) to record golden transcripts (input frames and AX trees, emitted lines, gate decisions). Replay them against the Rust brain and diff the results. Port the relevant `tests/` cases to Rust. Keep the Python brain selectable (`--brain-impl python|rust`) until the Rust brain matches on the benchmark set, then remove Python from the installer.

### Phase 5: packaging and release (≈1 week)
- One signed `freefall.exe` (client + brain + UI). MSIX or MSI, per-user install by default, plus an optional uiAccess build under Program Files.
- Auto-update with signature checks (port the `update.py` logic).
- Targets: **installer ≤ 30 MB** (whisper models downloaded on demand) · **idle RAM ≤ 60 MB** · **local overhead per step ≤ 50 ms**, not counting model time · **1080p capture to JPEG ≤ 30 ms**.
- Upstream: keep the MIT `LICENSE` and credit "Freefall contributors". Offer the PRs back upstream if the owner wants.

---

## 6. Rules for the coding session

- Work on the owner's **Windows PC** (local Claude Code in PowerShell or WSL with access to the Windows desktop). Real capture, UIA and input can't be tested in a Linux sandbox. Linux/macOS can only run `make check-windows` and the fakes.
- Never weaken a safety rule to make a test pass. If a rule blocks something legitimate, stop and ask.
- Every OS-facing piece gets a fake in `clients/core/src/fakes.rs` so its logic is testable on any OS.
- Don't commit API keys. Use Credential Manager and environment variables.
- Keep PRs small. Update `docs/windows-progress.md` (what was done, what was measured, what's next) at the end of each work block, so any later session can pick up from it.
- Ask the owner before any irreversible step (publishing a release, buying a signing certificate, pushing to upstream).

---

## 7. First commands

```powershell
# clone to a short path
git clone https://github.com/<your-account>/freefall C:\ff
cd C:\ff
$env:CARGO_TARGET_DIR = "C:\ft"
rustup default stable            # repo needs Rust >= 1.85, edition 2024
make venv                        # Python brain, for the baseline only
make test-clients
make check-windows
# terminal 1
make brain
# terminal 2
cargo run --locked --manifest-path clients/Cargo.toml -p freefall-windows -- --text "open notepad and type hello" --mode dry-run
```
