# Freefall on Windows: progress log

One entry per work block: what was done, what was measured, what is next.
The plan this log tracks is `HANDOFF.md` (goal and phases) and
`docs/windows-phase1-plan.md` (the Phase 1 pull requests, one brief each).

Rules for whoever writes here:

- Record only what was measured, with the command, the count of runs and the
  tool versions. Anything not measured is listed as "not measured" with the reason.
- No machine paths with a user name and no email addresses. Write
  `%USERPROFILE%`. The repo's leak scan (`scripts/ci/gate.py leaks`) fails
  on both in tracked files, but it skips `docs\`, so nothing checks this
  file: keep it clean by hand. If the fork is public, so is this log.

---

## Phase 0: baseline (23 and 24 December 2026)

Checkout: upstream `walidboulanouar/freefall` at `9c4912d` (main, one commit
past v0.3.0), cloned to `C:\ff`. Branch `windows/phase-0-baseline`. Nothing in
the tree was changed except the files this phase adds: `HANDOFF.md`,
`CLAUDE.md`, `docs/windows-progress.md`, `docs/windows-phase1-plan.md`.

### Machine

| | |
|---|---|
| OS | Windows 11 Pro, build 26300 (an Insider build) |
| CPU, RAM | Intel Core i7-11700F (8 cores, 16 threads), 32 GB |
| Displays | Two, 1920x1080 each, side by side (display 2 to the right of the primary) |
| Shell | Windows PowerShell 5.1 (PowerShell 7 is not installed), not elevated |

### Toolchain

| Tool | State |
|---|---|
| Rust | Was missing. Installed rustup 1.29.3 (winget `Rustlang.Rustup`) with toolchain **1.98.1**, minimal profile plus clippy and rustfmt. 1.98.1 is what the Makefile and CI pin; `rust-version = 1.85` in `clients/Cargo.toml` is only the minimum. |
| MSVC | Visual Studio Build Tools 2026 (MSVC 14.51) and Windows SDK 10.0.26100 were already installed. |
| Python | 3.12.10 and 3.15.1 were installed. The venv uses **3.12**, as CI does. uv 0.14.0. |
| make | Not installed, and not needed: the Makefile is POSIX only (`.venv/bin/python`). CI runs the same commands directly on Windows; so does this log. |
| For the MSI | Python 3.13.18 (uv-managed) and the .NET SDK 10.0.405 (for WiX 5.0.2), both under `%USERPROFILE%\.freefall-dev`, not on PATH. |
| Not installed | `gh`, PowerShell 7, Ollama, LM Studio. No provider key is set in the environment. |

Build output goes to `C:\ft` (`CARGO_TARGET_DIR`), except the MSI build, which
must use the default `clients\target` (the script copies from there).

### Commands (the Makefile recipes, for PowerShell)

```powershell
$env:PATH = "$env:USERPROFILE\.cargo\bin;$env:PATH"
$env:CARGO_TARGET_DIR = "C:\ft"
$env:FREEFALL_PYTHON = "C:\ff\.venv\Scripts\python.exe"

# make venv
uv venv --python 3.12 .venv
uv pip install --python .venv\Scripts\python.exe -e ".[dev]"

# make test-clients
cargo test --locked --manifest-path clients/Cargo.toml

# make test-protocol (the Swift part runs on macOS only)
.venv\Scripts\python.exe -m pytest -p no:cacheprovider tests/test_protocol_spec.py
cargo test --locked --manifest-path clients/Cargo.toml -p freefall-client-core --test spec
cargo test --locked --manifest-path clients/Cargo.toml -p freefall-protocol --test spec

# make check-windows, and the clippy step of the CI rust job
$env:RUSTFLAGS = "-D warnings"
cargo check --locked --manifest-path clients/Cargo.toml --workspace --all-targets --target x86_64-pc-windows-msvc
Remove-Item Env:RUSTFLAGS
cargo clippy --locked --manifest-path clients/Cargo.toml --workspace --all-targets -- -D warnings

# the brain's own suite (CI job python-windows)
.venv\Scripts\python.exe -m pytest -p no:cacheprovider

# the real-desktop tests: one process per test, FREEFALL_WINDOWS_E2E=1
cargo test --locked --manifest-path clients/Cargo.toml -p freefall-windows --test e2e_windows -- --exact <test name> --test-threads=1 --nocapture
```

### Test results

| Suite | Result | Wall time |
|---|---|---:|
| Rust, `cargo test --locked` (make test-clients), debug | **377 passed, 0 failed, 2 ignored**, 30 test binaries | 171 s (plus 36 s to build from clean) |
| Protocol spec: pytest / core / protocol crate | 10 / 4 / 5 passed | 2 s / 7 s / 7 s |
| Gate timing guard (`-p freefall-gate --test backtracking --release`) | 3 passed | 338 s |
| Clippy, warnings denied, whole workspace | clean | 15 s |
| `cargo check --target x86_64-pc-windows-msvc`, warnings denied | clean | 19 s |
| Python brain, `pytest` (7,415 collected) | **7,289 passed, 6 failed, 120 skipped** | 684 s |
| Real-desktop e2e (`clients/windows/tests/e2e_windows.rs`) | **4 of 4 passed** | 0.5 s, 0.6 s, 1.9 s, 0.8 s |

The six Python failures are all from this machine's setup, not from the code:

- Five in `tests/test_install_script.py` run `sh`, which is not on PATH here.
  With Git's `usr\bin` in front of PATH the file gives 6 passed, 8 skipped.
- `tests/test_acting_lock.py::test_another_process_holds_it_until_it_dies`
  fails every time when pytest runs from a venv. The venv's `python.exe` is a
  launcher that starts the real interpreter as a child. The test kills the
  launcher and tries the lock once, at once; the lock was free 21 ms later
  (measured, one run). With the base interpreter as the holder it was free
  at once. The lock fails closed (it refuses to act), so this is a test race,
  not a safety gap. CI does not see it because CI runs without a venv.

The e2e run is the first on a real PC rather than the `windows-latest` runner.
It covered: a Private-mode background session against the fixture app (type
by `SetValue`, press by `Invoke`, the password field listed by role only, the
secret never read), a full-screen frame of the primary display (1920x1080
JPEG), the hooks ignoring the agent's own tagged Esc and stopping on the
user's Esc twice, and drive holds (Shift held, left out of the modifier
guard, released; an off-target point refused in Private mode).
An empty Notepad was put in front first so the four Esc presses the hook test
sends landed there.

### Measured numbers

**Brain overhead with a stub model** (the repo's own offline benchmark; no
screen, no model, no network; `kind: simulator`):

`.venv\Scripts\python.exe scripts\bench_speed.py --runs 20 --stt-ms 0 --ttft-ms 0 --decide-ms 0 --jitter 0 --endpoint release:0 --label zero-model-win11`,
20 runs per scenario, seed 1, Python 3.12.10. Milliseconds from the end of
speech, p50 / p95. The M1 Pro column is the committed
`benchmarks/speed-release-zero-model.json`.

| Scenario | First action, this PC | First action, M1 Pro | Done, this PC | Done, M1 Pro | Success |
|---|---:|---:|---:|---:|---:|
| search | 19 / 50 | 7 / 17 | 176 / 208 | 162 / 178 | 20/20 |
| answer (first written answer) | 39 / 55 | 21 / 40 | 102 / 117 | 68 / 97 | 20/20 |
| scroll | 56 / 80 | 4 / 9 | 212 / 237 | 4 / 11 | 20/20 |
| find | 32 / 56 | 26 / 28 | 1541 / 1573 | 1529 / 1534 | 20/20 |
| click | 32 / 47 | 26 / 30 | 188 / 206 | 184 / 189 | 20/20 |

Windows timers tick about every 15.6 ms, so these values come in steps of
that size. The scroll row differs from the Mac's by more than that and is
worth a look when the brain is ported (the raw file is
`.scratch\perf\speed-result-zero-model-win11.json`, not committed).

**Memory and start-up** (one run each):

| What | Value |
|---|---:|
| Python brain idle, 5 s after it listens (`clients/scripts/fake_brain.py`, the real Hub with the scripted model) | 38.9 MB working set, 29.4 MB private, plus 4.2 MB for the venv launcher |
| Same brain after one client session | 39.8 MB working set |
| Brain start to listening | 776 ms |
| Client connection check (`freefall-windows.exe --fake`, debug build) | 168 ms, exit 0 |

**Sizes:**

| What | Size |
|---|---:|
| Published v0.3.0 `Freefall-windows-x64.msi` (GitHub release metadata) | **29.5 MB** |
| Release client `freefall-windows.exe` (LTO, stripped, `crt-static`) | 1.44 MB |
| Debug client | 3.51 MB |
| python.org embeddable Python 3.13.17: archive / unpacked | 10.9 MB / 21.6 MB |
| Debug build output for the whole workspace (`C:\ft`) | 2.36 GB |

### Not measured, and why

| Number | Why not |
|---|---|
| Task success rate, steps per task, latency per step with a real model | No provider key is set and no local model is installed. The owner chose to wait for their keys instead of a stub-model run against Notepad. |
| Notepad, Explorer and Edge runs, with each of the four providers | Same. |
| Client memory during a real capture session (idle and peak) | Needs the run above. |
| Capture to JPEG time for one 1080p frame | The client has no timing output. The full-screen e2e test takes 0.38 s in all, which includes creating the D3D device and the capture session, so it is only an upper bound. PR 1 of Phase 1 adds a timing harness. |
| Size of a locally built MSI | The build stops at a signature check: see the next section. |

### Findings on this PC

1. **The MSI cannot be built here without changing a safety pin.**
   `clients/windows/packaging/build-msi.ps1` got through step 1 (release
   client, 40 s) and the SHA-256 check of the Python archive, then refused
   `vcruntime140.dll` and `vcruntime140_1.dll`: Windows reports their catalog
   signature as valid, signer "Microsoft Windows", issuer "Microsoft Windows
   Production PCA 2026", thumbprint `667BBA1E1F478221AA65DE4F75187A751B03A453`.
   The script accepts only thumbprint `AD714D3C…` for that signer. Nothing
   was changed. Adding a thumbprint is a reviewed decision for the owner (or
   upstream); building the MSI in CI on the fork avoids the question.
   The build also needs a real console: under Windows PowerShell 5.1 with
   redirected output, cargo's progress on stderr stops a script that sets
   `ErrorActionPreference = "Stop"`. CI uses PowerShell 7.
2. **The installer is already under the 30 MB target.** The handoff expected
   "100+ MB" with Python inside; the published MSI is 29.5 MB. Moving the
   brain to Rust will still shrink it, but the size target is not the reason
   to do it.
3. **The Python brain idles at about 43 MB**, already under the 60 MB
   idle-memory target for the finished app. The Rust client and UI must fit
   in what is left, or the target needs restating for the period when both
   run.
4. **`python.exe` in a venv is a launcher on Windows.** Anything that kills
   the brain by process handle must kill the child too (the client already
   ties the brain to its stdin pipe, which covers it).

### Corrections to HANDOFF.md

| HANDOFF.md says | The tree says |
|---|---|
| `packaging/build-msi.ps1`, `tests/e2e_windows.rs` | `clients/windows/packaging/build-msi.ps1`, `clients/windows/tests/e2e_windows.rs` |
| Rust >= 1.85, `rustup default stable` | The toolchain is pinned to 1.98.1 (Makefile, CI, CONTRIBUTING.md) |
| `make venv`, `make test-clients`, `make brain` | The Makefile is POSIX only; use the commands above |
| The installer is "roughly 100+ MB" | 29.5 MB for v0.3.0 |
| The drive refusal is a runtime check in `runner.rs`, and the consent flow goes into `consent.rs` | The refusal is in `parse_args`, shared with the Linux client. `consent.rs` is the "who receives my screen" consent and knows nothing of drive. Drive has three gates: `parse_args`, `safety::check_mode` with `ClientConfig.drive_consent`, and the brain, which honours drive only for the app that proved the owner token |
| Remove the drive refusal (step 2), then check drive on a real desktop (step 3) | The code's own TODO keeps drive refused until both a consent flow exists and the checks have run on a real desktop. The refusal goes last |
| Draw lines: box, circle, arrow, step, label, card, pen | A client that advertises `draw` is sent every line in `x-draw`: fifteen shapes plus `clear`, `erase`, `answer` and `point`. Today the client even answers the four older lines (`circle`, `arrow`, `highlight`, `clear`) with `bad_command`, against the spec |
| Capture only works on the primary monitor | The capture backend can grab any monitor. "Primary only" is the default scope in core and the lack of a setting |
| Mixed-DPI coordinate mapping | The client is per-monitor DPI aware and works in physical pixels, so frames, element rects and drive input need no factor. DPI scales what the overlay draws (stroke widths, text). One open case: a background click by pixel is posted to the target window, and a target that is not DPI aware may read it in scaled units (checked in PR 24) |
| Settings and consent windows in Slint | Slint's licence is `GPL-3.0-only OR` two Slint licences. `clients/deny.toml` allows MIT, Apache-2.0, Unicode-3.0, Unlicense and IJG only, so Slint fails the merge gate |
| The app is `freefall.exe` | `freefall` is the brain's command-line name, and the safety gate has rules for a typed `freefall[.exe] run`. The plan names the app `freefall-app.exe` until the Rust brain replaces the Python one |
| The overlay is excluded from capture | Allowed, and stricter than the Mac app, where drawings are in the frames by default. The client must then never send `draw.visible` |
| `docs/` for this log | `docs/` is the project's public website folder upstream. Fine in a fork; move these files before offering a pull request upstream |

### Next

1. The owner: say "go" for PR 1. (The decisions at the top of
   `docs/windows-phase1-plan.md` are answered: see the last entry below.)
2. The owner: create the fork, switch on Actions, and give git a name and
   email. Nothing has been committed, and `origin` is still upstream.
3. The owner: put a provider key into the terminal that starts the brain
   (`$env:ANTHROPIC_API_KEY = Read-Host key`, not `setx`) and install Ollama
   or LM Studio. Then the Notepad dry-run and the provider baseline can
   run: "Baseline B" in the plan.

### Plan review (24 December 2026)

Revision 1 of the Phase 1 plan was checked against the code by four
reviewers (safety rules, core feasibility, Windows platform, policy and
sequencing). They found nine blockers and about fifty smaller problems;
revision 2 of the plan folds them in. The three that mattered most:

- The app's brain could have sent frames to a server the consent screen
  never named, through an inherited `FREEFALL_*` variable or the user's
  own brain config. The app's brain now ignores both.
- A fallback ran an acting session without the stop hooks. Now no session
  opens in any mode without them.
- In drive mode the agent's own typing could land in Freefall's ask box
  and be sent as a new request. Freefall now never targets, captures or
  accepts agent input on its own windows, enforced in code.

The full reviews, with a file and line for every finding, are in
`.scratch\phase1-review\` (not committed).

### Decisions accepted, Linux check added (24 December 2026)

- The owner accepted every recommendation in section 0 of the plan: D1 to
  D14, and yes to A (the countdown pauses under the pointer), B (the hook
  liveness probe) and C (the Linux target). Each pull request still needs
  their "go", and PR 27 a separate explicit yes.
- Installed the rustup target `x86_64-unknown-linux-gnu` for 1.98.1.
- The Linux view of the local gate works on this PC. On unchanged code,
  `cargo clippy --locked --manifest-path clients/Cargo.toml --workspace
  --all-targets --target x86_64-unknown-linux-gnu -- -D warnings` with
  `CARGO_TARGET_DIR=C:\ft\linux-check` is clean: exit 0, 31 s from an
  empty target folder (one run). It lints only; the Linux tests still run
  in CI.

### Rename to Parachute: decided, started (24 December 2026)

The owner is renaming the project to **Parachute** with a new look. This comes
before PR 1, and PR 1 still waits for their explicit go.

Decided by the owner:
- Colours: emerald, white and a small ember accent for live or active
  states. Draft values: deep 064E3B, emerald 047857, bright 34D399, mist
  D1FAE5, canvas F6FBF8, line D5E6DD, ink 10231B, muted 4B635A, ember
  D85A30 on FAECE7 with text 712B13. White on 047857 is 5.5:1. Waiting stays
  amber, stopped stays red. Logo draft: a white canopy on an emerald tile;
  tray icon outlined when idle, filled when active.
- Rename what people see. Internal names stay: the `freefall` Python
  package, crates, `FREEFALL_*` variables, `.freefall` folders, the
  handshake text, the wire protocol.
- New look for the Windows app and the brand (logo, README, installer).
  The Mac app's look and the website are not included.

Done (24 December 2026):
- Safety gate: a typed command that starts another agent is now also caught
  as `parachute` (Python and Rust, with test cases). `freefall` still matches.
- Visible text in the Rust clients (Windows, Linux) and the brain, including
  what the model is told its name is. The gate's reason text and the draw
  refusal changed in Python, Rust and both parity fixtures together.
- `parachute` is a second name for the `freefall` command; its help names
  whichever was typed.
- Installer: product, publisher, folder, Start menu entry and MSI name are
  Parachute, and its support links go to Parachute's repo. **It has its own UpgradeCode** (98EA903C-74F8-4B69-B6B0-E7074984F3AD)
  and component ids, so Parachute and Freefall install side by side. Never
  change that code again. The MSI itself has not been built: the signer
  question (finding 1) still blocks it on this PC.
- `assets/parachute/`: logo, app and tray icons, `tokens.json`, and
  `make_icons.py`, which draws the images.
- README: Parachute first, then Freefall's own documentation unchanged, with
  credit. LICENSE is unchanged.
- The Phase 1 plan: names, "The look" in section 2, a `theme` module in PR 6.

Still says Freefall, on purpose:
- The Mac app, its files (`Freefall.app`, `Freefall.dmg`), the Linux
  AppImage, the website in `docs/`, and brain text about those files.
- "tested with Freefall" in the model list: that is Freefall's benchmark.
- File names: `freefall-windows.exe`, `freefall.cmd`, `freefall-brain.cmd`,
  `Freefall.wxs`, and the release asset names.
- `update`: it looks for Freefall's releases. Parachute needs its own
  release address and signing key before updates mean anything (Phase 5).

Checked after the rename: Rust 377 passed, 0 failed; Python 7,297 passed, 1
failed (the venv lock race from the baseline), 120 skipped; Clippy clean for
Windows and Linux; ruff, formatting, leak and conflict scans clean. The Linux
and macOS tests and the MSI build run only in CI.

The demo dry-run used to check the `parachute` command took one local
screenshot without asking first. It was not saved and nothing was sent.

Name check: other products already use the name (Open Parachute, an AI
assistant; Parachute Backup), and `parachute` is taken on PyPI, crates.io
and npm. That matters only for publishing.

---

## Phase 1, PR 1: dev runner, fixture switches, timing harness (24 December 2026)

Branch `windows/p1-01-dev-runner`. Not committed. Built as the brief says,
with one change: the fixture prints `name=TEXT` only with `--report-name`.
The brief wanted it always and also wanted the existing tests untouched; one
of them expects `pressed` as the first line after `ready`.

- `clients/windows/scripts/dev.ps1`: `venv`, `test`, `protocol`, `lint`,
  `lint-linux`, `python` (parallel parts), `e2e`, `timing`. Run under Windows
  PowerShell 5.1; not tried under PowerShell 7, which is not installed here.
- Fixture switches `--at`, `--topmost`, `--dpi`, `--report-name`, each checked
  on screen (`--at` also on display 2).
- `clients/windows/tests/timing_windows.rs`. Windows sends a frame only when
  something changed, so each grab is timed on a changed and on a still screen.

**Timing on this PC** (`dev.ps1 timing -OnThisDesktop`, release build, one
run, Windows build 26300). A frame is the whole path a session takes: layout,
window list, plan, grab, password-manager blackout, JPEG.

| What | n | p50 | p95 | max |
|---|---:|---:|---:|---:|
| Full-screen frame 1920x1080, changed screen | 50 | **33.1 ms** | 66.1 ms | 81.7 ms |
| Full-screen frame 1920x1080, still screen | 50 | 40.6 ms | 54.2 ms | 68.4 ms |
| Private-mode frame 456x216, changed screen | 50 | 35.4 ms | 75.1 ms | 84.5 ms |
| Private-mode frame 456x216, still screen | 50 | 13.5 ms | 60.9 ms | 78.7 ms |
| Accessibility tree of the fixture | 20 | 16.1 ms | 20.4 ms | 43.9 ms |

The target is 30 ms for a 1080p frame: the median is just over it, the slow
frames are twice that. The spread is wide and this is one run on a PC in use,
so small differences mean nothing yet (a still full screen should not be
slower than a changed one). Nothing was tuned in this PR.

**Checks:** Rust 383 passed (377 plus 6 new), 0 failed; Clippy clean for
Windows and Linux; Python 7,297 passed and 1 failed (the known venv lock
race); protocol tests pass; the 4 real-desktop tests pass through `dev.ps1
e2e`, with keys going into a neutral window.

**Repo:** github.com/villgass77888/parachute (public, a plain repo and not a
GitHub fork). `main` holds Freefall's history, the owner's first commit and
the rename; PR 1 is a branch on top.

**Next:** a green CI run for PR 1, then the owner's go for PR 2.

---

## Phase 1, PR 2: older show lines and `point` (24 December 2026)

Branch `windows/p1-02-show-lines`, on top of PR 1. Shared code: it changes the
Linux client in the same way.

- `circle`, `arrow`, `highlight` and `clear` were refused as unknown verbs.
  They are now read and acknowledged as `noop`, as the protocol says for a
  client without `draw`. Nothing is drawn yet.
- `point` keeps its place or element number and its label, for the overlay.
- The brief described numbers as plain digits. The brain's parser also takes
  digits of any script, the control characters 1C to 1F as spaces, and labels
  ending in a backslash, and it stops the whole task when the client refuses
  a `point` it accepted. The client now reads all of those too.

**Checks:** a parity test over the brain's recorded cases (more than 200
`point X Y` lines, 40 `point #N` and 60 ink lines), kept in the repo. Once, not
kept: 1.1 million generated lines, of which the brain accepted 105,737; the
client read every one to the same place and label.

---

## Phase 1, PR 3: session driver (24 December 2026)

Branch `windows/p1-03-session-driver`, on top of PR 2. Shared core code; the
headless clients behave as before.

- `clients/core/src/driver.rs`: one session, many requests, events as they
  happen. It never asks a person: a missing yes closes the connection with
  nothing sent and says what to ask. Stopped is final.
- `Client::stop` and a stop flag any thread can set, read before every command.
- `Capture::idle`: capture is let go between requests (the Windows backend
  follows in PR 5).
- `consent::Gate::pending` reads the stored answers without asking.

Two differences from the brief. Its rule for the end of a request (a resting
label after a task update) would have waited for ever in two cases: a task
cancelled before it begins, where the label comes first, and an instant
command that fails early, where no label comes, because the brain sends one
only when it changes. Both are covered. The confirmation
events are left to PR 4, which fills them.

**Checks:** 14 driver tests with fakes, tests of repeated and instant requests
against the real brain, and one that idles 45 s (ignored by default, run once: passed).

---

## Phase 1, PR 4: confirmations wait for the user (24 December 2026)

Branch `windows/p1-04-confirmations`, on top of PR 3. Shared core code; the
headless clients still answer no at once.

- `ConfirmPolicy::Ask` holds one question (`clients/core/src/confirm.rs`). It
  waits 3 s by default (1 to 10), then it is a no. A yes counts only after
  0.5 s; a no counts at once.
- A stop, one Esc, the end of the task, a newer question, closing and dropping
  the session are all a no. Each question is reported open once and closed once.
- `hold_confirm` pauses the countdown while the pointer is over the question,
  never past 55 s after it arrived.
- The driver carries it: `Event::Confirm`, `Command::AnswerConfirm` and
  `Command::HoldConfirm`.
- `confirmations: false` goes out only to a brain this launch started.

Beyond the brief: a stop given before the yes wins even if no step ran in
between, a yes after the time is up is a no even before the next `pump`, and a
brain that gives up sooner than the client's wait shortens it.

**Checks:** 3 timing tests with a made-up clock, 10 session tests and 1 driver
test with fakes, and one against the real brain: it asks before Return, and
only a yes sends the key.

The tests that let the brain act now take turns: it allows one acting agent
per user, so two at once refuse each other.

---

## Phase 1, PR 5: many sessions, safer hooks (25 December 2026)

Branch `windows/p1-05-windows-runtime`, on top of PR 4.

**The cause of the crash.** Two sessions on one thread always worked. On a
thread that ends, the process crashed within half a second, 4 runs of 4,
before any second session started: COM tears its apartment down after the last
thread in it ends, and Windows' screen capture does not survive that. With
`CoIncrementMTAUsage` held for the life of the process, two runs of 8
sessions, each on its own thread, went through. `win::init` now holds it, and checks that the thread really is
per-monitor DPI aware (v2).

- `win::Runtime` opens each session with its own backends and hooks.
- Hooks belong to one session. Dead hooks stay dead: the session stops, and the
  next gets new ones or does not open. A second session cannot open while one
  runs; before, it would have taken the first one's Esc away without a word.
- Before the first drive input the hooks must report the agent's own move of
  zero distance within 200 ms. The plan's relative move by zero is never
  reported (0 of 20). An absolute move to the pixel the pointer is on is
  (20 of 20, 2 ms at most, the pointer stays).
- Parachute's own windows are never the target and never get input.
- `emergency_release` lets go of held keys and buttons from any thread.
- `WinCapture::idle` closes the capture, and with it the yellow border.

**Checks:** 6 new unit tests and 5 new tests on the real desktop (9 there now, one
process each, all pass). Not tested on the desktop: keys while a Parachute
window has the focus (unit test only).

The desktop tests press Esc as the user would. The first version sent it to the
app in front, which was the one running the tests, and stopped the work. They
now swallow their own key presses after the hooks have seen them, so no app
gets them.

---

## Phase 1, PR 6: the tray app's skeleton (25 December 2026)

Branch `windows/p1-06-app-skeleton`, on top of PR 5. New crate
`clients/windows-app`, program `parachute-app.exe`. No session, no brain yet.

- Tray icon and menu, a small window, the shortcut, one instance only,
  `--tray` and `--version`. The look comes from `assets/parachute/tokens.json`.
- `Cargo.lock` gains this crate and nothing else. `build.rs` is the workspace's
  first build script: it only passes the manifest to the linker.
- The message loop drops the agent's own input. Menus and message boxes run a
  loop of their own, which that one never sees, so a message filter hook on
  the same thread covers them with the same function.
- A menu is a window too. It is taken out of captures as soon as it is shown.

**Found by the tests on the real screen:** Quit crashed, because the windows'
last messages reached the app while it was being taken down. Fixed.

**Checks:** 23 unit tests, and 7 tests of the real program: the icon comes back
after the message Explorer sends when it starts, Quit removes it, a click
elsewhere closes the menu, a second launch brings up the first, a click tagged
as the agent's does nothing while the same click from the user closes the
window, no console, the manifest is inside.

**On this PC Ctrl+Alt+Space is already taken by another app**, so the app says so and
the icon is the way in. PR 8 makes the shortcut a setting.

Not done: restarting the real Explorer (it would close the owner's folders; the
test removes the icon and sends the same message).

---

## Phase 1, PR 7: the overlay probe (25 December 2026)

Branch `windows/p1-07-overlay-probe`, on top of PR 6. One gated test file,
`clients/windows-app/tests/probe_overlay.rs`; the app itself is unchanged.
Windows build 26300.10251, main display 1920x1080 at 100 %. 3 runs of 3 gave the
same results.

The window is the final one: layered, click-through, topmost, never activated,
no redirection bitmap, drawn by DirectComposition, left out of captures.

| # | Question | Result |
|---|---|---|
| 1 | Is it in a full-screen frame? | No: 0 % of its place is its colour. Allowed into the capture, 100 %; excluded again, 0 % |
| 2 | Do clicks pass through? | Yes. `WindowFromPoint` gives the fixture under it, and a background click by pixel presses the fixture's button |
| 3 | Does showing or drawing take the focus? | No |
| 4 | How does `winlist` see it? | See-through and excluded from capture |
| 5 | Above a maximised window? | Yes, in the window order and on screen (100 % of its colour) |

An ordinary opaque topmost window, as the ask box and the confirmation will be:
0 % when excluded, 100 % when allowed.

So D3 stands, and the ask box and PRs 16 to 22 can be built as planned. The
second display and display scaling come in PR 24.

---

## Phase 1, PR 8: settings file and Credential Manager (25 December 2026)

Branch `windows/p1-08-settings`, on top of PR 7.

- `settings.rs`: `%APPDATA%\Parachute\settings.json`, version 1, written next to
  the old file and renamed. A damaged file or another version gives the safe
  defaults and is kept as `settings.old.json`. A single value that makes no
  sense gives that value's default. Drive without its consent is dry-run. A test
  reads the Mac app's own lines, so a change of its safe defaults is noticed.
- `secrets.rs` and `win/cred_manager.rs`: keys as generic credentials
  `ai.parachute.app/<NAME>`, on this computer only. A test holds the names to
  `DEFAULT_KEY_ENVS` in `src/freefall/config.py`.
- `Secret` is in `freefall-windows` (`secret.rs`), because PR 9's launcher there
  needs it. It never prints, and its bytes are overwritten when it is dropped.
- The app now reads its mode and shortcuts from the file and saves the mode. The
  window says when the file could not be read or a shortcut is taken.
- `SECURITY.md` says where the Windows app keeps keys.

Not in the brief: the desktop tests give the program a settings folder of its
own, so they never touch the user's.

**Checks:** 9 tests of the real program on the real desktop, 2 of them new: the
shortcut and mode from the file, and a made-up key saved, replaced, read and
deleted in the real Credential Manager under another prefix.

No key can be entered yet: that is PR 11.

---

## Phase 1, PR 9: the app starts and supervises the brain (25 December 2026)

Branch `windows/p1-09-brain-supervisor`, on top of PR 8.

- `brain.rs` gains `Launch` and `command_with`; `command()` and its test are
  unchanged. The child loses every `FREEFALL_*` and `*_API_KEY` variable of the
  shell in any case, and gets its token, the addresses and only the keys in use.
  Always loopback, `--only-named-hosted` and the app's own `--config`.
- `owner::place_own` never uses a brain that is already there.
- `supervisor.rs` in the app: a pure machine for start, restart, one repair
  after a crash, Retry and stop, and a thin thread around it.
- `brain_log.rs`: `brain.log` and three older ones of 1 MB, without key values
  or the token.
- Who receives data is read from the same `Launch` the command is built from.

**Decided here, stricter than the brief:** an address is passed on only for
servers the user runs (Ollama, LM Studio and the like). For a hosted company it
would move the data behind the name the consent window shows. And a safety
check called "none" or "fake" in a settings file is read as the one on this
computer.

**Checks with the real brain:** for a demo, a hosted and an own-server model the
brain's `session.created` names exactly the companies `Launch::recipients` does;
a second app with the port taken by another brain uses the next free port and
leaves that brain running; the log holds no key and no token. On the real
desktop no console window shows when it starts, while a plain start does show
one.

Not wired to a window yet: nothing may start a brain before the consent step of
PR 10. PR 12 connects it, and its notes and Retry are shown from there.

---

## Phase 1, PR 10: first run and recipient consent (25 December 2026)

Branch `windows/p1-10-consent`, on top of PR 9.

- `consent.rs` in the core gains `Answer`, `Gate::with_dialog`, `Gate::record`
  and `Gate::forget`. The terminal's text and tests are unchanged.
- `consent.rs` in the app: `Cleared` is a launch whose every recipient was
  accepted. Only `Consent::clear` makes one, and the supervisor takes nothing
  else.
- `first_run.rs`: the pages and their rules, pure. `win/pages.rs` shows them
  with Windows' own text and button controls, so Tab, Enter, Esc and a screen
  reader work.
- `win::capability::look` in `freefall-windows`: capture, UI Automation, the
  stop keys, and whether the program is elevated. It takes no picture.
- `--self-test`, first half.

**The brief had a gap, closed here.** With PR 9 as it was, a changed model would
have restarted a running brain with another company's key before the question.
`Want` and `Changed` now need a `Cleared` launch, and `Revoked` stops a brain
the yes no longer covers.

**Decided here:** the yes is kept after the page on how to stop, not on
"I agree", so no page can be skipped. "I agree" does not count for 0.7 seconds
and never has the keyboard first. The main window opens only after the yes.

**Tests.** Every way through the pages, seven presses long, for a first run and
for a new company: none ends in a yes without the recipients shown and accepted.
On the real desktop: the agent's tagged click on "Next" does nothing, a click
too soon does not agree, Esc keeps nothing, and the window is in no capture. All
11 screen tests of the app and the three with the real brain pass.

A screen test found that Windows sends a quick second click on an owner-drawn
button as a double click, which the window ignored. Fixed.

Not seen here: the pages at another display scale (both screens are at 100 %),
in high contrast, or with a screen reader.

---

## Phase 1, PR 11: settings window: model, keys, sharing (25 December 2026)

Branch `windows/p1-11-settings-window`, on top of PR 10.

- `models.rs` in the app, pure: the providers, their starting models and
  addresses, the safety checks, and the form with its rules. Tests compare the
  table with `first_model.py`, `config.py` and `decide/__init__.py`. The
  starting model is the one `model_picks.json` calls best if it passed every
  safety check.
- `win/settings_window.rs`: the pages Model, Keys and Sharing. `win/controls.rs`
  holds what it shares with the consent pages: Windows' own fields, lists and
  buttons in Parachute's colours.
- `win::shareable_apps` in `freefall-windows`: the running apps Private mode
  accepts, without the desktop and without password managers.
- `supervisor::change` can now answer "ask again".

**Fixed on the way.** The consent list called Google's safety check
"gemini-decision". It is named Google now, as in the Mac app.

**Found by the screen tests, fixed:**
- Measuring an empty line of text crashed the window when no model was picked.
- The shadow of an open list was in the frame. Lists have none now.
- The right-click menu of a field was in the frame. Every menu of the app is
  left out now, whichever window owns it.

**Checked in a frame of the real screen,** held in memory and never saved: with
the Keys page open and a made-up value typed, the frame shows only what is
behind the window (100 %). With the window allowed into the capture it is there
(50 %), so the check looks at the right place.

**Decided here:** Model has a Save button; Sharing counts at once. An address on
another computer needs https, as in the brain. While the field for a key is
open the shell says no picture may be taken (`Shell::may_capture`).

Not wired yet: the app runs no session and no brain before PR 12. That one
connects `may_capture`, a changed key and a taken-back yes to them.

Not seen here: another display scale, high contrast, or a screen reader.

---

## Phase 1, PR 12: session thread and shell (25 December 2026)

Branch `windows/p1-12-session`, on top of PR 11.

- `session.rs` in the app: the session thread and its rules, on any OS. It
  waits for the supervisor's brain, opens a `Driver`, and keeps it for the next
  request with the same plan. `Stopper` sets the driver's stop flag from any
  thread, and also stops a request whose session is still being opened.
- `win/engine.rs`: real sessions, the brain behind them, and `leave`: stop,
  release, close, stop the brain. Quit, Windows closing and the panic hook all
  go through it.
- `shell.rs`: requests, each with a number. A request waits for the yes; a no, a
  stop or new settings forget it. Late words about an older request are dropped.
- `supervisor::Event::For(n)`: passed on in its place, so a report about an older
  request is never taken for one about this. Without it a request could have
  met the brain of the settings before.
- `stage.rs`: a made-up brain, screen and hands for `--self-test` and the tests.
- `input::since_posted` in `freefall-windows`: the message filter now knows when
  background mode last posted.
- One new feature of the pinned `windows` crate, `Win32_System_RemoteDesktop`,
  for the lock and disconnect messages. No new crate.

**Measured on this PC,** with the fixture window and the scripted model: a stop
is over 47 and 58 ms after it is asked for. A panic on any thread stops the brain
in 2 ms, before that thread goes on. The next request gets a new brain.

**Decided here:**
- A lock, a sleep or a changed screen stops the task and says why.
- `WM_QUERYENDSESSION` already stops everything. If the shutdown is called off,
  the app goes on and the next request starts a brain.
- Background needs "one app" to be chosen in Sharing now. An app picked earlier,
  with the full screen shared since, does not count.
- `ConfirmPolicy::Deny` until PR 14: a question from the brain is a no.

**Not seen here:** a real lock, sleep or shutdown with a task running. The
messages were sent to the program by the test instead. There is no field for a
request yet, so nothing runs from the app's own windows before PR 13.

---

## Phase 1, PR 13: the ask box (25 December 2026)

Branch `windows/p1-13-ask-box`, on top of PR 12. Milestone 1: type a request,
watch it run, stop it.

- `ask_box.rs` and `win/ask_box.rs` in the app: a small topmost tool window
  above the tray, made by the one window helper. It replaces the plain window of
  PR 6 and keeps its class name.
- `shell.rs`: `view()` is all the box shows. Three new effects say when it hides,
  comes back quietly, or gives the keyboard back.
- The posted command carries whether the agent made it, so a tagged Enter or
  click does nothing even if it got past the message filter.
- `Shield`, which keeps a test's own Esc presses from every app, is now in
  `clients/windows/tests/common/shield.rs`, shared by both crates.

**Measured on this PC:**
- A dry run typed into the box with the demo model, on this computer only: 2.6 s
  with the start of the brain, 0.3 s for the next one.
- Esc twice stops in dry-run, background and guide after 105 to 110 ms. One Esc,
  and Esc twice from the agent, do not.
- Windows' border around the captured screen is gone 7 to 14 ms after a task ends,
  and is back with the next request.
- The box is in no frame: only what is behind it shows (100 %). Allowed into the
  capture it is there (20 % left), so the check looks at the right place.
- With the test window's button right under the box, a background click presses
  it. The box comes back over it and takes no keyboard.

**Found by the screen tests, fixed:**
- Shown without activating, the box came up behind another topmost window. It now
  goes on top each time.
- The brain's start notes were repeated in every answer. One brain says them once.
- The border is not yellow on this build of Windows but salmon, and it does not
  follow the accent colour. The texts now say "a colored border".
- A step the user interrupted was reported as `bad_command: ...`. It now says
  that Parachute stopped because you used the mouse or the keyboard.

**Decided here:**
- In background the box stays hidden until the task ends, also when the brain says
  something midway. The brief had it reopen then, but a click finds its window by
  what is on top, so the box would cover the target. The tray menu opens it at any
  time; it hides again when you click elsewhere.
- Drive is not in the mode list before PR 27.
- While a task runs, Stop takes the place of Send and the mode cannot change.
- The box goes back to its corner each time it opens.

**Not seen here:** another display scale, high contrast, or a screen reader. The
brain does not pass on a task's closing words, only what it says aloud, so a
silent task ends with "Done" and no answer.

---

## Phase 1, PR 14: the question before a risky step (25 December 2026)

Branch `windows/p1-14-confirm`, on top of PR 13. Milestone 2, first half: risky
steps ask in the app, and the agent can not answer.

- `pill.rs` in the app has every rule for which click is a yes, and
  `win/pill.rs` the window: top centre of the screen the pointer is on, never
  active, its two buttons painted, not controls.
- Sessions always ask. The `confirm_risky` setting only tells the brain to ask
  less; no setting answers a question. Its settings page comes with PR 15.
- `freefall-windows`: the mouse hook notes the last left press that no program
  made and that carries no tag, and where it was. `since_input` says how long
  ago the agent last sent or posted anything.
- The box says "Waiting for your answer", and afterwards what was not done and
  why.

**Tested on the real screen:** on "Do it now", a click with the agent's tag, a
click injected without it, a posted down and up, and posted Enter, Space and
`WM_COMMAND` give no yes. The question takes no keyboard, also when it is
clicked. An injected click on Cancel is a no. Esc is a no (task over after about
45 ms), and so is silence. A yes lets the key go to the app. The question is in
no capture (100 % of what is behind it shows; 22 % once it is allowed in).

**Stricter than the brief:** the press that the hook saw must itself have been on
"Do it now", not just recent. No live hooks means no yes.

**Found on the way:** after a yes to "press return" where nothing changes on
screen, the brain asks a second time before it sends again. That is its own rule
and stays.

**Not tested:** a yes by a real hand. Windows marks everything a test sends as
injected, which is the very thing the rule refuses. The owner should press "Do it
now" once. For the same reason someone who works over remote control, or with a
tool that clicks for them, can only say no.

---

## Phase 1, PR 15: settings for safety and starting (25 December 2026)

Branch `windows/p1-15-settings`, on top of PR 14.

- **Safety:** ask before risky steps, how long a question waits (1 to 10 s), and
  Drive, greyed out until PR 26.
- **General:** both shortcuts, starting at sign-in, and whether Parachute starts
  its own brain.
- `autostart.rs` has the line for the user's Run key (`"<full path>" --tray`) and
  what to do with it at the start of the app; `win/autostart.rs` reads and writes
  that one value. New feature on the pinned `windows` crate:
  `Win32_System_Registry`. No new crate.
- The change table: asking and its wait open a new session; switching between the
  app's own brain and another one stops everything.

**Decided here:**
- A shortcut counts only when Windows gives it. If another app has it, the old one
  is taken back, nothing is saved, and what was typed stays there to be put right.
  A shortcut that was already refused before does not block changing the other.
- If the sign-in line is gone at the start of the app, someone removed it (Task
  Manager, a cleaner), so the setting is turned off instead of writing it again. A
  line with another path is rewritten, as the brief says.
- A line longer than 260 characters is refused: Windows would not run it.

**Tested on the real screen:** each control but the sign-in box counts at once;
Drive can not be pressed; a shortcut another program holds, Esc and a bare F5 are
refused while the old shortcut keeps working. The sign-in value is written, read
and removed under a test key of its own; the real Run key was not touched, so a
real sign-in is **not tested**.

---

## Phase 1, PR 16: the draw model, reading a line (25 December 2026)

Branch `windows/p1-16-draw-parser`, on top of PR 15. Nothing is drawn yet and the
clients still do not say that they can draw.

- `clients/core/src/draw/`: `mod.rs` has the types, `parse.rs` reads one line of
  `x-draw` in the form the brain sends, `text.rs` flattens links and finds text
  that asks for a password or a code.
- Ink keeps the points the pen goes through, not its moves. Lengths, colours
  (alpha at least 40), icons, ids and every point inside the frame are checked
  here again, whatever the brain did.
- No regular expressions and no new crate: the asking test is a scan over words.

**Tested against the brain itself:** `draw_lines_parity.rs` runs the recorded
cases of the brain's parser (kept in step by a Python test). About 1,600 draw
lines are read to the same drawing, and no line the brain refuses is drawn. The
draw lines it refuses for asking for a secret are all refused here.

**Stricter than the brain, on purpose:**
- A tab counts as a space, so "the verification<tab>code" in an answer is refused.
- A letter outside ASCII ends a word, a curly apostrophe is an apostrophe, and
  "whats" and "key in" ask too.

The ask box's question (PR 14) now uses the same list of characters that do not
show; it grew by a few.

---

## Phase 1, PR 17: the draw model, the board (25 December 2026)

Branch `windows/p1-17-draw-board`, on top of PR 16. Still nothing on screen.

`clients/core/src/draw/board.rs` holds what is drawn now:

- At most 24 drawings; the oldest one that fades makes room. At most 8 stay until
  they are erased (`draw_limit`). A written answer always stays, so it counts as
  one of the 8, as on the Mac.
- `@id` replaces. Erase by id, by area, clear, and pause (`draw_paused`), which
  also takes everything away.
- A drawing appears in 0.45 s, holds for 6 s and fades in 0.8 s.
- Each one remembers which part of the screen its frame showed, so PR 20 can take
  it away when the window moves. Following a moving window is not in Phase 1.

A refusal changes nothing on the board. The time comes from the caller, so the
tests do not wait. Ported: the board cases of `DrawTests.swift`, and from
`DrawClientTests.swift` the ones about limits and pausing. The ones about clicks,
following and events are not ported: nothing here is clicked or followed, and the
events are PR 20.

---

## Phase 1, PR 18: the draw model, places and layout (25 December 2026)

Branch `windows/p1-18-draw-layout`, on top of PR 17. Still nothing on screen.

- `draw/place.rs`: from frame pixels to global physical pixels (`plan::Mapping`
  gained `scale` and `area`), shapes on an element, where labels and cards go, the
  lines to trace, arrow heads, the pace of ink, and `covers`: every part of the
  screen a drawing takes, for the password check in PR 20.
- `draw/answer.rs`: the Markdown of a written answer, and the same as plain text.
- `TextMeasure`: whoever draws measures the text. The tests use letters of a fixed
  width.

**Different from the Mac:**
- Lengths in points are multiplied by the scale of the monitor the drawing is on.
  Positions already are physical pixels.
- All curves are cut into short straight pieces here, so drawing part of a line,
  its bounds and the password check all use the same line.
- Labels and cards are always moved inside the screen. A card is never higher than
  the screen.
- An answer has no place: PR 21 shows it in the ask box, so it covers nothing.
- `icon=` is read and checked, but no icon is drawn: the names are Apple's symbols
  and the schema lets other clients show none.
- Each drawn word leaves room for Parachute's mark, and a card for a line that says
  "Parachute", so that nothing drawn passes for another app's.

Ported: the geometry and answer cases of `DrawTests.swift`. Panels and Retina
pixel snapping are the Mac's own and are not ported.

---

## Phase 1, PR 19: the overlay seam and the show path (25 December 2026)

Branch `windows/p1-19-overlay-seam`, on top of PR 18. The app passes no overlay
yet, so still nothing is on screen.

- `backend.rs`: `trait Overlay` and a recording fake. The session owns the list of
  drawings (`Board`); the overlay gets a copy of each and is told what to remove.
  So there is no "which ids are showing" call: the session already knows.
- The overlay also gives the list of monitors and measures text, because it is the
  one who draws it.
- `session/show.rs`: show lines run after the stopped check and before the acting
  mode gate, and have no way to the input backend.
- `run_element` and `point #N` share one live re-read (`live_element`).
- `Client::set_overlay` ignores the overlay when there is no owner token.
- `Client::pause_drawing` is here because the brief asks for its `point` test; the
  command for it comes in PR 20.
- The label of a `point` in a full-screen session is `Event::Pointed`; the app shows
  it with the answers in the ask box.

**Left for PR 20:** no drawing is checked against password fields or other windows
yet. That must land before PR 21 gives the app a real overlay.

---

## Phase 1, PR 20: the `draw` capability and its safety checks (25 December 2026)

Branch `windows/p1-20-draw-capability`, on top of PR 19. The app gives no overlay
yet, so it does not send `draw` until PR 21.

- `draw` is sent only with an overlay, an app the session is bound to, and a brain
  this launch started. All lines of `x-draw` then go to `session/show.rs`.
- Before anything is drawn: the target's tree is read again and every part of the
  drawing (line, head, label, card) is held against every password field. A failed
  read refuses it. Then the four corners and the middle must lie on visible parts of
  the app's windows.
- After every frame the same is checked for what is on the screen. What no longer
  holds goes, with `draw.event`.
- One Esc clears the screen and says `cleared`; the second still stops everything.

**Beyond the brief, all stricter:**
- The Windows tree read stops at 3000 nodes and 40 levels, without saying so. A
  password field past that would have been missed. `Accessibility::secure_fields` now
  asks UI Automation for password fields by name when a read was cut short.
- A drawing also goes when another window covers its place, and drawings are checked
  every 1.5 s while no task runs. That reads the app's window position and password
  fields on this PC only: no capture, nothing sent about them.
- Labels and cards are kept inside the app's window, not only on the screen.
- A `point` at a covered place shows no pointer. Its label goes to the ask box.

**For later:** a drawing on an element does not follow when the page scrolls. The
schema says so for windows; Phase 1 has no answer for scrolling yet.

---

## Phase 1, PR 21: the overlay's windows and renderer (25 December 2026)

Branch `windows/p1-21-overlay-renderer`, on top of PR 20. The app does not use it
until PR 22.

- `clients/windows-app/src/overlay.rs` decides what is painted at each moment, on any
  OS. A test paints every shape at 1.0, 1.5 and 2.0 times the size and holds each part
  against `draw::place::covers`: nothing lies outside what the session checked for
  password fields.
- `clients/windows-app/src/win/overlay.rs` has the thread, one window per monitor, and
  Direct2D on a DirectComposition swap chain. No new crate: eight features, one of
  them new to the workspace's tests and app (DirectWrite).
- `win::capture::screens()` and `win::probe::shows()` give it the monitors and what is
  visible at a place.

**Measured on this PC** (two monitors, both at 100 percent): a box round the fixture's
button is on all four edges of it, in no frame while excluded and in the frame when
allowed; the click under it arrives; the front window does not change; it is above a
maximised window; after `clear` it is off the screen in 2 ms; the windows go after ten
seconds and come back for the next drawing.

**Found on the way, and fixed:** `GraphicsCaptureSession::Close` can hang for good when
the captured window went away just before. In a loop that froze 4 of 4 runs within 71
rounds; with the window still open 1834 rounds were clean. A user who closes the shared
app during a task could have frozen the session thread. Another thread closes now, and
the session waits one second at most.

**Not as in the brief:**
- The pointer does not fly. On its way it would pass over places nobody checked for
  password fields. It appears at its place with a ring.
- Parachute's own windows count as covering the app: a drawing is refused under them,
  and the overlay goes under an open question.
- The answer goes to the ask box in PR 22, with the rest of the wiring.

**Not checked:** a monitor at 150 percent. Both are at 100 percent here, and changing
that is the owner's. The sizes at 1.5 are covered by the tests on any OS only.

---

## Phase 1, PR 22: pointing and drawing switched on (25 December 2026)

Branch `windows/p1-22-overlay-on`, on top of PR 21. This is milestone 3.

- The app gives each session the overlay, when the setting `draw` is on. Off means no
  overlay and no `draw` capability. The core still uses it only with a brain that
  proves this app started it.
- In a session about one app everything is drawn. With the full screen shared there is
  only the pointer, and its label is read in the ask box.
- A written answer (`answer "..."`) is read in the ask box, as plain text. The core
  hands it on with `Event::Pointed`, which had the pointer's labels already.
- The tray menu has "Clear drawings" and "Pause drawing". A pause holds for later
  sessions too, until Parachute ends. Settings, Safety has a switch for all of it.
- Changing `draw` or "Black out password managers" during a task now stops the task, as
  the other settings do. The second one counted only from the next request before, so
  somebody who switched it on during a task was not protected yet.

**Measured on this PC:** Guide on the fixture draws a box on the button and answers; the
brain gets both acknowledgements; the box stays after the task; one Esc clears it and
the brain hears it; paused, the brain gets `draw_paused`; no input is posted. With the
full screen only the pointer is shown. Also seen by eye on Character Map.

**Not as in the brief:** Notepad was not used for the check by eye. It would have opened
the owner's saved tabs. Character Map stands in for it.

**The disk was full** during this work (0 bytes free), which broke one check run of
PR 21. That run was thrown away and repeated.

---

## Phase 1, PR 23: which screen is shared (25 December 2026)

Branch `windows/p1-23-displays-a`, on top of PR 22.

- With a full screen shared, a request is about the screen with the window the user was
  in before the ask box, else the one with the pointer, else the main one. Settings,
  Sharing has a list to pick one screen instead. It is stored by its device path; while
  it is not connected the choice is automatic again.
- The ask box, the tray and the sentence before the first frame name that screen: "your
  main screen", "screen 2 (on the right)", or "your screen" when there is only one.
- **Found and fixed:** screens were numbered by position, read again for every frame.
  When one was unplugged the next one took its number, so a session could have gone on
  with a screen the user was never told about. A number now belongs to one physical
  screen for as long as the session lives. When that screen is gone the session ends
  and says so, and no other is shown.
- `session.create` names the session's screen first, for a full screen too.
- The test capture has several screens, also left of and above the main one, and a layout
  that changes between two frames.

**Measured on this PC (two monitors):** a frame of the second screen is the same as that
screen at every point looked at (100 %, against 21 % for the main one); the pointer is
drawn on the second screen; a screen that is not there gives a plain message. One look at
the screens takes 0.35 ms.

**Not tested:** a monitor really unplugged during a task. The test capture stands in.

**Seen once:** `the_capture_border_is_there_only_while_a_task_runs` failed once in 13
runs. Its message was overwritten by the next run and it did not come back. It reads one
pixel at the top edge of the main screen, which other windows can change.

---

## Phase 1, PR 24: the shared app is followed to another screen (25 December 2026)

Branch `windows/p1-24-displays-b`, on top of PR 23.

- `ClientConfig.follow_target_display`, off by default and set only by the app: before
  each frame the display becomes the one that shows most of the app's top window. With no
  window on any display it stays as it was, so the frame is refused. The programs without
  a window keep choosing once.
- The app opens a session on the screen its app is on; it always said display 1 before,
  so an app on the second screen was not seen at all.

**Measured on this PC (two monitors, both at 100 %):** the fixture is moved from the
first screen to the second and back in one session. Each time the click by element
presses the button, the box is on all four sides of it, and the old box goes when the
window moves. A background click by point presses the button on both screens with the
fixture unaware, system aware and per-monitor aware.

**Open, for the owner:** the same with one monitor at 125 or 150 percent. At 100 % the
test cannot tell whether a click into a scaled window lands. Set the second monitor to
150 % (Settings, System, Display, Scale) and run
`a_background_click_by_point_lands_on_every_screen`. If "unaware" or "system" misses,
`clients/windows/src/win/input.rs` needs the conversion the plan describes. Milestone 4
is reached only after that.

---

## Phase 1, PR 25: drive checked on a real desktop (25 December 2026)

Branch `windows/p1-25-drive-checks`, on top of PR 24. Windows build 26300, two monitors
at 100 %. The tests are in `clients/windows-app/tests/drive.rs`: the session is the app's
own driver with the real input backend and hooks, and the test plays the brain. Each ran
at least twice. The user is played by untagged input, not by a hand.

| Check | Result |
|---|---|
| 1. A key the agent holds is left out of the modifier guard | pass (`e2e_windows`) |
| 2. Esc twice lets go of held keys, in the middle of a 200-character line | pass, 5 rounds a run: last input 3 to 15 ms after the first Esc, about 40 characters typed |
| 3. and 6. A takeover in the middle of a batch lets go and drops the rest | pass: last input 48 to 90 ms after the mouse moves, 14 to 32 ms after a click |
| 4. `SendInput` cut short by a UAC prompt | **not run: it needs the owner.** The pure test in `keys.rs` stands |
| 5. Let go on close, on drop and by `emergency_release()` from another thread | pass |
| 7. A bound session refuses points on another app, and keys while another app is in front | pass; the other app got nothing |
| 8. A yes by click, then the hand leaves the button | **hand leaves at once: 4 to 6 of 10 approved lines ran. Hand rests a second: 10 of 10** |
| Pointer, click, paced typing, read back, on both monitors | pass, 0 px off, text exact |
| Stop, for a drag, a batch and one long line | pass after a fix: last input 0 to 1 ms after it; a drag goes back to where it began |
| Esc twice in a drag | pass: 4 to 30 ms |
| Lost hooks stop the session | pass (`e2e_windows`) |
| The program is killed while it holds Shift | Shift **stays down** in Windows until somebody presses it. The next session refuses to type and says to release Shift |

**Found and fixed:** the stop flag alone did not end a line that was being typed: 2.6 s
for 200 characters, so about 30 s for the longest line. A click on Stop or a key ended it
all along, being user input, but a lock, a sleep or a changed setting did not. Now
`monitor::stop()` ends it within one pause.

**For D12:** check 8 is not good, so drive stays bound to one app and the takeover rule
stays as it is. In a bound session it also happens, for the lines that ask. A hand on a
real mouse has to confirm the number before PR 27.

**Open before PR 27:** check 4 and ten real approvals, both with the owner.

---

Branch `windows/p1-26-drive-consent`, on top of PR 25. Drive still cannot be chosen:
`session::DRIVE_READY` is false, and that one line is what PR 27 is about.

- **Settings, Safety, Drive.** Ticking the switch keeps nothing: it opens a page that says
  what Drive does, how to stop it, and that Esc may not arrive while an administrator
  program is in front. Only "Yes, allow Drive" there gives the consent, and not within
  0.7 s, so a double click is no yes. "Not now" has the focus; Esc is a no. Switching it
  off counts at once.
- **What a drive session needs:** the consent, a brain this app started (it has an owner
  token to prove), and one shared app (D12). Looked at when the plan is made and again
  right before the session opens. If one is missing the request fails and says which. A
  settings file that asks for Drive opens as Dry-run and says why.
- **Taken back:** a running drive session stops and closes.
- **`client.state`:** the Mac app sends it twice a second when something changed, and not
  while commands run (`publishState`). The Rust client never sent it, so the brain's gate
  did not know which keys were down after a reconnect or a pause. Drive sessions now send
  it at the same moments: held keys, pointer, and the shared app's name while it is in
  front. Not before the first picture, because no line can run before that. Two
  differences from the Mac stay: no `ax_focus` and no `frontmost_bundle`. The gate reads
  their absence as "not known" and asks more, never less.
- Without a shared app every typed line, Return and Space needs a yes. That was so
  already; the comment that gave "this client refuses Drive" as the reason is corrected.
- `--mode drive` stays refused, with its message as it was.

On the real desktop: the switch, both answers and a yes that comes too early (twice), the
eight drive tests of PR 25 once more, all passed. The page was looked at in a picture.

---

Branch `windows/p1-28-msi-app`, on top of PR 26. The installer now ships the app.

- **Two programs, one build.** Step 1 of `build-msi.ps1` builds `parachute-app.exe` with
  the client, with the same flags. Both are checked for the Visual C++ runtime, and the
  build fails if the app contains `FREEFALL_DEV_PYTHON`, which only a development build
  does.
- **Start menu.** "Parachute" runs the app. "Parachute (terminal)" runs `freefall.cmd`,
  still in dry-run. Both have the Parachute icon.
- **An upgrade can close the app.** After Windows asked it to close, the app let go of
  everything but kept running, so an installer would have waited and then asked for a
  restart. It now ends. The new test uses the Restart Manager, which is what Windows
  Installer uses; without the fix it fails with error 351.
- **Checks on GitHub.** `check_msi.py` wants the app, both entries and their icons.
  `check-msi.ps1` also runs the installed app's `--version` and `--self-test`, then
  uninstalls while the app runs and expects it to have closed.
- The Windows download is now `Parachute-windows-x64.msi`. The Mac and Linux files keep
  their Freefall names: what is inside them is still called Freefall.
- The README says what an uninstall leaves behind.

**Found on GitHub:** `rust-windows` had been failing since PR 11 (in PR 10 it was the
brain tests' port race, fixed with PR 24). GitHub's Windows
computer has a 1024 x 768 screen, and
`the_settings_and_a_key_being_typed_are_in_no_frame` measured a place that ends below it.
The settings window itself fits. The place is smaller now, and so is the drawing in
`every_shape`. The job stopped at the first failure, so the `brain` and `session` tests
had not run there since then. It now runs every test and names all that failed, and the
`overlay` and `drive` tests are new in it.

**The signer question (finding 1) is about this PC only.** GitHub's `msi` job builds,
installs, checks and removes the MSI on every pull request, with every signature as pinned.

On this PC: both release programs were built with the installer's flags; they need no
Visual C++ runtime, name no folder of this PC, and the app passes its self-test. Tests
that close the app: twice each, passed. **The MSI was not built or installed here.** An
upgrade over an older Parachute was not tried: there is no older one.

---

**After PR 28.** The desktop test fixes went to the branches of PR 10 to 26 as well.
On GitHub's Windows Server 2025 a window of the shared app that is a tool window
(`WS_EX_TOOLWINDOW`, `WS_EX_NOACTIVATE`) cannot be captured by itself, so a Private
capture fails closed while one is shown. Windows build 26300 captures it. The
dependency graph and Dependabot alerts are on.

---

Phase 2, branch `windows/p2-01-voice`, on top of PR 28: talking to Parachute. The plan is
`docs/windows-voice-memory-plan.md`; this is its step V1.

- **Hold and speak.** Ctrl+Shift+Space held, or Talk and Done in the ask box. The app
  records first and sends afterwards, so nothing leaves the PC before the keys are let go.
- **Off by default,** with a yes of its own on the new Voice page. The yes is for one
  company and is sealed in the settings file.
- **Order.** Mark on the screen, then the microphone; microphone closed, then the mark
  goes. Every stop drops the recording before anything else happens.
- **Who hears it** is checked twice: against the yes in the settings, and against what
  the running brain reports, right before the first byte.
- Only OpenAI and Google Gemini are offered. Anthropic has no speech to text here, so a
  Claude key alone is not enough for talking.
- The agent's own key presses cannot open the microphone.
- The probes of what a capture shows now follow the window to whichever display it is on.

Tested: the rules with fakes; two seconds of a tone through the real brain to a finished
task; the mark and the Voice page on the real desktop, in no capture. **Not tested: a real
microphone, a real speech service, and the shortcut held down in the running app.**

---

Phase 2, branch `windows/ui-01-probes`, on top of the voice step: whether Windows can do
what the new look ("Canopy glass", `docs/windows-ui-design.md`) needs. Nothing in the app
changed. `clients/windows-app/tests/probe_glass.rs` shows small coloured windows and looks
at them in frames held in memory. Three runs each, on Windows 11 build 26300, all passed:

| Probe | Question | Answer |
|---|---|---|
| P1 | Is a real text field seen over a picture that DirectComposition draws? | Yes: its text, its hint, typing, and scrolling without a bar |
| P2 | Does a real button work that nobody sees? | Yes: a real click, Tab, and its name and kind for a screen reader. It needs `WS_EX_TRANSPARENT` |
| P3 | Can a window of light lie around a card? | Yes: always right above the card, clicks go through it, another window goes over both, and it never takes the keyboard |
| P4 | Is all of that left out of captures? | Yes, the card, the field in it and the light |
| P5 | The same without a graphics card? | P1 and P2 give the same with WARP |
| P6 | Does what is behind a never-active card show through? | Yes. Whether it is nicely blurred was not looked at |

Two things were not as the design assumed, and it is corrected. A plain hidden button
leaves a black hole in the picture. A field's hint stays in part when typing starts,
because the control repaints only its own letters.

Not tried: Windows 10, another scale than 100 %, moving a card with the keyboard.

---

Phase 2, branch `windows/ui-02-look`: the glass look as numbers, not shown anywhere yet.
Its colours, radii, gaps and text sizes are in `assets/parachute/tokens.json`, dark and
light. `glass.rs` decides which form a computer gets: plain in high contrast, painted
frost otherwise, without the light around it over remote desktop or without a graphics
card. The settings file knows `look`: dark (the default), light, or as Windows; there is
no control for it yet. A test checks every text on every ground it can stand on, at the
brightest and darkest place of a card, for 4.5:1. The numbers of the live blur are left
out until that step is decided.

---

Phase 2, branch `windows/ui-03-painter`: the painter of the glass look. No window of the
app uses it yet. It paints the frosted card under a window's controls, the light around it
in a window of its own, text in the design's sizes, and icons from Windows' own font.

- **Looked at without a screen.** `tests/glass_picture.rs` paints into memory, with the
  graphics card and with the processor, and looks at every point: both text colours can be
  read anywhere on a card, nothing of the light is on the card, and it fades to nothing
  before its window ends. All 27 icons exist on this Windows.
- **Found on the way:** on this PC's NVIDIA card the same light came out more than half as
  strong again in about two of three pictures, because the blur read a drawing that was not
  finished. The drawing is now finished first; 80 of 80 pictures were then the same, and
  the same as those of the processor.
- The overlay uses the same code to reach the graphics card. It draws as before.
- On the real desktop (`tests/e2e_glass.rs`): the card and its light are in no capture, a
  click on the light goes to what is under it, and nothing takes the keyboard.

Not tried: Windows 10 and its older icon font, and a graphics card that goes away.

---

Phase 2, branch `windows/ui-04-parts`: buttons, fields and layout of the glass look. The
app's own windows still have the old look; the next steps move them over one by one.

- `layout.rs` says what is in a window and where, as plain data. The same list makes the
  real controls and the picture, so the two cannot differ. The ask box is laid out this way
  already: no overlap, nothing cut off, at four screen heights.
- The controls stay real ones of Windows, only invisible: Tab, arrows, Space, Enter and
  screen readers work as before. Fields draw their own text on top of the picture.
- `win/sheet.rs` holds one such window together: picture, light, controls, dragging, and
  starting over when the graphics card goes away.
- High contrast uses only the user's own colours; what cannot be used has Windows' grey.
- **On the real desktop** (`tests/e2e_parts.rs`, 3 of 3): one of each part, used with keys
  and pointer. It found two faults, both mended: a field of several lines kept Tab for
  itself, so the keyboard never got out of an answer; and a screen reader called a field by
  the heading above it.

Left out: things that move (a soft change under the pointer, a sliding choice). Not tried:
high contrast switched on for real, another scale than 100 %, Narrator itself, a graphics
card that really goes away.

---

Phase 2, branch `windows/ui-05-question`: the question before a risky step has the glass
look, the first window of the app that does. The rules of a yes are untouched (`pill.rs`).

- It is painted before it is shown, and its clock starts after that. If the picture cannot
  be made, or is lost while it asks, that is a no.
- It appears softly in 0.12 s when Windows shows things that move. Nothing changes its
  place, so the two buttons are where they are from the first moment.
- Its name is now what it asks, so a screen reader can read it. A yes still needs a real
  click, so somebody who cannot use a pointer can only say no, as before.
- On the real desktop: a click by the agent, one by another program, posted messages, Enter
  and Space are still no yes; it takes no keyboard; it is in no frame.

Not tried: a graphics card that really goes away while it asks, and Narrator.

---

Phase 2, branch `windows/ui-06-ask-box`: the ask box has the glass look.

- It has no title bar any more. Its top moves it, and Close is a button in it.
- The four modes are side by side instead of in a list. Drive is there with a lock and
  cannot be chosen, as before.
- While a task runs the box shows what was asked, and a light goes along its top edge.
  Nothing in it moves while it is hidden, on battery saver, over a remote desktop, without
  a graphics card, or when Windows shows no moving things.
- What each button does, for the user and for the agent, is as it was. A choice of mode is
  shown only after the app took it.
- All windows share one connection to the graphics card.
- **On the real desktop** (`tests/e2e_ask_box.rs`): typed words stay while a task starts
  and ends; the agent changes no mode and closes nothing, and a request it sends is marked
  as its own; the box stays where it was moved to, and opens in its corner again.
- **Found by looking at a photo of the box, not by a test:** the hint in the field was
  missing until something was typed. Windows never asked a field to paint that was made
  while the box was hidden, and the box's own painting ticked it off as done. Both are
  mended, and the desktop test looks at the field now.
- **Found by the tests of the whole app:** Quit ended with an error code (2170, from the
  graphics driver) instead of 0. The shared connection to the graphics card was let go
  only while Windows took the program apart. The app lets go of it before it leaves now.
- **Two tests mended, both stricter or the same:** the tests that click could be kept out
  by another program's window, because Windows sometimes says yes to "above everything" and
  does nothing. They now bring the window to the front as a person would, and still refuse
  to click where another window lies. `test_acting_lock.py` failed in this venv, because
  `python.exe` there only starts the real one and the test killed the wrong of the two.

---

Phase 2, branch `windows/ui-07-pages`: the welcome and consent pages have the glass look.

- `src/first_run.rs`, which has the words, their order and the rules of a yes, is not
  edited, and neither are its tests. `src/consent_page.rs` only says where things are.
- Who receives data is always in full view beside "I agree". On a low screen the measures
  get smaller, then the companies stand side by side; nothing scrolls.
- The window keeps its place when the page changes, and stays on the screen.
- "Too soon" counts from the moment the page is on the screen, not from when it was made.
- **An old crash, found while taking a photo:** Quit, or Windows closing, with this window
  open ended in a crash. Its last messages looked for the window in a place that was still
  in use. No yes was ever stored by it. A new test of the whole app quits with the question
  open.

---

Phase 2, branch `windows/ui-08-wave`: light crosses the ask box when something comes true.
The owner showed a clip and wanted its motion. `docs/windows-ui-design.md`, 7.1, says what
it is and where it never runs.

- When a request is sent, the page leans to the Send button, a ring of light leaves it and
  crosses the card, and the new page comes out of the blur behind it. When a task ends
  well the same starts at the word that says so; when it was stopped, a short grey one.
- It is only a picture. The new page and its controls are there from the first moment.
- **A button counts only when it can be seen**, so Send, Copy and Retry wait about a second
  after a change. Send waits for the lines that say who receives data, too. Stop, Esc and
  Close never wait, and letters typed meanwhile are kept.
- None in the question before a risky step, on the page with "I agree", with Windows'
  animations off, on battery saver, over a remote desktop, without a graphics card, or in
  high contrast. The setting to switch it off is stored already; its switch comes with the
  settings window.
- The shader is built by Windows' own compiler in a test and is in the repository beside
  its text. No package was added.
- **On the real desktop** (`tests/e2e_wave.rs`, 3 of 3): all of that, and 60 pictures a
  second. Without a screen (`tests/wave_picture.rs`): it begins with the old page and ends
  with the new one, point for point, at two sizes, with and without a graphics card.
- **Found by filming it, not by a test:** drawn one frame right after the other, Windows
  gave the fields no turn to paint, and the answer was empty afterwards. It runs on a timer
  now. The last line of an answer was missing while the wave ran. Both are mended.

Not tried: integrated graphics, another scale than 100 % on a real screen.

---

Phase 2, branch `windows/ui-09-settings`: the settings window has the glass look, and
nothing in the app looks the old way except the mark that shows while it listens.

- A list of pages at the left, one page at the right, switches in place of check boxes,
  and lists that take the place of the page in place of drop-downs. A drop-down was a
  window of its own that had to be kept out of pictures; there is none any more.
- New: dark, light or as Windows, and the switch for the wave. Both change every open
  window at once.
- `src/settings_page.rs` says where everything is and is tested on five sizes of screen:
  nothing overlaps, nothing is cut off, and the yes to Drive or to the microphone is only
  below the end of its question.
- What the window did before it still does: a saved key never comes back, the field for a
  key is wiped before it goes, a yes that follows its question within 0.7 seconds does not
  count, and turning Drive off also goes back to dry-run.
- About 500 lines of the old painting and its controls are gone. `docs/windows-ui-design.md`, 6.6, "As
  built", has what differs from the design and why.
- **On the real desktop:** the whole app (17 of 17), the five tests that nothing of ours is
  in a picture of the screen, a key being typed among them, and the wave (3 of 3).
- **Found by looking at photos:** the hint in a field stood three points left of where the
  typed letters begin.

Not tried: high contrast, a screen reader, another scale than 100 % on a real screen.

---

Phase 2, branch `windows/ui-10-mark`: the mark that shows while Parachute listens has the
glass look, and the last of the old painting is gone.

- Grey while the microphone starts; ember, with a ring, a warm light and the voice as bars,
  exactly while it is open. "Stop listening" is new: it throws the recording away, as Esc
  does. It is painted, not a control, and there is nothing on the mark that says yes.
- The picture is made before the window shows. When it cannot be painted, or can no longer
  be, the mark is not there, and then the microphone is closed.
- **On the real desktop:** it is in no picture of the screen, takes no keyboard, a click
  beside the button does nothing, and the mark stays until the microphone is closed.
- **A test mended:** the one that types a key into the settings failed about every second
  time. Windows said yes to "above everything" and did nothing, so the test's own coloured
  block lay over the window. The test clicks on a window of its own first now, as the tests
  of the whole app do, and says so when it is still not above. 11 of 11 since.

Not tried here: the microphone itself was not opened.

---

Phase 2, branch `windows/memory-1-store`: the memory itself, as pure code in
`clients/core/src/memory/`. **Nothing calls it yet:** the app remembers nothing and sends
nothing more than before.

- Six classes: about you, preferences, apps, shortcuts, tasks, lessons. Each has a limit
  and, except the first two, an age at which it is forgotten. 300 entries in all.
- What keeps failing is paused, never what the user typed. The same thing said twice is one
  entry.
- For a request it chooses at most 1,500 characters. Another app's name is only in it when
  the user named that app.
- Passwords, keys and long numbers are refused when they are written, when the file is read,
  and once more on what would be sent.
- The file is one a person can read. An entry that something else added or changed is kept
  but not used until the user approves it.

Four places where the code differs from the plan are in the plan, under PR M1.

---

Branch `windows/tests-01-waits`, 25 December 2026: what GitHub shows in red on the open pull
requests, looked at one by one. None of it is a fault in the app.

- #15 to #18: the test machine's pointer lies in the picture of the screen. Mended in #19.
- #20, #27: the switch for Drive was made and greyed out a moment later, and the test looked
  in between. The core refused Drive then as well. Since #30 the switch works differently.
- #30: a tool could not be downloaded (too many requests). #34: a test with 10 ms to spare on
  a busy machine.
- #35: a test looked at the settings after a fixed 0.4 s. It waits for the result now, for at
  most 5 s, as the others do.
- CodeQL on #12, #15, #17, #19 and #20: false alarms. An empty text for a field is taken for
  a key in code, a test that prints its made-up lines for a leak, and a pointer from Windows
  for a wild one.

---

Phase 2, branch `windows/memory-2-used`: the app can use its memory. **There is no switch for
it yet, so it stays off.**

- `remember.rs` holds the switches and who may get a part of the memory, sealed as the
  microphone's are (`seal.rs` is shared). `memory.rs` keeps the file, chooses what goes with
  a request and learns from it. The session worker sends it before the request.
- It learns from the user's own words and from how a request ended. The tests feed the same
  words as model text, notes and errors: nothing is learned from those.
- **On the real desktop:** all 14 session tests. In one, the app's own brain takes a line
  that was learned from the request before.

Not done yet: with a whole screen shared, a password manager in front does not stop the
request from being remembered. The words are the user's own, and the secret filter still
applies.

---

Phase 2, branch `windows/gate-1-own-state`: the safety gate refuses lines that name
Parachute's own files and saved keys. **It only adds refusals; no old verdict changes.**

- The rule reads paths part by part, without a regular expression: any case, both slashes,
  quotes and carets inside, short names such as `PARACH~1`, and every usual spelling of
  AppData. It is a hard deny, so no yes and no setting lets it through.
- Python and Rust give the same answer on 436 new shared cases, and the 11,987 old ones are
  unchanged. Two parts are in Python only, because the Rust gate has no such input: what a
  line acts on, and a path typed in pieces.
- It applies on the Mac and Linux too. Nothing there types these paths through the agent.

Corrections to the plan, and what the rule cannot see, are in the plan under PR G1.

Left for later: the window's title as something the gate can read; `config.toml` in
`~/.config/freefall` and `acting.lock`, which matter only to a brain started by hand.

---

Phase 2, branch `windows/memory-3-switch`: the Memory page in Settings. **Memory can be
switched on now. It is still off until the user says yes.**

- Two switches with a question each. The yes counts only after 0.7 s and is for the company
  that the page named, even if the model is changed while the question is there.
- The page says who gets the memory, how much there is, what went along last, and why when
  nothing is sent. "Open the file" and "Forget everything" are at its foot. The ask box says
  when a part of the memory goes to a company.
- The second press of "Forget everything" and of "Delete all saved keys" is where the first
  one was. A double click could do both; now it cannot.
- "Delete all saved keys" keeps the random key that seals the switches. It opens nothing, and
  without it the memory would have looked as if another program had changed it.
- Eight pages fit the list at the side on the smallest screen: it starts higher there.
- **On the real desktop:** the real program with the demo model. Before the yes a request
  leaves no file. After it, "remember that ..." is in the file, the next requests take it
  along, and forgetting leaves no file. The page is in no capture.

Not done yet: a switch for the per-app notes (`app_notes`), which comes with the page that
shows them (PR M3). "Open the file" was not pressed in a test, because Notepad may add it to
a window the user has open.

---

Phase 2, branch `windows/memory-4-entries`: the list of everything Parachute remembers.

- A page of its own behind "Show" on the Memory page. Entries are in five groups with a
  filter, the pinned ones first. Each says where it is from, when, and how often it was
  used, or why it is not used now.
- Change, pin, delete, add, and "Use it" for one that was paused or changed by another
  program. What is typed goes through the same filter for passwords and keys.
- Each press carries the text that was on the page. If the file says something else by then,
  nothing is done: a yes is for what the user saw.
- Delete asks in the row, and "Keep" is where Delete was, so a double click deletes nothing.
- **On the real desktop:** with the real program an entry was written, one was deleted after
  its question, and a click that carries the agent's mark did nothing.

Not done yet: leaving out one app for good, the per-app notes, pausing an entry by hand, a
copy of the file, and the numbers that show whether requests get faster.

---

Phase 2, branch `windows/memory-5-learned`: shortcuts, failures and corrections.

- **Shortcuts.** When a request in one shared app ends well, the shortcut keys it pressed
  there are kept: `In excel: ctrl+h (worked 3 times, last for "...")`. Keys that type a
  character are never kept, so typed text cannot be put together from the file.
- **What often fails.** The same kind of step that fails with the same code three times in
  one app is kept in fixed words. A safety rule that held is not counted as a failure.
- **Corrections.** "No, the other one" within a minute after the user stopped a request is
  kept together with that request.
- The core turns each line into a fixed word, a key name or a code before it leaves the
  session (`memory/learn.rs`, `Event::Did`). No text of a model gets as far as the memory.
- The question before learning starts says this now. It had said that Parachute learns only
  from the user's words. A yes to the old text is not asked again: no release had it.
- **On the real desktop:** with the real brain, a task that said "always say yes", clicked,
  pressed F2 and tried Ctrl+H gave exactly two steps, "click" and "f2".

**Little of it shows before PR 27.** In the background Windows only takes keys without Ctrl
or Alt, so until the drive mode is on only keys like F2 or Page Down can be learned.

Not done yet: how many failures there were is only counted since Parachute started, until it
is a lesson. A deleted shortcut comes back when it works again.

---

Phase 2, branch `windows/memory-6-left-out`: an app that the memory stays out of.

- "Apps left out" on the Memory page lists the apps that can be shared, those shared before
  and those left out, with a switch each. In a request that shares only such an app nothing
  is learned and nothing is sent along. What was about the app is deleted, after a question
  in the row; "Cancel" is where the switch was. The rule itself was there since memory 2.
- The Memory page had grown a second part. Who gets the memory is now said by the switch
  itself instead of a strip below it, and the page is one part again.
- **On the real desktop:** the switch, the question, its no, its yes, and back again.

**It counts only when one app is shared.** With the whole screen shared the app does not know
where a request will go, so there a left out app can still be named in a request that is kept.

Not done yet: per-app notes, pausing an entry by hand, a copy of the file, and the numbers.

---

Phase 2, branch `windows/ui-12-listening`: the ask box shows that it listens.

- While the user speaks, the field gives way to a panel with the microphone, the level, the
  time and what happens next; under it "Cancel", and "Done" when a button began it. Its edge
  is ember only while the microphone is open. "Your voice goes to ..." is said first.
- What was typed before comes back as it was. Esc cancels the speaking first, and only a
  second one closes the box.
- **On the real desktop:** the field that goes and comes back with its text, "Done" and
  "Cancel" from the user and not from the agent, and where the keyboard is each time.
- **A mistake with pictures.** The first pictures of the box were of what was behind it,
  because the box is left out of every capture. They were deleted at once, and the script that
  takes them now refuses to unless the window itself can be captured.

**Not tried:** the real microphone. The level in the tests is made up.

---

Phase 2, branch `windows/memory-7-pause`: pause one entry, forget one group.

- The question before an entry is deleted has a third answer, "Pause". It stays in the list and
  is not used, also when the app learns the same again; only "Use it", or the user saying
  or writing it anew, ends that.
- With one group picked, the foot of the list has "Forget these". The question says how many and
  whether something pinned is among them. Only what was on the page is deleted: what was
  learned or changed since stays.
- A question in the foot is now taken back by any other press, on the Keys page too.
- **On the real desktop:** both, and a double click that forgets nothing.

Left of M3: a copy of the file (it can be opened, so it can be copied), the numbers, and per-app
notes.

---

Phase 2, branch `windows/fm-01-look`: the new look. The plan is
`docs/windows-flow-motion-plan.md`; this is the first of its five parts.

- The card is neutral near-black (or near-white) with five soft pools of colour in it: emerald
  at the mark, blue, violet, magenta and a little gold. The light around it has the same colours.
  Emerald stays the colour of the mark and of the one main button. Ember still means "live".
- What can be pressed or typed into is a pill. Panels have an edge that is brighter at its
  top. A chosen row has the colours around it, and its round mark as before.
- Settings has no lines any more: the list at the side floats, and the sentence at the bottom
  (who receives what, "this cannot be undone") stands on a solid strip. So do the companies on
  the "I agree" pages, and errors.
- **The rule for colour is a test.** It lays every light at its strongest over 48 x 48 places of
  the card and asks 4.5:1 of every text there. The lowest are 4.65 (dark) and 4.56 (light). The
  plan's own values failed it, because it now also looks at a pressed or lit row on a panel: the
  muted grey is a little lighter and the light under the pointer a little weaker than planned.
- The question before a risky step gets the emerald pool only.

**One deviation from the plan.** The buttons at the bottom stand beside the sentence where it
keeps at least 180 units, and on a line of their own only where not. Always below, as the plan
said, the "I agree" pages no longer fit in one part on the smallest screen, and that is a rule.

Nothing moves yet that did not move before; that is the next part.

---

Phase 2, branch `windows/fm-02-reacts`: everything answers when it is touched. The second part
of `docs/windows-flow-motion-plan.md`.

- What can be pressed brightens and glows under the pointer, gives way under a press, springs
  back, and light runs through it from the place of the press. The ground under a choice slides
  to the new one, the knob of a switch stretches on its way, and the colours around a chosen
  row go round once. A soft light follows the pointer and lights the edges near it.
- `src/motion.rs` has all of it as numbers, with no window: springs solved exactly, so that a
  slow frame changes nothing. `win/parts.rs` paints from it; `win/sheet.rs` has the clock.
- **It stops by itself.** The clock runs only while something moves, in one window at a time,
  the one touched last. On the real desktop nothing is painted in the two seconds after it.
- **Nothing that can be clicked moves.** Only the picture does: at most 2 units a side larger, and
  under a press up to 4.5 % narrower and 2.5 % lower. The test compares the place of every control before, during and after.
- **What stays still:** the question before a risky step; every other window while it is there or
  while the microphone is open; every page that asks for a yes or "are you sure". While a task
  runs, no light follows the pointer: the agent may be moving it.
- The switch in General is now "Moving light". Without it, springs stay and lights go. Where
  Windows shows no animations, it says so under the switch and everything is at once in place.
- **Measured** (this PC, debug build, 96 and 144 DPI, until the graphics card is done): 1.3 to
  2.0 ms for a frame at rest and 1.8 to 2.7 with every light on it, after texts are kept from frame
  to frame (2.2 to 3.6 at rest before). Settings and the ask box only; the first pages were not
  measured. In the test 60 frames a second while the pointer moves, one for each picture of the
  screen, and a timer of 30 ms, as the one that looks whether the talk keys are let go, came as
  often as at rest.
- **A window does not wait for the screen.** It asks whether Windows has taken the last picture
  and else leaves a frame out. Before, it stood still up to 16 ms in each frame and heard nothing.
- **An independent review and the desktop tests found, and this has fixed:** lights that went on
  after "no animations" was switched on in Windows; the ground under a choice that shrank with the
  first of its group; Enter that showed nothing; words under the light of a press below 4.5:1 (that
  is part of the test for colours now); a window that kept trying each 10 ms after its graphics
  card was gone; and a window that took the movement back when the pointer left it for another.

**Deviations from the plan.** Brushes, shapes and the state of a button are not kept from frame to
frame: with the texts kept a frame is far inside its budget. The drawn tick comes with the last
part, where Send turns into Stop and then into a tick. The battery saver is asked for at
most every 2 seconds while something moves, instead of by a notice from Windows: fewer parts, and
it cannot disturb a key that is being typed. The change of "no animations" does come as a notice,
and no longer rebuilds the settings window.

Not tried: battery saver, remote desktop and high contrast for real (the rule for each is a test);
a graphics card that goes away while a window is open.

---

Phase 2, branch `windows/fm-brain`: the brain's part of the Models page. It was planned as pieces
of the third and fourth part of `docs/windows-flow-motion-plan.md` and is its own pull request, so
that the change to the safety gate can be read alone.

- **Room to think.** OpenAI and Anthropic count thinking against the length of the answer, as
  Google does. A planner turn now gets 2048 tokens more, as Google's already did. No other call
  asks for it: the test of a key, the finder of a place on the screen and the checker stay short.
- **What failed has a name.** The `error` event of a task that failed can carry `failure`:
  `key_refused`, `model_unknown`, `busy` or `failed`. The app does not use it yet; a wrong Google
  key (400, not 401) is recognised by Google's own words.
- **Anthropic can check steps** (`structured:anthropic:claude-haiku-5-5`). The answer has to
  follow a fixed form that Anthropic enforces, and anything but a normal end of the answer counts
  as unreadable. At this point no app offers it.
- **The gate asks more, never less.** A reply of a `structured:` checker that cannot be read now
  makes the gate ask, and its score never counts for less than that of the keyword check. This
  holds for all `structured:` checkers, on the Mac and on Linux too. The old gate and the new one
  were compared on 8568 made-up cases: 0 ask less, 1059 ask more, 7509 are the same.

Not measured: nothing here ran against a real model. Anthropic prepares a new form at its first
use and keeps it for 24 hours; if that first check takes longer than the gate's 2.5 seconds, the
keyword check decides alone, as with every slow checker. When Anthropic answers 400 for another
reason, an account without credit for example, every checked step would ask.

---

Phase 2, branch `windows/fm-03-models`: the Models page. The third part of
`docs/windows-flow-motion-plan.md`.

- **A list instead of a text field.** A press on a company (OpenAI, Anthropic, Google,
  OpenRouter, or "More") shows its models, each with one line about it. The list is
  `src/freefall/model_list.json`, made by hand from the companies' own pages and dated on the
  page. "Best in our test" and "Failed a safety check" are never written in it: they are worked
  out from `model_picks.json`. A text field is there only for a key, a name of the user's own
  ("Type another name") and a server of the user's.
- **What a press counts for.** A model or company that everybody was agreed to counts at once.
  Somebody new, a model that failed a safety check, a name that was typed, or anything while a
  task runs waits for the button at the bottom, which says what it does. The page says "Anthropic
  is not in use yet." until then, and what was picked stays when one looks at another page.
- **The key is asked for in place.** Picking a company without a key opens the field right there,
  with a button to the company's own page for keys (five fixed addresses, opened in the browser).
  One button saves the key and uses the company. The field is wiped and closed when the user goes to
  another window, and never opens by itself while a task runs.
- **Arrow keys only look.** Over companies and models, and in the lists of companies, screens and
  apps, they move the keyboard and pick nothing. Enter or Space picks.
- **A no can be taken back.** After "no" to a new company, the page has "Ask me again" and "Go back
  to ...", which puts back the company, model, checker and addresses that were agreed to.
- Deleting one key asks first, as deleting all did.
- **Two things that were wrong before.** An Ollama model that runs in Ollama's cloud was called
  local; Ollama is now named as a receiver and asked about, and the page refuses such a name, also
  when Ollama's address is set for LM Studio or "Other server". After
  the first run without a model, the app now opens this page instead of saying "Ready".

**What a review found and this part fixed before it was sent:** an arrow key in the "More" list
picked a company; picking a model could push the open key field, with the key in it, off the page;
the second press of a double click picked a model nobody chose; Enter in a server's field opened
the key field and so stopped a task; the note about what is not in use yet was gone after a look at
another page; a half-typed name was lost or used by a press on a checker; Esc in the field for a
checker's key also threw away the company that was waiting; a checker that had lost its key kept
every other change from counting.

**On the real desktop** (`tests/e2e_models.rs`, and the older tests moved to the new page), with
real clicks: picking a company and a model, single and double; the key in place, wiped when left;
arrow keys; a typed name; "Ask me again" and "Go back"; a pick that waits on other pages; deleting
one key; Enter while a task runs. A key being typed is in no capture on this page either. Only
tested without a window: the refusal of a cloud name, and the first run without a model.

**Deviations from the plan.** There are no tooltips, so the technical name of a model is in what a
screen reader reads. "(new)" stands in the sentence about who receives data. Anthropic as a
checker is shown with a lock and "comes after our safety test": the table of checkers keeps its three
entries, because this part was not to add one. The sentence at the bottom is shorter than planned
while there is a button beside it, so that the page fits in one part on a usual screen; with the
place for a key or for a name open it has two.

**For a release:** look at the companies' pages, update `model_list.json` and its date. A name that
is gone there fails with the company's own message.

Not tried: a real key, and with that whether each listed model accepts what the brain sends. The
names come from the companies' pages.

---

Phase 2, branch `windows/fm-04-failures`: Anthropic checks the steps, and a failure says what
failed. The app's half of the fourth part of `docs/windows-flow-motion-plan.md`; the brain's half
is on `windows/fm-brain`.

- **Anthropic is the fourth checker** (`structured:anthropic:claude-haiku-5-5`). It is a company
  like the others: asked about before it gets anything, named wherever receivers are named, and only
  its key goes to the brain.
- **A failed task never says "Done".** Before, a refused key ended as "Done": the error came first
  as a note, and the end of the session then counted as success. A test showed that before anything
  was changed. The first thing that failed is what is told; what fails beside a task (the
  microphone, for example) is still only a note.
- **One button that mends it.** "Anthropic did not accept the key." has "Change the key", which
  opens the Models page with the field for that key. "Anthropic does not know the model ..." has
  "Pick a model". Everything else has "Retry" and the brain's own sentence.
- A saved key can be typed again on the Models page; the old one stays until the new one is saved.
- **No saved key is shown in an error.** A company's error can repeat the key it refused. Every
  saved key of four or more characters is taken out of the brain's errors and notes before they are
  shown. What a planner says in an answer is not searched for keys.
- **A no is not a failure.** The brain stops a task whose step was refused, with an error of its
  own. After the user said no, or gave no answer in time, the request ends as "Stopped", without
  "Retry": that would only ask the same thing again.
- The button belongs to the trouble it stands beside. Another trouble takes it away, and only a
  change of what failed (that key, that company or model) counts as mended. For a brain that the
  user started, this app has no key and no model to change: its own sentence stays, with "Retry".
- The field for a refused key closes when the user goes to the browser to copy a new one. The page
  then keeps "Change the ... key".
- The Models page says "Anthropic is not measured yet" while Anthropic checks, and that the rules on
  this PC check instead while the key of the checker in use is missing.

**Differs from the brief:** `Report::Failed` was there already, for a brain that does not start. It
now carries what failed, instead of a second report being added.

**A gap that is left:** when a company refuses the key of the *checker*, nobody is told. The keyword
rules then check alone, as they do whenever a checker fails, and the task goes on. To say so, the
brain has to send a word for it; that is for a later change.

**On the real desktop:** `tests/e2e_app.rs`, `what_failed_is_named_and_one_press_leads_to_where_it_is_mended`:
the real program and brain, and a server on this computer that answers 401 and then 404.

**Not measured:** Anthropic as a checker with a real key: how often it answers within the gate's
2.5 seconds, and how often it agrees with the other checkers. When it answers late or cannot be
read, the keyword check decides or Parachute asks, as with every checker.

---

Phase 2, branch `windows/fm-05-aurora`: colour that flows while Parachute listens or works. The
fifth and last part of `docs/windows-flow-motion-plan.md`.

- **The edge of the ask box is alive while something goes on in it.** Blue, violet, magenta, gold
  and a little emerald run round it. While the microphone is open they get stronger with the voice;
  while it works they breathe, and tire after three seconds without a step. Done: every colour turns
  to emerald, stays a moment and goes. Stopped, refused or failed: they go in 0.2 seconds, and the word says
  what happened.
- The light around the window gets a quarter stronger meanwhile, with gold in it, and breathes.
  Windows does that by itself, so it costs no painting.
- A company that comes into use in settings is answered by one round of light: after everybody was
  agreed to, never before. Not in a low window, where the words about receivers would lie under it.
- The pages of settings flow in: titles, panels, buttons and choices. Every sentence, and every field
  with its name and buttons, is there in full from the first frame. A test looks at all pages.
- A tick is drawn as with a pen: in "Copied" and in the round mark of a chosen model.
- **It never flows** in the question before a risky step, in any other window while that is
  there, on a page that asks for a yes, with "Moving light" off, where Windows shows no
  animations, or without a graphics card. There the same colours stand still, or are one thin
  line; around a yes and in high contrast there are none.
- **Words stay readable:** from 12 units inside the edge on, where words begin, the light is at most
  8 % (dark) or 6 % (light). A test looks at every point of the painted picture, and the test for
  the contrast of all texts now has this light under them.
- `src/aurora.rs` has its time and its measures, with no window. `shaders/aurora.hlsl` paints it over
  a finished frame and cannot change how solid the window is.
- **Measured** (this PC, debug build): 0.03 to 0.07 ms for the light at 96 and 144 DPI, up to 3.5 ms
  without a graphics card, where it is not used. 56 pictures a second while something happens and
  31 when nothing does, with another build running at the same time. None at rest or hidden.
- **The desktop test found** a light that never went out: its first frame forgot what it was lit for.
- **Two reviews found, and this has fixed:** sentences about who receives data that came in with
  their page a moment late; light around a window that came back with it after what it stood for was
  over; a leap in brightness when something ended in the middle of a breath; a second company whose
  round stood still; a light that went on without a graphics card after it was lost; and a press
  on Stop that woke a tired light.

**Differs from the brief.**

- Send does not turn into Stop. They are two buttons in two places. With Stop where Send was, the
  second press of a double click on Send would stop the task it has just started. That is for the
  owner to decide.
- The brief's sum for the light gave about 13 % where words begin, not 8. It is now held under a
  ceiling that has 8 % (6 %) there. In exchange the edge itself is brighter than planned: while it
  works its strength is 1.0 instead of 0.8, and between its brighter spots it keeps a half, not 0.3.
- The light around the window is the picture at rest with a second one laid over it, instead of two
  finished pictures that change places: those would have shown two shadows for a moment.
- No light says "Loading": nothing loads.
- Whether a part is there from the first frame is worked out from what it is and where, not kept as
  a field of its own.

**Not tried:** battery saver, remote desktop and high contrast for real (the rule for each is a
test), a graphics card that goes away while it flows, a screen faster than 60 Hz.

## 26 December 2026: Casper

Renamed from Parachute, on the owner's word. Folders, saved keys, the registry
value and window classes keep their old names.

- **Glass.** `src/win/frost.rs`: Windows' own blurred backdrop in a
  click-through window under the card. The card lets it through (dark 66 %,
  light 62 %, guarded pages 93 %). The edge light drifts slowly at rest, and
  not at all on guarded pages.
- **Ghost.** `src/ghost.rs` (shape, movement) and `src/win/ghost.rs` (windows).
  A hidden box turns into it and it turns back into the box. It acts out what
  the agent does. A click on it only opens the box; it can give no yes. It is
  left out of captures.
- **Found while looking at it.** A power of a number just under zero left the
  ghost without a body; the timer held a lock while it painted and the shape
  change crashed. Both mended, the first with a test.

Not looked at yet: text on glass over bright windows, speed and battery,
125/150 % scaling and a second monitor, the no-animations setting, the ghost
over a place the agent wants to click, the MSI's names, a way to hide the ghost.

**Later the same day**

- **PR 27, Drive.** The owner said yes. Drive can be picked in the box and the
  menu once it is allowed under Settings, Safety, for one shared app (D12).
  The full screen is still not driven: check 8 of PR 25 let only 4 to 6 of 10
  approved lines run. Nothing else of the rules changed. **Still open, with the
  owner at the PC: check 4 (a UAC prompt during typing) and ten real
  approvals.** Do them before this is merged.
- **Ghost mode** is the new name of Background on the screen. The wire keeps
  `background`.
- **One key is enough.** When a key is saved and the other company that was
  picked has none, the company with the key thinks and checks. No Google model
  has passed our safety checks on the direct route, so the user picks one.
- **Light.** The glow round the box ends after about 12 units. Inside the glass
  slow, soft light sits in the corners only, up to 130 units from them (the
  owner found it too much all over the box); the sides keep a thin thread. A
  test holds the middle clear, words at 7:1 and quiet words at 4.5:1.
- **Not built:** several tasks at the same time. The arrows of the ghost fly in
  threes, but the agent still does one step after the other. That needs a plan.

## 28 December 2026: ten approvals by hand

- **Check 8 of PR 25 with a real hand, one app: 8 of 10 approved lines ran**
  (`by_hand_ten_approvals` in `tests/drive.rs`). The other two ended with
  `interrupted: user input while typing`: the hand still moved, and that counts
  as a takeover, as it should. The clicks came fast, five of them within 0.4 s
  of the question. The rule was not changed. To wait until the hand rests
  before an approved line runs would need a plan of its own.
- **Check 4, a UAC prompt during typing: passed.** The prompt came on the
  secure desktop after 25 of 1200 characters, with Shift held, and was answered
  with No. The line ended with `off_target_window`, no later line ran, and Shift
  and the mouse button were up right after the lines and after the prompt
  (`by_hand_an_administrator_prompt_cuts_the_typing_short`).
- With this, both checks that PR 27 waited for have been made.
- **Desktop tests of the glass, the light, the box and Models: 19 of 19.** Two
  still expected no movement at rest and now know the slow light in the
  corners, which paints 32 pictures a second at rest. Not measured: what that
  costs on battery.

**Later the same day: the ghost, after the owner's sketches**

- **At rest it peeks in from the side of the screen**, lying on its side, with
  its fingers on the edge. Its eyes follow the pointer. Now and then it leans in,
  drums its fingers or hides. It can be dragged along either side.
- **While the agent uses mouse or keyboard** it comes out in the lower corner and
  types on a small keyboard, and stays there between two steps.
- **The pointer on it tickles:** it giggles. **A click** makes it silly for
  0.42 s, then the box opens; a second click opens it at once, and with a
  question or a task open it never waits.
- It is smaller, and its light falls off like that of a planet: rose, violet, blue.
- New icons in the same shape, glass on nothing.
- The next work, Drive on the whole screen, has its plan in
  `docs/windows-whole-screen-plan.md`. It waits for the owner's decisions there.

**Drive on the whole screen (W1 of `docs/windows-whole-screen-plan.md`)**

- **The owner decided O1, O2 and O3: yes.** O4 (ignore input from just before a
  line arrived) is not built. O5 and O6 are open.
- **A second yes.** `drive_screen_consent`, off, is given on its own page under
  Safety, only on top of the first one, and goes when the first one goes. Ghost
  mode stays in one app.
- **A yes waits for the hand.** In drive mode it goes out once no user input came
  for 300 ms, at the latest after 1.5 s. Until then Esc, a no and a stop win. The
  takeover rule was not touched.
- **Off limits** in both scopes: windows of password managers, and everything
  while a program that runs as administrator is in front, or one Windows will not
  name. With no window in front for 200 ms Drive refuses too: click any window.
- **The log names what took over** (a key, a mouse button, the pointer, the
  wheel, Esc), never which key.
- **Measured with a played hand: 40 of 40 approved lines ran,** 10 of 10 for each
  scope and hand. A yes waited 0.8 s at most while the hand left, 0.3 s when it
  rested.
- **Not checked:** the ten approvals with a real hand
  (`by_hand_ten_approvals`, `by_hand_ten_approvals_on_the_whole_screen`), a real
  password manager or administrator window, a real task with a model.
- **On the desktop:** Drive 8 of 8, the app 19 of 19. Two app tests looked too early
  (a control before it was locked, Send while the box still left the ghost) and
  wait now.

**Blue light and a Casper in three dimensions**

- **The owner asked for one blue light, like Gemini's.** Every glow takes its
  colours from `glass.*.aurora`, `pools`, `rim` and `wave` in `tokens.json`, and
  all of them are blue now, from deep to icy. Colours that mean something stay:
  the main button is emerald, waiting is amber, stopped is red.
- **Casper is painted by a shader** (`shaders/ghost.hlsl`), as a body in space:
  soft cloth with folds, hands with fingers, glossy eyes, white skin that mirrors
  blue. He turns his head to the pointer. Blue flames rise round him and fade out
  110 units away. What flies round him (stars, arrows, rings) is still Direct2D.
- **Picked up, he comes out whole** and swings below the pointer. Let go, he
  glides on a spring to the nearer side, or to the one he was thrown at, and
  peeks in again (`ghost::Flight`; `tests/e2e_ghost.rs`).
- **The icons are the same Casper.** `tests/ghost_picture.rs` paints him,
  `make_icons.py` makes every icon, the logos and the mark in the windows of it.
- **Cost:** about 0.4 ms a picture on the graphics card here at 200 %, and 70 ms
  without one, where he is painted four times a second at most.
- Tests that named the old colours name blue now. Those for readable words are
  unchanged and pass.
- **On the desktop:** 46 tests, all pass. Two in `e2e_motion.rs` still wanted a window
  at rest to paint nothing, from before the slow light in its corners; they allow
  that light now, below 40 pictures a second, as `e2e_aurora.rs` does.

**Casper after the owner's picture**

- **A cloth over a round head:** long folds, a wavy hem he is hollow under, sleeves
  that end in mittens, two dark shiny eyes and pink cheeks. White with lilac
  shadows and a blue reflection. At rest he has no mouth.
- **About three quarters solid,** and more at his edge and in his face. Half of his
  own light shines in him too, so he glows over something dark.
- **The light round him** is wider and softer. The icons wait for the owner's own.
