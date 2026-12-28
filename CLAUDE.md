# Casper for Windows: working notes for Claude Code

This checkout is Casper, the Windows port of Freefall. It was called Parachute
until 26 December 2026. New visible text says Casper and the program is
`casper-app.exe`. Code names, `FREEFALL_*`, `.freefall` and wire strings keep
the Freefall name; window classes, saved keys, the registry value and the
folders `%APPDATA%\Parachute` and `%LOCALAPPDATA%\Parachute` keep the
Parachute name, so nothing a user saved is lost (`FOLDER` in the app's
`lib.rs`; the gate guards them by that name). Colours and icons come from
`assets/parachute/`. Read these, in this order,
before doing anything:

1. `docs/windows-progress.md`: what has been done and measured, and the
   corrections to the handoff. Newest entry last.
2. `docs/windows-phase1-plan.md`: the Phase 1 pull requests, one brief each,
   and the decisions that are the owner's. Execute briefs as written.
3. `HANDOFF.md`: the goal and the phases. Where it disagrees with the two
   files above, they are right.

## How the work is split

Planning, design and anything that needs judgment about architecture or
safety is done in a Fable session. Execution of the briefs is done in an
Opus session. If a brief turns out to be wrong or incomplete, stop and say
so instead of redesigning it on the fly.

## Rules

- Never weaken a safety rule to make something pass: the checklist is
  section 3 of the plan. That includes pins (toolchain, dependencies,
  signer thumbprints, hashes) and tests. If a rule blocks something
  legitimate, stop and ask the owner.
- Ask the owner before anything irreversible or outward-facing: commits,
  pushes, installs, anything that moves their pointer, types for him or
  captures their screen.
- The owner has said go for every Phase 1 pull request, and on 26 December 2026
  also for PR 27 (drive on, one app only). On 28 December 2026 also for drive on
  the whole screen, W1 of `docs/windows-whole-screen-plan.md`. Merging stays with the owner.
- No new crates in Phase 1. Only new features on the pinned `windows` crate.
- Never put a key value in a file, a log, an argument or the chat. Check
  only whether a key variable is set.
- No user-name paths or email addresses in tracked files (the leak scan
  fails on them). Write `%USERPROFILE%`.

## This PC

- `make` is not installed and the Makefile is POSIX only. Use the commands
  in `clients/windows/scripts/dev.ps1` (`help`, `lint`, `test`, `python`, ...).
- Rust is the pinned 1.98.1. Prefix PATH with `%USERPROFILE%\.cargo\bin`
  and set `CARGO_TARGET_DIR=C:\ft`, except for the MSI build.
- The venv is Python 3.12 at `.venv`; `FREEFALL_PYTHON` points at
  `.venv\Scripts\python.exe` for the Rust tests.
- The Linux lint works here: target `x86_64-unknown-linux-gnu` is
  installed; use `CARGO_TARGET_DIR=C:\ft\linux-check` (plan, section 3, rule 4).
- `dev.ps1 lint`, `lint-linux`, `test` and `python` can run at the same time;
  together they take about 5 minutes.
- Run one cargo at a time. Tests that touch the real desktop need
  `FREEFALL_WINDOWS_E2E=1`, one process per test, and a warning to the owner first.
- The shell is Windows PowerShell 5.1: no `&&`, and redirected stderr from
  cargo or pip stops a script that sets `ErrorActionPreference = "Stop"`.
- Two monitors, 1920x1080 each. Windows build 26300.
- Local notes that are not committed: `.scratch\phase1-maps\` (code maps
  with file and line for every claim), `.scratch\phase1-review\` (the four
  reviews behind revision 2 of the plan) and `.scratch\phase0\` (the
  baseline scripts and logs).
- `origin` is the owner's public repo, github.com/villgass77888/parachute.
  `upstream` is Freefall and its push address is disabled: never push there.
  Never push Freefall's `v*` tags: a tag starts the release workflow.
- The repo is public: no names, email addresses or keys in anything tracked.
- Keys: never `setx`. A key goes into one terminal with
  `$env:NAME = Read-Host key`, typed by the owner, or into the app once PR 11 lands.
