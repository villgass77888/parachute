# Parachute for Windows, Phase 1: the desktop app

The project was renamed from Freefall to **Parachute** on 24 December 2026,
after the decisions below were accepted. Only visible names changed: crates,
the Python package, `FREEFALL_*` variables, `.freefall` and the wire strings
keep the old name. `docs/windows-progress.md` has the details.

Status: **revision 2. The owner accepted every recommendation in section 0 (D1
to D14, and yes to A, B and C).** On 24 December 2026 the owner
said go for all 28 pull requests. That go does not cover PR 27 (drive
switched on), which needs a separate yes once PR 25's results are in; merging;
or real-desktop runs, each of which is announced and asked for first. (For
the night of 24 December the owner cleared the desktop runs too, while away.)

This is the plan for the executing session. It was written after reading the
whole Phase 1 surface (Rust clients, the Swift app as the parity reference,
the brain's configuration, repo policy and CI) and after the Phase 0 baseline
in `docs/windows-progress.md`. Revision 2 folds in four adversarial reviews
of revision 1 (safety rules, core feasibility, Windows platform, policy and
sequencing), which found nine places where revision 1 was unsafe or could
not work as written.

Each pull request has a brief meant to be executed as written. Where a brief
says "verify first", read the named code before relying on the statement. If
a brief turns out wrong, stop and say so; do not redesign it on the fly.

Local reference material, in the git-ignored `.scratch\` (not committed):

- `.scratch\phase1-maps\*.core.md` and `*.findings.md`: eight code maps with
  a file and line for every claim. Open the matching map before a PR.
- `.scratch\phase1-review\*.md`: the four reviews, with evidence for every
  rule in this revision and a "verified OK" list of claims already checked.
- `.scratch\phase0\`: the scripts and logs of the baseline.

---

## 0. Decisions for the owner

**All accepted as recommended.** Where a brief says "if yes A" or "if yes B
is given", the answer is yes.

| # | Decision | Recommended | Why, and what the other answer costs |
|---|---|---|---|
| D1 | UI toolkit for settings and consent windows | **Raw Win32 through the `windows` crate already pinned. No Slint.** | Slint's licence (`GPL-3.0-only OR` two Slint licences) is outside `clients/deny.toml`'s allow list, so it fails the merge gate. Raw Win32 adds no crate: every API needed is a feature of `windows =0.62.2` (checked in the pinned source). The windows will look plain. egui was not checked against `deny.toml`; do not assume it passes. |
| D2 | Name of the app binary | **`parachute-app.exe`** (Start menu name "Parachute"; was `freefall-app.exe` before the rename) | `parachute` (also `freefall`) is the brain's command-line name, the MSI puts `bin\` on PATH, and the safety gate's rule for a typed `parachute run` matches `parachute.exe` but not `parachute-app.exe` (same pattern as before). Rename in Phase 5, with the gate rules. |
| D3 | Is the overlay in the frames the model sees? | **No: always excluded from capture** (as the handoff says) | Stricter than the Mac app, where drawings are visible to the model by default. Cost: the model cannot check its own marks, and the client never sends `draw.visible`. Revisit in Phase 3 with accuracy numbers. |
| D4 | Drawing in a full-screen session | **Drawing only when a session is bound to one app. Full screen gets the pointer glyph only: no shapes, no drawn text.** | "Never draw over a password field" needs the frames of password fields, and "accessibility reads only the bound target" means a full-screen session cannot read them. The Mac app reads frames of whatever window is under the drawing; that is an exception to a client rule and needs your yes. |
| D5 | Drive mode | **Only the app can drive, after its own consent step and after the real-desktop checks pass. The headless clients keep refusing `--mode drive`.** | The refusal lives in argument parsing shared with Linux. Deleting it would open drive on both headless binaries, which have no consent UI. |
| D6 | Which keys reach the brain the app starts | **Only keys saved in the app (Credential Manager), and only the ones the chosen models need. Inherited `*_API_KEY` variables are stripped.** | As the Mac app: only companies named in the consent screen can receive data. The command-line client is unchanged. |
| D7 | Settings file format | **JSON** (`%APPDATA%\Parachute\settings.json`) | `serde_json` is already a client dependency and the consent file is JSON. `toml` is in the lock file only as a Linux build-time dependency, so it would be a new direct dependency. The handoff said TOML. |
| D8 | Where the work is pushed | **Your fork, with Actions switched on, before PR 2** | Much of the merge gate (formatting, the macOS and Ubuntu builds, the licence and secret scans) cannot run on this PC. A PR is only known to be good when the fork's CI is green. |
| D9 | What the MSI ships | **Both programs: the app as the Start menu entry, the headless client kept for scripts and tests** | Upstream's tests assert "no new program ships"; the fork changes those tests on purpose. |
| D10 | The app's brain and your own brain settings | **The app's brain ignores your shell's `FREEFALL_*` variables and `%USERPROFILE%\.config\freefall\config.toml`.** | Those can name a server, a pointer lane or `confirmations = false` that the consent screen never showed, and the brain does not report them back. If you want them honoured, the brain must first report what it will use; that is a brain change. |
| D11 | Whose yes counts for the app | **The app keeps its own list of accepted recipients (`%APPDATA%\Parachute\consent.json`).** | The terminal client's question says "while this run lasts" yet stores the yes for good. With a shared file, a yes typed once in a terminal would let the always-running tray app send to that company without asking. |
| D12 | Drive: bound app first | **Drive ships first for a session bound to one app. Full-screen drive follows only if PR 25's check 8 is good.** Changed by the owner on 28 December 2026: full-screen drive with a yes of its own (`docs/windows-whole-screen-plan.md`, W1). | In full-screen drive every typed line needs a click on the confirmation, and moving the mouse to click can count as "the user took over" and stop the task. PR 25 measures how often. |
| D13 | The brain's control channel while Drive is on | **Keep it, and write the exposure down.** | The brain writes a port and token to `%USERPROFILE%\.freefall\control-<port>.json` for `freefall mcp`. A program running as you can steer the app's session through it. Such a program can already move your pointer by itself, so this adds little, and MCP needs the channel. The other answer is a brain flag `serve --no-control` (Python first). |
| D14 | Oldest Windows the app supports | **Windows 10 version 2004 (build 19041)** | Excluding a window from capture only works from that build; before it the window shows as a black box in every frame. Older PCs can use the terminal client. |

Smaller yes or no, each marked in its brief:

- **A.** May the confirmation's countdown pause while your pointer rests on it, as on the Mac? (Recommended yes; the brain still gives up after 60 s.)
- **B.** Before a drive session posts anything, may Parachute send one tagged mouse "move" of zero distance to prove its stop hooks are alive? The pointer does not move. (Recommended yes.)
- **C.** May I install one rustup target, `x86_64-unknown-linux-gnu` for toolchain 1.98.1? It lets every shared-code change be type-checked for Linux on this PC. (Recommended yes.)

Things only you can do:

- **The fork.** Create it, switch on Actions and the dependency graph, and
  give git a name and email. With your yes the session then adds it as a
  remote named `fork` and disables pushing to upstream (`git remote set-url
  --push origin DISABLED`), so nothing can go to the original project by
  accident.
- **Provider keys.** Do not use `setx`: it puts the key in the command
  history and in the registry in clear text. In the terminal that starts the
  brain, type `$env:ANTHROPIC_API_KEY = Read-Host key` (one company per
  terminal; the value lives in that process only). From PR 11 on, keys go
  into the app. Install Ollama or LM Studio for the local runs.
- **The MSI signer pin** (`docs/windows-progress.md`, finding 1): approve
  adding this PC's second "Microsoft Windows" thumbprint next to the
  existing one after checking it, or let the fork's CI build the MSI.

---

## 1. What Phase 1 delivers

A tray app, `parachute-app.exe`, that starts and owns the brain, asks for
consent before anything is captured, takes typed requests, runs them in
dry-run, background, guide and (last) drive mode, shows confirmations,
points and draws on screen, works on more than one monitor, and keeps
provider keys in Windows Credential Manager.

Not in Phase 1: voice (Phase 2), Live mode, OCR and other accuracy work
(Phase 3), the Rust brain (Phase 4), signing and auto-update (Phase 5),
history and memory windows, agent-account detection, spoken replies, the
on-screen status pill and speech bubble (status and replies show in the ask
box and the tray tooltip), the idle pointer that follows the cursor,
drawings that follow a moving window, clicking a drawing to dismiss it, the
first-run practice page, checking a key with the provider before saving,
Insert, a dark theme (standard controls follow the system colours), and
approving a confirmation without a mouse (keyboard and screen-reader users
can only cancel). The program file has a generic icon until
Phase 5; its windows, tray and Start menu entry use the Parachute icon.

**Honest size.** The handoff says one to two weeks. This plan is 28 small
pull requests, eight of them with sessions at the real desktop, each
needing your go and a green CI run. Expect **ten to fourteen weeks
elapsed**.

| Milestone | After PR | What works |
|---|---:|---|
| M1 | 13 | Tray app, first-run consent, model and key settings, ask box; dry-run, background and guide tasks |
| M2 | 15 | Confirmations answered in the app, all settings |
| M3 | 22 | Pointing and drawing on screen |
| M4 | 24 | More than one monitor |
| M5 | 27 | Drive mode, after the checks |
| M6 | 28 | The installer ships the app |

---

## 2. Architecture

```
parachute-app.exe  (GUI subsystem, per-monitor DPI v2 from its manifest,
                   Windows 10 build 19041 or later)

  UI thread            tray icon and menu, hotkeys, ask box, settings,
                       first-run and consent windows, confirmation pill
  Overlay thread       one layered, click-through, topmost window per monitor,
                       excluded from capture; Direct2D over DirectComposition;
                       created with the first drawing, destroyed when idle
  Session thread       created once, never restarted; COM MTA; owns
                       win::Runtime, the Backends and the core Driver; the
                       only thread that captures, reads UI Automation, posts
                       input or talks to the brain. It never waits for a person.
  Hook thread          win::monitor, installed while a session is open
  Supervisor thread    starts, watches and restarts the brain process

  channels (std::sync::mpsc); the UI is woken only with PostMessageW to the
  tray window, one pending wake at a time

        ws://127.0.0.1:<port>/v1/session, owner proof on every session
                         |
  python.exe -I -B -m freefall.cli serve --host 127.0.0.1 --only-named-hosted
             --config <the app's own file>
  (the bundled brain, started by the app with a fresh owner token, the keys
   it needs in its environment only, and nothing inherited from the shell)
```

Why these threads: `Backends`, the consent gate and the user monitor are
not `Send`, and capture and UI Automation hold COM pointers from an MTA, so
one thread owns a session from start to end. The brain pings every 20 s and
drops a client that has not read the socket for 20 s more, so the session
thread must keep stepping and must never block on a dialog. `brain::ensure`
can block for a minute. The overlay animates while a modal dialog may block
the UI thread.

No async runtime in Phase 1. `tungstenite` is synchronous and the session
loop is a poll loop. tokio arrives with the Rust brain in Phase 4.

### A session's life

- A session opens with the first request, never before consent is stored.
- It stays open for follow-up requests and closes after 120 s with no task.
- **Stop is final for that session.** The stopped latch in core is never
  reset. After Stop, Esc twice, a tripped frame guard, a mode, capture or
  display change, or a brain restart, the session closes and the next
  request opens a new one (fresh client, arbiter and owner nonce). The
  brain's follow-up history starts again with it.
- Between tasks the capture streams are released, so Windows' yellow
  capture border goes away when nothing is being shared.
- The hooks are installed when a session opens and removed when it closes.
  No session opens in any mode if they cannot be installed.
- On lock, a remote-desktop disconnect, sleep, logoff or Quit: the task is
  stopped, input is released and the session closes.

### The look

Emerald, white and a little ember: `assets/parachute/tokens.json` holds every
colour, size and radius and says what each is for. The rules:

- Light theme only in Phase 1: white cards on the `canvas` colour, one
  emerald main action per window, `ink` text, hairlines in `line`.
- Ember marks only what is live: the dot of a running task, the active tray
  icon, Drive while it is on. It is never on a button that says yes.
- Colour never carries meaning alone: each state also has a word or a mark.
- When Windows high contrast is on, every window uses the system colours.
- No new crate. Text fields, lists and check boxes stay standard controls
  (keyboard and screen readers keep working); backgrounds, cards, the mode
  selector and buttons are painted by one `theme` module. Buttons stay real
  button controls with owner drawing, except the pill's "Do it now" (PR 14).
- The overlay's default drawing colour is emerald; a colour the model names
  is used as given. The pointer glyph is the canopy.

### Parachute's own windows

One rule, enforced in code (PR 5, PR 6), not left to each window:
**Parachute never targets, captures or accepts agent input on its own windows.**

1. Every top-level window of the app is created by one helper that sets
   `WDA_EXCLUDEFROMCAPTURE` and reads it back. A window that cannot be
   excluded is not shown while a session captures. So no Parachute window is
   ever in a frame, and none counts as covering a password manager.
2. The app's message loop drops every keyboard and mouse message whose
   `GetMessageExtraInfo()` equals `EVENT_TAG`, and any that arrive while the
   session thread is posting input or within 0.3 s after, before dispatch.
3. The app's own process is never a Private-mode target, and the input
   backend refuses to post to a window of the current process in every mode.
4. When a background or drive request is sent, the ask box gives the
   foreground back to the window that had it and hides until the task ends.

### Crates

- `clients/core`: gains a long-lived session driver, an interactive
  confirmation seam, a structured consent entry point, the pure drawing
  model, and an `Overlay` seam with a fake. All tested on any OS.
- `clients/windows`: gains `win::Runtime` (many sessions per process, hooks
  per session), the own-process rule, an emergency release, a brain launch
  with settings, display helpers. Stays a library plus the headless binary.
- `clients/windows-app` (new; package `freefall-windows-app`, binary
  `parachute-app`): pure logic in the library half, Win32 code under
  `cfg(windows)` in `src/win/`. It must build, lint and test on macOS and
  Linux too, because CI runs the whole workspace there.

### Dependencies

**No new package in `clients/Cargo.lock` in Phase 1.** That is the stop
rule. Features of `windows =0.62.2` are free to add: the crate has no
optional dependency, so a feature cannot add a package (checked). The new
crate declares every feature it uses itself, with the same `=0.62.2` pin
and a `Checked:` comment. Expected beyond what `clients/windows` enables:
`Win32_UI_Shell`, `Win32_UI_Controls`, `Win32_Security`,
`Win32_Security_Credentials`, `Win32_System_Registry`,
`Win32_System_Console`, `Win32_System_SystemInformation`,
`Win32_System_DataExchange`, `Win32_Graphics_Direct2D`,
`Win32_Graphics_Direct2D_Common`, `Win32_Graphics_DirectWrite`,
`Win32_Graphics_DirectComposition`.

Core gets no regex engine. If a brief seems to need a new crate, stop and ask.

### Where state lives

| What | Where | Notes |
|---|---|---|
| App settings | `%APPDATA%\Parachute\settings.json` | Versioned (`"version": 1`), written with temp file plus rename |
| Accepted recipients | `%APPDATA%\Parachute\consent.json` | The app's own file (D11), same format as the terminal client's |
| Drive consent | `drive_consent` in the app settings, default false | App only; the headless client cannot drive |
| Provider keys | Credential Manager, generic credentials named `ai.parachute.app/<ENV NAME>`, for example `ai.parachute.app/ANTHROPIC_API_KEY` | Never in a file, a log, an argument or the socket. Any program running as you can read them, as with an environment variable |
| The brain's config | `%LOCALAPPDATA%\Parachute\brain\config.toml`, written by the app, empty in Phase 1 | Passed with `--config`, so the brain reads no other config file (D10) |
| Brain working folder | `%LOCALAPPDATA%\Parachute\brain` | Created before the brain starts |
| Logs | `%LOCALAPPDATA%\Parachute\logs`, three rotations | No typed text, no key values, no owner token |

Uninstalling the per-machine MSI leaves the per-user settings, logs, saved
keys and the start-at-sign-in value. The README says so and Settings has
"Delete all saved keys".

### Client name

The app sends `freefall_windows::CLIENT_NAME` (`freefall-windows/0.3`) as
its client name, so `platform_of` keeps returning `windows`. Any other name
silently drops the Windows branches in core and the `platform` field.

---

## 3. Rules for every pull request

0. **Before PR 2:** the fork exists with Actions and the dependency graph
   on, git has a name and email, the fork is a remote named `fork`, and
   pushing to `origin` is disabled. A PR is done only when its fork CI run
   is green on every job. Branches form one stack, each cut from the
   committed tip of the one before; "side by side" in the table means the
   order inside the stack is free, not parallel branches.
1. **Never weaken a safety rule.** Check the diff against this list and say
   in the PR text that you did:
   - Dry-run stays the default mode everywhere.
   - Guide never acts: no input-posting line passes in guide.
   - No frame before the user accepted every recipient. Nothing is sent to
     or acted on from a brain that has not proved the owner token.
   - Confirmations default to no. A timeout, a stop or silence is a no.
     `ConfirmPolicy::Approve` stays for tests only. The agent can never
     answer its own question.
   - Drive needs `drive_consent`, set only by an explicit user action, and
     an owner-proven brain.
   - Password fields: never read, never set through accessibility, never
     drawn over; typing into one needs a confirmed line.
   - Esc twice stops everything in every mode. No session opens without
     the hooks. The hooks never swallow input; losing them stops the
     session. `InputArbiter` and the takeover rule are not changed.
   - The stopped latch is never reset.
   - Everything the agent holds is released on every stop path.
   - Agent input carries `EVENT_TAG`; untagged input is the user's.
   - Private mode shows and reads only the bound app instance and fails closed.
   - Password-manager windows stay blacked out.
   - Parachute never targets, captures or accepts agent input on its own windows.
   - Keys never reach a file, a log, an argument or the socket.
   - A scripted model (`fake:`) never acts: dry-run or guide only.
   - No telemetry, no new network endpoint.
   - Pins (toolchain, crates, hashes, signer thumbprints) and test
     assertions are not loosened.
   If a rule blocks something legitimate, stop and ask the owner.
2. **Every OS-facing piece gets a fake** and its decisions are tested on any
   OS. Tests that touch the real desktop (tray, hotkey, overlay, input,
   Credential Manager) are `#![cfg(windows)]` and return at once unless
   `FREEFALL_WINDOWS_E2E=1`. Each such test runs in its own process.
   Fake key values in tests are built at run time from short pieces, as
   `tests/test_redact.py` does, never written as one provider-shaped
   literal: the secret scan reads the whole history and cannot run here.
3. **Dependencies:** see "Dependencies" above.
4. **Before calling a PR done**, run (PowerShell; PR 1 wraps these in `dev.ps1`):
   ```powershell
   $env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
   $env:CARGO_TARGET_DIR = "C:\ft"
   $env:FREEFALL_PYTHON = "C:\ff\.venv\Scripts\python.exe"
   cargo fmt --manifest-path clients/Cargo.toml --all --check
   cargo clippy --locked --manifest-path clients/Cargo.toml --workspace --all-targets -- -D warnings
   cargo test --locked --manifest-path clients/Cargo.toml
   .venv\Scripts\python.exe -m pytest -p no:cacheprovider tests/test_protocol_spec.py tests/test_version.py
   # after `git add` of new files: the scans read tracked files only
   .venv\Scripts\python.exe scripts\ci\gate.py leaks
   .venv\Scripts\python.exe scripts\ci\gate.py conflicts
   ```
   Baseline to hold: 667 Rust tests pass (since PR 28), clippy clean.
   - **Linux view** (needs yes C once: `rustup target add
     x86_64-unknown-linux-gnu --toolchain 1.98.1`). For every PR that
     touches `clients/core`, `clients/protocol`, `clients/linux` or the new
     crate: `cargo clippy --locked --manifest-path clients/Cargo.toml
     --workspace --all-targets --target x86_64-unknown-linux-gnu -- -D
     warnings` with `CARGO_TARGET_DIR=C:\ft\linux-check`. The Makefile's
     `check-linux` does the same with no linker. If it cannot run here,
     stop and report; do not edit the Linux crate blind.
   - Run the full Python suite when a PR touches the protocol schema,
     `clients/windows/packaging`, `scripts/ci`, `.github/workflows`, any
     `Cargo.toml`, `Cargo.lock` or any `.py` file. Several tests pin their
     text. The six known failures on this PC are in the progress log.
   - If a PR touches `clients/brain/gate` or the regex pins, also run the
     release backtracking test.
   - In the PR text say which parts ran here and which only in fork CI
     (ruff, cargo-deny, gitleaks, actionlint and the macOS and Ubuntu jobs
     have no Windows route). Do not tick "make ci passes on my machine".
   - The leak scan skips `docs\`, so nothing checks this file or the
     progress log: keep machine paths and addresses out of them by hand.
5. **Real-desktop checks** are part of the PR when the brief lists them. Tell
   the owner what the check will open, press or capture before running it,
   and write the result into `docs/windows-progress.md`.
6. **One branch per PR**, named `windows/p1-NN-slug`. Commit only when
   the owner asks; push only to the owner's repo. Update the READMEs, `SECURITY.md`
   and `clients/MONOREPO.md` for anything a user would notice. End each
   work block with an entry in `docs/windows-progress.md`.
7. **Protocol changes go schema first** (`protocol/freefall-protocol.v1.json`),
   then brain and clients, then the protocol tests.

---

## 4. Sequence

| PR | Title | Needs | Size | Touches |
|---:|---|---|:---:|---|
| 1 | Dev runner, fixture switches, timing harness | - | M | `clients/windows/scripts`, `bin/fixture.rs`, new gated tests |
| 2 | The four older show lines and `point` are parsed, not refused | - | S | core `lines.rs`, `session.rs`, `plan.rs` |
| 3 | Session driver | - | L | core, new `driver.rs`, `session.rs`, `backend.rs` |
| 4 | Confirmation seam and the `confirmations` field | 3 | M | core, protocol crate |
| 5 | Windows runtime: sessions, hooks, own windows, emergency release | 1 | L | `clients/windows/src` |
| 6 | App skeleton: tray, menu, hotkeys, single instance | - | M | new crate |
| 7 | Overlay probe | 1, 6 | S | one gated test file |
| 8 | Settings file and Credential Manager | 6 | M | new crate, `SECURITY.md` |
| 9 | The app starts and supervises the brain | 8 | M | `clients/windows/src/brain.rs`, core `owner.rs`, new crate |
| 10 | First run and recipient consent | 3, 9 | L | core `consent.rs`, new crate |
| 11 | Settings A: model, keys, sharing | 8, 9, 10 | L | new crate |
| 12 | Session thread and shell | 3, 5, 10 | M | new crate |
| 13 | Ask box | 7, 11, 12 | M | new crate |
| 14 | Confirmation pill | 4, 13 | M | new crate, `clients/windows` hooks |
| 15 | Settings B: safety and general | 11, 14 | S | new crate |
| 16 | Draw model A: parser and client checks | 2 | M | core, new `draw/` |
| 17 | Draw model B: the board | 16 | M | core `draw/` |
| 18 | Draw model C: geometry and layout | 17 | M | core `draw/`, `plan.rs` |
| 19 | Overlay seam and show path | 3, 18 | M | core |
| 20 | `draw` capability, `draw.event`, schema | 19 | M | core, protocol crate, schema |
| 21 | Overlay windows and renderer | 7, 18 | L | new crate |
| 22 | Pointing and drawing switched on | 13, 20, 21 | M | new crate |
| 23 | Displays A: choice, disclosure, a display that vanishes | 13 | M | core, `clients/windows`, new crate |
| 24 | Displays B: follow the bound window, mixed DPI | 22, 23 | M | core, `clients/windows` |
| 25 | Drive checks on a real desktop | 5 (display 2: 23) | M | gated tests, progress log |
| 26 | Drive consent | 14, 15 | M | new crate, core |
| 27 | Drive enabled in the app | 25, 26, the owner's yes | S | new crate, docs |
| 28 | The MSI ships the app | 13 | L | packaging, workflows, Python tests |

Order is free among {1, 2, 3, 6} at the start, between {4, 5} and {8, 9},
between {16, 17, 18} and {14, 15}, and PR 25 may be done any time after PR 5.

PR 7 comes early on purpose: it tests the three behaviours the ask box, the
pill and the whole overlay rest on. If it fails, stop before PR 10.

---

## 5. Briefs

### PR 1: dev runner, fixture switches, timing harness

**Built**, in review. Results in the progress log.

**Goal.** One command for each check on Windows, a fixture the later tests
can use, and the numbers Phase 0 could not measure.

**Do.**
- `clients/windows/scripts/dev.ps1` with subcommands `venv`, `test`,
  `protocol`, `lint` (fmt check, clippy, leak and conflict scans),
  `lint-linux`, `python`, `e2e`, `timing`. ASCII only. Runs under Windows
  PowerShell 5.1 and PowerShell 7. It does not set `ErrorActionPreference`
  to `Stop` around cargo or pip (their stderr would stop it under 5.1),
  sets `FREEFALL_PYTHON` from `.venv`, respects an existing
  `CARGO_TARGET_DIR`, and writes only under `.scratch\` and the build
  folders. Start from `.scratch\phase0\rust-suite.ps1` and `e2e.ps1`.
- `e2e` and `timing` take `-Package` and `-Test` (defaults
  `freefall-windows` and `e2e_windows`) so later gated files reuse them.
  They run one process per test, need an explicit `-OnThisDesktop` switch,
  print what they will do first, and put a neutral window in front before
  a test that sends keys. If they cannot, they skip that test and say so.
- `python` adds Git's `usr\bin` to PATH for that run when `sh` is missing.
- Fixture (`clients/windows/src/bin/fixture.rs`): switches `--at X,Y`,
  `--topmost`, `--dpi unaware|system|permonitor`, and `--report-name`: a
  line `name=TEXT` on stdout on every change of the Name field. Defaults
  unchanged, so the existing tests pass untouched.
- `clients/windows/tests/timing_windows.rs`: `#![cfg(windows)]`, gated.
  Three tests, each in its own process (the capture scope is fixed when the
  backends are built): 50 full-screen grabs of display 1 after five
  warm-up frames; 50 Private-mode grabs of the fixture; 20 accessibility
  tree reads of the fixture. Print p50, p95 and max in milliseconds. Assert
  only that frames are JPEGs, never a time limit.

**Done when.** `dev.ps1 lint` and `dev.ps1 test` pass, and the progress log
has the capture and tree-read times for this PC (target to compare with
later: one 1080p frame to JPEG in 30 ms).

**Leave alone.** `ci.yml`, the Makefile.

### PR 2: the four older show lines and `point` are parsed, not refused

**Built**, in review. Results in the progress log.

**Goal.** The spec says a client without the `draw` capability acknowledges
`circle`, `arrow`, `highlight` and `clear` as no input. Today
`lines::parse` falls to `unknown verb` and the client answers
`bad_command`. `point` is acknowledged but its arguments are thrown away.

**Do.**
- In `clients/core/src/lines.rs` add typed show variants. `circle X Y R`,
  `arrow X1 Y1 X2 Y2`, `highlight X Y W H` and `clear` always arrive in the
  brain's canonical form (`draw.py` `format_line`): integers, single spaces.
- `point` does not: `point X Y` arrives as the model wrote it. Accept
  exactly what `src/freefall/commands.py` lines 403 to 414 and `_label`
  (285 to 298) accept: two numbers (digits with an optional fraction,
  rounded half to even) separated by spaces or commas, then nothing, or an
  optional `:` and one string quoted with `"` or `'`, whitespace collapsed,
  at most 120 characters, no control characters. `point #N` is followed by
  nothing or one double-quoted label.
- **A `point` line the Python parser accepts must never be `bad_command`
  here.** The brain stops the whole task on any error for `point` (it is
  not one of the draw verbs that survive a client error).
- "Out of range" means the i32 range of `int()`, not the frame: there is
  no mapping lookup in this PR.
- `posts_input()` stays false. `plan::plan` matches every variant with no
  wildcard, so add the new ones there (they plan no events).
- In `Client::run`: the stopped check first, then show lines are
  acknowledged with `observed {"via": "noop"}` before the mode gate.
- Fix the stale comments that claim this already worked.

**Tests.** Each line is acknowledged `ok: true` in dry-run, background,
drive-with-consent and guide; the fake input recorder stays empty; a stopped
session refuses them like any line. The `point` rows of
`clients/brain/lines/tests/fixtures/lines_cases.json` as a parity test.

**Note.** After this PR the headless clients answer ok for the four shapes
while nothing is drawn. The schema asks for exactly that.

**Leave alone.** Capabilities, the protocol schema, `x-todo`.

### PR 3: session driver

**Built**, in review. Results in the progress log.

**Goal.** The headless runner connects, sends one request and exits. The app
needs a session that stays open, takes several requests, reports as it goes,
and never waits for a person.

**Do.** Add `clients/core/src/driver.rs`:

```rust
pub enum Command { Ask(String), AnswerConfirm { id: String, approve: bool }, Close }
pub enum Event {
    Created(SessionCreated), Recipients(Vec<String>), Sharing(String),
    Label(String), Said(String), Result(CommandResult), Log(String),
    Task { id: String, state: String, title: String },
    BrainError { code: String, message: String },
    Refused { code: String, message: String },     // missing_key, dry_run_only, bad_config
    Released(Vec<String>), Idle, Stopped,
    Confirm { id: String, summary: String, wait: Duration },      // PR 4
    ConfirmClosed { id: String, approved: bool, why: &'static str },
    Closed(Result<(), String>),
}
pub enum OpenError { NeedsConsent(consent::Request), Failed(String) }
impl<T: Transport> Driver<T> {
    pub fn open(cfg, transport, backends, hooks) -> Result<(Self, Vec<Event>), OpenError>;
    pub fn step(&mut self, wait: Duration) -> Result<Vec<Event>, String>;
    pub fn send(&mut self, command: Command) -> Result<Vec<Event>, String>;
    pub fn stop_flag(&self) -> Arc<AtomicBool>;
}
```

- States: idle, pending, awaiting a confirmation, stopped, closed. Write
  down which command is legal in each, and test the table.
- **`open` never waits for a person.** It runs the owner proof, the
  disclosure line, then checks the gate with an ask that answers at once
  from the stored file. If a recipient is not yet accepted, it drops the
  client (closing the socket), having sent no frame and no text, and
  returns `NeedsConsent`. The embedding program asks the user with no
  session open, stores the yes through the gate, and calls `open` again.
- **Every `Ask`** (not only the first) runs `capture_once` and then
  `send_text`, as the runner does for its one request. `Ask` is refused
  while a task is pending.
- **Pending** starts at `Ask` and ends at the first of: a
  `computer.label.updated` of `Listening` or `Paused` arriving after a
  `task.updated` seen since this `Ask`; a brain `error` with code
  `missing_key`, `dry_run_only` or `bad_config`; a brain `error`
  `bad_event` before any `task.updated` since this `Ask`; the stopped
  latch; the session closing. Do not use "first `task.updated` done": the
  brain publishes it for tasks the model opens and closes itself. Move
  `REFUSED_REQUEST` out of the runner so both use it.
- `step` is one turn of `wait_for_task`: `poll_user`, `pump`, and a frame
  once a second **only while pending**. Call it at least every 5 s also
  when idle (pump only, no frame): the client answers the brain's ping only
  inside a read, and the brain drops a silent client after about 40 s.
- When a task ends the driver calls a new `Capture::idle()` (default
  no-op; the Windows backend closes its streams, in PR 5) and emits `Idle`.
- **Stop.** Add `Client::stop()` with the body of the Esc-twice branch of
  `on_user_event` (latch, release, drain the queue as interrupted, nack
  with scope `escape`) and `Client::set_stop_flag(Arc<AtomicBool>)`;
  `poll_user` reads the flag first. So a Stop set from another thread
  lands before the next command exactly as Esc twice does. **The latch is
  never reset.** After `Stopped` the driver accepts only `Close`; an `Ask`
  returns an error and sends nothing. Do not add a reset method.
- Events are produced as they happen. The driver drains `Client.said`,
  `labels`, `results` and `log` with `std::mem::take` on every step, so a
  long session does not grow. Add `Client::take_refusal_hints()` and a
  `released` list filled where input is released. Brain error text passes
  through `without_typed_text` before it becomes an event.
- Make `privacy::private_display` public.
- `runner::run_with_output` keeps its behaviour and its tests.

**Tests** (fakes and the in-memory transport): a gate whose ask would
block is never called by `open`; `NeedsConsent` sends no frame and no text;
two requests in one session, each with a fresh frame; the pending rules,
one test each; no frames while idle; an `Ask` after `Stopped` sends
nothing; the stop flag set between two commands of a batch refuses the
second; a brain that fails the owner proof gets nothing; lists are drained.
Two cases in `clients/core/tests/brain_e2e.rs` against the real brain with
the scripted model: a second request sent after the `Listening` label is
accepted; a session left idle for 45 s, stepping, still takes a request
(slow; gate it).

### PR 4: confirmation seam and the `confirmations` field

**Built**, in review. Results in the progress log.

**Goal.** Today `confirm.request` is answered at once from a fixed policy.
The app must show it and answer later, and silence must mean no.

**Do.**
- `safety::ConfirmPolicy` gains `Ask`. `Deny` stays the default; `Approve`
  stays for tests.
- With `Ask`, `Client::handle` stores the request (id, summary, arrival
  time, wait). The brain always sends `countdown_s` 60 and itself gives up
  after 60 s (a late reply is ignored), so the wait is `cfg.confirm_wait`
  (1 to 10 s, default 3); a missing or non-positive `countdown_s` uses it too.
- `Client::answer_confirm(id, approve)`. A no always counts. A yes is
  ignored during the first 0.5 s after arrival and for an unknown or
  closed id.
- The request is denied automatically: when the wait runs out (`pump` caps
  its own wait at the deadline, as it does for `wake`, and denies before it
  returns); when the session stops, closes or drops; when a second request
  arrives (the older one first); when a `Listening` or `Paused` label
  arrives; and when the monitor reports one untagged Esc key-down while it
  is pending (that Esc still counts toward Esc twice). Each close is
  reported once.
- If yes A is given: `Client::hold_confirm(bool)` pauses the countdown
  while the embedding program reports the pointer over the pill, never
  past 55 s after arrival.
- The summary goes through `without_typed_text` before it reaches a log.
- Protocol: add `confirmations: Option<bool>` to the client's
  `SessionCreate` (`skip_serializing_if`) and `ClientConfig.confirmations:
  bool`, default true. Send `Some(false)` only when it is false **and**
  `owner_token` is set; otherwise omit the field. The schema already has
  it; extend the `SessionCreate` case in `clients/core/tests/spec.rs`.

**Tests.** Yes after the settle time is sent as approved; a yes inside it is
ignored and the request then times out to no; no; timeout; stop, drop,
label and Esc while pending; second request; the headless default still
denies at once; `confirmations` false is sent only with an owner token.

**Safety.** No path answers yes without `answer_confirm(id, true)` from the
embedding program. No "approve all" switch.

### PR 5: Windows runtime: sessions, hooks, own windows, emergency release

**Built**, in review. Results in the progress log.

**Goal.** CI notes that building the Windows backends a second time in one
process "is not supported yet". A tray app runs many sessions, for days.

**Do.**
- **Find the cause first**, with a gated test: two sessions on one thread,
  then two on two successive threads. The hook statics and `win::init` do
  not explain it (`Monitor::start` replaces the sink and `Drop` clears it;
  a second `CoInitializeEx` is fine). The likely cause is apartment
  lifetime: the MTA is torn down when the thread that entered it ends,
  while the `windows` crate keeps WinRT factories in process-wide statics.
  Write what you find into the PR text.
- `win::Runtime`: created once on the session thread. `Runtime::new` calls
  `CoIncrementMTAUsage` once per process before `CoInitializeEx` and never
  releases it. It hands out `Backends` for each session
  (`runtime.backends(target, background)`). `win::backends` and the
  headless path keep working.
- **Hooks per session.** The runtime installs the hooks when a session
  opens and removes them when it closes; `Monitor::start` and `Drop`
  already support that in sequence. Never clear the lost flag and reuse a
  monitor. Track whether the hook thread is alive (a flag cleared when its
  loop exits for any reason); a dead monitor is replaced before the next
  session, and if that fails no session opens. Nothing is queued while no
  session is open.
- If yes B is given: before a drive session posts its first event it sends
  one tagged mouse move of zero distance and requires the hook to report
  it within 200 ms; otherwise the session stops as on hook loss. (Windows
  can remove a slow low-level hook without telling the process.) *Measured:
  the hooks never see a relative move by zero; an absolute move to the pixel
  the pointer is on is reported every time, and the pointer stays.*
- At the end of `win::init`, check the thread really is per-monitor v2
  (`AreDpiAwarenessContextsEqual(GetThreadDpiAwarenessContext(),
  DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2)`; the older "awareness"
  call cannot tell v1 from v2) and fail if not: capture, element rects and
  input all assume physical pixels.
- **Own-process rule.** `winlist::find_target_in` takes the current pid and
  refuses any window it owns; `refusal()` also names `parachute-app` and
  `freefall-windows`. `win::input` refuses with `off_target_window: a
  Parachute window` when the window under a pointer event
  (`WindowFromPoint`) or the foreground window for a key event belongs to
  `GetCurrentProcessId()`, in background and in drive, bound or full screen.
- **Emergency release.** `win::input::emergency_release()`: a process-wide
  record of the keys and buttons the agent holds, kept up to date by
  `WinInput`, that any thread can release with tagged `SendInput`.
- `WinCapture::idle()` closes every capture stream (the seam from PR 3);
  the next grab reopens them.

**Tests.** The gated two-session tests, then Esc twice still seen in the
second. Post `WM_QUIT` to the hook thread between two sessions: the second
gets new hooks or refuses to open. `find_target` on the app's own name is
refused. Unit tests for every new pure decision.

**Safety.** Losing the hooks must still stop the session. Each session
starts with a fresh arbiter and an empty queue.

### PR 6: app skeleton

**Built**, in review. Results in the progress log.

**Goal.** A program that sits in the tray. No brain, no session yet.

**Do.**
- New crate `clients/windows-app`: package `freefall-windows-app`,
  `[[bin]] name = "parachute-app"`, version, edition, rust-version, licence
  and `publish = false` from the workspace. Add it to `members` and to the
  layout list in `clients/MONOREPO.md`; commit the lock change.
- `src/main.rs`: `#![cfg_attr(all(windows, not(test)), windows_subsystem =
  "windows")]`; on other systems `main` says the app is Windows only
  (follow `clients/windows/src/bin/fixture.rs`).
- Manifest (per-monitor DPI v2, common controls 6, `supportedOS` for
  Windows 10 and 11, no `trustInfo` block): embedded by the MSVC linker
  from a `build.rs` that reads `CARGO_CFG_TARGET_OS` and
  `CARGO_CFG_TARGET_ENV` (never `cfg!(windows)`), prints
  `/MANIFEST:EMBED` and `/MANIFESTINPUT:<absolute path>` for both
  `cargo:rustc-link-arg-bins` and `cargo:rustc-link-arg-tests`, prints
  `cargo:rerun-if-changed`, and does nothing for other targets. No
  resource compiler. This is the workspace's first build script; say so in
  the PR text.
- At start: refuse to run below build 19041 (`GetVersionExW`), and refuse
  if the process is not per-monitor v2 (the check from PR 5).
- **Window helper.** One function creates every top-level window of the
  app, sets `WDA_EXCLUDEFROMCAPTURE` and reads it back with
  `GetWindowDisplayAffinity`. **Message filter.** The message loop drops
  tagged keyboard and mouse messages before `TranslateMessage` (rule 2 of
  "Parachute's own windows"); one shared function with a pure test.
- Tray: a hidden **top-level** window (a message-only window never gets
  `TaskbarCreated`, `WM_DISPLAYCHANGE` or `WM_ENDSESSION`),
  `Shell_NotifyIconW`, two icon states, re-added on `TaskbarCreated`.
  Icons come from `assets/parachute/*.ico`, embedded with `include_bytes!`. The tooltip is a
  short form that always fits 127 UTF-16 units; test the shortener.
- Menu on right click (`SetForegroundWindow(tray window)` before
  `TrackPopupMenu`, `WM_NULL` after): Open Parachute, Stop (greyed out),
  Mode (Dry-run checked; Background, Guide; Drive greyed out with "needs
  consent"), Settings (greyed out until PR 11), Quit.
- Hotkeys: `RegisterHotKey` with `MOD_NOREPEAT`, default Ctrl+Alt+Space
  opens the ask box. A failed registration never stops the app: the menu
  shows "Shortcut not set (in use by another app)". A stop hotkey, when
  one is set, does what the tray Stop does. From PR 8 both come from the
  settings file. Before the real-desktop check, find out whether
  Ctrl+Alt+Space is already taken on this PC and tell the owner.
- Single instance: mutex `Local\ai.parachute.app.single`. A second launch
  finds the first's window by class, calls `AllowSetForegroundWindow` for
  it, posts a registered message and exits 0.
- Arguments: `--version`, `--tray` (start without opening the ask box) and,
  from PR 10, `--self-test`. None starts a task. `--version` and
  `--self-test` call `AttachConsole(ATTACH_PARENT_PROCESS)` first; callers
  wait with `Start-Process -Wait -PassThru`.
- `theme.rs`: reads `assets/parachute/tokens.json` at build time through
  `include_str!`, gives brushes and fonts scaled to the window's DPI, and
  switches to system colours in high contrast. Pure part tested on any OS:
  the tokens parse, and text on every fill has a contrast of at least 4.5:1.
- Pure logic in the library half, tested on any OS: the shell state
  machine, the hotkey model (parse, format, reserved combinations; Esc
  refused; a modifier required), the tooltip shortener, the message filter.

**Real-desktop checks** (list them to the owner first): the icon is in the
tray or its overflow flyout; it comes back after Explorer restarts; the
hotkey opens the window; a second launch brings up the first and exits;
the menu closes on an outside click; Quit removes the icon; no console
window flashes.

### PR 7: overlay probe

**Built**, in review. Results in the progress log.

**Goal.** Test, before anything is built on them, the three behaviours the
ask box, the pill and the overlay rest on.

**Do.** One gated test file in the new crate, no drawing model:
- Create the final overlay window: `WS_POPUP`, extended styles
  `WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_NOACTIVATE |
  WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP`, a DirectComposition
  visual filled with one colour, `WDA_EXCLUDEFROMCAPTURE`.
- Check, with the existing capture backend and the fixture (`--at`):
  1. A full-screen frame does not contain the coloured rectangle.
  2. `WindowFromPoint` under it returns the fixture, and a background
     click by pixel on the fixture's button under it succeeds.
  3. Showing and updating it never changes the foreground window.
  4. `winlist` classifies it as see-through and excluded from capture.
  5. It stays above a maximised window.
- Repeat check 1 for an ordinary topmost, capture-excluded, opaque window
  (what the ask box and the pill will be).

**Done when.** Each result is in the progress log with the Windows build.
**If check 1 or 2 fails, stop:** D3, the ask box and PRs 16 to 22 need a
new design.

### PR 8: settings file and Credential Manager

**Built**, in review. Results in the progress log.

**Goal.** Somewhere to keep settings and keys, with the Mac app's safe defaults.

**Do.**
- `settings.rs` (pure): a versioned struct, loaded and saved as JSON with a
  temp file and rename. Unknown versions and unreadable files fall back to
  defaults, never to a less safe value. Fields and defaults:
  `mode` "dry-run"; `capture` "screen"; `private_app` none;
  `recent_private_apps` empty (at most 8); `display` "auto";
  `provider` none (the planner, `vendor:model`); `decider` "local";
  `stt` "off"; `base_urls` empty; `hide_password_managers` true;
  `confirm_risky` true; `confirm_wait_s` 3 (clamped 1 to 10);
  `drive_consent` false; `hotkey_open` "Ctrl+Alt+Space"; `hotkey_stop` none;
  `auto_start_brain` true; `launch_at_login` false; `draw` true.
  The safety ones must match `app/Sources/FreefallApp/AppState.swift`
  lines 501 to 510.
- `secrets.rs` (pure): `trait SecretStore { save, has, read, delete, names }`
  and a fake. A `Secret` type whose `Debug` prints nothing and which
  overwrites its bytes when dropped.
- `win/cred_manager.rs`: `CRED_TYPE_GENERIC`, `CRED_PERSIST_LOCAL_MACHINE`
  (never `ENTERPRISE`, which roams), target `ai.parachute.app/<ENV NAME>`,
  the blob is the key's UTF-8 bytes (at most 2560). `ERROR_NOT_FOUND` from
  read, delete and enumerate means "not set". Zero the returned blob before
  `CredFree`. Key variable names come from `DEFAULT_KEY_ENVS` in
  `src/freefall/config.py`.
- `SECURITY.md` line 16: say the Windows app keeps keys in Credential
  Manager and passes them only to the brain it starts, as the README says
  for the Keychain.

**Tests.** Defaults; round trip; a corrupt file; clamps; an older version.
The fake store. One gated real test that writes, reads and deletes a
credential under a prefix that does not match `ai.parachute.app/*`.

**Safety.** A key value is never logged, formatted or written to the
settings file.

### PR 9: the app starts and supervises the brain

**Built**, in review. Results in the progress log.

**Goal.** The app owns the brain's lifetime, hands it the user's settings,
and makes sure the brain can send nothing the consent screen did not name.

**Do.**
- `clients/windows/src/brain.rs`: add `Launch` (planner spec, decider,
  speech spec, base URLs, keys as name and `Secret`, working folder,
  config file) and `command_with(python, addr, token, &Launch)`.
  `command()` keeps its exact arguments; its test pins them.
- `command_with` builds the child's environment like this, in order:
  1. Remove every inherited variable whose name, compared without case,
     starts with `FREEFALL_`, ends with `_API_KEY`, or equals a saved key
     name. (D6, D10.)
  2. Set the owner token, `FREEFALL_EXIT_WITH_APP=1`, `FREEFALL_APP_KEYS`
     (the names passed, never values), the `FREEFALL_<VENDOR>_BASE_URL`
     values from `Launch`, and **only the keys the chosen planner, a named
     hosted decider and a named speech model need**. Other saved keys stay
     in Credential Manager.
- Arguments: always `--host 127.0.0.1`, `--only-named-hosted` and
  `--config <working folder>\config.toml` (a file the app writes, empty in
  Phase 1: with an explicit `--config` the brain reads no other config
  file); the planner as `--app-provider` (as the Mac app); `--decider` and
  `--stt` only when the user named one.
- Create the working folder before the spawn. `CREATE_NO_WINDOW` sits
  behind `#[cfg(windows)]` (`brain.rs` is OS-neutral and has unix tests).
- **Never reuse someone else's brain when auto-start is on.** Add
  `owner::place_own`, which treats a Freefall brain already on the port
  like any other program and moves to the next free port (up to 10 on).
  The supervisor does not call `brain::ensure`. With `auto_start_brain`
  off, a brain the app did not start is named unverified, receives no keys
  and can never drive.
- Supervisor (pure decisions, thin thread): start when a session is wanted;
  restart with a fresh token when the provider, decider, speech spec, a
  base URL or a key in use changes (wait for the old brain's `stop` to
  return first); reconnect only when the mode or capture scope changes;
  restart once after a crash, then show the problem with Retry; stop the
  brain on Quit. Show the brain's `note:` lines to the user.
- Logs: create `%LOCALAPPDATA%\Parachute\logs` with three rotations. The
  brain's output goes there scrubbed of saved key values; the owner token
  is never written.
- The recipients lookup given to `disclosure::recipients` is built from the
  same `Launch`. Because of step 1 and `--config`, that is everything the
  brain can read.
- Development only: in debug builds, and only when `bundled_python(exe)`
  finds no bundled brain (not inside an install), `FREEFALL_DEV_PYTHON`
  names the Python to run the brain with. The code is behind
  `#[cfg(debug_assertions)]`; PR 28 adds a check that the shipped
  executable does not contain that string.

**Tests.** The exact argument and environment lists for several settings:
keys never among the arguments; inherited `FREEFALL_OLLAMA_BASE_URL`,
`FREEFALL_POINTER`, `FREEFALL_CONFIRMATIONS`, `FREEFALL_DECIDER` and
`openai_api_key` (lower case) absent from the child; only keys in use
passed; loopback host, `--only-named-hosted` and `--config` always present.
`place_own`: a listener that answers the Freefall probe at 8765 leads to a
start on 8766 with an owner token. Every restart rule. Output scrubbing. A
brain that dies. A remote base URL in the settings is named as a recipient.

**Real-desktop check.** No console window flashes when the brain starts.

**Safety.** Keys only in the child's environment. Loopback only. The owner
token is fresh for every start and never logged.

### PR 10: first run and recipient consent

**Built**, in review. Results in the progress log.

**Goal.** Nothing is captured or sent before the user has seen who receives
what and said yes, in a window instead of a terminal.

**Do.**
- `clients/core/src/consent.rs`: add a structured entry point next to the
  terminal one, which keeps its text and tests:
  `Request { recipients, new, first_time }`, `Answer { Accept, Decline,
  NoOne }`, `Gate::with_dialog(path, ask)`. The ask returns at once
  (accepted or not), which is what `Driver::open` needs. Same rules: one
  yes per set of recipients, a new company asks again, everything local
  still needs the first yes, an unreadable file is not a yes. Add
  `Gate::record(recipients)` for the app to store a yes, and
  `Gate::forget`.
- The app's gate uses `%APPDATA%\Parachute\consent.json` (D11).
- **The dialog is shown with no session open.** Before the brain starts,
  the app names recipients with `disclosure::recipient(spec, lookup)` for
  planner, decider and speech, so the names equal those `Driver::open`
  computes from `session.created`. If `open` still returns `NeedsConsent`
  (the brain reported a company that was not shown), the session is
  already closed; the app asks, stores the yes and opens a new session.
- First-run window (created by the PR 6 helper, so never in a frame),
  three pages, none skippable: what Parachute does and the four modes; what
  is captured and who receives it; how to stop (Esc twice, the tray Stop,
  and that Esc may not reach Parachute while an administrator window has
  focus). Then a capability check: capture supported, UI Automation
  reachable, the hooks can be installed, and a warning if the app runs as
  administrator.
- The consent dialog for later changes names what is new.
- `--self-test`, first half: with a throwaway settings folder, the fake
  secret store (never Credential Manager) and `fake:demo`, prove that no
  brain is started and no session opens before consent. Exit code 0 or 1.

**Tests.** The page state machine cannot reach "may send" without the
recipients page shown and accepted. Gate cases for the structured entry
(mirror the terminal ones).

**Safety.** No frame, no request and no brain with keys before the yes.

### PR 11: Settings A: model, keys, sharing

**Built**, in review. Results in the progress log.

**Goal.** A way to choose a model and save a key before the first request.

**Do.** One window (PR 6 helper and `theme`):
- Model: provider and model for the planner; the safety check ("on this
  computer" by default, or a named hosted model); speech shown but disabled
  until Phase 2. Providers: Anthropic, OpenAI, Gemini, OpenRouter,
  DeepSeek, Ollama, LM Studio, another OpenAI-compatible server, and the
  demo model. A base-URL field for the three local kinds. Default models
  come from `src/freefall/model_picks.json`.
- Keys: one row per provider with "Saved" or "Not set", Replace and Delete,
  and "Delete all saved keys". The entry field is a password edit
  (`ES_PASSWORD`). **While the key field is open no frame is captured.**
  No check of the key with the provider in Phase 1: the client has no
  HTTPS stack and no crate may be added.
- Sharing: full screen or one app; the app picker (running apps by
  executable name, plus recent ones; never the app itself, never
  `WindowsTerminal` or `ApplicationFrameHost`); hide password managers;
  forget accepted recipients.
- Changing a model, key or base URL restarts the brain (PR 9) and, if the
  recipients change, asks for consent again before the next frame.

**Tests.** The settings-to-recipients function for every provider
combination, including a remote base URL. The change-to-effect table
(nothing, reconnect, restart, ask again).

**Real-desktop check.** A full-screen frame saved while Settings is open on
the Keys page, with a fake value typed, shows the desktop behind it and
neither the window nor the value.

### PR 12: session thread and shell

**Built**, in review. Results in the progress log.

**Goal.** Everything of milestone 1 that needs no window.

**Do.**
- Session thread, created once: creates `win::Runtime`, waits for the
  supervisor's brain, builds `ClientConfig` (mode, scope, owner token,
  hide password managers, `ConfirmPolicy::Deny` until PR 14), opens the
  driver, then loops on `step` (at least every 5 s) and the UI's commands.
  It only posts to UI windows and never waits on them. If it dies, the app
  shows the problem and asks to be restarted.
- The session rules of section 2 ("A session's life"): open on the first
  request, close after 120 s idle, a new session after every stop or
  mode, capture or display change.
- The tray Stop and the stop hotkey set the driver's stop flag directly.
- **A scripted planner never acts:** with `fake:` the session mode is
  dry-run, or guide when guide is chosen, whatever the selector says, and
  the app says so.
- Background needs a chosen app. Refuse it with a plain sentence otherwise.
- **Leaving cleanly.** The panic hook, Quit, `WM_ENDSESSION` and
  `WM_QUERYENDSESSION` call `win::input::emergency_release()` and then
  stop the brain, before returning. On `WM_WTSSESSION_CHANGE` (lock,
  disconnect) and on suspend: stop the task, release, close the session.
  The UI thread never waits on the session thread for more than 500 ms.
- `--self-test`, second half: a dry run with fake backends completes with
  nothing captured.

**Tests.** Shell state machine: every event and effect, including "a
request typed before consent waits for it", "a stale session's late events
are ignored" and "a request after Stop opens a new session". Gated real
test: the app's session code against the fixture with the scripted brain,
in dry-run, and in background through a test-only seam for the mode.

### PR 13: ask box

**Built**, in review. Results in the progress log.

**Goal.** Milestone 1: type a request, watch it run, stop it.

**Do.**
- A small topmost tool window near the tray (PR 6 helper): a text field
  (Enter sends), the mode selector, one line naming who receives data, the
  running status with a Stop button, the answer area (read-only,
  scrolling, Copy), a problem line with Retry.
- **Focus.** When a request is sent, the box gives the foreground back to
  the window that had it before the box opened. In background and (later)
  drive it hides while the task runs: status is the tray icon and tooltip,
  Stop is Esc twice or the tray menu, and the box reopens without
  activating when the task ends or an answer arrives.
- Tray: active icon while a task runs; the tooltip is the short sentence
  naming what is sent and to whom; the full sentence is in the box.

**Tests.** The shell model ignores a tagged Enter. Gated real tests: a
tagged Enter and a tagged click sent with `SendInput` to the focused ask
box send nothing; with the fixture under the tray corner, a background
click at that corner succeeds while a task runs.

**Real-desktop checks.** A dry-run request with the demo model chosen in
Settings (nothing leaves the PC). The ask box is not in a saved frame. The
yellow capture border disappears within a second of a task ending and
returns with the next request. Esc twice stops in every mode. In dry-run,
background and guide, typing in the ask box does not interrupt the task
(takeover applies in drive, and in dry-run only while a `wait` is queued);
do not change the rule to make typing count.

### PR 14: confirmation pill

**Built**, in review. Results in the progress log.

**Goal.** Milestone 2, first half: risky steps ask in the app, and the agent
can never answer.

**Do.**
- The app's sessions **always** use `ConfirmPolicy::Ask`. `confirm_risky`
  off only sets `ClientConfig.confirmations = false`; the brain then asks
  less, and whatever it still asks (credentials, signatures, payments) is
  shown. It never means `Approve` or `Deny`.
- The pill: `WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW`, shown
  with `SW_SHOWNOACTIVATE`, answers `WM_MOUSEACTIVATE` with
  `MA_NOACTIVATE` (a pill that took the foreground would move the agent's
  keys), created by the PR 6 helper. It shows the brain's summary, a
  countdown, Cancel and "Do it now".
- "Do it now" is **not** a button control (those also fire on a posted
  click or a UI Automation Invoke). The pill hit-tests the left button
  down and up itself. A yes needs all of: both inside the rectangle; extra
  info not `EVENT_TAG` on both; the left button physically down
  (`GetAsyncKeyState`) at the down; an untagged, non-injected left press
  seen by the hook thread in the last 500 ms (pass `MSLLHOOKSTRUCT.flags`
  through `hooks::mouse` for this); not within 0.3 s of the agent's own
  input; and at least 0.5 s since **the pill was shown** for this request
  (its own clock, as well as core's from arrival).
- No default button. Enter and Space do nothing. Esc cancels (core, PR 4).
  A timeout is a no. A pill that could not be shown answers no. Every yes
  is logged with its source.
- If yes A is given: the countdown pauses while the pointer is over the pill.

**Tests.** Pill model: each rule above. Gated real test: a tagged click on
"Do it now" is ignored; a posted `WM_LBUTTONDOWN`/`UP` pair is ignored.

**Safety.** Do not change `InputArbiter` or the takeover rule to make
approvals survive; PR 25 measures that.

### PR 15: Settings B: safety and general

**Built**, in review. Results in the progress log.

**Do.** Add to the settings window: confirm risky steps and the wait (1 to
10 s); hotkeys; start the brain automatically; start at sign-in (off by
default; the value under the user's Run key is the quoted full path plus
`--tray`, rewritten at start when the path differs, removed when turned
off); the Drive section, greyed out until PR 26.

**Tests.** The Run value's quoting. The change-to-effect table grows.

### PR 16: Draw model A: parser and client checks

**Built**, in review. Results in the progress log.

**Goal.** A typed parser for every drawing line, tested on any OS.

**Do.** New `clients/core/src/draw/`:
- Every line in `x-draw` (`protocol/freefall-protocol.v1.json`): box,
  highlight, circle, ellipse, line, arrow, stroke, step, label, card, text,
  pen, marker, erase, clear, answer, with their options (`@id`, `color=`,
  `icon=`, `width=`, `speed=`, `straight`, `keep`). The brain rewrites
  draw lines to a canonical form before sending, so parse that form. The
  reference is `app/Sources/FreefallCore/Draw.swift`. Do not depend on
  `clients/brain/lines` from core (it pulls the regex engines into both
  client binaries).
- Client checks: bounds against the frame, text limits, colour alpha at
  least 0x40, Apple logo icons refused, links flattened to plain text
  (two simple scans).
- `asks_for_secret`, written by hand (no regex in core): lowercase the
  text; for each whole-word match of enter, type, give, send, share, tell,
  provide, paste, input, write, reenter, re-enter, confirm, submit, say,
  "read out", "what's", "what is", look for a whole-word password,
  passcode, passphrase, pin, or "(verification, security, one-time, one
  time, 2fa, login, sms, authentication) code", each with an optional
  plural s, starting within the next 30 characters with no full stop or
  newline in between. When in doubt, refuse.

**Tests.** Port the parser cases of
`app/Tests/FreefallCoreTests/DrawTests.swift`. Every `asks_for_secret`
case in `tests/test_draw.py` and `DrawTests.swift`: a text Python refuses
must be refused here.

### PR 17: Draw model B: the board

**Built**, in review. Results in the progress log.

**Do.** Ids; replace by `@id`; at most 24 on screen with the oldest unkept
one evicted; at most 8 kept (`draw_limit`); erase by id or rectangle;
clear; expiry (6 s life, fades); pause (`draw_paused`). Each drawing
remembers the frame region it was placed from.

**Tests.** Port the board cases of `DrawTests.swift` and
`DrawClientTests.swift`.

### PR 18: Draw model C: geometry and layout

**Built**, in review. Results in the progress log.

**Do.** Frame pixels to global physical pixels through `plan::Mapping` (add
the size scaling it lacks); placement of labels and cards; arrow shapes;
the markdown subset of the answer card (headings, paragraphs, lists,
numbered steps, fenced code, rules); a `TextMeasure` trait so layout is
testable with a fixed-width fake.

**Tests.** Port the geometry cases of the two Swift suites.

### PR 19: overlay seam and show path

**Built**, in review. Results in the progress log.

**Goal.** Core can hand `point` and the four older lines to an overlay. No
capability or schema change yet.

**Do.**
- `backend.rs`: `trait Overlay` (show a placed drawing, move the pointer
  glyph, remove, clear, which ids are showing, and "is this rectangle over
  visible parts of the bound app's windows") and a recording fake in
  `fakes.rs`. Calls must not block: the session loop never sleeps.
- **Do not add a field to `Backends`** (its Linux construction sites are in
  Linux-only code). Add `Client::set_overlay(Box<dyn Overlay>)`, called
  before `start` like `set_user_monitor`; `Driver::open` takes an
  `Option<Box<dyn Overlay>>`. An overlay is set only when `owner_token` is.
- `Client::run`: show lines take the show path: stopped check, frame
  mapping by `frame_seq`, for `#N` forms the same table lookup and live
  re-read as element lines, then the acknowledgement. They never go
  through the acting mode gate and never reach `Input`.
- **`point` is never refused for drawing reasons.** The only errors a
  `point` may return are `bad_command`, `no_frame_mapping` and, for `#N`,
  `stale_target`. When drawing is paused, over a limit, or the point or
  its label would cover a password field: acknowledge ok and show nothing,
  or the glyph without the label.
- **Session not bound to an app:** only `point` (the glyph; its label is
  an event for the ask box) reaches the overlay. `circle`, `arrow`,
  `highlight` and `clear` keep PR 2's `noop` acknowledgement and show
  nothing. Nothing is refused.
- `ink.draw` and the preview target in `computer.safety.started` stay
  ignored in Phase 1. Say so in a comment.

**Tests.** Guide mode: show lines pass, acting lines are still refused, the
fake input stays empty. A full-screen session with an overlay present
records no shape for circle, arrow and highlight. `point` while paused is
acknowledged and shows nothing.

### PR 20: `draw` capability, `draw.event`, schema

**Built**, in review. Results in the progress log.

**Do.**
- Capabilities: keep `CAPABILITIES` as the array of every capability these
  clients may send and add `"draw"` (the spec test keeps checking each
  against `x-capabilities`). Build the list in `Client::start` by name,
  not by index: `ax.query` always; `ax.elements` when bound; `draw` only
  when an overlay is set, the session is bound to an app and
  `owner_token` is set. Never `draw.visible`.
- Draw verbs take the show path with the `draw_*` errors.
- **Password fields.** Read the target's tree for the newest frame and walk
  the raw tree (as `privacy::types_into_secure` does), not the element
  table, which is cut at 150 rows: refuse a drawing whose rectangle,
  stroke, label or card overlaps any secure node (`draw_secure_field`). A
  tree read that fails, or no frame to read it for, counts as an overlap.
- **Other windows.** Refuse a drawing (`off_target_window`) unless its
  rectangle lies over visible parts of the bound app's windows; the
  overlay seam answers this with the same `WindowFromPoint` plus owner
  test the input backend uses, at the four corners and the centre. A
  Private-mode frame shows the target even where another window covers it.
- **A drawing belongs to the frame it was placed from.** On every capture
  cycle, when the bound window's region differs from a drawing's, when
  the window is minimised or closed, when the display changes, or when the
  new tree puts a secure node under it: remove it and send `draw.event`
  (`dismissed` by client, or `cleared` when all go). Following a moving
  window (`moved`) is not in Phase 1; say so in the schema note and README.
- `draw.event`: send `protocol::brain::DrawEvent` (it exists and is
  schema-checked); add one case to `clients/core/tests/spec.rs`. Senders:
  cleared, dismissed (by client), paused, resumed. One untagged Esc clears
  all drawings and reports `cleared`; it still counts toward Esc twice.
  Nothing is sent after stop.
- `driver::Command` gains `ClearDrawings` and `PauseDrawing(bool)`.
- Schema first: delete only the `windows` key of `x-todo`; rewrite the
  `linux` value in full (it says "same as Windows"); change "TODO: Windows
  and Linux." to "TODO: Linux." in the `draw.event` description; say the
  Windows app draws only in sessions bound to one app. Then
  `protocol/README.md`, the `TODO(draw)` comments in `lines.rs` and on
  `ev::DRAW_EVENT`. Run the protocol tests and the full Python suite.

**Tests.** Capability sent or not in each combination. A password field
past row 150; a failed read; a window that moves under a kept drawing; a
drawing over another app's window. Each client error. One Esc clears and
Esc twice still stops. The spec tests.

### PR 21: overlay windows and renderer

**Built**, in review. Results in the progress log.

**Goal.** Pixels on screen, on the design PR 7 proved.

**Do.**
- One window per monitor on the overlay thread, the six styles of PR 7,
  sized to the monitor's rectangle in physical pixels, shown without
  activating, excluded from capture. Created when the first drawing
  arrives; destroyed 10 s after the board is empty (two full-monitor swap
  chains are about 33 MB).
- Direct2D device context on a DirectComposition swap chain, premultiplied
  alpha, DirectWrite for text (the `TextMeasure` of PR 18). Redraw only
  while something animates.
- Sizes the spec gives in points (stroke widths, badge 26, fonts, card
  width 260) are multiplied by that monitor's DPI over 96. Positions are
  already physical pixels.
- Windows are rebuilt on `WM_DISPLAYCHANGE` and `WM_DPICHANGED`, from the
  same monitor list capture uses.
- Fully click-through. The user's controls are Esc and the tray menu
  (Clear drawings, Pause drawing).
- The answer card is shown in the ask box's answer area, not on the overlay.

**Real-desktop check.** On a monitor at 150 percent, a box around the
fixture's button lines up with the button. Repeat PR 7's checks 1 to 3
with real drawings.

**Safety.** The overlay never takes focus, never takes a click, never
injects input, and is never composited into a Private-mode frame.

### PR 22: pointing and drawing switched on

**Built**, in review. Results in the progress log.

**Goal.** Milestone 3.

**Do.** Give the app's sessions the Windows `Overlay` (a channel from the
session thread to the overlay thread carrying placed drawings in global
physical pixels). `point` flies a pointer glyph to the place and shows a
ripple; the real pointer never moves. In a bound session the full drawing
set is on and `draw` is sent. In a full-screen session only the glyph is
shown and labels go to the ask box. Tray menu: Clear drawings, Pause
drawing. The `draw` setting off means no overlay and no capability.

**Tests.** Gated real test: a guide session bound to the fixture with a
scripted brain that draws a box on the button and an answer; check the
acknowledgements, that no input was posted, and that Esc clears and reports.

**Real-desktop check.** Guide mode on Notepad with the scripted model.

### PR 23: Displays A: choice, disclosure, a display that vanishes

**Built**, in review. Results in the progress log.

**Do.**
- Full screen, `display` "auto": the monitor of **the window that was in
  front before the ask box opened**, else the pointer's, else the primary.
  A different display means a new session.
- The setting can name one monitor; store its device interface path
  (`EnumDisplayDevicesW` with `EDD_GET_DEVICE_INTERFACE_NAME`). The GDI
  name `\\.\DISPLAYn` can be reassigned when monitors are re-plugged. When
  that monitor is absent the choice falls back to automatic.
- `Client::start` puts the session's display first in
  `session.create.displays` for full screen too (today only for Private):
  the brain files a frame under `displays[0]` until its metadata arrives
  and treats a mismatch as a stale target.
- The disclosure sentence and the tray tooltip name the display really shared.
- A display that disappears mid-session ends the session with a plain
  message instead of "unknown display".
- A capture fake with several displays, negative origins and a layout
  change between frames.

**Tests.** Display choice; the vanished display; `session.create` order;
mapping with a monitor at negative coordinates. Gated real test: a frame
from display 2.

### PR 24: Displays B: follow the bound window, mixed DPI

**Built**, in review. Results in the progress log.

**Goal.** Milestone 4.

**Do.**
- Following is opt-in: `ClientConfig.follow_target_display: bool`, default
  false, set only by the app. When true, `capture_once` calls
  `privacy::private_display` after `refresh()` and updates the display in
  `cfg.scope` before `plan_capture`. When it finds no window, keep the
  last display so the frame is refused; never fall back to another one.
  The runner and both headless clients keep choosing once.
- This plan does not capture several monitors into one frame. The Mac app
  does not either.

**Real-desktop checks** (the owner sets one monitor to 125 or 150 percent,
then back):
- Frames, element rects, the overlay box and a click by element line up on
  both monitors; move the fixture across while a session runs.
- A background `click X Y` (a pixel line, not `#N`) on the fixture's
  button on the scaled monitor, with the fixture run `--dpi unaware`,
  `system` and `permonitor`. Posted coordinates go to a window that may
  work in scaled units. If the first two miss, fix
  `clients/windows/src/win/input.rs`: convert under the target window's
  DPI context (`SetThreadDpiAwarenessContext(GetWindowDpiAwarenessContext(h))`,
  then `PhysicalToLogicalPointForPerMonitorDPI` and `ScreenToClient`),
  restore the thread's context, and keep the owner check unchanged.

### PR 25: drive checks on a real desktop

**Built**, in review. Results in the progress log.

**Goal.** Run what the code's `TODO(drive)` lists, on this PC, and write
down the results. Needs only PR 5: these tests drive the input backend
directly and set `drive_consent` themselves.

**Do.** Gated tests, own file, one process each, the fixture (`--topmost`)
bound as the Private target. Every test that types starts with a click in
the Name field and types text with no Return and nothing a shell would run.
1. A key the agent holds is left out of the modifier guard (covered today).
2. Held keys are released on Esc twice.
3. Held keys are released on takeover.
4. Held keys are released when `SendInput` is cut short. **Not automated:**
   a non-elevated test cannot cause it. Keep the pure test in `keys.rs` as
   the proof and add one manual run: start a 200-character typed line,
   the owner triggers a UAC prompt and cancels it, then record each held
   key's state and the log line. If a key is still down, stop and report.
5. Held keys are released on exit and on drop, and by
   `emergency_release()` from another thread.
6. Takeover fires in the middle of a batch.
7. In Private mode, points and keys outside the target are refused, and
   keys are refused when the target is not in front.
8. Approve a confirmed `type` with a click and move the pointer away
   normally, ten times; record how many ran and how many were stopped as
   takeover. (D12 depends on this.)
Also: pointer move and click on the fixture's button; paced typing and
what the fixture read back (`name=`); a stop in the middle of a typed
line; the time from Esc twice, and from the tray Stop, to the last posted
event for a drag and for a long batch, measured from the session's own
monitor (do not start a second one); the hook liveness probe; kill the app
while it holds Shift and record what state the key is left in; the same
click on display 2 (after PR 23). A guard releases held keys if a test panics.

Tell the owner before each run: these tests move the pointer and type. Run
with hands off, the fixture in front, nothing unsaved open.

**Done when.** `docs/windows-progress.md` has a table of the checks with
pass or fail, the stop latencies and the Windows build.

### PR 26: drive consent

**Built**, in review. Results in the progress log.

**Goal.** The consent step the code's TODO asks for. Drive still cannot run
after this PR: the mode stays greyed out until PR 27.

**Do.**
- A Drive section in Settings with a warning screen in plain words:
  Parachute will move your pointer and type with your keyboard; how to stop
  (Esc twice, or just use the mouse or keyboard); that Esc may not reach
  Parachute while an administrator window has focus; that confirmations
  stay on. The switch is off by default and turning it on is the only way
  `drive_consent` becomes true.
- The app sets `ClientConfig.drive_consent` only when the setting is on and
  `cfg.owner_token` is set (`start` then fails unless the brain proves
  it). Otherwise Drive is not offered, and a stored mode of drive opens as
  dry-run with the reason shown. **There is no fallback that acts.**
- Turning consent off while a drive session runs stops the task and closes
  the session.
- Verify first: the brain's gate reads the keys the agent holds from
  `client.state` (`src/freefall/server/dispatch.py` lines 146 to 156), and
  the Rust client never sends it (`Client::send_state` is called only from
  tests). Find when the Mac app sends it (`ClientSession.swift`) and send
  it at the same moments in drive sessions. This is a requirement for PR 27.
- With no bound app every typed line, Return and Space needs a confirmed
  line (existing fail-closed rule). Update the comment in `session.rs`
  that justifies it by "this client refuses Drive".
- `parse_args` keeps refusing `--mode drive` (D5). Leave its message and
  the `TODO(drive)` text as they are until PR 27.

**Tests.** `session.create` carries `drive_consent: true` only after the
switch and only with an owner token; a session with it off refuses every
acting line; consent withdrawn mid-task; `client.state` sent in drive; the
headless refusal test still passes.

### PR 27: drive enabled in the app

**Needs.** PR 25 all green; the gated own-window tests of PR 13 passing in
a drive session; D12 and D13 answered; the owner's explicit yes.

**Do.** Enable Drive in the ask box and the tray menu when consent is on:
for a bound app, and for full screen only if D12 says so. Reword the
`TODO(drive)` comment and the refusal message to record that the checks
ran and where the results are; update the two READMEs and `SECURITY.md`.
The headless refusal stays. **Leave `clients/windows/packaging/freefall.cmd`
alone:** it still runs the headless client in dry-run, so its sentence "It
does not click or type yet" stays true and a test pins it.

### PR 28: the MSI ships the app

**Built**, in review. Results in the progress log.

**Goal.** Milestone 6. Many Python tests pin the packaging text.

**Do.**
- Build `parachute-app.exe` inside step 1 of `build-msi.ps1` (keep the four
  step labels: two tests slice the script at them) with the same flags as
  the client (`crt-static`, both `--remap-path-prefix`); stage it in
  `bin\`; run `check_msi.py imports` on it too; add a check that it does
  not contain the string `FREEFALL_DEV_PYTHON`.
- The Start menu entry "Parachute" runs the app, with an icon (a WiX `Icon`
  from `assets/parachute/parachute.ico`). `freefall.cmd` stays as a second entry,
  "Parachute (terminal)", with its dry-run assertions unchanged. Reword its
  "already running" text to name the tray app.
- Update together: `build-msi.ps1`, `Freefall.wxs`, `check-msi.ps1`,
  `scripts/ci/check_msi.py`, the msi jobs in `ci.yml` and `release.yml`
  (keeping the strings the tests look for and the workflow policy,
  `scripts/ci/gate.py workflows`), `tests/test_windows_msi_installer.py`,
  `tests/test_check_msi.py`, `tests/test_msi_paths.py`,
  `tests/test_msi_rustflags.py`, `tests/test_msi_wix.py`,
  `tests/test_windows_msi_python.py`, `tests/test_version.py`, the
  READMEs, and the "one binary per OS" line in `clients/MONOREPO.md`. Keep
  Parachute's upgrade code (new since the rename, so Parachute and Freefall
  install side by side). The release asset names still say Freefall: change them
  here. The
  app never writes into the install folder.
- The app exits on `WM_QUERYENDSESSION` and `WM_ENDSESSION` so an upgrade
  can close it; check by upgrading with the app running. The README says
  what uninstall leaves behind.
- Add the new gated tests to the Windows CI job. The two-monitor and
  mixed-DPI ones cannot run on the runner; mark them.
- This PC cannot build the MSI until the signer question is settled. With
  the owner's yes, the fork's msi job uploads the built MSI as an artifact
  (the pinned `upload-artifact` and seven-day retention that `release.yml`
  already uses) so it can be tried on their PC. Do not run `check-msi.ps1`
  here: it installs for all users, needs administrator rights and edits
  the machine PATH.

---

## 6. What must be checked on a real desktop

Collected from the briefs, so nothing is assumed from reading code:

- A capture-excluded window is absent from a Windows.Graphics.Capture
  monitor frame on this Windows build; a layered, click-through, topmost
  window is skipped by `WindowFromPoint`; the overlay never changes the
  foreground window (PR 7, again in PR 21).
- Two sessions in one process, on one thread and on two (PR 5).
- Tagged input sent to Parachute's own windows changes nothing (PR 13, PR 14).
- The yellow capture border goes away between tasks (PR 13).
- A key typed into Settings is in no frame (PR 11).
- Mixed DPI: frames, element rects, overlay and clicks line up, including
  a pixel click on a window that is not DPI aware (PR 24).
- Every drive item in PR 25, the stop latencies, and what a killed app
  leaves held.
- The tray icon survives an Explorer restart (PR 6).
- With an administrator window in front: Esc twice, UI Automation and
  input. Record it; fixing it is Phase 5's `uiAccess` build and needs its
  own safety review.

## 7. Baseline B: provider runs (when keys exist)

Not Phase 1 code, but the missing half of Phase 0. For each of Anthropic,
OpenAI, Gemini and one local model:

1. In a terminal that holds only that company's key (`$env:ANTHROPIC_API_KEY
   = Read-Host key`), start the brain:
   `.venv\Scripts\python.exe -m freefall.cli serve --only-named-hosted --decider local --provider <vendor:model>`
   Without `--only-named-hosted`, a key in the environment can switch on a
   hosted safety check from another company and mix the numbers. Take the
   model names from `src/freefall/model_picks.json` and
   `app/Sources/FreefallCore/BrainLaunch.swift` lines 43 to 56.
   `python -m freefall.cli doctor` lists what is set.
2. Open Notepad, then in a second terminal:
   `C:\ft\debug\freefall-windows.exe --text "type hello" --mode dry-run --private Notepad --seconds 60`
   `--private Notepad` sends only Notepad's window to the provider, not the
   whole screen. The client prints "brain not verified" (expected for a
   brain it did not start) and asks before the first frame. The owner answers
   that question himself on the first run for each provider; the yes is
   remembered, so runs two and three do not ask. Never pass `--yes` for him.
3. Three runs each. Record: finished or not, steps, seconds from request to
   done, the client's and the brain's peak memory.
4. Then the same in background mode, then against File Explorer and Edge.

Put the table in `docs/windows-progress.md`. One run is not a success rate;
say how many runs each number comes from.

## 8. Risks

| Risk | What to do |
|---|---|
| PR 7's probe fails on this build | Stop before PR 10. Without capture exclusion the ask box, pill and overlay all need another design |
| The reason two backend builds in one process fail is deeper than apartment lifetime (PR 5) | One long-lived set of backends for the app's life; `WinCapture`'s target is fixed at construction, so re-binding needs a new method |
| Approving a typed line in full-screen drive often counts as takeover (PR 25, check 8) | A yes goes out only when the hand rests (W1 of `docs/windows-whole-screen-plan.md`); do not loosen the takeover rule |
| A hard kill of the app leaves a key held | Measured in PR 25; `emergency_release` covers every exit the process sees |
| Raw Win32 windows take longer than a toolkit would | Keep them plain; no custom drawing outside the overlay |
| Full-screen sessions get no drawings (D4) | Guide works fully for a bound app; revisit with the owner after M3 |
| The local MSI build stays blocked | The fork's CI builds it and uploads the artifact |
| Upstream moves the `windows` pin or the lock file | Rebase the stack; each branch that edits `Cargo.lock` will conflict |
| Upstream may not accept a second Windows program | The fork carries the difference; the core fixes (PR 2, 3, 4, 16 to 20) stand alone and can be offered first |
| The brain's wording says "Freefall.app" and "Keychain" when an app starts it | Cosmetic; fix in the brain later, Python first |
