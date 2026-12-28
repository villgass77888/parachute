# Parachute's tray app for Windows

`casper-app.exe` sits in the tray. Click its icon, type what you want and
press Enter. It can show what it would do, work in one app's windows in the
background, or point things out. It does not move your pointer yet
(`docs/windows-phase1-plan.md`).

```
casper-app             # into the tray, with its window open
casper-app --tray      # into the tray only
casper-app --version
casper-app --self-test # shows that nothing starts before your yes, and that a dry run only talks
```

- Click the icon to open the window, right-click it for the menu. Closing the
  window leaves Parachute in the tray; Quit ends it.
- Ctrl+Alt+Space opens the window too; `hotkey_open` in the settings file
  changes it. When another app has the shortcut, the menu and the window say so.
- Only one Parachute runs. Starting it again brings up the first.
- Windows 10 version 2004 (build 19041) or later. Older versions cannot keep a
  window out of a capture.

## Your yes comes first

The first time you open Parachute it shows what it does, what is shared and
with whom, and how to stop it. Then it checks whether this computer can do it.
No brain starts and nothing is captured or sent before you agree. Closing the
window means no, and it asks again next time.

What you accepted is in `%APPDATA%\Parachute\consent.json`, one entry for each
company. A model or a safety check from another company asks again and says who
is new. The terminal client keeps its own list; a yes there does not count here.

"I agree" does not count in the first 0.7 seconds after its page appears, so
the second click of a double click cannot give it.

## Settings and keys

Right-click the tray icon and choose Settings.

- **Model:** who plans the steps, and who checks them. The line above Save says
  who receives data with that choice. An address on another computer needs
  `https://`.
- **Keys:** add, replace or delete a provider's key. A saved key is never shown
  again. Parachute does not try a key out when you save it.
- **Sharing:** a full screen or one app, whether password managers are blacked
  out, and "Forget", which takes back every yes about who receives data.
- **Safety:** whether it asks before risky steps, how long a question waits, and
  the consent to Drive. The switch opens a page that says what Drive does; only
  the yes there counts. With it, Drive can be picked for one shared app. A second
  switch, with a page and a yes of its own, lets Drive use the whole screen you
  share. Turning Drive off turns both off.
- **Voice:** whether you may talk to Parachute, and who turns speech into text
  (OpenAI or Google Gemini, with your saved key). Off until you say yes there.
- **Shortcuts:** the keys that open Parachute, stop a task and let you talk.
- **General:** dark, light or as Windows; moving light; starting at sign-in
  (off unless you turn it on); and whether Parachute starts its own brain or uses
  one you started on port 8765.

Switches and choices count at once. Model and Shortcuts have a Save button.

Settings are in `%APPDATA%\Parachute\settings.json`. A file that is damaged or
from another version gives the safe defaults (dry-run, confirmations on, drive
off) and is kept as `settings.old.json`.

Keys never go in that file. They go in Windows Credential Manager, as
`ai.parachute.app/<NAME>`, on this computer only. Uninstalling leaves them
there; "Delete all saved keys" removes them.

## The ask box

It opens above the tray and is in no capture. Hold it by its top to move it;
the word there says whether Parachute is ready, listening, working or waiting.

- Pick a mode under the field. The lines below say what that mode does, who
  receives data, and what runs. While a task runs, the box shows what you asked
  and Stop takes the place of Send. Drive can be picked once
  it is allowed under Safety.
- Sending gives the keyboard back to the window you came from. When the task
  ends, the box comes back with the answer and takes no keyboard.
- In a mode that works in windows, the box hides until the task ends: a click
  goes to whatever is on top, so the box must not cover the target. You can open
  it in between; it hides again when you click elsewhere.
- Send and Enter count only when you press them. Input that carries the agent's
  own mark is dropped (`filter.rs`).
- When a request fails, the box says why and offers Retry.

## Talking

Turn it on in Settings, under Voice. Then hold Ctrl+Shift+Space, speak, and let
go. Or press Talk in the ask box, and Done when you have finished.

- A mark at the bottom of the screen shows that Parachute listens. The
  microphone opens after the mark is there and closes before it goes; if the
  mark cannot be shown, the microphone stays closed (`shell.rs`, `win/mark.rs`).
- What you said is sent when you finish, not while you speak. The box then shows
  what was heard.
- Esc, Stop, locking the PC and closing the mark throw the recording away. So
  does a press shorter than 0.3 seconds. 110 seconds is the longest.
- While a task runs, what you say goes to that task: say "stop" to end it.
- Starting to talk answers an open question with no. Talking is never a yes.
- It works only with the brain that Parachute starts itself. That brain has to
  report the company you agreed to, or nothing is sent.
- What you said is not kept, so a spoken request has no Retry.
- The yes in the settings file carries a seal made with a random key in Windows
  Credential Manager. A file that another program changed switches voice off.

## Memory

Turn it on in Settings, under Memory. There are two switches, and each asks
before it goes on: "Use memory" sends a small part with your requests, and
"Learn new things" adds to it.

- It learns from what you ask and how that ended. Say "remember that I use
  Edge" to tell it something yourself.
- In an app that you share alone it also learns the keyboard shortcuts that
  worked and the steps that often fail. If you stop a request and say "no, ..."
  within a minute, it remembers what you meant.
- The page names who gets the part that is sent. With a model from another
  company nothing is sent until you agree again.
- "Sent last time" shows the exact text. "Open the file" shows all of it in
  Notepad.
- "Show" next to what it remembers lists every entry by group. You can change,
  pin and delete each one, and add your own. An entry that is not used says
  why, and "Use it" brings it back.
- "Apps left out" is for apps it should not learn in. When you share only such
  an app, nothing from your memory goes along either. What it knew about the
  app is deleted, after a question.
- To stop using one thing without losing it, press its bin and then "Pause".
  Learning the same again does not end the pause. Pick a group at the top of
  the list to forget all of it at once, after a question.
- "Forget everything" deletes the file. It asks first, and a double click does
  not count as the answer.
- The file is `%LOCALAPPDATA%\Parachute\memory\memory.json`. It is not
  encrypted. An entry that another program changed is not used.
- "Delete all saved keys" leaves the memory alone. "Forget", under Sharing,
  switches "Use memory" off.

## The question before a risky step

Before a step that sends, buys, deletes or the like, a small window at the top of
the screen says what Parachute wants to do and waits for you (3 seconds, unless
you set another time). It never takes the keyboard.

- **Do it now** is the only yes, and only your own mouse or touchpad can give it.
  A click made by any program does nothing there, Parachute's own included
  (`pill.rs` has every rule). That also holds for remote control and for tools
  that click for you: with those you can only say no.
- **Cancel**, Esc and silence are a no. So is a question that can not be shown.
- The countdown waits while your pointer is on it, for 55 seconds at most.
- Turning "ask before risky steps" off makes the brain ask less. What it still
  asks is shown and needs the same yes.
- The app's output says for every answer where it came from.

What no yes allows: Parachute's own files. A request that types or opens the
path of its settings, accepted recipients, memory or saved keys, or acts on
something that shows such a path, is refused and ends there. You can open
these files yourself. What this cannot see is in [SECURITY.md](../../SECURITY.md).

## A request

One thread runs every session (`session.rs`); the windows only hear from it and
never wait for it.

- A session opens with the first request and stays open for the next ones. It
  closes after two minutes without a task. Between tasks nothing is captured.
- It also closes after every stop, and when the mode, what is shared, a screen,
  a key or the brain changes. The next request opens a new one.
- **Stop** in the menu and the stop shortcut act at once, also while the brain
  is still starting. So does Esc twice.
- When you lock the PC, it goes to sleep, or its screen is taken over remotely,
  the task is stopped. Quit, a Windows shutdown and a crash of any part also
  let go of every key and button, and stop the brain.
- A request typed before your yes waits for it. A no forgets the request.
- The demo model never acts: in background it runs as a dry run, and says so.
- Ghost mode works in one app that you picked. If only one app is to be shared
  and it is not open, nothing is shared instead.

## The brain

The app starts its own brain for the first request and stops it when it ends
(`supervisor.rs`). It takes only a launch that `consent.rs` has cleared, so there is no
way to a brain without your yes. That brain gets

- a fresh owner token for every start, which it has to prove;
- only the saved keys that the chosen models use;
- nothing from your shell: `FREEFALL_*` and `*_API_KEY` variables are taken
  away, and it reads no other config file than the app's own.

So everything it can send to is what the consent window names. A brain that is
already running on port 8765 is never used; the app's own takes the next free
port. Its folder is `%LOCALAPPDATA%\Parachute\brain` and its output is in
`%LOCALAPPDATA%\Parachute\logs`, without key values.

In a development build `FREEFALL_DEV_PYTHON` names the Python to run it with.

## Installed

The installer (`../windows/packaging`) puts the app in the Start menu as
"Parachute", for everyone on this PC. It never starts the app or turns on
starting at sign-in by itself. The app writes nothing into its own folder.

When an upgrade or a removal finds Parachute running, Windows asks it to close.
It stops the task and its brain, lets go of every key and button, and ends.

Removing Parachute takes away the programs, the Start menu entries and the PATH
entry. It leaves what belongs to you:

- settings and what you agreed to: `%APPDATA%\Parachute`;
- logs and the brain's folder: `%LOCALAPPDATA%\Parachute`;
- saved keys, in Windows Credential Manager under `ai.parachute.app/`;
- the value `Parachute` that starts it at sign-in, if you turned that on. It
  points at nothing then, and Windows ignores it.

To leave nothing, use "Delete all saved keys" and turn off starting at sign-in in
the settings first, and delete the two folders afterwards.

## How it is built

What the app decides is in `src/*.rs`, needs no Windows and is tested on any
OS. `src/win/` only calls Windows.

| File | What it holds |
|---|---|
| `shell.rs` | the menu, the modes and what each command does |
| `hotkey.rs` | shortcuts as text; Esc and the usual ones are refused |
| `settings.rs` | the settings, their defaults and their file |
| `secrets.rs` | what a key store does, and one in memory for tests |
| `consent.rs`, `first_run.rs` | the yes and who it covers; the pages that ask for it |
| `consent_page.rs` | where everything is on those pages: who receives data never needs scrolling |
| `self_test.rs` | `--self-test` |
| `models.rs` | the providers, their starting models, and the form that picks one |
| `supervisor.rs`, `brain_log.rs` | when the brain starts, restarts and stops; its log |
| `ask_box.rs`, `win/ask_box.rs` | what the ask box says and where it goes; its window |
| `autostart.rs`, `win/autostart.rs` | starting at sign-in: one value under the user's Run key |
| `pill.rs`, `win/pill.rs` | which click is a yes, and the window that asks. It is painted before it is shown; one that cannot be painted is a no |
| `session.rs` | the session thread: when a session opens and closes, and what it reports |
| `stage.rs` | a made-up brain, screen and hands, for `--self-test` and the tests |
| `filter.rs` | which messages never reach a window: the agent's own input |
| `theme.rs` | colours, sizes and fonts from `assets/parachute/tokens.json`, the glass look in dark and light among them |
| `win/glass.rs`, `win/letters.rs` | paint it: the frosted card under a window's controls, the light around it, text and icons |
| `layout.rs` | what is in a window on glass and where: every part with its place, in the order of Tab |
| `win/parts.rs`, `win/sheet.rs` | paint the parts; the window on glass that keeps the picture, the light and the real controls together |
| `glass.rs` | which form of the glass look a computer gets, and its shapes and noise as numbers (`docs/windows-ui-design.md`) |
| `wave.rs`, `win/wave.rs`, `../shaders/` | the wave of light when a request is sent or a task ends: where it is at each moment, and the shader that paints it |
| `motion.rs` | what moves when something is touched: springs, lights and the clock's rules, as numbers only |
| `tooltip.rs`, `ico.rs`, `args.rs` | the tray text, icon files, the command line |
| `memory.rs` | the memory file: what goes with a request, and what is learned from it |
| `remember.rs` | the memory switches, who may get a part of it, and the words of both questions |
| `seal.rs` | the mark that shows whether another program changed a switch or an entry |
| `settings_page.rs` | what is on each page of the settings and where; a page that is too high comes in parts |
| `win/pages.rs`, `win/settings_window.rs` | the consent pages, and the settings window |
| `win/controls.rs` | Windows' own fields, buttons and switches under the painted ones |
| `win/window.rs` | the one function that makes a top-level window |
| `win/cred_manager.rs` | keys in Windows Credential Manager |
| `win/engine.rs` | real sessions, the brain behind them, and the way out |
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
that clicks pass through it and that it never takes the focus. The ask box, the
question and the settings window, with a made-up key being typed, are checked
the same way.

`-Test e2e_ask_box` uses the ask box as the user and as the agent, and moves it
once.

`-Test brain` starts the real brain (`FREEFALL_PYTHON`) and checks that no
console window shows. Quit a running Parachute first.

`-Test session` runs requests in a small test window with a scripted model: a
dry run that touches nothing, background that types and presses only there (also
under the ask box), a question that no program can answer with yes, stopping with
the menu and with Esc twice in every mode, and a panic. One test captures the main screen, to see Windows' border around it
come and go. No picture is saved.
