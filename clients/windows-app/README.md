# Parachute's tray app for Windows

`parachute-app.exe` sits in the tray. It has no session yet: it does not start
the brain, capture anything or take requests. Those parts come one at a time
(`docs/windows-phase1-plan.md`). The client that works today is
`freefall-windows` (`../windows/README.md`).

```
parachute-app             # into the tray, with its window open
parachute-app --tray      # into the tray only
parachute-app --version
```

- Click the icon to open the window, right-click it for the menu. Closing the
  window leaves Parachute in the tray; Quit ends it.
- Ctrl+Alt+Space opens the window too; `hotkey_open` in the settings file
  changes it. When another app has the shortcut, the menu and the window say so.
- Only one Parachute runs. Starting it again brings up the first.
- Windows 10 version 2004 (build 19041) or later. Older versions cannot keep a
  window out of a capture.

## Settings and keys

Settings are in `%APPDATA%\Parachute\settings.json`. A file that is damaged or
from another version gives the safe defaults (dry-run, confirmations on, drive
off) and is kept as `settings.old.json`.

Keys never go in that file. They go in Windows Credential Manager, as
`ai.parachute.app/<NAME>`, on this computer only. Nothing saves one yet: the
settings window comes later.

## The brain

The app will start its own brain and stop it (`supervisor.rs`; nothing asks for
one yet, because the consent window comes first). That brain gets

- a fresh owner token for every start, which it has to prove;
- only the saved keys that the chosen models use;
- nothing from your shell: `FREEFALL_*` and `*_API_KEY` variables are taken
  away, and it reads no other config file than the app's own.

So everything it can send to is what the consent window names. A brain that is
already running on port 8765 is never used; the app's own takes the next free
port. Its folder is `%LOCALAPPDATA%\Parachute\brain` and its output is in
`%LOCALAPPDATA%\Parachute\logs`, without key values.

In a development build `FREEFALL_DEV_PYTHON` names the Python to run it with.

## How it is built

What the app decides is in `src/*.rs`, needs no Windows and is tested on any
OS. `src/win/` only calls Windows.

| File | What it holds |
|---|---|
| `shell.rs` | the menu, the modes and what each command does |
| `hotkey.rs` | shortcuts as text; Esc and the usual ones are refused |
| `settings.rs` | the settings, their defaults and their file |
| `secrets.rs` | what a key store does, and one in memory for tests |
| `supervisor.rs`, `brain_log.rs` | when the brain starts, restarts and stops; its log |
| `filter.rs` | which messages never reach a window: the agent's own input |
| `theme.rs` | colours, sizes and fonts from `assets/parachute/tokens.json` |
| `tooltip.rs`, `ico.rs`, `args.rs` | the tray text, icon files, the command line |
| `win/window.rs` | the one function that makes a top-level window |
| `win/cred_manager.rs` | keys in Windows Credential Manager |
| `win/app.rs`, `win/tray.rs`, `win/paint.rs` | the message loop, the tray icon and menu, painting |

Two rules hold for every window (plan, "Parachute's own windows"). Each one is
left out of every capture, the menu included. Input the agent sent is dropped
before a window sees it, also while a menu is open.

`build.rs` hands `parachute-app.manifest` to the linker, so the program sees
real pixels on every display. It runs no other tool.

## Tests

`cargo test -p freefall-windows-app` runs the tests that need no desktop. The
rest open windows, click, or save a made-up key and delete it, one process each:

```
powershell -ExecutionPolicy Bypass -File clients\windows\scripts\dev.ps1 e2e -OnThisDesktop -Package freefall-windows-app -Test e2e_app
```

`-Test probe_overlay` asks Windows what the overlay and the ask box rest on: it
shows a magenta block for about two seconds and checks that it is in no frame,
that clicks pass through it and that it never takes the focus.

`-Test brain` starts the real brain (`FREEFALL_PYTHON`) and checks that no
console window shows. Quit a running Parachute first.
