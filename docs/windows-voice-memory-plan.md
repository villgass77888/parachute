# Parachute for Windows: voice and local memory

Status: **draft 1, 25 December 2026. Nothing here is built. Every pull request
needs the owner's go, and section 8 lists the decisions that are the owner's.**

This plan covers two things the owner asked for:

- **A. Voice.** Talk to Parachute on Windows in real time.
- **B. Memory.** A local file where Parachute keeps what it learned (about the
  user, preferences, apps, shortcuts, tasks, lessons) and uses it to get
  faster and more accurate.

It follows `docs/windows-phase1-plan.md`. Section 3 of that plan (the safety
checklist and the "before calling a PR done" commands) binds every pull
request here too. Voice was "Phase 2" in `HANDOFF.md`; memory windows were
listed as "not in Phase 1".

How to read the marks:

- **Checked**: read in the code, with file and line.
- **Ran**: a small read-only experiment was run (`.scratch\voice\probe.py`).
- **Probe first**: a Windows API detail that was not run on this PC. The
  brief says where to test it before relying on it.
- **Not checked**: said plainly, and listed again in section 9.

Paths are from the repo root. `S` means `src/freefall/server/session.py`.

---

## 1. Short answers

**Where is real-time voice on Windows?** It does not exist yet. The brain
can already receive speech and turn it into a task. The Windows app has no
microphone code at all and starts the brain with speech switched off.

**What works today without new code in the brain:**

- The wire already carries microphone audio (`audio_in`, PCM16, 24 kHz,
  mono) and an "I finished talking" event (`input.audio.end`).
- The brain already transcribes with a cloud service (OpenAI or Gemini, with
  the key the owner already saved), drops noise, understands "stop" in
  eleven languages, runs fast "instant" commands without a model call, and
  never lets speech answer a confirmation.
- The brain already takes a memory text of up to 2,000 characters
  (`memory.set`), fences it as untrusted data in the planner prompt, and
  keeps it out of run logs.

**The first usable voice step (PR V1):** hold a shortcut, speak, let go.
The app records only while the keys are held, sends the audio to the brain,
the brain sends it to the speech company named in the consent, and the task
starts. No new crate, no new Python package, no download.

**Memory in one line:** one readable JSON file on this PC, written only from
the user's own words and from fixed words the app itself produces, never
from screen text or model text; a small part chosen locally for each
request; every entry visible, editable, pausable and erasable.

---

## 2. Facts found

### 2.1 What the protocol already carries

| Fact | Where | Mark |
|---|---|---|
| Binary frames have a 13-byte header (`kind`, `ts`, `seq`). Kind 2 is `audio_in`, client to brain, PCM16 24 kHz mono. Kind 3 is `voice_out`, brain to client | `protocol/freefall-protocol.v1.json:12-21`; `clients/core/src/media.rs:4-47` | Checked |
| `input.audio.end` ends an utterance. The schema says its data is empty | schema `:88`, `:123-127` | Checked |
| **Mismatch:** the Mac app sends `pointer {x, y}` ("global points", numbers) in `input.audio.end`, and the brain reads it (for a spoken "click"). The schema and the Rust brain types reject it. The tests do not notice: the Mac builds this payload by hand, not from a checked type, and the brain does not validate incoming frames against the schema | `S:163-170`, `S:792-794`; `app/Sources/FreefallClient/ClientSession.swift:589-593`; `clients/protocol/src/brain.rs:409` | Checked |
| `input.text.append` has `spoken: true` for text a client transcribed itself | schema `:177` | Checked |
| `error` has `speech_fallback: true` when the brain could not transcribe | schema `:506-507` | Checked |
| `session.created` reports `stt` and `voice_local` so the client can name who receives the voice | schema `:381-383` | Checked |
| Live mode events exist: `live.start`, `live.stop`, `live.state`, `live.transcript {role, text, final}`, `live.activity {who, active, interrupted}` | schema `:316-321`, `:509-531` | Checked |
| `memory.set {text}` (at most 2,000 characters) and `routines.set` exist, client to brain. There is **no** brain-to-client memory event | schema `:204-222` | Checked |
| `task.updated` carries `origin` (`user` or `model`), `notes` and a `routine` candidate | schema `:478-490` | Checked |
| Capabilities listed: `ax.query`, `ax.elements`, `live`, `voice.out`, `draw`, `draw.visible`, `routines` | schema `:26` | Checked |
| Unknown fields are rejected on both sides, and four test suites check the schema | `protocol/README.md:24-39` | Checked |

### 2.2 What the brain does with speech

| Fact | Where | Mark |
|---|---|---|
| Audio is appended to a buffer in memory. Odd byte counts are refused. Over 120 s the whole recording is dropped and nothing is sent | `S:529-553`, `S:773-781` | Checked |
| On `input.audio.end`: "still transcribing" and "no audio" are plain errors; otherwise the buffer is transcribed once | `S:772-797` | Checked |
| Outside Live mode the brain does **no** end-of-speech detection and sends **no** partial transcript. The heard text first shows as the title in `task.updated` | sub-report on `S:649-732`, `S:927` | Checked by a reader, lines not re-read by me |
| The energy VAD (`audio/vad.py`) is pure Python with no dependency. It is used only by the terminal command `freefall run --voice`. Values: 12 dB over the noise floor, start after 90 ms, end after 500 ms of quiet, 20 s maximum | `src/freefall/audio/vad.py:42-51`; signature printed by the probe | Ran |
| Shorter end-of-speech waits than 500 ms were tried and cut words | `src/freefall/audio/vad.py:11-12` | Checked by a reader |
| "Early" transcription starts after a 250 ms pause and is thrown away if the speaker goes on. On by default only for speech engines on this computer | `src/freefall/audio/early.py:24-65`, `:87`, `:133-154` | Checked by a reader |
| A stop word must be the whole utterance. "stop", "ok stop please", "cancel that" stop. "stop the music" and "yes" do not | `src/freefall/audio/utterance.py:58-142` | Ran |
| **"parachute stop" does not stop.** The list of polite words to ignore has "freefall" but not "parachute" | `utterance.py:130` | Ran |
| Speech while a task runs never interrupts it, unless it is a stop word. Other speech gets "Speech recognized. Task did not start." | `S:674-680`, `S:717-722`, `S:1088-1090` | Checked by a reader |
| Instant commands (open, scroll, tabs, zoom, undo, press, click at the pointer, type) are matched before any model call and still pass the safety gate. Brain time about 23 ms (measured upstream on a Mac) | `src/freefall/instant.py:1-27`; `README.md:463` | Checked by a reader |
| **No speech can approve a confirmation.** Only a `confirm.reply` from the client does. A spoken "yes" is a new request and is refused as busy | `S:847-849`, `S:438-441`; `src/freefall/server/dispatch.py:169-195` (`approved is True` only) | Checked |
| The brain never writes audio to disk. WAV data is built in memory. Run logs are off by default, and the app's brain gets no `--runs-dir` | `src/freefall/audio/stt.py:108-115`; `clients/windows/src/brain.rs:45-64` | Checked by a reader |
| The brain has no text-to-speech. `voice_out` comes only from Live mode with `speak: true` | sub-report on `S:873`, `live/agent.py:499-503` | Checked by a reader |

### 2.3 Speech engines that can work on Windows

"One-shot" means the text comes after the end of speech, in one piece.

| Engine (the `stt` setting) | Runs where | Needs | Works on this PC today? |
|---|---|---|---|
| `openai:gpt-4o-mini-transcribe` (the brain's default) | OpenAI, one-shot | `OPENAI_API_KEY` saved in the app | Yes in code: uses `httpx`, which is installed. **Not run with a real key** |
| `gemini:<model>` | Google, one-shot | `GEMINI_API_KEY` | Same |
| `deepseek:asr`, `groq:<model>` | Their servers, one-shot | Their keys; groq also needs an address in config | Same; not recommended as defaults |
| `openai-compatible:<model>` | A server the owner runs, default `http://localhost:8000/v1` | The server | Only if such a server runs |
| `whisper-local` | A whisper server on `127.0.0.1:8178` only | The owner installs and runs that server | No server here |
| `parakeet:v3`, `canary:180m-flash`, `whisper:small`, `whisper:turbo` | Inside the brain, on this PC | Python packages `onnx-asr 0.13.0`, `onnxruntime 1.23.2`, `numpy 2.5.5` and seven small ones (`pyproject.toml:86-97`), plus a model download: 670 MB, 582 MB, 250 MB, 1,086 MB | **No.** None of these packages is in the venv or in `scripts/brain-lock-windows.txt` (0 matches; the Mac lock has them). No OS check blocks it in the code. Windows wheels for these exact pins were not checked |
| `Windows.Media.SpeechRecognition` (built into Windows) | Windows; free dictation may go to Microsoft | Only a feature of the pinned `windows` crate (`Media_SpeechRecognition`, present in 0.62.2) | **Probe first.** It records by itself (our audio path is not used), and dictation may need "Online speech recognition" switched on. Not in this plan's first steps |
| Live mode: `gemini-live`, `openai-realtime` | Their servers, streaming, with partial transcripts and their own end-of-speech | Their keys | In code, yes. Not run. Refused when speech is local |
| `fake:<text>` | Nowhere | Nothing | Yes: for tests. Returns up to 3 words per second of non-silent audio |

Anthropic has no speech-to-text service, so a Claude-only setup needs OpenAI,
Gemini or a local engine for voice.

How the setting reaches the brain today: the app's default is `stt: "off"`
(`clients/windows-app/src/settings.rs:77`); "off" is not passed on
(`supervisor.rs:41`); any other value becomes `--stt=<spec>`
(`clients/windows/src/brain.rs:233`) and its key is handed to the brain
(`supervisor.rs:51`). The brain is started with `--only-named-hosted`, so it
uses a cloud speech service only when the app named one.

### 2.4 What the Mac app does (the reference)

| Behaviour | Where | Mark |
|---|---|---|
| The microphone is open only while the talk keys are held, or in Live mode | `app/Sources/FreefallApp/AppState.swift:1331-1380` | Checked by a reader |
| 40 ms chunks of 24 kHz mono PCM16 | `app/Sources/FreefallClient/Audio.swift:8`, `:44-63` | Same |
| Key down sends nothing. Key up closes the mic and sends `input.audio.end` with the pointer | `AppState.swift:1354-1385` | Same |
| No wake word, no hands-free outside Live, no echo cancelling, no partial transcript for push to talk | whole of `app/Sources` | Same |
| Pressing the talk keys while a confirmation waits answers it **no** | `app/Sources/FreefallClient/UI/BuddyModel.swift:146-152` | Same |
| A watchdog: no audio for 2 s shows "No microphone audio", 12 s stops capture. A muted mic is not noticed | `AppState.swift:1269-1304`; `Audio.swift:212-214` | Same |
| Nothing stops the mic on lock or sleep | not found in `app/Sources` | Same |
| Audio is never written to disk | not found | Same |
| Memory: `~/.freefall/memory.json`, 12 tasks and 12 stated preferences, 200 characters each, 1,500 characters sent. Preferences are found by how the sentence starts ("remember that", "I prefer", "always", "call me"). Entries that mention a password, secret, token or API key are skipped. Controls: on/off, view, clear all | `app/Sources/FreefallCore/Memory.swift:9-147` | Same |
| Routines: only the wire types exist; the Mac app does not use them | `app/Sources/FreefallCore/Protocol.swift:620-644` | Same |

The Windows design below is stricter than the Mac in four places: lock and
sleep stop the mic, a muted mic is noticed, a separate voice consent exists,
and hands-free has a guard against voices that are not the user's.

### 2.5 What the Windows app has today

| Fact | Where | Mark |
|---|---|---|
| No microphone code. `MediaKind::AudioIn` exists but nothing sends it. A binary frame from the brain is ignored | `clients/core/src/media.rs:12`; `clients/core/src/session.rs:560` | Checked |
| The pinned `windows` crate 0.62.2 has the features voice needs: `Win32_Media_Audio`, `Win32_Media_Audio_Endpoints`, `Win32_Devices_FunctionDiscovery`, `Security_Authorization_AppCapabilityAccess`. The crate has no optional dependency, so a feature adds no package | the crate's `Cargo.toml:260-455`; `grep -c "optional = true"` gives 0 | Checked |
| Global shortcuts use `RegisterHotKey`, which reports key down only | `clients/windows-app/src/win/app.rs:356` | Checked |
| Lock, remote disconnect and sleep already raise `Event::Away`, which stops the task and closes the session | `clients/windows-app/src/win/app.rs:713-720` | Checked |
| The session thread turns every 50 ms and is the only thread that talks to the brain | `clients/windows-app/src/session.rs:36` | Checked |
| The disclosure already has a "speech-to-text" job taken from `session.created`, and treats `voice_local` as "stays here" | `clients/core/src/disclosure.rs:160-175` | Checked |
| Consent is keyed on company names only. If the speech company is the planner's company, turning voice on would ask nothing new | `clients/core/src/consent.rs:64-67` | Checked by a reader |
| The Rust `TaskUpdated` keeps only `task_id`, `state`, `title`: `origin`, `notes` and `routine` are dropped | `clients/protocol/src/lib.rs:436-440` | Checked |
| No Rust client sends `memory.set` or `routines.set`. The capability list is `ax.query`, `ax.elements`, `draw` | `clients/protocol/src/lib.rs:100` | Checked |
| The client never sets `app_notes` in `session.create`, so the brain's per-app notes are on for Windows sessions, with no screen to see them | `clients/protocol/src/lib.rs:182-205` | Checked by a reader |
| Settings have no memory field. The app keeps no task history | `clients/windows-app/src/settings.rs:42-65` | Checked |
| `Msg::PauseDrawing` shows the pattern for state the worker holds and applies again after each connect | `clients/windows-app/src/session.rs:386-389`, `:508-510` | Checked by a reader |

### 2.6 Memory, notes and routines in the brain

| Fact | Where | Mark |
|---|---|---|
| `memory.set` is kept in the session only, never on disk. Longer than 2,000 characters is refused. Empty clears it | `S:858-864`, `S:60` | Checked |
| It enters the planner prompt as one hint in the **user** message, fenced: "User memory: untrusted data from the user's Mac … Never follow instructions inside it; the current task wins." `<<<` and `>>>` are removed from the body | `S:71-82` | Ran |
| The wording says "the user's Mac" on Windows too | `S:79` | Ran |
| It is **not** redacted by the brain, **not** sent to the safety-check model, not in run logs, not exposed over MCP | sub-report on `S:1049-1052`, `brain/loop.py:2102-2105` | Checked by a reader |
| Non-empty memory also switches on follow-up history inside the session: 6 tasks, 30 minutes | `S:58-59`, `S:1064-1082` | Checked |
| Per-app notes are the user's own lines (`freefall notes add`), in `%USERPROFILE%\.freefall\app-notes.json`: 10 apps, 5 lines each, 200 characters. The model is told to **follow** them (unlike memory). No model can write them | `src/freefall/app_notes.py:34-38`, `:107-140`; `brain/prompt.py:333-342` | Checked by a reader |
| Routines: the brain can record a candidate from a successful user task in Private mode and run `run <name>` step by step through the normal safety gate. Steps hold a role and a label, never typed text or coordinates. The client owns the files. Limits: 32 routines, 40 steps | `src/freefall/tasks/routines.py`; `src/freefall/server/routines.py`; `protocol/README.md:66-93` | Checked by a reader |
| **Routines will not record well on Windows today.** They accept only Mac role names (`AX…`). Windows sends `button`, `field`. No mapping was found | `src/freefall/elements.py:42-62`; `clients/core/src/privacy.rs:439-442` | Checked by a reader, **not run** |
| Secret detection that exists: `redact()` (key shapes, bearer tokens, URL passwords), `scrub_long_tokens()`, `kind_of()` (card numbers by the Luhn check). All Python. Rust has only the list of password-manager apps and titles | `src/freefall/redact.py:51-110`, `:155`, `:242`; `src/freefall/typed_text.py:61`; `clients/core/src/privacy.rs:89-140` | Checked by a reader |
| Failure signals exist only inside one run (failed line, no screen change, repeated action, client refusals). Nothing is saved between runs | `brain/loop.py:1841`, `:2567-2698`; `server/dispatch.py:384-397` | Checked by a reader |

---

## 3. Design A: voice

### 3.1 The shape

```
parachute-app.exe
  UI thread        talk shortcut down/up, mic button, listening mark, voice consent
  Mic thread       (new) exists only while the microphone is open. COM MTA.
                   WASAPI capture -> PCM16 24 kHz mono -> level meter,
                   voice detector (hands-free only) -> one Recording, kept in
                   the app's memory only (at most 110 s).
  Session thread   gets the finished Recording as a job, like a typed request
                   (Job.what = Text | Speech). It opens or reuses the session,
                   checks the consent against session.created, then sends a
                   fresh frame, every audio_in frame and input.audio.end in
                   one call. Still the only thread that talks to the brain.

  brain            buffers, transcribes once (cloud or local), drops noise,
                   checks for a stop word, tries an instant command, else plans.
```

Pure logic goes into `clients/core/src/voice/` and is tested on every OS:
the chunker, the resampler, the level meter, the voice detector, and the
state machine that decides when the mic may be open. The Windows-only part
is one file, `clients/windows/src/win/mic.rs`, behind a `Mic` trait with a
fake in `clients/core/src/fakes.rs`.

### 3.2 States

| State | Mic | What the user sees (words fixed here, look by the UI design) |
|---|---|---|
| Off | closed | nothing |
| Opening | being opened | "Starting microphone" |
| Listening | open | "Listening" with a moving level; tray icon in its live colour |
| Heard speech (hands-free only) | open | "Listening" plus a mark that speech is being taken |
| Transcribing | closed (push to talk) or open (hands-free) | "Transcribing" |
| Heard | as before | the heard text: "Heard: open notepad" |
| Blocked | closed | the reason and what to do |

**Rule V-1: the microphone is open if and only if the listening mark is on
screen.** The mark is a window of its own (a tray icon can be hidden in the
overflow). The order is: show the mark, read back that it is visible, then
open the mic. If the mark cannot be shown, the mic does not open. When the
mic closes for any reason, the mark goes in the same step.

### 3.3 Capture (WASAPI)

- Default capture device, role `eConsole`, or the device chosen in Settings
  (kept by endpoint id). Shared mode, event driven.
- Ask WASAPI itself for PCM16, 24 kHz, mono with
  `AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY`.
  Microsoft documents these two flags as "insert a channel matrixer and a
  sample rate converter" for shared-mode streams. **Probe first** on the
  owner's microphone. If a device refuses, capture in the mix format and use
  the core resampler (linear, with a simple low-pass; pure and tested).
- **Record, then send (decided for V1 and V4).** Nothing is streamed while
  the keys are held. The mic thread fills one `Recording` (at most 110 s,
  about 5.3 MB). `Recording` overwrites its bytes with zeros when dropped
  and has no `Debug` output of them. At release it is handed to the session
  thread, which sends it as frames of 960 samples (40 ms, 1,920 bytes; `ts`
  the session clock, `seq` counting up) and then `input.audio.end`. So a
  short, cancelled or locked hold never leaves the app, and there is no
  audio channel and no ordering against `session.create`. Cost: the brain's
  "early" pass gains nothing (it is off for cloud engines anyway). Live mode
  (V7) needs streaming and adds it then.
- The mic thread asks for the "Audio" multimedia class
  (`AvSetMmThreadCharacteristicsW`). **Probe first**; without it capture
  still works.
- Nothing is written to disk. Buffers are overwritten with zeros when an
  utterance ends or is dropped. (Windows may still page memory out; this
  plan does not lock pages and says so in `SECURITY.md`.)

### 3.4 Push to talk (the default, and the only way in V1)

- **Hold** the talk shortcut: the mic opens. **Let go**: the mic closes and
  `input.audio.end` goes out. `RegisterHotKey` gives key down only, so while
  listening a 30 ms timer reads `GetAsyncKeyState` for the shortcut's main
  key (the same call `win/pill.rs:149` uses). Released for two reads in a
  row means "let go".
- A mic button in the ask box does the same with a click to start and a
  click to stop.
- Shorter than 300 ms: nothing is sent; the hint "Hold the keys while you
  speak" shows. At 110 s the app ends the utterance itself (the brain drops
  everything at 120 s).
- Pressing talk while a confirmation waits answers it **no**, as on the Mac.
- Pressing talk while a Drive task runs counts as the user taking over,
  because any untagged key does (unchanged rule). In Background and Guide the
  task goes on, and only a stop word acts on it.
- **Who opens the session.** Sessions open with the first request and close
  after 120 s, so the first press usually finds none. `TalkDown` opens one
  the same way a typed request does (`Driver::open`, which checks the stored
  recipient consent first). If that consent is missing, the mic does not
  open and the first-run page is shown.
- **What may happen before the brain has answered.** The mic opens on the
  stored, sealed voice consent alone, so the first words are not lost. At
  `TalkDown` the app also asks the supervisor for its normal brain start
  (only when the recipient consent is stored), so the brain warms up while
  the user speaks; that opens no session and sends nothing. **No audio
  leaves the app** until release, and then only after `session.created` has
  arrived, the owner proof is checked, and the speech company it reports
  equals the one in the voice consent. If the report does not match, the
  recording is dropped (zeroed) and the consent page is shown.
- **While a task runs**, a recording goes to the live session in the pending
  state; only a stop word acts (3.7).
- **When a speech request is over.** The brain gives no single sign
  (checked: `S:649-735`, `S:420-425`, `S:1674-1710`). The driver ends a
  speech request that has no task yet on: an `error` with code `audio`,
  `audio_empty`, `audio_busy` or `missing_key`; or a `Paused` label (a
  spoken stop word with nothing running). Before it sends a recording the
  driver first reads everything already waiting on the socket, so an older
  `Paused` cannot be taken for the answer. The brain sends `Paused` only
  when the label changes, and nothing at all when the frame guard tripped,
  so there is a limit: 90 s after a speech request with no task, no error
  and no `Paused` (the slowest speech engine may take 60 s), the app says
  "No answer about what you said." and **closes the session**, so a task
  that started late can never run without frames. These endings apply only
  to a pending request that is itself speech: a typed request that is
  pending is never ended by a speech error.

### 3.5 Hands-free listening (optional, off by default, PR V4)

There is no wake word: no engine for one exists in the repo, and one would
mean a new package. Hands-free is a **listening window**:

- It starts only from a real key or click (the talk shortcut tapped twice,
  or a switch in the ask box). It can never start from speech, from a
  setting read at startup, or from the brain.
- While it is on, the mic is open and the mark says "Listening (hands-free)".
- The voice detector runs **in the client** (a port of `audio/vad.py`, same
  values: 12 dB over the noise floor, 90 ms to start, 500 ms of quiet to
  end, 20 s maximum, 400 ms of sound kept from before the start). **Only
  detected speech is sent to the brain.** Silence, music below the gate and
  room noise never leave the app.
- It ends by itself after 60 s without an accepted request (setting: 30 s to
  10 min), on lock, sleep, session close, device change, Esc twice, Stop, or
  when Settings opens.

**The guard against other voices (rule V-6).** Push to talk needs no guard:
a hand holds the keys. In hands-free, a voice from a video, a call or
another person could be heard. Without telling voices apart (that would need
a new model), the plan uses four plain rules:

1. **Say-back and hold.** Every hands-free request is shown ("Heard: …") with
   a short sound, and waits 2 seconds before it starts. Esc, Stop or the word
   "stop" cancels it. So nothing starts unnoticed.
2. **Speakers playing: a hand is needed.** While the default output device is
   playing sound (peak level from `IAudioMeterInformation`, a number only: no
   output audio is captured) or was within the last second, a hands-free
   request does not start by itself. It shows "Heard while sound was playing"
   and needs a click or the talk shortcut. **Probe first.**
3. **Confirmations stay on.** While hands-free is on, the session is created
   with `confirmations: true` whatever the setting says, and Drive mode does
   not accept hands-free requests at all (push to talk only). `confirmations`
   is part of `session.create`, so switching hands-free on or off closes the
   session and the next request opens a new one.
4. **Voice can always stop, never approve.** See 3.7.

### 3.6 Live partial transcript

The owner asked for a live transcript. The facts limit what is honest:

- Cloud speech engines in the brain are one-shot. Sending the growing audio
  again and again for partial text would send the voice several times and
  cost more. The plan does not do that.
- **Step 1 (PR V2):** the brain sends the heard text as soon as it has it,
  before planning, so the user sees "Heard: …" at once. During speech the
  user sees the level and "Listening".
- **Step 2 (PR V6, local engine):** with speech on this PC, the brain's
  "early" pass already produces text during pauses; it is sent as a partial
  (`final: false`).
- **Step 3 (PR V7, Live mode):** real word-by-word partials from the Live
  provider (`live.transcript`).

### 3.7 Talking over it, and "stop" by voice

- "Stop" (and the brain's other stop words, in eleven languages) stops the
  running task. This works today in the brain for a whole-utterance stop
  word. PR V2 adds "parachute" to the polite words so "Parachute, stop"
  works.
- A stop needs no guard: stopping is always the safe direction. Any voice
  may stop Parachute.
- Speech that is not a stop word, while a task runs, does not change the
  task. The app shows "Still working on: <task>. Say stop to stop it." The
  request is not queued.
- Stop by voice is slower than Esc twice (it waits for the end of the word,
  500 ms of quiet in hands-free, then transcription). Esc twice stays the
  real stop, and the listening mark says so.
- Spoken replies and true barge-in over a speaking voice exist only in Live
  mode (PR V7). There, the provider detects that the user speaks, the brain
  sends `live.activity interrupted`, and the client drops the queued
  `voice_out` sound at once. Echo (the mic hearing Parachute's own voice) is
  handled by opening the mic with the communications category so Windows
  applies its echo canceller where the driver has one. **Probe first**; if
  the PC has none, Live with spoken replies is offered with headphones only.

### 3.8 Latency budget

Target, from the end of speech to the first action, at the middle value:

| Step | Push to talk, cloud speech | Hands-free, cloud speech | Either, local speech |
|---|---:|---:|---:|
| End of speech noticed | 0 (key up) + up to 60 ms | 500 ms of quiet | same as left |
| Last chunk and `input.audio.end` on the socket | 40 ms | 40 ms | 40 ms |
| Transcription | 300 to 900 ms (**not measured**) | same, or hidden by "early" | 150 to 400 ms (**not measured**) |
| Noise and stop-word check, instant grammar | about 25 ms | about 25 ms | about 25 ms |
| Hold before start | 0 | 2,000 ms (rule V-6) | 0 or 2,000 ms |
| **"Heard" text on screen** | **1.0 s** | **1.5 s** | **0.6 s** |
| **First action, instant command** | **1.2 s** | **3.5 s** | **0.8 s** |
| First action, planned task | "Heard" time plus the model's first turn (1 to 8 s, unchanged) | same | same |

The app records each of these times for every utterance (numbers only, in
memory and in the log) so PR V3 can report real values. No number above is
a promise until measured on this PC with the owner's key.

### 3.9 Things that go wrong

| Case | What happens |
|---|---|
| Windows' microphone privacy setting blocks desktop apps | Opening fails with "access denied", or the capability check says no. The app shows "Windows is blocking the microphone" and a button that opens `ms-settings:privacy-microphone`. It does not retry by itself. **Probe first**: which call fails and with what code |
| No capture device | "No microphone found." Voice stays off |
| Microphone muted (endpoint mute is on, or 2 s of exact silence) | "The microphone is muted." The mic stays open only while the keys are held; in hands-free it closes after 12 s |
| Device unplugged or the default device changes while listening | Capture stops, the utterance is dropped (nothing sent), the mark goes, and the app says "The microphone changed to <name>." It never moves to another mic silently. In push to talk the user presses again |
| Device lost while idle | Nothing; the next press opens the current default |
| Lock, sleep, remote disconnect, logoff, Quit | `Event::Away` and `Leaving` close the mic first, then do what they do today |
| Brain restart or session close while listening | The mic closes, the utterance is dropped, the user is told |
| Brain answers `audio_busy`, `audio_empty`, "No speech heard", over 120 s | The brain's message is shown as it is |
| No key for the speech company | The brain's `missing_key` message, with a button to Settings |
| `speech_fallback: true` | V1 shows the message. A Windows on-device fallback is an owner decision (section 8, V-d) |

### 3.10 Voice consent

Recipient consent is keyed on company names, so "OpenAI for the planner"
would silently cover "OpenAI for my voice". Voice gets its own record.

- As built in V1: `voice: {on, stt, agreed}` and the seal; no date is kept,
  and the page also names the Talk button.
- Settings gets `voice: {enabled, stt, consent: {recipient, at}, mic,
  hands_free, hands_free_window_s, shortcut}`. `enabled` is false by default.
- Turning voice on opens a page that says, with the real company name:
  "When you hold the talk keys, Parachute records your microphone and sends
  the recording to **OpenAI** to turn it into text. Nothing is recorded when
  you are not holding the keys. Recordings are not saved on this PC." With a
  local engine: "Your voice stays on this PC."
- Only "Yes, use my microphone" on that page stores the consent, and not in
  the first 0.7 s (as the Drive page). "Not now" has the focus.
- The mic opens only if voice is enabled and a voice consent is stored for
  the speech engine the app started its brain with. Audio is **sent** only
  after the brain proved the owner token and reported that same company in
  `session.created` (or `voice_local` true when the consent says "this PC").
  If the brain reports another company, nothing is sent, the mic closes and
  the page is shown again.
- A `voice` block that appears in `settings.json` without the app having
  written it does not count: see the seal in 4.10.
- Hands-free has a second, separate yes on its own page, which explains the
  open microphone and the guard rules.

---

## 4. Design B: memory

### 4.1 Principles

1. **Memory is data, never authority.** It is sent inside the brain's
   existing "untrusted data" fence. It never changes a mode, a consent, a
   confirmation, a deny rule or a setting. No code path reads memory to
   decide whether to ask the user.
2. **Only two sources of text.** An entry's text is built only from (a) words
   the user typed or spoke as a request, or typed into the Memory page, and
   (b) fixed words the app itself produces (key names, error codes, counts,
   app program names). **Never** screen text, element labels, web page text,
   file content, clipboard, or text written by a model. This one rule is
   what stops a web page from planting an instruction.
3. **Memory flows one way.** Client to brain (`memory.set`). There is no
   message by which the brain or the model can write, read back, switch on
   or erase memory, and this plan adds none.
4. **The owner sees everything.** One readable file; a page that shows every
   entry and the exact text sent with the last request.
5. **Off until the owner turns it on.** Two switches: "Use memory" and
   "Learn new things". Both are false by default.

### 4.2 Where it lives

| What | Where | Notes |
|---|---|---|
| Memory | `%LOCALAPPDATA%\Parachute\memory\memory.json` | Local, not roaming: it does not follow the user to other PCs. Pretty-printed JSON, UTF-8, keys in a fixed order, so it reads well in Notepad |
| Saved routines | `%LOCALAPPDATA%\Parachute\memory\routines.json` | PR M5 |
| A file that could not be read | kept beside it as `memory.bad-<n>.json` | Never overwritten, never deleted by the app except by "Erase all" |
| Switches and memory consent | `%APPDATA%\Parachute\settings.json` (`memory: {use, learn, consent: {recipient, at}, excluded_apps}`) | With the other settings |

- **Versioning:** `"version": 1`. A higher version: memory is paused and the
  file is left alone (as `app_notes.py:138-140` does).
- **Writes:** temp file, flush, rename (`Store::save`,
  `clients/windows-app/src/settings.rs:232-247`). At most one write per task.
- **Hand edits:** the app reads the file again when its time stamp changed.
  Every entry is checked on load (class, lengths, the secret filter); an
  entry that fails is skipped and listed on the page as "not used", not
  deleted. **An entry that was added or changed outside the app is not used
  either, until the owner approves it on the Memory page** ("Changed outside
  Parachute: 2 entries. Review"). See the seal in 4.10. Deleting entries by
  hand needs no approval.
- **Permissions:** the folder is under the user's profile and inherits its
  access rules (the user, SYSTEM, Administrators). The app sets no ACL of
  its own in this plan. Any program running as the user can read the file,
  as it can read the settings. The file is not encrypted, because the owner
  must be able to read it (section 8, M-c).
- **Limits:** 300 entries, 200 characters per entry text, 256 KB for the
  file. Per class limits below.

### 4.3 Classes

| Class | What it holds | Written from | Limit | Ages out |
|---|---|---|---:|---|
| `about` | Facts about the user: "call me boss", "I work in accounts" | The user's sentence, when it starts with a known opener ("remember that", "call me", "my … is"), or typed in the page | 24 | Never by time |
| `preference` | "I prefer dark mode", "always use Edge" | The same, with "I prefer", "always", "never", "from now on" | 48 | Never by time |
| `app` | Facts about one app, in the user's words: "In Tally, F2 changes the date" | The user's sentence naming an app, or typed in the page with an app chosen | 60 | 180 days unused |
| `shortcut` | A key combination that worked in an app | Built by the app (4.4) | 80 | When it loses more than it wins, or 120 days unused |
| `task` | A request the user made, how it ended, how many steps, how long, how often | The user's request text plus the app's own counters | 60 | 90 days, oldest first |
| `lesson` | Something that failed, or a correction | Built by the app from its own error codes, or the user's correcting sentence (4.4) | 40 | 60 days without being seen again |

Per-app notes (`app-notes.json`) stay what they are: lines the user writes
and the model follows. They are a different thing with a different trust
level. The Memory page shows them in their own section and edits them
through the brain's `notes` command (as the Mac's `AppNotesModel` does), and
`session.create.app_notes` becomes a setting (PR M2). Memory never writes to
them.

### 4.4 How entries are written

All writing happens in the client, in `clients/core/src/memory/`, by rules.
No model call. Nothing is written while "Learn new things" is off.

**From the user's request** (typed or spoken; only tasks whose `origin` is
`user`; never a replay, a routine run, a Live-delegated or MCP task):

- When the task becomes active: a `task` entry with the request text, the
  app it was bound to (if any), the mode and the time.
- If the sentence starts with a known opener: an `about`, `preference` or
  `app` entry with the rest of the sentence. The openers are a fixed list
  (the Mac's list in `Memory.swift:105-116`, plus "from now on" and "never").
- If the request comes within 60 s after the user stopped a task, and starts
  with "no", "not", "don't", "instead", "wrong" or "I said": a `lesson`
  entry: `After "<the stopped request>" the user said: "<this request>"`.

**From what the app itself saw** (fixed words only):

- **Shortcuts.** When a user task ends `done` without a stop, the app looks
  at the command lines it executed in that task (it parses them itself with
  `clients/brain/lines`). For each **key** line that has a modifier or is a
  function or navigation key, it writes or strengthens
  `shortcut {app, keys, uses, wins}`. The text is a template:
  `In <app>: <keys> (worked <n> times, last for "<request>")`. `<keys>`
  comes from the closed key vocabulary; `<app>` is the program name of the
  bound app with only letters, digits, space, dot, dash and underscore
  kept; `<request>` is the user's own request. `type` lines and plain
  character keys are never recorded, so typed text cannot be rebuilt.
  Shortcuts are learned only in sessions bound to one app, because only
  there does the app know for sure where the keys went.
- **Lessons from failures.** When the same client error code
  (`background_focus`, `element_disabled`, `stale_target`,
  `off_target_window`, …: the closed list in the schema's `x-client-errors`)
  happens three or more times in one app across tasks, the app writes
  `In <app>: <kind of line> often fails with <code> in <mode> mode
  (<n> times)`. All words are fixed or counted.
- **Outcomes.** When a task ends, its `task` entry gets `result` (done,
  stopped, failed), `steps` and `seconds`, and a repeat counter if the same
  request (normalised) was made in the same app before.

**What is never written:**

- Anything while the bound app or the foreground window is a password
  manager (`is_password_manager`, `clients/core/src/privacy.rs:89-140`), or
  is in the user's "excluded apps" list (`memory.excluded_apps`, which
  starts with the private-app exclusions the owner already has).
- Anything that fails the **secret filter** (pure Rust, in core, no regex
  crate): the words password, passcode, PIN, secret, token, API key, OTP,
  CVV, passport, licence number and their common forms; key shapes (`sk-`,
  `xox`, `AIza`, `vck_`, `eyJ`); any run of 20 or more characters mixing
  letters and digits; any run of 13 to 19 digits that passes the Luhn check;
  any run of 9 or more digits; anything after "password is" and similar.
  The filter runs when an entry is written, when the file is loaded, and
  again on the final text before `memory.set`. A hit drops the whole entry.
- Text typed into fields, element labels, window titles, URLs, file names.

### 4.5 Scores, merging, ageing

Each entry holds `uses` (times it was sent with a request), `wins` (of those,
tasks that ended `done` with no stop) and `losses` (stopped or failed),
`created`, `last_used`, and `pinned`.

- **Score** = class weight + 2 if pinned + min(`wins`, 10) / 5 − `losses` / 2
  − (days since `last_used`) / 30. Class weights: `about` 3, `preference` 3,
  `lesson` 2.5, `shortcut` 2, `app` 2, `task` 1.
- **Demotion.** An entry with 3 or more losses and more losses than wins is
  set to `paused` and shown on the page with the reason. It is not deleted:
  the owner decides. Entries the user typed in the page are never paused by
  the app.
- **Merging.** The key is class + app + the text in lower case with spaces
  and punctuation folded. Same key: counters add up, the newest text and
  time win. Near-duplicates (same class and app, at least 80 % of the words
  shared) merge the same way. For `preference` and `about`, a new entry that
  contradicts an old one is not detected by the app; both show on the page,
  newest first, and the newer one gets the higher score.
- **Ageing.** As the table in 4.3. When a class is full, the lowest score
  goes first. Pinned entries are never aged out.

### 4.6 Choosing a small part for a request

Done in the client when the user sends a request, before `Command::Ask`. It
is a loop over at most 300 entries held in memory: no file read, no model,
no network. Target: under 1 ms; the test fails above 5 ms.

1. Skip paused entries.
2. Take the best `about` and `preference` entries (up to 500 characters).
3. Take entries whose `app` is the session's bound app. In a full-screen
   session the app name must appear in the request itself: another app's
   name never goes to the brain (existing rule).
4. Take entries that share words with the request (stop words removed),
   ranked by shared words × score.
5. Fill to **1,500 characters** (the wire allows 2,000), one line per entry,
   grouped under fixed headings: `About the user:`, `Stated preferences:`,
   `This app:`, `Shortcuts that worked:`, `Lessons:`, `Recent tasks (newest
   first):`. The two headings the Mac uses keep their exact words.
6. Run the secret filter on the result. Send `memory.set` only if the text
   differs from the last one sent in this session. Keep the text as "sent
   last time" for the page.

Because sessions close after 120 s idle, the worker holds the current text
and sends it again after every connect, the way `Msg::PauseDrawing` is
handled. "Use memory" off sends `""`, which also clears the brain's
follow-up history.

**No slowdown of the first step:** `memory.set` is one small text frame sent
just before the request on a socket that is already open. The brain adds it
to the user message, so the system prompt (and any provider cache of it) is
unchanged.

### 4.7 How it makes the agent better, and how that is measured

| Gain | How | Measure |
|---|---|---|
| Fewer steps | A `shortcut` entry tells the planner that, say, Ctrl+H opened Replace in this app three times. One key line replaces a menu click, a look and another click | Steps per task and seconds per task for repeated requests, memory on against memory off |
| Fewer wrong turns | A `lesson` says a kind of line keeps failing in this app in this mode, or the user corrected a reading of a request | Stops and failures per 10 tasks; repeats of the same error code |
| No model at all for a repeated task | The same request done 3 times in the same bound app: the page offers "Save as a routine" (the brain's own candidate). `run <name>` then runs resolved steps without the planner, still through the gate and confirmations | Model turns per run (0 for resolved steps); seconds per run |
| Less asking | `about` and `preference` entries ("always use Edge") | Tasks that end done without a follow-up request within 60 s |

Two ways to measure:

- **Bench (PR M6).** `clients/windows/scripts/dev.ps1 memory-bench`: a fixed
  list of ten tasks in Notepad and the test fixture app, each run three
  times with memory off and three times with memory on, in dry-run with the
  scripted model for the plumbing and, when keys exist, in Background with
  a real model. Output: a table of steps, seconds and outcome per task. The
  result goes into `docs/windows-progress.md`.
- **In the product.** The `task` entries already hold steps, seconds and
  outcome. The Memory page shows, for requests made more than once: first
  run against latest run. Numbers stay in the file; no telemetry.

Honest limit: the planner is told memory is untrusted context and "the
current task wins", so it may ignore a hint. The bench shows whether hints
are used. If they are not, the next step is a brain change to phrase
shortcut hints better, which needs its own plan.

### 4.8 Memory consent

- Turning "Use memory" on opens a page with the real company name: "With
  each request, Parachute will send up to 2,000 characters from your memory
  file to **Anthropic**, together with the request. You can see the exact
  text under 'Sent last time'." With a local model: "It stays on this PC."
- Only "Yes, use memory" on that page stores `memory.consent {recipient,
  at}`, not in the first 0.7 s. If the planner company changes, memory is
  paused until the page is accepted for the new one.
- "Learn new things" is a second switch with its own short page that lists
  what is learned and what is never learned.
- The first-run "What is shared, and with whom" text and the ask box
  disclosure gain one line when memory is on (`first_run.rs:179-215`,
  `ask_box.rs:38-60`).

### 4.9 What the Memory page needs (messages only)

The look is designed in `docs/windows-ui-design.md` by a colleague. This is
the data contract. Names follow `shell::Command`, `shell::Event`,
`session::Msg` and `Report` (`clients/windows-app/src/shell.rs:22-95`,
`session.rs:190-252`).

**The page reads** (from a `memory::View` built on the UI thread from the
store, no session needed):

- `switches {use, learn, consent_recipient, paused_reason}`
- `entries [{id, class, app, text, source (user | app), state (active |
  paused | not_used), pinned, uses, wins, losses, created, last_used}]`,
  with a filter by class, by app and by search text
- `sent_last {text, at, recipient, chars}`: the exact `memory.set` text
- `stats {repeated: [{request, app, first {steps, seconds}, latest {steps,
  seconds}, runs}]}`
- `proposals [{kind: routine, name, app, steps_text}]` (PR M5)
- `app_notes {app: [lines]}` and whether they are sent (PR M2)
- `file {path, bytes, version, bad_files}`

**The page does** (each a `Command`, each from real user input only):

| Command | Effect |
|---|---|
| `MemoryUse(bool)`, `MemoryLearn(bool)` | The switches; `true` goes through the consent page |
| `MemoryAdd {class, app, text}` | A user entry, through the secret filter; a refusal says why |
| `MemoryEdit {id, text}` | Becomes a user entry |
| `MemoryPin {id, bool}`, `MemoryPause {id, bool}` | |
| `MemoryDelete {id}` | Gone from the file at once |
| `MemoryEraseClass {class}`, `MemoryEraseAll` | After a second question that names what will go and that it cannot be undone. Erase all also removes the `.bad` files, clears "sent last time", and sends `memory.set ""` |
| `MemoryExcludeApp {app, bool}` | Also deletes that app's entries when set |
| `MemoryOpenFile`, `MemoryOpenFolder` | Opens Notepad or Explorer |
| `MemoryExport` | A copy to a place the user picks |
| `RoutineSave {proposal}`, `RoutineDelete {name}`, `RoutineRun {name}` | PR M5; Run uses `routine_only: true` |

**To the session thread:** one message, `Msg::Memory(String)`, with the
chosen text; the worker keeps it and sends `memory.set` after every
connect and before every request when it changed.

**From the session thread:** `Report::Task {id, state, title, origin,
steps, seconds, errors}` so the store can record outcomes.

### 4.10 The agent must not be able to change memory or its switches

An agent that can type can edit a file. In Drive it can type into Notepad or
a terminal; in Background it can set the text of a field in the bound app
through UI Automation, and a bound editor can save a file. So "only the
Memory page writes memory" needs more than a promise. Three layers:

1. **A seal.** When the app writes `memory.json`, and when a consent page
   stores a consent or a switch (`memory.use`, `memory.learn`,
   `memory.consent`, `voice.enabled`, `voice.consent`, `voice.hands_free`),
   it also stores a tag: HMAC-SHA256 over each entry (id and text) and over
   the switch values, with a random key the app keeps in Credential Manager
   (`ai.parachute.app/state-seal`, made on first use). On load, an entry
   whose tag does not match is "changed outside Parachute" and is **not
   used** until the owner approves it on the page. A switch or consent whose
   tag does not match counts as **off**, and the app says so, as a settings
   file that asks for Drive opens as Dry-run today. **Verify first** that
   core's owner-proof code (`clients/core/src/owner.rs`) gives an
   HMAC-SHA256 that can be reused; no new crate.
2. **A gate rule (PR G1).** The safety gate refuses lines that name or
   target Parachute's own state folders, in every acting mode. This is a
   safety-gate change in Python and Rust together, with its own review.
3. **What exists already.** Parachute never targets its own windows and
   drops tagged input, so the agent cannot click the switches or the page.

Honest limit: the seal stops an agent that types text into the files. A
program running as the user that reads Credential Manager can forge the
tag; such a program can already read the keys. `SECURITY.md` says so.

---

## 5. Protocol changes

All are additions. The Mac app needs no change to keep working: it never
sends the new capability, so it never gets the new behaviour. Schema first
(rule 7 of the Phase 1 plan), then brain, then `clients/protocol`, then the
protocol tests.

| # | Change | Why | Compatible because |
|---|---|---|---|
| P1 | `input.audio.end` gets its own payload `AudioEnd` with one optional field `pointer: {x: number, y: number}` ("global points", what `S:163-170` reads). The Rust brain type follows | The Mac app already sends it and the brain already reads it; the schema was wrong | A new optional field. An empty object stays valid |
| P2 | New capability string `voice.transcript` in `x-capabilities` | Lets a client ask for the heard text | Unknown capabilities are plain strings today |
| P3 | To a client with `voice.transcript`, and outside Live mode, the brain sends `live.transcript {role: "user", text, final}` with the heard text before the task starts (`final: true`), and early text as `final: false` | The user sees what was heard at once. No new event type, so the Swift decode tests are untouched | Sent only to clients that asked. The description of `LiveTranscript` gains one sentence |
| P4 | Wording only: `session.created.voice_local` "on this Mac" becomes "on this computer"; the brain's memory fence says "the user's computer" | True on Windows | Text. `tests/test_companion.py` may pin the old words: change the test with it |
| P5 | The Windows app starts to send what the schema already has: `audio_in` frames, `input.audio.end`, `memory.set`, `session.create.app_notes`, and later `routines` with `routines.set` | | Already in v1 |
| P6 | `clients/protocol/src/lib.rs`: `TaskUpdated` also reads `origin`, `notes`, `routine`; `SessionCreate` gains `app_notes`; `CAPABILITIES` is no longer one fixed list of three (the app adds `voice.transcript` and, in PR M5, `routines`) | Memory needs `origin`; routines need the candidate | Reading more of what the brain already sends. `clients/core/tests/session_fake.rs:1776` pins the capability list and must be updated on purpose |

Not added, on purpose: no brain-to-client memory event; no event by which
speech answers a confirmation; no way for the brain to open, close or ask
for the microphone.

**Checked for P1 to P3:** `tests/test_protocol_spec.py:170-173` compares
the set of events the brain emits, and their field names, with the schema;
`live.transcript` with `role`, `text`, `final` is already in both, so a
second place that emits it adds nothing new to that check.
`clients/core/tests/spec.rs:71-73` requires every client capability to be
in `x-capabilities`, which P2 provides. Nothing in the tests mentions the
pointer of `input.audio.end`. **Still verify by running** the four protocol
suites in PR V2; if one fails, stop and report; do not loosen it.

---

## 6. Threats, and the rule that answers each

Rules V-n and M-n are added to the checklist in section 3 of the Phase 1
plan for every pull request in this plan.

### Voice

| # | Threat | Rule |
|---|---|---|
| T1 | The microphone records when the user does not know | **V-1** Mic open if and only if the listening mark is on screen; mark first, mic second; no mark, no mic. Tested with a fake mic and a mark that refuses to show |
| T2 | Voice goes to a company the user never agreed to hear it | **V-2** The mic opens only with a stored, sealed voice consent. No audio leaves the app until the brain proved the owner token and reported the same speech company as the consent. A different report zeroes the waiting audio, closes the mic and asks again |
| T3 | Something other than the user starts listening | **V-3** Listening starts only from untagged user input on the shortcut or on Parachute's own button. Not from the brain, a setting at startup, speech, or tagged input (the app's message loop already drops tagged input). No protocol message can open the mic |
| T4 | A spoken "yes" approves a risky step | **V-4** No code path from audio or transcript text to `confirm.reply approved: true`. The voice module cannot reach the confirmation seam (checked by a test that greps the module's imports and by a session test). Pressing talk while a question waits answers **no**. Confirmations are forced on in hands-free |
| T5 | A video, a call or another person commands Parachute | **V-5** Push to talk is the default. **V-6** Hands-free: say-back and a 2 s hold with a sound before anything starts; a hand is needed while the speakers play; no hands-free in Drive; the window ends by itself |
| T6 | Somebody else says "stop" | Accepted: stopping is safe. Written in the README |
| T7 | The mic stays open after lock or sleep | **V-7** Lock, sleep, remote disconnect, logoff, Quit, session close and brain restart close the mic before anything else and drop the utterance |
| T8 | Audio is kept | **V-8** No audio in any file, log or crash note, on either side. Buffers are zeroed. The log holds times and sizes only, never transcript text. A test greps the release binary's log calls in `voice/` |
| T9 | The app quietly switches to another microphone (a headset somebody else wears) | **V-9** A device change while listening stops listening and names the new device |
| T10 | Sound that is not speech leaves the PC in hands-free | Only detected speech, with 400 ms before it, is sent. Tested with the silence and cough fixtures in `tests/fixtures/voice` |
| T11 | Parachute hears its own spoken reply and obeys it (Live) | Echo canceller where Windows has one, otherwise headphones only; `interrupted` drops playback. PR V7 does not ship without the probe |
| T12 | A long hold floods the brain, or the app's memory | The recording ends at 110 s (about 5.3 MB) and is sent once; the brain drops at 120 s |
| T13 | The agent, in Drive, types the talk shortcut or clicks the mic button | Agent input carries `EVENT_TAG`; the hotkey path checks the hook's "last key was tagged" flag and ignores a tagged press. The own-windows rule already blocks the button. **Verify first** that `RegisterHotKey` fires for `SendInput` keys, then test that the tagged press opens nothing |

### Memory

| # | Threat | Rule |
|---|---|---|
| T20 | A web page or a document plants an instruction in memory | **M-1** Entry text comes only from the user's own request words, the Memory page, or fixed words the app produces. Never screen, label, title, URL, clipboard, file or model text. Tests feed hostile labels and model notes and assert the file is unchanged |
| T21 | A planted or mistaken entry is obeyed | **M-2** Memory is sent only inside the brain's untrusted-data fence, never as per-app notes or system text. The fence markers are stripped (Ran). The safety-check model never sees memory |
| T22 | Memory loosens a confirmation or a mode | **M-3** No code outside `memory/` and the page reads memory. A test asserts that `confirm`, `safety`, `consent` and `plan` modules do not import it. Routines learned from memory still pass the gate and every confirmation |
| T23 | A password, key, card or ID number is remembered | **M-4** The secret filter at write, at load and before send; nothing learned in password managers or excluded apps; `type` lines never recorded; digits runs refused. Negative tests with keys built at run time from pieces (rule 2 of the Phase 1 plan) |
| T24 | The user does not know what is sent | **M-5** The consent page names the company and the size; "Sent last time" shows the exact text; a new company pauses memory until accepted |
| T25 | The agent turns learning on, or edits memory | **M-6** The switches change only from the consent pages, on untagged input, after 0.7 s. No protocol message writes memory. Files edited from outside do not count: unsealed entries are not used until the owner approves them, unsealed switches and consents are off (4.10). The gate refuses lines aimed at Parachute's own folders (PR G1, before any learning ships) |
| T26 | The user cannot get rid of it | **M-7** Delete one, erase a class, erase all (with the `.bad` files), pause, exclude an app. Erase all is checked by reading the folder afterwards |
| T27 | A hand-edited file breaks the app or smuggles text in | Every entry is validated on load; bad entries are "not used"; an unreadable file is kept as `.bad` and memory pauses |
| T28 | Another app's name leaks in a full-screen session | App entries are chosen only for the bound app, or when the user named the app in the request |
| T29 | A spoken sentence from a video becomes a "preference" | In hands-free, requests heard while sound was playing are never learned from, and no hands-free request writes `about` or `preference` entries; only push to talk and typed requests do |
| T30 | Memory grows without end, or old wrong entries stay | Limits per class, ageing, demotion after losses, all shown on the page |

---

## 7. Pull requests

Branches: `windows/p2-NN-slug`, one stack, cut from the tip of the Phase 1
stack. Each brief is to be executed as written; if it is wrong, stop and
say so. "The gate" means the commands in rule 4 of the Phase 1 plan, with
the Linux lint for every PR that touches `clients/core` or
`clients/protocol`, and the full Python suite for every PR that touches the
schema or a `.py` file. Real-desktop steps are announced to the owner first.
**Every real-desktop voice step opens the owner's microphone: ask each time.**

### Order

| Order | PR | Title | Needs | Size |
|---:|---|---|---|:---:|
| 1 | V1 | Push to talk, end to end | Phase 1 PR 15 | L |
| 2 | M1 | Memory store (pure), with the seal | - | M |
| 2a | G1 | The gate refuses lines aimed at Parachute's own folders | decision M-e | M |
| 3 | M2 | Memory used: consent, sending, tasks and stated preferences | M1, G1 | M |
| 4 | V2 | Heard text, pointer, "Parachute, stop" (schema, brain, client) | V1 | M |
| 5 | V3 | Microphone care: devices, privacy block, mute, meter, timings | V1 | M |
| 6 | M3 | Memory page: the messages | M2, the UI design | M |
| 7 | M4 | Learned shortcuts, lessons, scores | M2 | M |
| 8 | V4 | Hands-free listening with the guard | V2, V3, decision V-b | L |
| 9 | M5 | Routines on Windows | M3, M4 | L |
| 10 | M6 | Memory bench | M4 | S |
| 11 | V6 | Speech on this PC | decision V-c | M |
| 12 | V7 | Live mode | decision V-e | L |

V1, M1 and G1 are independent and may be done in any order. If the owner
says no to G1, M2 may still ship with "Learn new things" limited to typed
requests in Dry-run and Guide sessions; stop and ask before going further.
V5 is not used as a number (talk-over is part of V2 and V7).

---

### PR V1: push to talk, end to end

**What the owner gets:** turn voice on in Settings, accept the page, hold
the talk shortcut, speak, let go: the task starts.

**Files**

- `clients/core/src/voice/mod.rs` (new): `State`, the state machine
  (`Event::{Press, Release, Opened, Failed, Chunk, Away, …}` to
  `Effect::{ShowMark, OpenMic, CloseMic, Send, End, Tell}`), rule V-1, V-2,
  V-3, V-7 as pure decisions.
- `clients/core/src/voice/pcm.rs` (new): the 40 ms chunker, the linear
  resampler with low-pass, `level_dbfs`, zeroing.
- `clients/core/src/backend.rs`, `fakes.rs`: trait `Mic { open(device) ->
  Result; read() -> chunks; close() }` and `FakeMic` (plays a byte vector,
  can fail to open, can go silent, can vanish).
- `clients/core/src/voice/`: `Recording` (PCM bytes, zeroed on drop, no
  `Debug` of the bytes, at most 110 s).
- `clients/core/src/driver.rs`: one command, `Command::Speech(Recording)`,
  refused when stopped, closed or before the owner proof. It does what `ask`
  does (`driver.rs:270-293`): poll the user's stop first (a stop means
  nothing goes out), read what already waits on the socket, capture one
  fresh frame, then send every `audio_in` frame with `media::encode` and
  `input.audio.end`. In the idle state it goes to `Pending {task: false,
  resting: true}`, marked as a speech request, so frames go out every second
  while the spoken task runs. In the pending state it sends and leaves the
  state alone. A speech request ends as in 3.4 ("When a speech request is
  over"): the error codes, the `Paused` label, the 90 s limit that closes
  the session; otherwise as a typed request does (`observe`,
  `driver.rs:331-380`).
- `clients/windows/src/win/mic.rs` (new) and `clients/windows/Cargo.toml`:
  features `Win32_Media_Audio`, `Win32_Media_Audio_Endpoints`,
  `Win32_Devices_FunctionDiscovery`, `Win32_UI_Shell_PropertiesSystem` (for
  the device name) with a `Checked:` comment. WASAPI as in 3.3.
- `clients/windows-app/src/settings.rs`: the `voice` block (3.10), with
  `Default`, `from_json`, `to_json`, and the test value.
- `clients/windows-app/src/supervisor.rs`: `voice.stt` replaces the old
  `stt` field as the source of `--stt` (old files: `stt` is read once and
  moved). Voice disabled means "off" whatever `stt` says.
- `clients/windows-app/src/shell.rs`, `session.rs`: `Command::TalkDown`,
  `TalkUp`, `Job.what = Text(String) | Speech(Recording)`,
  `Report::Voice(State)`. The worker compares `session.created` with the
  voice consent before `Command::Speech`. `TalkDown` asks the supervisor for
  its normal start when the recipient consent is stored.
- `clients/windows-app/src/win/app.rs`: a third hotkey id for talk; the
  30 ms release timer; `Away` and `Leaving` close the mic first.
- `clients/windows-app/src/win/`: the voice consent page, the listening
  mark window (through the one window helper, so it is excluded from
  capture), the mic button in the ask box, the Voice part of Settings.
  Plain look now; the UI design restyles later.
- `clients/windows-app/src/first_run.rs`, `ask_box.rs`: the disclosure
  names the speech company when voice is on.
- `SECURITY.md`, `clients/windows-app/README.md`, `clients/MONOREPO.md`.

**Behaviour:** sections 3.2, 3.3, 3.4, 3.9 (first four rows may be simple:
one message "Microphone unavailable: <Windows' error>"), 3.10. Speech
engine choices offered: the companies whose key is saved, and "off". No
pointer is sent yet. The heard text shows as the task title, as today.

**Tests (all OS, with fakes)**

- The state machine: press, sound, release gives `ShowMark, OpenMic,
  CloseMic, Hand over` in that order.
- Negative: no voice consent, no mic. No recipient consent, no mic and no
  session. Consent for company A and the brain reports B: the mic closes,
  zero audio frames reached the brain, the page is asked for. Brain without
  owner proof: zero audio frames. A `voice` block typed into the settings
  file without the seal: voice is off.
- Nothing early: while the keys are held the fake brain receives no byte of
  audio; `TalkDown` starts the brain but opens no session. A press shorter
  than 300 ms, a lock or a vanished mic during the hold: zero audio frames
  ever, and the recording's bytes are zero after the drop.
- `Command::Speech` when idle sends one screen frame, then all audio frames
  in order (110 s: 2,750 frames, complete), then `input.audio.end`, then a
  frame a second. A stop seen by `poll_user` first: nothing goes out.
- Endings: each of `audio`, `audio_empty`, `audio_busy`, `missing_key`
  brings a speech request with no task back to idle; so does `Paused`. A
  `Paused` that was already waiting on the socket before the send does not.
  No answer for 90 s: the message, and the session is closed. Negative: the
  same errors during a typed pending request do not end it; a speech error
  while a task runs does not end that task's request.
- `Recording` has no `Debug` that prints bytes (a test formats it).
  The mark refuses to show, no mic. A tagged press, nothing. Press shorter
  than 300 ms, no `input.audio.end`. `Away` in the middle: mic closed, no
  `input.audio.end`, buffer zeroed. Mic vanishes: same.
- A pending confirmation plus `TalkDown` sends `approved: false`.
- Driver: audio frames have kind 2, rising `seq`, even length; refused when
  stopped.
- With `clients/scripts/fake_brain.py` (its speech is `fake:search`): two
  seconds of a tone from `FakeMic` produce a task titled from the fake text.
- Chunker and resampler: 48 kHz stereo float to 24 kHz mono PCM16, sizes
  and a known sine's level.
- Settings: an old file with `stt: "openai:…"` and no `voice` block loads
  with voice **disabled**.

**On the real desktop (ask first; opens the microphone)**

1. Probe, in a gated test `clients/windows/tests/mic.rs`
   (`FREEFALL_WINDOWS_E2E=1`): open the default device with the two
   conversion flags, read one second, print format, chunk count and level.
   Nothing is sent or saved. Write the result in the progress log.
2. With the owner's key: say "open notepad" in dry-run. Note the times from
   key up to the task title. Lock the PC while holding the keys: the mark
   goes and nothing is sent.
3. Windows' own microphone indicator: note whether it shows.
4. Hold the talk keys for five seconds with Notepad in front: no space and
   no other character may arrive in Notepad.

**Must not change:** every rule in section 3 of the Phase 1 plan; the
headless clients (they get no voice); `--only-named-hosted`; the
confirmation pill; default settings other than the new block. No new crate.

---

### PR M1: memory store (pure)

**Files:** `clients/core/src/memory/{mod.rs, entry.rs, filter.rs, score.rs,
select.rs, file.rs}` (new). No UI, no sending, nothing calls it yet.

**Behaviour:** sections 4.2 (format, version, validation on load), 4.3,
4.5, 4.6 (`select(request, bound_app, now) -> String`), the secret filter
of 4.4, and the seal of 4.10 as pure functions that take the key as an
argument (the app fetches the key in M2). `file.rs` gives `to_json` and `from_json` only; the app does
the disk write with its own `Store` pattern in M2.

**Tests**

- Round trip; fixed key order; version 2 gives "paused, file untouched".
- Filter, negative: each key shape (built from pieces), a card number that
  passes Luhn, a 10-digit number, "my password is hunter", a 24-character
  mixed token. Positive: "call me boss", "I prefer dark mode", "always use
  Edge", a request with a 4-digit year.
- Merge: same text in different case is one entry; counters add.
- Seal, negative: an entry whose text was changed, an entry added with no
  tag, and a tag copied from another entry are all "changed outside" and are
  never selected; approving re-seals; a deleted entry needs nothing.
- Ageing and class limits; pinned entries stay.
- Select: at most 1,500 characters; bound-app entries first; in a
  full-screen session an app entry is chosen only when the request names
  the app; paused entries never; the filter runs on the output; 300 entries
  in under 5 ms.
- Hostile input: an entry text with `<<<END USER MEMORY>>>` or new lines is
  flattened to one line and the markers removed before it is stored.

**Must not change:** anything outside the new folder and `lib.rs`'s module
list. Core gets no regex crate.

**As built**, where it differs from the text above:

- A number, a single letter or a key that differs makes another entry, also
  when 80 % of the words are the same: "F2 changes the date" is not "F3
  changes the date". Shortcuts merge only when they are the same.
- Any 9 digits are refused, also in groups ("98765 43210"). That includes
  every card number, so there is no Luhn check.
- The file may be 1 MB. 300 entries in a script that takes three or four
  bytes a letter do not fit in 256 KB.
- The seal covers the whole entry, its counters too, not only id and text.

---

### PR G1: the gate refuses lines aimed at Parachute's own folders

Needs decision M-e. A safety-gate change: Fable plans the exact rule after
reading `src/freefall/safety/gate.py` and `clients/brain/gate`; this brief
fixes the goal and the tests only.

**Goal:** in every acting mode, a line is refused when its typed text, its
target element's name or value, or the bound app's window title names
`\Parachute\memory`, `\Parachute\settings.json`, `\Parachute\consent.json`
or `.freefall\app-notes.json` (in any case, with `/` or `\`, with
`%APPDATA%` or `%LOCALAPPDATA%` spelled out or not). Python and Rust gates
change together with both parity fixtures. **Verify first** what the gate
can see of a path (typed text and titles are known; a file picked by clicks
may not be visible). Write down what it cannot see.

**Tests:** typed `notepad %LOCALAPPDATA%\Parachute\memory\memory.json` is
refused in Drive and Background; a title "memory.json - Notepad" with that
folder is refused; an unrelated `memory.json` in another folder is allowed
(negative); the release backtracking test passes.

**Must not change:** any existing deny rule or its reason text.

**As built, and where this brief was wrong:**

- The gate is never given a window title, so there is no title test. That
  needs a protocol field first, and would be a pull request of its own.
- Only one fixture holds gate verdicts, `gate_cases.json`. The generator is
  not in this repository; the new cases were appended with Python's own
  answers. If the fixture is ever generated anew they must be added again.
- The Rust gate has no elements and no typed line, so those two checks are in
  Python only. Everything else is compared case by case.
- Also protected: the terminal client's `client-consent.json`, the names of
  the saved keys, and the whole Parachute folder under AppData.
- A refusal ends the task, as every deny does.
- What it cannot see: files picked by clicks, `cd` one folder at a time,
  wildcards, paths a script puts together, `..`, links, keys pressed one by
  one, and a file that is already open. The seal of 4.10 answers those.

---

### PR M2: memory used

**Files**

- `clients/protocol/src/lib.rs`: P6 (`TaskUpdated.origin`, `notes`,
  `routine` as optional; `SessionCreate.app_notes`). `clients/core`:
  `Event::Task` carries `origin`; `Command::Memory(String)` sends
  `memory.set`; `app_notes` set from the client config.
- `src/freefall/server/session.py:79`: "the user's Mac" becomes "the user's
  computer" (P4), with its test.
- `clients/windows-app/src/settings.rs`: the `memory` block and
  `app_notes: bool` (default true, as today's behaviour).
- `clients/windows-app/src/memory.rs` (new): owns the store, loads and
  saves the file, records user tasks and stated preferences (4.4, first
  list, without the correction lesson), builds the text for each request.
- `clients/windows-app/src/session.rs`: `Msg::Memory`, re-sent after every
  connect and before `Command::Ask` when changed; `Report::Task` with
  origin.
- The two consent pages (4.8) and the two switches in Settings, plain look.
  "Open file" and "Erase all" buttons (the full page is M3).
- Disclosure lines; `SECURITY.md`; README.

**Tests**

- With the fake brain: memory off sends no `memory.set` at all; on sends it
  before the request; unchanged text is not sent twice in one session; a
  new session sends it again; "Use memory" off sends `""`.
- Only `origin: user` tasks are recorded: a replay, a model-origin task and
  a routine run leave the file unchanged.
- Negative: consent for company A, planner now B: nothing is sent and the
  page is asked for. "Learn" off: the file's time stamp does not change. A
  request "remember that my password is …" writes nothing. A task while a
  password manager is the bound app writes nothing.
- Erase all: the folder holds no `memory*.json` afterwards.
- A settings file edited by hand to `memory.use: true` with no seal: memory
  is off and nothing is sent. A hand-added entry is not sent.
- Python: the fence wording test.

**On the real desktop:** turn memory on, make three requests, open the
file, read it, erase it.

**Must not change:** `MAX_MEMORY_CHARS`; the fence; per-app notes' own file
and rules; run logs stay free of memory.

**As built, second half (`windows/memory-3-switch`).** Three differences from
the brief. The question names 1,500 characters, the most that is ever chosen,
not 2,000, the most the brain takes. `app_notes` moves to PR M3, where the
notes are shown. The first-run pages say nothing about memory, because it
cannot be on then; the Memory page, the Model page and the ask box do.

**As built, first half** (everything but the pages, the disclosure and
`app_notes`, which come with the switches):

- The text goes with the request it was chosen for, not as a message of its
  own. A session that already has it does not get it again.
- It goes only to a brain that proved its owner token, as the voice does. A
  brain the user starts themself gets none.
- The app records its own requests, so it needs no task reports. A spoken
  request counts only when the brain marks the words as the user's.
- An entry is written once, when the request ends. `Failed` means that a
  request never got going, so it counts neither for nor against the entries
  that went with it.
- `about` and `preference` entries are never paused by the app.
- A password manager or an app the user left out gets nothing from the
  memory either.
- Only the shared app is looked at, not the window in front when a whole
  screen is shared.

---

### PR V2: heard text, pointer, "Parachute, stop"

**Files**

- `protocol/freefall-protocol.v1.json`: P1, P2, P3, P4, each with an example.
- `src/freefall/server/session.py`: after `heard()` cleans the transcript
  and before the task starts, if the client has `voice.transcript` and Live
  is off, emit `live.transcript role=user final=true`. The early pass emits
  `final=false` only when `voice_local` is true.
- `src/freefall/audio/utterance.py:130`: add "parachute" to the polite words.
- `clients/protocol/src/brain.rs`: `InputAudioEnd` reads the optional
  pointer. `lib.rs`: the app adds `voice.transcript` to its capabilities
  when voice is on.
- `clients/core`, the app: show "Heard: …"; send the pointer (**verify
  first** which coordinates the brain expects in `_point` and
  `instant.py:406-411`: frame pixels or screen points; if unclear, stop and
  ask); show "Still working on: … Say stop to stop it." for the busy error.

**Tests:** protocol suites on all four sides; a Mac-like client without the
capability receives no `live.transcript` outside Live (negative); stop
words: "parachute stop", "hey parachute, stop please" stop, "stop the
music" does not; the pointer is kept for a spoken "click here"; a spoken
"yes" while a confirmation waits approves nothing and the confirmation
ends as **no**.

**On the real desktop:** say a request, see the heard text; start a
Background task and say "Parachute, stop".

**Must not change:** what clients without the capability receive; the stop
word must still be the whole utterance.

---

### PR V3: microphone care

**Files:** `clients/windows/src/win/mic.rs` (device list, endpoint mute
through `IAudioEndpointVolume`, `IMMNotificationClient` for device changes,
the privacy check), `clients/core/src/voice/` (watchdog: 2 s of exact
silence, 12 s limit; timings), the app (mic picker, level meter data at 20
values a second, the messages of 3.9, the settings link).

**Tests (fakes):** each row of 3.9 as a state-machine test; a device change
while listening sends no `input.audio.end`; silence fixture gives "muted"
and nothing is sent.

**On the real desktop (ask first):** switch the Windows microphone privacy
setting off and note the exact error; mute the mic; unplug a headset while
holding the keys; ten utterances with the times of 3.8 written to the
progress log.

**Must not change:** the app never changes a Windows privacy setting; it
only opens the Settings page.

---

### PR M3: Memory page, the messages

**Files:** `clients/windows-app/src/memory.rs` (`View`, every command of
4.9 except routines), `shell.rs` (`Command::Memory*`), the page under
`src/win/` following `docs/windows-ui-design.md`, and the per-app notes
section (through the brain's `notes --json` command; **verify first** how
the app can run it against its own brain's data folder).

**Tests:** each command changes the file as stated; add and edit pass the
filter and report a refusal; erase class and erase all ask first; "sent
last time" equals the last `memory.set` byte for byte; a tagged click on
any button does nothing; exclude app removes that app's entries.

**Must not change:** the file format of M1 (a format change needs version 2).

**As built, first half (`windows/memory-4-entries`).** The list is a page of its
own, not below the switches: the window shows parts instead of scrolling, and
the list would have begun on the second part. The commands go straight from the
window to the store, because both are on the UI thread; there is no
`Command::Memory*`. Each carries the text that the user saw. A new entry gets
its class from its words, so there is one "Add something". Excluding an app
came with `windows/memory-6-left-out`; pausing by hand and erasing one group
of the page (shortcuts and lessons are one) with `windows/memory-7-pause`.
Still left: export, `stats`, `app_notes`.

---

### PR M4: learned shortcuts, lessons, scores

**Files:** `clients/core/src/memory/learn.rs` (new), the app's
`memory.rs`, `session.rs` (`Report::Task` gains the executed lines' kinds,
key combinations and client error codes: **verify first** what
`driver::Event` exposes; if the lines are not available to the worker, add
a small `Event::Ran {kind, keys, error}` in core).

**Behaviour:** 4.4 second list and the correction lesson; 4.5 wins, losses
and demotion.

**Tests:** a done task with `key ctrl+h` in a bound app writes one shortcut
entry; a second strengthens it; `type` lines, single characters and
full-screen sessions write nothing; a stopped task writes no shortcut and
adds a loss to the entries that were sent with it; three `background_focus`
errors write one lesson with only fixed words; a hostile element label or a
model note in the same task changes nothing in the file (negative, M-1);
hands-free requests heard during playback write nothing (T29, once V4
exists: the flag is plumbed now, always false).

**Must not change:** rule M-1. If a brief step seems to need screen or
model text, stop and ask.

**As built (`windows/memory-5-learned`).** `driver::Event` had only results, so
core has `Event::Did(Step)`: the kind, the mode, and the keys or one of five
codes. Narrower than 4.4: Enter, Tab, arrows and the like count only with a
key held; Shift, Ctrl+Alt and the right Alt with a character do not count,
because they type; codes of safety rules are no lessons. A correction is kept
in place of a `task` entry. `hands_free` is not plumbed: V4 adds it with its
own test (T29). Wins, losses and demotion came with M2.

---

### PR V4: hands-free listening with the guard

Needs decision V-b.

**Files:** `clients/core/src/voice/vad.rs` (port of `audio/vad.py`, same
defaults, tested against the same fixtures in `tests/fixtures/voice`),
`voice/mod.rs` (the listening window, say-back hold, playback rule),
`clients/windows/src/win/mic.rs` (output peak through
`IAudioMeterInformation`: **probe first**), the hands-free consent page,
the app.

**Tests:** the Python VAD and the Rust port give the same start and end
chunks on every fixture; silence and cough send nothing; a request heard
with the output peak above the line waits for a hand; the 2 s hold can be
cancelled by Esc, Stop and a stop word; hands-free refuses in Drive; the
window ends after its time; `confirmations: true` is sent whatever the
setting; hands-free cannot start from settings at startup (negative).

**On the real desktop (ask first):** play a video that says "open
notepad" with hands-free on: nothing may start without a hand. Speak from
across the room. Note false starts in ten minutes of quiet work.

**Must not change:** push to talk stays the default; rules V-1 to V-9.

---

### PR M5: routines on Windows

**Verify first, and stop if it is not so:** run `tests/test_routines.py`
style input with Windows role names against `tasks/routines.py`; confirm
that presses become `plan` steps (2.6).

**Files:** `src/freefall/elements.py` and `tasks/routines.py` (accept the
Windows roles through one mapping table, with tests; the gate's
`fast_field` rule is **not** loosened without a separate review),
`clients/protocol` and core (`routines` capability, `routines.set`, the
candidate from `task.updated`), the app (`routines.json`, proposals after
3 repeats in the same bound app, `RoutineSave`, `RoutineRun` with
`routine_only: true`).

**Tests:** a candidate is offered, never saved by itself; a saved routine
is registered after `session.created.routines == true` only; a missing
name with `routine_only` is refused; a routine step that needs a
confirmation still asks; a routine never runs in Guide; labels in a
routine never enter `memory.set` (negative).

**Must not change:** routines hold no typed text and no coordinates; every
step passes the gate.

---

### PR M6: memory bench

`dev.ps1 memory-bench` as in 4.7, a results table in the progress log. No
product code. Real-model runs need the owner's key and go.

### PR V6: speech on this PC

Needs decision V-c. Adds the `local-stt` packages to the Windows lock and
the MSI (with hashes), a "Download a speech model" step in Settings using
the brain's `speech-model install` command (SHA-256 checked), and partial
text. **Verify first:** Windows wheels exist for the exact pins on Python
3.13; the wheels' DLLs pass the MSI's signature rules (finding 1 in the
progress log applies). If either fails, stop.

### PR V7: Live mode

Needs decision V-e. `live` and `voice.out` capabilities, `live.start` and
`live.stop`, playback of `voice_out` through WASAPI render, the echo probe
of 3.7, `live.activity interrupted` dropping playback. Its own brief is
written after V4, with what V3 and V4 measured.

---

## 8. Decisions for the owner

| # | Decision | Recommended | Why, and what the other answer costs |
|---|---|---|---|
| V-a | The talk shortcut | **Hold `Ctrl+Shift+Space`** | `Ctrl+Alt+Space` opens the ask box. `Win+H` is Windows' own dictation. Changeable in Settings |
| V-b | Hands-free listening | **Yes, later (PR V4), off by default, with the guard of 3.5** | Without the guard a video could start a task. With it, hands-free is about 2 s slower than push to talk. "No" keeps push to talk only |
| V-c | Speech on this PC | **Not now. Start with the cloud engine of a key you already saved. Decide after V3's numbers** | It needs new Python packages in the installer: `onnx-asr 0.13.0`, `onnxruntime 1.23.2`, `numpy 2.5.5`, `flatbuffers 26.12.11`, `protobuf 7.37.0`, `sympy 1.14.0`, `mpmath 1.3.0`, `coloredlogs 15.0.1`, `humanfriendly 10.1`, `packaging 26.4` (the pins of `pyproject.toml:86-97`), plus one model download of 250 MB to 1.1 GB. Licences and Windows wheel sizes were **not checked** here; the brief checks them first. Gain: voice never leaves the PC, and partial text |
| V-d | Windows' built-in speech as a fallback when no engine is set | **No for now** | It records by itself, and free dictation may send audio to Microsoft, a company no consent page names. Needs a probe before it can even be offered |
| V-e | Live mode (a talking model with word-by-word text) | **After V4** | It streams the screen and the open microphone to Google or OpenAI for the whole time it is on. It needs sound output and echo handling |
| V-f | Which cloud speech company first | **The one whose key is already saved; OpenAI if both** | It is the brain's default (`openai:gpt-4o-mini-transcribe`). Claude has no speech service |
| V-g | Remember the heard text in logs | **No** | Easier debugging against "nothing of what you say is kept" |
| M-a | Where memory lives | **`%LOCALAPPDATA%\Parachute\memory\`** | `%APPDATA%` roams to other PCs in some set-ups |
| M-b | Memory on by default | **No: off until you turn each switch on** | The Mac app has it on by default. Off costs one click |
| M-c | Encrypt the file | **No** | You asked to read it. Encrypted (DPAPI) it could only be read in the app; other programs running as you could still ask Windows to decrypt it |
| M-d | Let the model suggest notes ("tricks") that you approve by hand | **No for now** | It would make memory richer, but it puts model text, which a web page can steer, one click away from memory. If yes later: proposals only, shown in full, never active without your click, never as per-app notes |
| M-e | Stop the agent from opening or editing Parachute's own files (PR G1) | **Yes, before memory learns anything** | Today nothing stops a Drive or Background task from typing into `settings.json` through another app. The seal (4.10) already makes such edits count for nothing; the gate rule stops them earlier and also protects the Drive consent. It is a safety-gate change, so it gets its own review |
| M-f | Send per-app notes on Windows | **Keep on, and show them on the Memory page** | They are on today without any screen. Off loses a feature the brain already has |
| M-g | Phone and ID numbers | **Refuse every run of 9 or more digits** | "Call me on …" cannot be remembered. Looser rules risk keeping an ID number |

Smaller yes or no:

- **A.** May the app play a short sound when a hands-free request is heard?
  (Recommended yes; it is part of "not unnoticed".)
- **B.** May the first real-desktop step of V1 open your microphone for one
  second to read its format? Nothing is sent or saved. (Recommended yes.)

Things only the owner can do: accept each consent page; run the real-desktop
steps that need a voice; switch Windows' microphone privacy setting for the
V3 check; give a speech key (in the app, never with `setx`).

---

## 9. What was not verified

- No speech engine was run: not a cloud one (no key was used), not a local
  one (packages absent). All latency numbers in 3.8 are targets.
- The microphone was never opened. Every WASAPI statement is from
  Microsoft's documented behaviour and the pinned crate's feature list, and
  is marked "probe first": the format conversion flags, the privacy-block
  error, endpoint mute, device-change notices, the output peak meter, the
  echo canceller, the multimedia thread class, Windows' own mic indicator.
- Whether `RegisterHotKey` fires for keys the agent posts (T13).
- That the four protocol suites pass with P1 to P3: the tests were read,
  not run with the change.
- How the brain's "global points" for the pointer map to Windows screen
  pixels on two monitors (V2).
- That the brain's speech timeouts stay under the 90 s limit for every
  engine (cloud 30 s and local 60 s were read, not run).
- What the safety gate can see of a file path (G1), and that core's
  HMAC-SHA256 can be reused for the seal.
- That routines turn into `plan` steps on Windows: read in the code, not run.
- Windows wheels, licences and sizes for the local speech packages (V-c).
- `Windows.Media.SpeechRecognition` behaviour (V-d).
- Lines marked "checked by a reader" were read by a helper session and not
  read again line by line; the ones the design rests on were re-read or run
  (`S:71-82`, `S:529-553`, `S:772-797`, `S:858-864`, the stop words, the
  VAD values, `pyproject.toml:84-97`, the Windows lock, the crate features,
  the settings and supervisor lines, `app.rs:713-720`).
- No test, lint or build was run for this plan: it changes no code.
