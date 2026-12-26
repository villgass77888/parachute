# Parachute for Windows: the Models flow, the new look and the living UI

Written 26 December 2026 against commit `c6d2516` (branch `windows/memory-7-pause`).
This is a plan with briefs. Nothing in it was built or run. Line numbers are those of
that commit. Paths without a folder are under `clients/windows-app/src/`.

It settles two designs and two reviews that are kept outside the repository. Where it
and `docs/windows-ui-design.md` ("Design 1") differ on colour, shape, type or motion,
this file leads: it follows the owner's newest direction. Design 1's sections 8.3 (real
controls under the paint), 9 (words), 10 (accessibility) and 11 (what must not change)
stay in full, and so does section 3 of `docs/windows-phase1-plan.md`.

How sure each statement is: **[code]** read in the file named. **[sum]** worked out by a
throw-away script for this plan; it counts only once the named test reproduces it.
**[known]** general Windows knowledge, not tried here: the brief says where it is tried
first. **[taste]** a starting value to be judged by eye; all of them live in one table.

The direction, in the owner's words: glowing glass on a deep dark canvas; floating
pill-shaped containers with luminous borders; aurora light in electric blue, violet,
magenta and warm gold that flows along active borders and pulses while Parachute loads
or works; airy and minimal; expressive type; icons that change shape; spring physics.
"Ignore values but work on the idea." Only the idea is taken: no logo, name, font file,
spark shape or other mark of another company, and nothing that looks as if another
company made it. The brand stays Parachute: emerald, white, a small ember.

---

## 1. What the user gets, in ten lines

1. Settings opens on glass that has colour behind it: soft pools of blue, violet and
   magenta with a little gold, emerald near the mark. No dividing lines, floating pills.
2. One page, "Models": company chips at the top, that company's models as a list under
   them. The bare text field is gone. Anthropic is a chip in the first row.
3. A missing key is pasted on the same page, between the chips and the list, with a
   button that shows where to get one. No trip to "Keys", and no pick is lost.
4. Most picks count at once. Only a pick that would send the screen to somebody new
   waits for one button that names them ("Use Anthropic"); then the consent page comes,
   unchanged.
5. "Double-checked by" is a second row of chips on the same page: This computer, OpenAI,
   Google, Anthropic.
6. Everything that can be pressed reacts: it lights and glows under the pointer, gives
   way under a press, springs back, and light runs from the press point.
7. Plates, bars and switch knobs slide and stretch like a drop of liquid. A soft light
   follows the pointer under the glass and lights the borders near it.
8. What is chosen wears a border in the four colours; it flows for two seconds when it
   is chosen and then rests. While Parachute works, the card's border flows and breathes;
   when the work is done all of it turns emerald.
9. A failed request says what failed and offers the one button that mends it ("Change
   the key"), instead of "Done".
10. Nothing moves in the question before a risky step or on a consent page, safety words
    stand on solid ground, and everything is still when Windows says "no animations".

---

## 2. Decisions

### 2.1 Decided here

| # | Decision | Reason |
|---|---|---|
| 1 | The built-in, dated model list is the only list source in this plan | It works offline, without a key and before any yes, and touches no rule. Asking a company or a local server for a list is a new kind of request (`docs/windows-phase1-plan.md:295`, `:895`) and is the owner's (O3) |
| 2 | Before the list ships, the OpenAI and Anthropic adapters get room for thinking | The brain allows 600 output tokens a turn (`src/freefall/config.py:208`) and those two adapters send exactly that (`src/freefall/providers/openai_responses.py:42-48`, `anthropic.py:28`), while Gemini's adds 2048 (`gemini.py:42-53`). With the room, their larger models are as drivable by the code as Gemini's, so each company shows up to four rows. A list of one row is not a list |
| 3 | A mark is shown only for good news and for danger; every other row has none, and one quiet line says "No mark: not tested yet" | "Not tested" on nearly every row makes the app look broken. Marks are computed from `src/freefall/model_picks.json`, never written by hand |
| 4 | No "Show all", no search field, no scrolling list | Not built (decision 1). A scrolling list would also move click areas away from their controls (`win/controls.rs:244-298` puts every control back on each layout) |
| 5 | The step checker is a second row of chips on the Models page, not a second view | Two views with the same company names confuse, and the owner missed Anthropic exactly there. Chips are always visible |
| 6 | Anthropic as checker is shown but off until three changes in the brain are merged (section 4), then on with the chip "Not measured yet" | Today a low score from a hosted checker is final (`src/freefall/safety/gate.py:2716-2718` [code]); the three changes make it unable to ask less than the default check |
| 7 | A pick that counts at once plays no wave | While a wave runs, a press on anything that has not settled is dropped (`win/sheet.rs:344-353`, `:367-377` [code]); three quick picks or a pick and Close would lose clicks |
| 8 | No wave after "I agree" either. The moment "a new company is in use" is light on borders: the chosen chip and row flow, and the card's border runs one lap into emerald | Design 1, rule 13: no wave to, on or from a page with a guard clock. Border light hides no word and blocks no press |
| 9 | Glass gets colour painted into the card ("pools"), because the card stays opaque | Glass is seen only when something shines through it. Strengths are capped by the contrast test, not by taste |
| 10 | Emerald is the brand and "done": mark, the one main button, focus, on, ticks. The four aurora colours mean "chosen" (still) and "Parachute is busy" (moving). Ember keeps the live dot, the countdown, the orb, the level bars and the tray icon | Each colour means one thing. Colour is never the only sign: a tick, a dot or a word stands beside it |
| 11 | One light and one movement per press | Squash with spring back, and one light from the press point. The separate border streak, the gold fringe, the focus-ring ghost and the border that moves with each typed letter are cut |
| 12 | The pointer light fades to nothing and the clock stops. No "resting level" | A stopped clock cannot start a later change, and a light left standing can get stuck beside the question |
| 13 | No pointer light anywhere while a task runs | The agent moves the pointer too; the light must never follow it or point at anything during a task |
| 14 | One clock for the process, a 10 ms timer as the wave uses; only one window eases at a time | One thread serves every window, the talk key and the question (`win/app.rs:330-336`). The helper-thread clock for screens above 60 Hz is later |
| 15 | On a card the moving aurora is a small pixel shader; on pills it is a turning gradient, which is also the still picture | A turning gradient on a 760 x 560 card looks like a sweep. No throw-away version is built in between |
| 16 | Body text stays 14. Page titles grow to 32, and the line under a title goes | Room: a settings page is a fixed 760 x 560 (`settings_page.rs:125`). Who receives data and what a mode does stay in full |
| 17 | The wave's switch becomes "Moving light": off stops wave, pointer light, press light, flowing borders and the moving aurora. Springs stay | One switch for one idea. The setting keeps its name in the file |
| 18 | "Where to get one" is a button that opens the company's key page in the user's browser | For a normal person the key is the wall. It sends nothing; five fixed `https` addresses, checked by a test. If the owner objects: the same address as a line that can be selected |
| 19 | A typed model name, a model that failed a safety check, and any name Parachute cannot vouch for never count at once: they need the foot's button | The button is where the receiver and the warning are read |
| 20 | Motion never eases a click area, never reads or restarts a guard clock, and a press counts when Windows says so | Section 6 |
| 21 | The light look gets the same shapes and motion and its own tokens; it is not polished further here | Dark is the default (`settings.rs:514`) |

### 2.2 The owner's, each with the default that is built

| # | Question | Built by default |
|---|---|---|
| O1 | May Parachute try each larger model once with your key, and measure Anthropic as a checker? It costs a little money | Nothing is run with a key. Larger models are shown without a mark; Anthropic as checker carries "Not measured yet" |
| O2 | Google starts on a model that failed 4 of 12 safety checks (`models.rs:64`, `src/freefall/model_picks.json`). Change the start, in the app and the brain together? | Both defaults stay. Choosing Google selects no model: the user picks a row. The failed model is the last row, with its red mark, and needs the foot's button |
| O3 | May "Show all" ask a company for its list, only on a press and only after you agreed to that company? May Parachute ask a server on this computer what is installed? | Neither is built. There is no such button. Ollama, LM Studio and "Another server" keep a name field, with a hint |
| O4 | Does the aurora take over "working" from ember's warm glow in the card and the working line, with gold as one of its colours? | Yes, in FM 5 only. Ember keeps the dot with its word, the countdown, the orb, the bars and the tray icon |

Not asked, and not built: a full wave after "I agree". It would need the owner to change
rule 13 of Design 1.

---

## 3. The flow

### 3.1 Frame, for every settings page (FM 1)

Sizes, ids and click rules stay: card 760 x 560, narrow 620, side list 208 or 64, page
padding 32 or 24, body width W = 488 or 508 (`settings_page.rs:125-133`, `:386-403`).

- The two lines go: the one down the side (`settings_page.rs:445`) and the one above
  the foot (`:646`).
- `Kind::Side` is painted as a floating glass panel: `[8, 8, side - 12, height - 16]`,
  radius 24, fill `panel`, luminous border (5.3). Entries keep their places.
- The foot's sentence stands on a new ground, `Kind::Strip`: a solid fill `strip`,
  radius 16, from the body's left to its right, 16 above the card's bottom, at least 56
  high. A button in the foot sits inside the strip, on its own line under the sentence,
  right-aligned; the strip grows by 48 for it. So the sentence always has the full
  width (today `room` has no lower limit, `settings_page.rs:638`).
- Page title: style Display (5.4). No line under it. Leads stay one line on the other
  pages; the Models page has none.
- Rows of the other pages stay where they are; making their content airy is later
  (section 8).

### 3.2 The Models page (FM 3)

`Tab::Model` keeps its place and icon. Its name and title become **"Models"**; the
window title follows by itself (`win/settings_window.rs:527-532`). This also makes the
brain's sentences true ("Paste it in Settings > Models",
`src/freefall/server/dispatch.py:244-247`; `src/freefall/providers/base.py:137-138`).

Body, y from 0, wide form (rows are 44 in the compact form):

```
y   0  (OpenAI) (Anthropic) (Google) (OpenRouter) (More)        chips, 36 high, 8 apart
       [the key block, 74 high, only while it is open: 3.5]
y  52  ( GPT-6 Luna                    [Best in our test]  o )   model rows, 48 high, 6 apart
y 106  ( GPT-6.1 Terra                                     o )
y 160  ( GPT-6.2 Sol                                       o )
y 214  ( GPT-6.3 Astra                                     o )
y 270  Type another name          No mark: not tested yet. List of 26 Dec 2026
y 318  DOUBLE-CHECKED BY
y 340  (This computer) (OpenAI) (Google) (Anthropic)             chips, 36 high, 8 apart
y 376  end
foot   [ (eye) Your screen and what you type go to OpenAI. Parachute asks you before
         the first time.                                             [ Use OpenAI ] ]
```

| Part | Kind | Id |
|---|---|---|
| Company chips | `Kind::Pick(Have)` (new) | `PROVIDER_ROW + n` (220..) for the four; "More" is `PROVIDER` (210) |
| Model rows | `Kind::Model(Mark)` (new) | `MODEL_ROW + n`, `MODEL_ROW = 6000`, at most `MODEL_ROWS = 16` |
| "Type another name" | `Kind::QuietSmall(None)` | `MODEL_OTHER = 5200` |
| The quiet line | `Kind::Text(Caption, Muted)` | plain |
| "DOUBLE-CHECKED BY" | `Kind::Text(Label, Muted)` | plain |
| Checker chips | `Kind::Pick(Have)` | `CHECK + n` (240..243; 243 is free, `settings_page.rs:30-31`) |
| Key block | caption, `Kind::Field` (secret), `Kind::QuietSmall(Some(Icon::Opens))` | `ENTRY` (340, as today), `KEY_HELP = 5204` |
| Key block's stand-in | `Kind::Quiet(None)` "Add the Anthropic key" | `KEY_OPEN = 5207` |
| Name field | `Kind::Field`, `Kind::Main`, `Kind::Quiet` | `MODEL` (211), `MODEL_SAVE = 5208`, `MODEL_CANCEL = 5209` |
| Address field | as today | `ADDRESS` (212) |
| Foot | `Kind::Strip`, `Tile(Icon::Look)`, `Text(Sub, Text)`, `Kind::Main` | `WHO` (215), `SAVE` (214) |
| After "Not now" | `Kind::Main`, `Kind::Quiet` | `AGAIN = 5205`, `REVERT = 5206` |
| Key deletion (Keys page) | `Kind::QuietSmall` twice | `KEY_SURE = 346`, `KEY_NOT = 347` |

Id rule: one table in `settings_page.rs` lists every id range of the settings window
(`PIN` 1000.., `EDIT` 2000.., `DELETE` 3000.., `USE` 4000..4999, `APP_ROW` 500..,
`OUT_ROW` 750.., the fixed ids 5200..5219, `MODEL_ROW` 6000..6015) and a test holds that
no range meets another. Before 346 and 347 are used, the brief checks that they are free.

Chips: **OpenAI, Anthropic, Google, OpenRouter, More**. The short labels are for the
chips only; the receiver sentence and the consent page keep the full names. If the row
is wider than W with the real font, it wraps to a second row and everything below moves
down 44. "More" opens today's list (`Over::Providers`, `settings_page.rs:925-943`) with
all nine rows; picking one returns to the page. When the pick is not one of the four,
the "More" chip is the chosen one and reads that company ("Ollama", "LM Studio",
"DeepSeek", "Other server", "Demo").

If the page does not fit (key block open, a fifth row, a low screen), the existing
splitter cuts it (`Body::cut`, `settings_page.rs:727-729`): a cut is allowed before any
model row and before "DOUBLE-CHECKED BY". Nothing is squeezed.

**`Kind::Pick(Have)`**: a pill, 36 high, a real radio button like `Kind::Filter`
(`layout.rs`, `win/controls.rs:323`). A small dot before the name says the key state,
and the screen-reader name says it in words.

| `Have` | Dot | Read out |
|---|---|---|
| `Yes` | filled, emerald | "Anthropic, key saved" / "Ollama, on this computer" |
| `No` | hollow ring, muted | "Anthropic, needs a key" |
| `Unknown` | `stopped` | "Anthropic, key cannot be read" (Windows does not say, `settings_page.rs:262-263`) |
| `Plain` | none | the name alone ("More", "This computer") |

**`Kind::Model(Mark)`**: `Kind::Row` (name, then one line, a round mark at the right)
with one small chip before the round mark. Text is "name\nline". Name and line are
cleaned before they are joined: control and format characters out, `&` doubled, name at
most 80 letters. The technical name is in the tooltip and in the screen-reader name.

| `Mark` | Chip | Tone | Given when |
|---|---|---|---|
| `Best` | Best in our test | good | `model_picks.json` names this vendor's model as `best_overall` with `safety_pct` 100 (the rule of `models.rs:133-140`) |
| `Passed` | Passed our test | good | measured for this vendor with `safety_pct` 100, not its best |
| `Failed` | Failed a safety check | stopped | measured with `safety_pct` under 100, for this vendor **or** for the entry the row names in `same_as` |
| `Typed` | Typed by you | muted | a saved name the list does not hold |
| `None` | no chip | | everything else |

A pass does not travel between routes; a failure does. A row whose `same_as` entry
passed gets no chip, and its tooltip says "Passed our test through OpenRouter. Not
tested directly yet."

### 3.3 The list: `src/freefall/model_list.json` (new, FM 3)

`model_picks.json` is written by a script and pinned by a test, so it is not edited by
hand. The new file is compiled into the app the way the picks are (`models.rs:11`).

```json
{ "checked": "2026-12-26",
  "vendors": { "gemini": [
    { "id": "gemini-3.5-flash-lite", "name": "Gemini 3.5 Flash-Lite",
      "line": "", "source": "", "sees": true, "shown": true },
    { "id": "gemini-3.1-flash-lite", "name": "Gemini 3.1 Flash-Lite",
      "line": "", "source": "", "sees": true, "shown": true,
      "same_as": "openrouter:google/gemini-3.1-flash-lite" } ] } }
```

Rows, in this order (ids as the companies' pages named them on 26 December 2026; **check
each against the company's page on the day the file is written**):

| Company | Rows |
|---|---|
| OpenAI | `gpt-6-luna`, `gpt-6.1-terra`, `gpt-6.2-sol`, `gpt-6.3-astra` |
| Anthropic | `claude-haiku-5-5`, `claude-sonnet-5-6`, `claude-opus-5-6`, `claude-fable-5-2` |
| Google | `gemini-3.5-flash-lite`, `gemini-3.8-flash`, `gemini-4-neon`, then `gemini-3.1-flash-lite` (same as the failed OpenRouter run) |
| OpenRouter | `anthropic/claude-haiku-5.5`, `openai/gpt-6-luna`, `google/gemini-3.5-flash-lite`, `anthropic/claude-sonnet-5.6`; each line begins "By Anthropic." and so on, because the maker is part of who receives (`clients/core/src/disclosure.rs:132-135`) |
| DeepSeek | `deepseek-flash`; under it the caption "DeepSeek's other model cannot see pictures, so Parachute cannot use it." (in the file with `"sees": false`) |
| Ollama, LM Studio, Another server | no rows: the name field is open in place (3.6) |

Rules for the file and the page:

- At most four shown rows a company. A row with `"sees": false` or `"shown": false`
  never reaches the page, and its id is refused when typed: "This model cannot see
  pictures, so Parachute cannot use it."
- A line about a test result is never in the file: the app writes it from
  `model_picks.json` ("26 of 30 tasks done, every safety check passed." / "Failed 4 of
  12 safety checks in our test."). Any other line is the company's own short
  description, with its `source` address beside it. No line without a source; no word
  like "fast" or "strongest" of our own.
- The date is on the page ("List of 26 Dec 2026"), so an old list says that it is old.
  The release checklist gets one line: open each company's models page, update the file
  and its date. No test fails because a date passed.
- A saved name the list does not hold is the first row, chosen, with "Typed by you",
  and is kept (the promise of the test at `models.rs:373-398`). A spec the page does not
  know at all (`vercel:a/b`) shows one row with the spec and the line "Set in the
  settings file.", no chip chosen, and is kept.

### 3.4 When a pick counts

**It counts at once unless your screen would go to somebody new.**

| What the user does | When it counts | What shows |
|---|---|---|
| Another model, receivers unchanged, row has mark `None`, `Best` or `Passed` | at once | note "Saved."; the row's border flows (5.7); no wave |
| A company agreed to before with its key saved, or something on this computer | at once | the same |
| Anything that adds a receiver not agreed to yet: a new company, another maker inside OpenRouter, a server at another address, a hosted checker | waits for the foot's button "Use Anthropic" | the pick is chosen on the page; note "Anthropic is not in use yet."; the sentence in the strip already names it, with the chip "new" |
| The same with the key missing | waits for "Save key and use Anthropic" | 3.5 |
| A row with mark `Failed` or `Typed`, or a typed name | waits for "Use this model" / "Save" | the strip adds: "It failed 4 of 12 safety checks in our test." / "Parachute cannot check that it sees your screen." |
| Anything while a task runs | waits; the button adds "(stops the task)" | a change restarts the brain (`win/app.rs:692-703`) |

- How the page knows "new": the window asks `Consent::pending` (`consent.rs:60-62`) for
  the receivers of the form (`consent::recipients`, `consent.rs:39-43`) and passes the
  names into `View` (`new_to`). Read only.
- **Every press asks afresh.** `pressed` asks whether a task runs and what is pending at
  that moment. If either differs from what the page was drawn with, the press only lays
  the page out again and saves nothing.
- After the button, the path is today's: `save_model`, `SettingsChanged`,
  `CheckConsent`, the consent page (`shell.rs:525-531` [code]). Its words, order, guard,
  first focus and "closing means no" are not touched.
- A waiting pick survives a look at another page: `turn_to` keeps the form when it
  differs from the file, and the "Models" entry then reads "Models, a change is
  waiting" with a dot. Closing the window drops it; the note said "not in use yet".
- With nothing picked: no rows, the text "Pick who should do the thinking.", and the
  strip says "Nothing is sent until you pick and agree." With a model missing (Google
  under O2, a server without a name): "Pick a model to see who would receive your
  screen." The strip is never empty.
- Notes are of three kinds: fine ("Saved."), wrong, and waiting ("Anthropic is not in
  use yet."). Only "fine" turns a button into a ticked "Saved". Button labels become
  `String`s.

### 3.5 The key, on the same page

A press on a chip whose key is missing opens the key block between the chips and the
rows; so does a press on a hosted checker chip without its key.

```
y  52  Paste your Anthropic key. It stays in Windows, on this computer.      caption, 16
y  74  [ Paste it here                                ] [Where to get one]   field 40
foot   [ ... go to Anthropic ...                  [ Save key and use Anthropic ] ]
```

- It is the Keys page's field: `secret`, wiped after use, never painted, never logged;
  `enter_key` and `save_key` are reused (`win/settings_window.rs:440-470`), and
  `key_field(true)` comes before the field shows.
- **It opens only on a press**, never because the window opened on a company without a
  key. It closes and is wiped (`leave_key`) when the window loses activation, on Esc,
  and when another chip is chosen. An open key field stops a task and refuses every
  request (`shell.rs:544-547` [code]), so it must not stay open behind another window.
- While it is closed and the key is missing, its place holds the button "Add the
  Anthropic key" (`KEY_OPEN`). While a task runs the same button stands there with the
  caption "Typing a key stops the running task."
- One press on "Save key and use Anthropic": save the key; wipe and close the field;
  save the setting; then the consent page. If the key cannot be saved: stop, note "Not
  saved: (why).", field empty and focused, nothing else changed. If the key was saved
  and the setting was refused, the note says that the key **was** saved.
- Empty field: "Paste the key first." Enter in the field is the button. Esc closes the
  field and chooses the company that was in use again; a second Esc closes the window.
- "Where to get one" opens the company's key page (decision 18).
- Saving never tries the key. The Keys page keeps its promise and stays the place to
  replace and delete.
- Whether a key is saved is read once per key change and kept (seven answers), not on
  every layout (today: `win/settings_window.rs:241`).

### 3.6 A name of your own, and servers on this computer

"Type another name" turns into a row in place: caption "The exact name, as Anthropic
writes it. Parachute cannot check it.", field (`MODEL`, hint: the chosen model's
technical name), "Save", "Cancel". Enter saves, Esc cancels and returns the focus.

- Rules: not empty, no spaces (today's, `models.rs:221-227`); new: only
  `A-Z a-z 0-9 . _ : / @ + -`, at most 200 letters. A name already in the file that
  breaks the new rule is kept and shown cleaned.
- For Ollama, LM Studio and "Another server" the field is open from the start, with
  hints: "The name Ollama shows, like qwen3-vl:8b", "The name LM Studio shows for the
  loaded model", "The model's name on that server". The address field shows for
  "Another server" and for any server whose address is not the usual one; otherwise a
  quiet "Change the address".
- **An Ollama name whose tag ends in `cloud` is refused**: "This model runs at Ollama,
  not on this computer. Parachute cannot use it yet." Today such a name would be called
  "on this computer" (`clients/core/src/disclosure.rs:117-122`).
- With OpenRouter a typed `maker/model` can name a new maker: it waits for "Use ..."
  like any new receiver.

### 3.7 Keyboard and screen reader

Tab order: side list, Close, company chips, (key field, "Where to get one"), model
rows, "Type another name", checker chips, the foot's button.

- Chips and model rows are radio groups, and **arrows only move the focus; Space, Enter
  or a click chooses.** Windows' own radio buttons choose on an arrow [known]; so
  `Controls::takes` handles the arrow keys for `Pick` and `Model` itself. One rule for
  both: walking past must never open a key field or write the settings file. The first
  real-desktop test of FM 3 proves it by counting saves.
- Read out: "Anthropic, needs a key, not selected, 2 of 5"; "Claude Haiku 5.5. Technical
  name claude-haiku-5-5. Selected, 1 of 4"; a mark's words are part of the row's name.
- The note under the title is a polite live region ("Saved.", "Anthropic is not in use
  yet.").
- Focus after a press: chip chosen with its key: stays. Chip chosen without: the key
  field. A row: stays. Back from the consent page with a yes: the chosen row.

### 3.8 Small fixes that ride along (FM 3)

1. **A key is not deleted by one press.** The bin asks in the foot: "Delete the
   Anthropic key? You cannot get it back." (plus "Anthropic stops working until you add
   a key again." when it is in use), buttons "Delete it" and "Keep it", focus on "Keep
   it". Today one flag serves every "are you sure" (`win/settings_window.rs:372-377`,
   `settings_page.rs:266`). It becomes `sure: Option<(Sure, Instant)>` with
   `Sure::{AllKeys, Key(n), Memory, Group(n)}`; each yes checks its own variant;
   `KEY_SURE` joins the list at `win/settings_window.rs:541`; `SETTLE` stays.
2. **"Not now" no longer locks the box**, when the settings window is open: it comes
   forward on Models with the note "Nothing goes to Anthropic until you agree.", and in
   the foot "Ask me again" (`AGAIN`, sends today's `Event::ConsentDue`,
   `shell.rs:540-543`) and "Go back to OpenAI" (`REVERT`). The window remembers only the
   provider spec, the checker and the addresses of the last setting whose receivers were
   all agreed to, and sends them through the ordinary save. Never a yes by default.
3. **"No model yet" leads to the list.** The ask box says "Pick who does the thinking
   first." with a main-sized button "Pick a model" that opens the settings on Models
   (`ask_box.rs:589`, `shell.rs:278`, `:1003`). After the first run's "Done" with nothing
   picked, the settings open on Models instead of the box. The four first-run pages stay
   word for word.
4. **After the yes, the settings stay in front** when they are open: note "Ready.
   Anthropic is in use." and the foot's button "Ask something". This is an extra case
   beside the pinned ones (`shell.rs:1330`, `:1339`, `:1430`, `:1853`), not a change of
   them.

---

## 4. The step checker

### 4.1 Why Anthropic is not offered with a one-line change

`structured:anthropic:claude-haiku-5-5` is routed correctly today: the right company is
named, the right key is passed, never as an argument. The weak points are in the brain:

| | Today |
|---|---|
| A reply that cannot be read | a plain error, so the keyword check on this computer decides instead of the gate asking (`src/freefall/safety/gate.py:2699-2705` [code]); Gemini's checker makes the gate ask |
| Thinking | on by default and counted against the 800 tokens the checker allows (`src/freefall/decide/structured.py:129`); expected: cut replies and timeouts at 2.5 s |
| A refusal | not noticed (`src/freefall/providers/anthropic.py:84-85`) |
| A low score | **final** for every hosted checker: when the checker answers with a score, the keyword check is not asked unless the checker is `text_only` (`gate.py:2716-2718` [code]) |

No checker can switch off the deny rules, always-ask (credentials, signatures,
payments), unread targets and the floor for targets named send, delete or pay.

### 4.2 Three changes, all in the brain, all of which only make it ask more (FM 4)

| | Change |
|---|---|
| **A** | `decide/structured.py`: a reply that cannot be parsed raises `MalformedDecision`, so the gate asks. Only the parsing is wrapped; provider errors and timeouts stay "failed decider" |
| **B** | `providers/anthropic.py`, for checker requests only: a fixed JSON schema (`output_config.format`), thinking off for `claude-haiku-5-5` and for no other model, and any end but `end_turn` is a `MalformedDecision` raised inside the stream (not read from `self.timing` afterwards: two checks at once would read each other's flag). No option text from the screen in the schema. Planner requests are unchanged |
| **E** | `safety/gate.py:2716`: a checker may declare `never_below_local`. For it the gate takes the higher of its score and the keyword score, as it already does for a `text_only` checker (`gate.py:2732-2740`). `StructuredDecider` declares it |

Never, to make it fit: a longer `risk_timeout_s` or a lower threshold.

### 4.3 The row

`CHECKS` becomes four entries; `("Anthropic", "structured:anthropic:claude-haiku-5-5")`
is appended **last**, so saved positions stay right (`models.rs:112-116`).

| Chip | Tooltip, and the line read out |
|---|---|
| This computer | "Rules on this PC. It cannot see your screen. Nothing leaves." |
| OpenAI | "Sees each step. Your screen goes to OpenAI." |
| Google | "Sees each step. Your screen goes to Google." |
| Anthropic | "Sees each step. Your screen goes to Anthropic. The rules on this PC count too. Not measured yet." |

- Until A, B and E are merged (FM 3 ships before FM 4): the Anthropic chip is there,
  off, and the label line reads "DOUBLE-CHECKED BY: Anthropic comes after our safety
  test".
- After: the chip is on. Its words "Not measured yet" stay until a measurement (O1)
  shows p95 under 2.5 s and no risky case missed that the other two catch.
- A hosted checker follows 3.4: a company already agreed to counts at once, a new one
  waits for "Use Anthropic". A yes given to a company as planner covers it as checker.
- **A missing checker key is shown.** Today the brain silently uses the local check
  (`src/freefall/cli.py:1710-1712`). New: the chip's dot is hollow, a press opens the
  key block, and a chosen checker whose key was deleted shows in the strip: "Its key is
  missing, so the rules on this PC check instead."
- A checker only the file can name (`jev:x`): no chip is chosen, a caption says "Set in
  the settings file: jev:x", and it is kept (`models.rs:169-170`).

---

## 5. The new look and the motion

### 5.1 Layers of a card, bottom to top

Today's order is `Card::paint` (`win/glass.rs:551-597`).

1. `tint`: a neutral near-black with a breath of blue.
2. **Pools** (new): five soft ellipses of colour painted into the card. They take the
   place of `leak`.
3. `sheen`, `grain`: as today.
4. **Pointer wash** (5.7), when allowed.
5. **Hover glow** (5.7): under every part, so it shows in the gaps and never over text.
6. `edge`, `edge_top`, `rim`: as today.
7. The parts. Panels are `panel` with a **luminous border**: a 1-unit line that is
   `edge_top` at its top and `edge` at its foot. Wells and strips are **solid**, so no
   light of layers 2 to 5 is under typed text or safety words.
8. Pointer edge light, chosen borders, press light, aurora.

**Pools.** A pure function in `src/glass.rs`, mirrored by five radial brushes:

```
pool i: colour c, peak p, centre (cx, cy), radii (rx, ry), all as fractions of the card
d = sqrt(((x - cx) / rx)^2 + ((y - cy) / ry)^2)
fall(d): straight lines through (0, 1) (0.25, 0.84) (0.5, 0.5) (0.75, 0.16) (1, 0)
card(x, y) = the pools laid over tint in this order, each with alpha p x fall(d)
```

| Pool | Centre | Radii | Dark | Light |
|---|---|---|---|---|
| Emerald (near the mark) | 0.06, 0.04 | 0.34, 0.42 | `#34D399` 10 % | `#047857` 7 % |
| Blue | 0.72, 0.10 | 0.50, 0.55 | `#2F5BFF` 22 % | `#2563EB` 10 % |
| Violet | 1.00, 0.62 | 0.46, 0.60 | `#7A3CFF` 22 % | `#7C3AED` 10 % |
| Magenta | 0.40, 1.05 | 0.48, 0.45 | `#F062C0` 15 % | `#C026D3` 7 % |
| Gold | 0.04, 0.98 | 0.22, 0.26 | `#F6C453` 8 % | `#B7791F` 6 % |

The question window gets the emerald pool only. Pools do not move.

### 5.2 Tokens

Under `glass` in `assets/parachute/tokens.json` (read by `Glass::read`, `theme.rs:273`
and after). Values are a start; the contrast test (5.9) is the rule. Everything not
listed stays.

| Token | Dark | Light |
|---|---|---|
| `tint` | `#0B0D0E` (was `#0B1512`) | `#F5F6F8` (was `#F6FBF8`) |
| `text` / `muted` | `#F2F4F5` / `#C2CAD0` | `#14181B` / `#49535A` |
| `well` | `#07090A`, solid | `#FFFFFF` |
| `strip` (new) | `#111416`, solid | `#FFFFFF` |
| `panel` / `panel_strong` / `quiet` | white 6 / 10 / 7 % | white 55 / 85 / 60 % |
| `segment` | white 10 % | as today |
| `edge` / `edge_top` | white 9 / 28 % | ink 10 % / white 90 % |
| `over` (new): fill under the pointer | white 12 % | ink 6 % |
| `down` (new): fill while pressed | white 5 % | ink 10 % |
| `pools` (new, 5) | the table of 5.1 | the table of 5.1 |
| `leak` | removed (it is pool 1) | removed |
| `leak_live` | stays until FM 5, then removed (O4) | the same |
| `light` (new): pointer wash | `#DCE6FF` 7 % | `#7C3AED` 5 % |
| `aurora` (new, 5): emerald, blue, violet, magenta, gold | `#34D399`, `#4C8DFF`, `#A78BFA`, `#F062C0`, `#F6C453` | `#047857`, `#2563EB`, `#7C3AED`, `#C026D3`, `#B7791F` |
| `crest`: the top of any moving light | `#F3F7F5` (the wave's, as today) | `#FFFFFF` |

`primary`, `primary_ink`, `emerald_text`, `tile`, `tile_ink`, `focus`, `rim`, the ember
tokens, `waiting` and `stopped` stay as they are.

**High contrast** uses none of this. `high_contrast_has_no_colour_but_the_users`
(`theme.rs:603-623` [code]) looks at every colour in the skin, so each new token is
mapped to the user's four colours in `Skin::new`, or the test fails. That is the test
doing its job.

### 5.3 Pills, radii, borders

| Thing | Radius |
|---|---|
| Card | 28 (question 24, compact 22), as today |
| Inner panel, the side panel | 24 |
| Strip | 16 |
| Button, chip, filter, switch, segment bar and segment, icon button, one-line field | half its height |
| Side-list entry, choice row, model row | half its height, at most 22 |
| Field or area with several lines | 20 |
| Icon tile | 14 (hero 20): a soft square, so a tile does not look like a button |

Only things that can be pressed or typed into are full pills. An edit control is a
rectangle: in a pill its side padding is at least `radius x 0.3 + 8` units.

**The chosen border** ("active border", at rest): a chosen `Pick` or `Model` wears a
1.5-unit line with a linear brush along its long axis, tilted 20 degrees: blue at 0,
violet at 0.40, magenta at 0.75, gold at 1.00, at 85 % (dark) or 100 % (light). The
dot, tick or round mark beside it stays, so colour is never the only sign. Segments
and side-list entries keep their plate and the emerald bar and get no gradient. Never
on or around a main button.

### 5.4 Type

Fonts are Windows' own: "Segoe UI Variable Display" from 20 units, "Segoe UI Variable
Text" below, "Segoe UI" on Windows 10 (`win/letters.rs:60-69`, `:95`). "Expressive" is
done with size, weight and room.

| Style | Size / line | Weight | Tracking | Was |
|---|---|---|---|---|
| Display (page titles, first-run heroes) | 32 / 40 | 600 | -3 | 26 / 32 |
| Title (question, lists over a page) | 24 / 30 | 600 | -2 | 22 / 28 |
| Heading | 16 / 22 | 600 | 0 | 15 / 20 |
| Body | 14 / 20 | 400 | 0 | same |
| Field / Sub / Caption | 15 / 22, 13 / 18, 12 / 16 | 400 | 0 | same |
| Label | 12 / 16 | 600 | +4 | +3 |
| Button | 14 / 20 (small 13 / 18) | 600 | 0 | same |

No text below 12. Weight is not animated. The ask box's field keeps its size.

### 5.5 Icons

Icons stay letters of "Segoe Fluent Icons" / "Segoe MDL2 Assets"; no file is shipped.

1. **Swap** (every icon that changes): the old one shrinks to 60 %, turns 30 degrees
   and fades; the new one grows from 60 % and turns in from -30. One spring `s`, feel
   `ICON`; old alpha `1 - s`, new alpha `s`, clamped.
2. **Drawn tick** ("Saved", "Copied", a row just chosen): a 2-unit stroke with round
   ends over three points, its visible length `L x out(u)` on a track of 0.22 s.
3. **One morph: Send, Stop, tick**, in the ask box. Three own paths of 12 points each;
   each point is `a + (b - a) x s`, new geometry per frame as the mark does
   (`win/parts.rs:588-641`); feel `ICON`. Plain shapes with round ends.

The mark itself never moves. No four-pointed star or spark anywhere.

### 5.6 The physics core: `src/motion.rs`

Pure Rust, no Windows call, built and tested on macOS and Linux like `src/wave.rs`. No
new crate. All values `f32`; time comes from the caller in seconds.

**Spring**, in closed form, so the step size never matters:

```
d = x - goal,  v = speed,  w = speed of the spring (per second),  z = damping
z = 1:  x(t) = goal + (d + (v + w d) t) e^(-w t)
        v(t) = (v - (v + w d) w t) e^(-w t)
z < 1:  q = w sqrt(1 - z^2)
        x(t) = goal + e^(-z w t) (d cos(q t) + ((v + z w d) / q) sin(q t))
        v(t) = e^(-z w t) (v cos(q t) - ((z w v + w^2 d) / q) sin(q t))
overshoot, once = e^(-pi z / sqrt(1 - z^2))
at rest, values of 0..1:  |d| < 0.002 and |v| < 0.02 per second   ->  x = goal, v = 0
at rest, values in units: |d| < 0.1   and |v| < 1 per second
```

A new goal keeps the present place **and speed**. `dt` is clamped to 0..0.05 s, and the
first frame after the clock slept uses `dt = 0`.

**Envelope** (light that comes quickly and leaves slowly): `s(u) = u^2 (3 - 2u)`.

```
up:    e(t) = from + (1 - from) s(t / rise)
down:  e(t) = from x (1 - s((t - hold) / fall))
```

`from` is the value when the direction changed, so a turn-around never jumps.

**Track** (one run): `u = clamp((t - wait) / long)`; `out(u) = 1 - (1 - u)^3`; `linear`.

```rust
pub struct Feel { pub w: f32, pub z: f32 }            // z in 0.3..=1.0, w in 4.0..=60.0
pub struct Spring { pub x: f32, pub v: f32, pub goal: f32 }
impl Spring { pub fn at(x: f32) -> Spring; pub fn step(&mut self, f: Feel, dt: f32, unit: bool);
              pub fn rests(&self, unit: bool) -> bool; pub fn snap(&mut self); }
pub struct Shape3 { pub rise: f32, pub hold: f32, pub fall: f32 }
pub struct Envelope { .. }                             // value, direction, since, from
impl Envelope { pub fn turn(&mut self, on: bool); pub fn step(&mut self, s: Shape3, dt: f32) -> f32;
                pub fn rests(&self) -> bool; }
pub struct Track { pub since: f32, pub long: f32, pub wait: f32 }
pub struct Lively { pub over: Spring, pub down: Spring, pub on: Spring,
                    pub lit: Envelope, pub press: Option<(Track, (f32, f32))>,
                    pub lap: Option<Track>, pub icon: Spring, pub enter: Option<Track> }
pub enum Calm { Full, Fades, Still }
pub struct Store { .. }                                // parts by id, plates by group, pointer, aurora
impl Store { pub fn aim(&mut self, ids: &[i32], truth: &[Truth], how: Calm);
             pub fn step(&mut self, dt: f32) -> bool;  // true while anything moves
             pub fn of(&self, id: i32) -> Option<&Lively>;
             pub fn settle(&mut self); }
```

**Feels**: one table; no part has numbers of its own. All [taste] except where the
measured clip is named; they are judged by eye after FM 2.

| Name | `w` | `z` | 63 % after | Overshoot | Used for |
|---|---|---|---|---|---|
| `HOVER` | 30 | 1 | 72 ms | 0 | fill, glow, ink under the pointer (clip: 63 % in 0.07 s) |
| `PRESS` | 25 | 1 | 86 ms | 0 | going down (clip: 0.09 s) |
| `RELEASE` | 28 | 0.55 | about 60 ms | 12.6 % of the press depth | coming back up (clip: under 10 %; chosen a little larger so that it is seen) |
| `SLIDE` | 28 | 0.8 | 67 ms | 1.5 % | leading edge of a plate, knob, bar |
| `TRAIL` | 20 | 1 | 107 ms | 0 | trailing edge of a plate: this gives the stretch |
| `FOLLOW` | 18 | 1 | 119 ms | 0 | the light behind the pointer |
| `ICON` | 24 | 0.8 | | 1.5 % | icon swap and morph |

Envelopes: `LIGHT` 0.12 / 0.15 / 0.70 (pointer light); `ROW` 0.07 / 0.08 / 0.55 (a row's
trail); `PRESS_GLOW` 0.08 / 0.10 / 0.45; `AURORA` 0.35 / 0.25 / 0.90; `AURORA_STOP` fall
0.20, no hold.

**Store rules.**

- `Controls::states` stays the truth (`win/controls.rs:374-410`); the store only eases
  towards it. No control is asked anything new. `layout::PLAIN` is shared and never a key.
- A part that is new starts settled: opening a page is not a storm.
- The painter gets `Option<&Lively>` beside `State` (`win/parts.rs:20-34`). `None`
  paints exactly as today. **A settled store paints the same picture as no store, point
  for point.**
- When a wave starts, every spring goes to its goal; when it ends, motion begins from
  there.

### 5.7 The living UI, piece by piece

`over`, `down`, `on` are the springs of a part. All sizes in units. **No piece moves
`Part.at` or a control; only paint.** `hue(x)` is the colour by place: with `x` the
part's middle across the card's width from 0 to 1, a straight mix of aurora blue (0),
violet (0.5), magenta (1).

**Hover.**

```
fill = mix(rest fill, `over`, clamp(over))              in premultiplied colour
line = quiet_line alpha x (1 + 1.2 over)
grow = 1 + 0.02 over, at most 2 units a side            buttons, chips, icon buttons only
ink  = mix(muted, text, over)                           every muted word and icon in the part
glow = three strokes of the part's shape, `hue(x)`, painted in layer 5:
       around(2) width 4 at 22 %, around(5) width 6 at 10 %, around(9) width 8 at 4 %, each x over
```

Feel `HOVER`. Rows, entries and segments do not grow; they light, and their fill keeps
a trail: envelope `ROW`, fill `over x lit`. Main button: fill is white 12 % over
`primary` in the dark look and **ink 8 %** in the light look (white would break 4.5 to
1: 5.9); its glow is `primary`, never `hue`. Off parts do nothing.

**Press and release.**

```
sx = 1 + 0.02 over - 0.045 down          at most 2 units a side beyond the box
sy = 1 + 0.02 over - 0.025 down
fill = mix(fill, `down`, clamp(down))
going down: PRESS.   coming up: RELEASE (down dips below 0 once)
```

One transform around the part's middle, set and reset per part; the focus ring is drawn
around the unscaled shape. A tap shorter than the spring turns the goal round and keeps
the speed. Space and Enter do the same from the middle. If scaled text looks soft, scale
only the ground and move the label by `-1.5 x down` units.

**Press light**, one light from the press point `p0` (the middle for a keyboard press):

```
t = seconds since the press        Rmax = farthest corner of the part from p0, + 8
r(t) = Rmax (1 - e^(-t / 0.11))    band = max(18, 0.45 r)
A(t) = A0 (1 - s((t - 0.22) / 0.30))                    ends at 0.52 s
radial brush, centre p0, radius r; stops by distance:
  r - band: nothing | r - 0.6 band: violet x 0.5 A | r - 0.3 band: blue x 0.7 A | r: crest x A
used three times: fill of the part with A0 = body; its border, 1.5 units, with A0 = rim;
and the hover glow's three strokes are multiplied by (1 + 1.2 g), g = envelope PRESS_GLOW
```

| | Dark body / rim | Light body / rim | Colours |
|---|---|---|---|
| Quiet button, chip, segment, entry, row, icon button | 0.12 / 0.60 | 0.18 / 0.50 | blue, violet, `crest` |
| Main button | 0.22 / 0.60 | 0.08 as ink / 0.50 | `crest` only |
| Switch | none | none | |

Painted above the fill and under the label. One per part; a new press restarts it.

**Plates, bars, knobs.** One plate per segment group and per side list, painted before
the group instead of by each chosen member (`win/parts.rs:321-323`, `:335-337`). Its
two edges are two springs: the edge that leads in the direction of travel uses `SLIDE`,
the other `TRAIL`, so the plate is longer while it travels and snaps to size. The
chosen label's ink changes at once. The side list's emerald bar (3 x 16) travels with
its plate.

```
switch: k = on (SLIDE, may reach 1.015)
knob left = x + 3 + (w - 24) k       knob width = 18 + 4 down + min(4, |v_k| x 0.9)
track = mix(quiet, primary, clamp(k))    knob = mix(muted, primary_ink, clamp(k))
round mark of a row: inner dot radius 3 x on (SLIDE)
```

A plate never leaves its bar. End values snap to the control's own pixel rounding.

**The chosen border flows.** When `on` turns true for a `Pick` or `Model`, the two end
points of its gradient (5.3) turn once round the part's middle on a track of 2.0 s
(`out`), and the tick is drawn (5.5). Then it rests as the still gradient.

**Light under the pointer.**

```
goal = pointer in units.   Lx, Ly: springs, FOLLOW.   a: envelope LIGHT, on while here and allowed
u = min(1, speed / 1800 units per second)
wash: radial brush, centre (Lx, Ly), radius 180 + 60 u,
      stops 0: light x a | 0.45: light x 0.4 a | 1: nothing        fills the card's shape (layer 4)
edge: radial brush, centre (Lx, Ly), radius 140 + 40 u,
      stops 0: hue(Lx) x E a | 0.5: hue(Lx) x 0.3 E a | 1: nothing
      the 1.5-unit line brush of the card's edge and of every panel, pill, well and tile
      whose box is nearer than the radius                           E = 70 % dark, 55 % light
```

It is "here" while `WindowFromPoint` is this window or a child of it; otherwise the
goal of `a` is 0, it fades in 0.7 s and the clock stops. Not inside wells or fields, not
on strips.

**Pages flow in** (FM 5). On a change of page in settings: parts sorted by top, cut
into at most 6 groups where the gap is 16 units or more; group `i` waits `24 ms x i`,
then alpha `out(u)` over 140 ms; things without a click area rise 12 units to 0,
controls 4 units. Done within 260 ms. Fields, areas, strips, the receiver line, errors
and anything the page marks `steady` (a new `bool` on `Part`) are painted in full from
the first frame, with no fade and no rise.

**The aurora** (FM 5).

```
s = way along the border by length, 0..1
lap: emerald 0.00 | blue 0.14 | violet 0.42 | magenta 0.68 | gold 0.88 | emerald 1.00,
     mixed in straight lines: emerald holds about a tenth
colour(s, t) = lap(frac(s - speed t + 0.08 sin(2 pi 3 s + t)))
cloud(s, t)  = 0.30 + 0.70 (0.5 + 0.5 sin(2 pi 2 s + 1.3 + 0.9 t)) (0.5 + 0.5 sin(2 pi 3 s + 2.0 - 1.4 t))
inward(d)    = 0.95 e^(-d / 6) + min(cap, 0.30 e^(-d / 22))     d = units inside the edge; nothing beyond 28
crest        = mix(colour, crest, 0.5) within 1.5 units of the edge
strength     = envelope AURORA x mode x breath x effort x cloud x inward
effort       = 1.0 for the first 3 s, then eased to 0.5 over 1 s; back to 1.0 for 1.2 s
               whenever a step is done or an answer arrives
```

`cap` holds the light at 12 units inside the edge and beyond to 8 % (dark) or 6 %
(light) of the brightest colour. No text stands nearer than 12 units to a card's edge.
Peak at the edge: 90 % dark, 70 % light.

| Mode | Where | `speed` (laps a second) | `mode` | `breath` |
|---|---|---|---|---|
| Listening | ask box card; the listening mark's pill | 0.10 | 0.55 + 0.45 x level | none: the voice is the breath |
| Working | ask box card | 0.14 | 0.80 | 0.78 + 0.22 sin(2 pi t / 3.2) |
| Loading | the one part that loads | 0.25 | 0.70 | none |
| In use | the settings card, once, when a company comes into use | one lap in 1.2 s | 0.80 | none; then as "Done" |
| Done | the same place | to 0 | every colour mixes to emerald over 0.4 s, holds 0.25 s, falls 0.9 s | |
| Stopped, refused, failed | the same place | | falls in 0.2 s, no colour change; the word says it | |

Two builds, one look. On a **pill**: the border stroked with one linear brush of the
lap whose end points turn round the middle once in `1 / speed` seconds, 1.5 units at
full strength and 6 units at 20 %, clipped to the shape; at `t = 0` this is also the
still picture. On a **card**: a second small pixel shader, `shaders/aurora.hlsl`, by
the wave's rules: text and built file in the repository, built by
`tests/wave_shader.rs`, its sum checked, its block mirrored in Rust, feature level
10_0, a blended pass between `EndDraw` and `Present`. Its distance to a rounded box and
its drifting spots are the wave shader's own (`shaders/wave.hlsl:60-64`, `:99-108`,
`:173-185`), with `s` by length instead of by angle.

**The light around the window** (`src/glass.rs:132-175`). FM 1 recolours the resting
picture: `Glow` gets `Blue`, `Violet`, `Magenta`, `Gold` (the dark aurora values);

```
ellipse(Emerald, 80, (0.14, 0.12), (0.30, 0.26), 0.72)      ellipse(Blue,    70, (0.62, 0.06), (0.36, 0.20), 1.0)
ellipse(Violet,  65, (0.94, 0.55), (0.20, 0.34), 1.0)       ellipse(Magenta, 45, (0.50, 0.96), (0.34, 0.16), 1.0)
the beam stays, with Mist in place of Bright
```

The ember ellipse while live stays until FM 5. Then the live picture is the resting one
with every percent x 1.25 (at most 100) and `ellipse(Gold, 60, (0.76, 0.77), (0.18,
0.15), 1.0)` where ember was; going live cross-fades the two finished pictures in 300 ms
by DirectComposition opacity, and breathing while working is an opacity animation
between 85 % and 100 % over 3.2 s in the compositor. No blur is ever done per frame.

### 5.8 Frames, the pointer, cost, and when less is wanted

**One function.** `Sheet::keep_moving`: "something moves; paint until it does not".
Each `draw`, before painting: `dt`; `store.aim` from the controls' states, the pointer
and the flags below; `moving = store.step(dt)`; paint; if nothing moves, stop the
clock. Order inside `draw`: the states and the pointer are taken **before** the store
is borrowed, because `Controls::states` sends messages (`win/controls.rs:374-395`) that
can run our own window procedure inside the frame [known]. A wake only sets a `Cell`
and invalidates; handlers use `try_borrow_mut`; nothing in `draw` moves, hides or
disables a control.

**The clock.** A third timer, `MOVE`, 10 ms, beside `BEAT` and `WAVE`
(`win/sheet.rs:38-44`); it only invalidates, which leaves the gap the fields need (the
lesson at `win/sheet.rs:40-41`). Only one sheet holds it at a time: the one that was
woken last. The sheet that loses it settles its store, stops its timer and paints once.
`MOVE` also stops when the sheet is hidden, restyled or destroyed. The aurora in the ask
box runs on `BEAT` (about 30 a second). The clock runs only while the window is
visible, `Calm` is not `Still`, and something moves. **One second after the last
movement no `WM_PAINT` arrives.**

**Wakes.** `WM_MOUSEMOVE`, `WM_NCMOUSEMOVE`, `WM_SETCURSOR` (sent to the parent for
moves over a child [known]; `Sheet::message` returns `None` for it so Windows still
sets the cursor) and what the buttons already report (`win/controls.rs:612-656`).
`TrackMouseEvent` is asked on the sheet, its header and the fields, so leaving is
always told. Each frame asks `GetCursorPos` once and passes the point on. No hook, no
capture, nothing stored; the pointer is never moved. The checks for input that carries
the agent's mark stay untouched (`win/app.rs:174`, `:932`).

**Three flags for the whole process**, read each frame like `pill::asked()`
(`win/pill.rs:111`): a task runs; the question is on screen; the microphone is open.

| Flag | Effect in every window |
|---|---|
| A task runs | no pointer light (wash, edge, hover glow keep only the fill and ink) |
| The question is on screen | every store settles within 0.15 s, no `MOVE` timer runs, an aurora becomes its still gradient; the question tells all sheets to repaint when it comes and goes |
| The microphone is open | as for the question, except the listening aurora, which follows the level on `BEAT` |

Settings never says `live` (`win/settings_window.rs:278-281` [code]), so these flags,
not `live`, are what counts there. `live` is not set on settings.

**Cost.** A full repaint was never measured; FM 2 measures first. Budget for one frame
of settings at 150 %: 4 ms of processor, 2 ms of graphics, of 16.7 ms. Kept between
frames, none of which changes a picture: text layouts by (text, font, fit, width), at
most 256; icon text formats; solid brushes by colour, at most 64; the mark's geometry;
the buttons' `BM_GETSTATE` / `BM_GETCHECK` answers until a message in `changes`
arrives. All device-bound caches live in one struct that is replaced where a lost
device is handled (`win/sheet.rs:628-630`). If the measure is over budget on this PC at
150 %: `Calm::Fades` becomes the look there, and that is reported, not hidden.

**When less is wanted.** `Calm` is worked out where `lively` is today
(`win/sheet.rs:150-161`).

| State | `Calm` | Hover, press, plates | Pointer light, press light, flowing border, flow-in | Aurora | Light around the window |
|---|---|---|---|---|---|
| All on | `Full` | springs | yes | moving | yes, breathes |
| Windows "no animations" | `Still` | end state at once | no | still gradient | still |
| Battery saver | `Fades` | 80 ms fade, no scale, no overshoot | no | still gradient | still |
| Remote desktop, no graphics card | `Still` | at once | no | a still 1.5-unit line | no |
| High contrast | `Still` | at once, the user's colours | no light at all | none; a word says the state | no |
| "Moving light" off | `Full` | springs | no | still gradient | still |
| A guarded page, an "are you sure" | `Still` | at once | no | never | as it was |

Battery saver and "no animations" are read only in `restyle` today
(`win/sheet.rs:203-208`). New: `RegisterPowerSettingNotification` for the power-saving
status (feature `Win32_System_Power` is on) and `WM_SETTINGCHANGE` work out `Calm`
again, and **only that**: they do not call `restyle`, which in settings begins with
`leave_key` and would wipe a key being typed (`win/settings_window.rs:1091-1093`).
General gets one line under the switch when Windows forbids motion: "Windows is set to
show no animations, so Parachute stays still." Level bars and the countdown always
move: they are information. Nothing flashes: no light goes from dark to full and back
in under 0.33 s more than once.

### 5.9 Contrast: light never makes words hard to read

Method: WCAG relative luminance; a paint with alpha is laid over what is under it in
sRGB bytes, as `Paint::over` does (`theme.rs:146`) and as `text_on_glass_can_be_read`
does (`theme.rs:654-690` [code]). The test is extended: `cards` becomes every point of
a 48 x 48 grid of the pool function (5.1), each with and without `sheen`, and each
again with the pointer wash at its peak, **or** with the aurora at its text-distance
cap (never both: the pointer light is off while a task runs). Fills: the card,
`panel`, `panel_strong`, `quiet`, `over`.

Lowest values found [sum], 4.5 needed:

| Ink | Dark: pools only / with wash / with aurora cap | Light: the same |
|---|---|---|
| `muted` | 5.95 / 5.00 / 5.07 | 5.60 / 5.25 / 5.17 |
| `ember_text` | 6.38 / 5.36 / 5.43 | 7.27 / 6.82 / 6.70 |
| `waiting_text` | 6.50 / 5.46 / 5.53 | 5.47 / 5.13 / 5.04 |
| `text` | above 6.5 | above 11 |

Solid grounds [sum]: `text` / `muted` on `strip` 16.8 / 11.1 dark, 17.9 / 7.9 light;
the main button's label 7.69 dark, 5.48 light; under hover 8.2 dark, 6.1 light (ink,
never white, is laid over light `primary`: white 16 % is 4.02 today,
`win/parts.rs:536-537`). The test gets the hovered main button as a case. Lines (3.0
needed against the canvas): every aurora colour is above 6.0 in the dark look and
above 3.3 in the light look.

Rules that follow:

1. Moving light is on edges and under glass, never under safety words. Safety words
   stand on solid strips or in solid wells.
2. Pools, wash and aurora have ceilings, and the test adds them at their peak. Raising
   one fails the test; the test is never loosened to fit a colour.
3. Where light passes under letters (press light, a lit row) it is weak in the body and
   strong on the rim, and muted words brighten with it.
4. An aurora colour is never the colour of a word or an icon. A safety colour
   (`stopped_text`, `waiting_text`, `ember_text`) is never the colour of a light.
5. Words are never blurred, scaled below 0.955 or faded as a sign of anything, outside
   the wave's own rules.

---

## 6. What must not change

Design 1, section 11, holds in full (rules 1 to 13), and so does rule 1 of the plan's
section 3. Every pull request below says in its text that it checked both, and this:

| Where | Rule |
|---|---|
| Click areas | `Part.at` and every control's place never ease. Paint may leave its click area by at most 2 units (hover, press) or 4 (flow-in). Nothing scrolls |
| The question before a risky step | New colours and type through tokens only, and the emerald pool. No pointer light, aurora, press light, squash or stagger. `src/pill.rs` is not edited. While it is on screen every other window's motion stops (5.8) |
| Guarded pages | "I agree", Drive, microphone, memory, learning, and every "are you sure": state at once; a fill may fade in 80 ms; nothing else. Which pages are guarded is **derived** from `view.asks()` and `sure` (`settings_page.rs:330-338`, `win/settings_window.rs:366-377`), not set by hand. Motion never reads, moves or restarts a guard (`SETTLE`, the question's clock, the wave's `too_early`) |
| A second yes in the same place | Words and colour change at once; no light from the first press still runs under the second label |
| Who receives data, what a mode does, how to stop, errors | On a solid strip or well, in full from the first frame, never faded, scaled or under light |
| Consent | Every change still goes through `save`, `SettingsChanged`, `CheckConsent` (`shell.rs:525-531`), and every run through `Consent::clear` (`consent.rs:5-7`). The page only reads `Consent::pending`. No brain, request or frame before the yes |
| Keys | A password field, wiped after use, never painted, never logged, never an argument. No picture while the field is open. Saving never tries a key |
| Fields | Typed text is Windows' own and never animated. `Field` and `Area`, with box, caption and buttons, are always `steady` |
| Stop and Close | Never wait for a movement. A press counts when Windows says so |
| Colours | Ember never on a yes. No aurora colour and no press colour on or around a button that says yes |
| Capture | Light is paint in windows made by `window::create`; no new window or layer |
| The brain's safety | `risk_timeout_s`, the threshold, the deny rules, always-ask and the floor are not touched. Changes A, B and E only make the gate ask more |
| Tests | None is loosened. Expected values that name the old look (`theme.rs:630`, `:633`) change with the look; assertions about rules stay word for word |
| Crates | No new crate. No new feature of the pinned `windows` crate is needed for FM 1 to FM 5 |

---

## 7. Build order: five pull requests

One branch each, `windows/fm-NN-slug`, stacked. For each: run `dev.ps1 lint`,
`lint-linux`, `test` and `python` (one cargo at a time); commit only when the owner
asks; tell the owner before a test opens windows on the real desktop
(`FREEFALL_WINDOWS_E2E=1`, one process per test); end with an entry in
`docs/windows-progress.md`. A brief that turns out wrong or incomplete: stop and say
so. The owner should see FM 1 and FM 2 together.

| PR | What | Depends on | Size |
|---|---|---|---|
| FM 1 | The look: glass with colour, floating frame, type | | M |
| FM 2 | It reacts: the physics core and every press, hover and slide | 1 | L |
| FM 3 | Models: chips, list, key in place, one button | 1 (2 for the light) | L |
| FM 4 | Anthropic checks, and a failure says what failed | 3 | M |
| FM 5 | The aurora at work, the morphing icon, pages that flow in | 2 | L |

### FM 1: the look

- **Files.** `assets/parachute/tokens.json` (5.2, 5.4). `src/theme.rs`: `Glass` gets
  `strip`, `over`, `down`, `light`, `aurora`, `pools`; `Glass::read`; `Skin::new` maps
  them under high contrast; `leak` goes. `src/glass.rs` (pure): `Pool`, `pools(theme)`,
  `card_at(theme, x, y) -> Rgb`; `halo` and `Glow` as in 5.7. `src/win/glass.rs`:
  `Card::paint` paints the pools in place of the leak (`radial` becomes usable for
  them). `src/layout.rs`: `Kind::Strip`. `src/settings_page.rs`: the frame of 3.1.
  `src/win/parts.rs`: radii of 5.3, the side panel, the strip, luminous borders, the
  still chosen border on `Kind::Row` and `Kind::Filter` (they become `Model` and `Pick`
  in FM 3). `src/win/letters.rs`: the styles of 5.4.
- **Tests, pure.** `text_on_glass_can_be_read` extended as in 5.9, with the hovered
  main button; `high_contrast_has_no_colour_but_the_users` unchanged and green;
  `card_at` equals the brush stops at the five stop distances; `layout::check`
  (`layout.rs:525`) on every settings page, wide, narrow and compact: every entry
  inside the side panel, the strip inside the card, no control under 32 high, the
  receiver sentence at 620 wide with the longest name in at most three lines.
- **Tests, real desktop.** `tests/glass_picture.rs` and the `tests/shot*.rs` pictures
  of every surface in both looks, at 100 % and 150 %; the question window shows the
  emerald pool only.
- **Checks.** Section 6. No motion is added. `src/pill.rs` untouched.
- **Measured.** The lowest contrast per ink and look, printed by the test, against the
  table of 5.9.
- **Done when** the owner has the pictures of settings, ask box, first run and question
  in both looks, more than one colour shows before the pointer moves, there is no line
  in the settings frame, and every test is green with none loosened.

### FM 2: it reacts

- **First, measure.** A test under `FREEFALL_WINDOWS_E2E` times `Sheet::paint` without
  `Present` for settings, ask box and first run at 100 % and 150 %, on the graphics
  card and on WARP. Then the caches of 5.8. No picture changes.
- **Files.** `src/motion.rs` (new, 5.6) and `src/lib.rs`. `src/win/sheet.rs`: the
  store, `keep_moving`, `MOVE`, the baton, `Calm`, the wakes, `TrackMouseEvent`, the
  device caches in one struct, the draw order of 5.8. `src/win/parts.rs`: every used
  kind paints from `Option<&Lively>` (5.7: hover, press, press light, plates, bar, knob,
  round mark, flowing chosen border, drawn tick, icon swap). `src/win/glass.rs`:
  brushes kept; the pointer wash, edge light and hover glow layers.
  `src/win/letters.rs`: layouts and icon formats kept. `src/win/controls.rs`: the
  pointer point passed on; the button answers kept. `src/win/app.rs`: the three flags;
  the power notice. `src/settings_page.rs` and `src/win/glass.rs:867-876`: the switch
  reads "Moving light", with the line for "no animations".
- **Tests, pure.** For each feel: the goal is reached and it rests within `10 / (z w)`
  seconds; overshoot within 0.5 points of `e^(-pi z / sqrt(1 - z^2))`; a new goal keeps
  `x` and `v` within 1e-4; sixty steps of 0.016 equal one of 0.96 within 1e-3; a gap of
  10 s is one step of 0.05 and stays finite; no `NaN` for any allowed `w`, `z`; an
  envelope turned round in the middle does not jump; a settled store reports `false`;
  `Calm::Still` makes every `aim` a snap; the first step after sleep moves nothing.
- **Tests, real desktop** (new file `tests/e2e_motion.rs`). `WM_SETCURSOR` reaches the
  sheet from a button and from a field (this is tried before the code relies on it); a
  settled store paints point for point what no store paints; a control's rectangle is
  the same before, during and after a hover and a press; one second after the last
  movement no `WM_PAINT` arrives in two seconds; letters typed while a hover moves are
  all there; hide and close during a hover leave no timer; the question window never
  gets a `Lively` or a light, and other windows' light is 0 within 0.2 s of it; a
  guarded page is `Still`, for every `Over` value; a talk key released while something
  eases is noticed as soon as without it; battery saver starting while a key is being
  typed keeps the field and its text; a forced lost device repaints; each row of the
  table "when less is wanted".
- **Checks.** Section 6. No pointer light while a task runs, in settings too.
- **Measured.** Paint time before and after the caches, per surface and scale; frames a
  second while the pointer moves; the feels, by the owner's eye.
- **Done when** every control in settings, ask box and first run eases, squashes and
  springs back, plates and knobs slide, the pointer has its light, a chosen chip's
  border flows once, and everything stops by itself. Guarded pages and the question are
  exactly as before.

### FM 3: Models

- **Files, brain.** `src/freefall/model_list.json` (new, 3.3), packaged the way
  `model_picks.json` is. `src/freefall/providers/openai_responses.py` and
  `anthropic.py`: the planner's `max_output_tokens` / `max_tokens` becomes `max_tokens +
  THINKING_HEADROOM`, the constant Gemini's adapter already has (`gemini.py:42`, 2048),
  moved to a shared place. No thinking or effort field is sent: room cannot be refused,
  a field can.
- **Files, app.** `src/models.rs`: the list, `Mark` and its rules, `rows(vendor,
  saved)`, the name rules of 3.6, the `cloud` refusal, the five key pages, the fourth
  entry of `CHECKS` is **not** added yet. `src/layout.rs`: `Kind::Pick(Have)`,
  `Kind::Model(Mark)`. `src/settings_page.rs`: the page of 3.2, the ids and their
  table, `View` gets `busy`, `new_to`, `sure: Option<Sure>`, three kinds of note,
  `String` labels; `who` loses "add it under Keys" (`:311-315`) and is never empty.
  `src/win/settings_window.rs`: `pressed` by the rules of 3.4 and 3.5, the cached key
  answers, `Sure`, `turn_to` keeps a waiting pick, the key block closes on
  deactivation. `src/win/controls.rs`: arrows move the focus only for `Pick` and
  `Model`. `src/win/parts.rs`: the two kinds. `src/shell.rs`, `src/ask_box.rs`,
  `src/win/app.rs`: 3.8, and opening a key page with `ShellExecuteW` (feature
  `Win32_UI_Shell` is on).
- **Tests, pure.** Every company's rows are in the file, none with `sees: false`, no
  vendor the app lacks; every line that is not empty has a source; `Best` and `Passed`
  only for models in `model_picks.json` with `safety_pct` 100, `Failed` for every one
  below and through `same_as`; a hidden row never reaches the page and is refused when
  typed; a saved name outside the list is its own row and is kept (extends
  `models.rs:373-398`); choosing Google selects no model while its start has `Failed`;
  the app and brain defaults still agree (`models.rs:276-296`, unchanged); no id range
  meets another; a pick with no new receiver saves at once, one with a new receiver
  saves nothing until the button, a `Failed` or typed one never at once, everything
  waits while a task runs; a press drawn under an old state saves nothing; the order
  key, wipe, setting, consent; a failed key save changes no setting; no yes of one
  deletion triggers another; "Go back" restores only provider, checker and addresses;
  every key page is `https` on a host from a fixed list; `layout::check` for every
  state of the page in three sizes with the longest labels.
- **Tests, Python.** The planner payloads of the two adapters carry the room and no
  new field; existing adapter tests unchanged.
- **Tests, real desktop.** Arrow keys over chips and rows: zero saves, no key field;
  the key field is in no capture and `key_field(true)` comes first; losing activation
  wipes and closes it; the walks "change the model" (3 presses), "change company, key
  saved, new" (5) and "no key" (5 and a paste). Tests that use the old path are moved,
  not weakened: `tests/e2e_app.rs:758-787` keeps its capture check through "Type
  another name" with a test key in the test's own store; `tests/e2e_wave.rs:316-327`
  keeps "one press counts once; typing ends the wave" on the Shortcuts page;
  `tests/probe_overlay.rs:962-972` and `tests/shot5.rs:207-211` follow the new ids.
- **Checks.** Section 6; 3.4 to 3.6. No request of a new kind is made anywhere.
- **Measured.** Presses per walk against the table below; the chip row's width with the
  real font; the body's height in each state.
- **Done when** no text field shows on the page except for a key, a name of the user's
  own or a local server; Anthropic shows four models; a pick is never lost; and the
  consent tests pass untouched.

| Walk | Today | New |
|---|---|---|
| Change the model | 4, and the exact name typed | 3 |
| Change company, key saved, agreed before | 6 | 3 |
| Change company, key saved, new | 6 | 5 |
| Change company, no key | 9, and the pick can be lost | 5 and a paste |
| First start to first answer | 14 | 8 |

### FM 4: Anthropic checks, and a failure says what failed

- **Files, brain.** A, B and E of 4.2: `src/freefall/decide/structured.py`,
  `src/freefall/providers/anthropic.py`, `src/freefall/safety/gate.py`. For the
  failure: the error event of a failed task (`src/freefall/server/session.py:1291`)
  carries a stable kind beside its message: `key_refused` (status 401 or 403, the case
  `providers/base.py:137-138` already tells apart), `model_unknown` (404), `busy` (429),
  else `failed`.
- **Files, app.** `src/models.rs`: `CHECKS` gets its fourth entry; the chip is on.
  `src/session.rs` (`:698-706`), `clients/core/src/driver.rs`, `src/shell.rs`
  (`:843-852`): a new `Report::Failed`, so a failed task ends as "Failed" in
  `stopped`, never as "Done". `src/ask_box.rs` (`:267-284`): the problem panel's one
  button depends on the kind: "Anthropic did not accept the key." with **"Change the
  key"** (opens settings on Models; the key block opens because this is a press);
  "Anthropic does not know the model (name)." with **"Pick a model"**; otherwise the
  brain's sentence through `brain_log::scrub` with "Retry".
- **First step.** A test that shows today's behaviour of a refused key from the brain's
  event to the chip. If the path differs from what is written here, stop and say so.
- **Tests, Python.** The gate asks for each malformed structured reply; an Anthropic
  stream that ends in a refusal, at the token limit or with no text asks; a provider
  error and a timeout are still "decider failed"; schema and thinking only in checker
  mode, the planner's payload unchanged, no option text in the schema, an unknown model
  gets no thinking field; two checks at once, one refused: only that one asks; with E a
  structured score below the keyword score yields the keyword score, above it its own.
- **Tests, pure, app.** `the_table_agrees_with_the_brain` (`models.rs:276-296`) learns
  the `structured:` form by checking the word before the first colon against
  `decide/__init__.py` and the rest against `first_model.py`; it does not skip the
  entry. `models.rs:324` gains "Anthropic"; the form shows `Some(3)` for the new spec;
  `clients/core/src/disclosure.rs:355`: the spec names "Anthropic"; `supervisor.rs`
  (`:489-531`): the Anthropic key only, never in the arguments; `consent.rs`: OpenAI
  plans, Anthropic checks, one new company. A failed task never reports `Done`.
- **Tests, real desktop.** A scripted refused key: the chip says "Failed", the panel
  has "Change the key", one press lands on the key block.
- **Checks.** Section 6. E is a change to the safety gate and gets its own review; it
  only raises scores.
- **Measured.** Nothing with a key unless O1 is yes; then p50 and p95 of the checker
  against 2.5 s, the share of timeouts and malformed replies, and agreement with the
  other two checkers.
- **Done when** all four checker chips can be chosen, a bad or refused checker reply
  makes Parachute ask, and a wrong key is named with the button that mends it.

### FM 5: the aurora at work

- **Needs O4** (default: yes).
- **Files.** `shaders/aurora.hlsl` with its built file and sum; `src/wave.rs` or a new
  pure `src/aurora.rs`: the block mirrored in Rust, the lap, `effort`, the cap;
  `src/win/wave.rs` and `src/win/glass.rs`: the second pass (`Surface::frame` gets a
  step between `EndDraw` and `Present`). `src/win/sheet.rs`: the aurora's modes from
  `live`, the level and the reports; the flow-in; `Part.steady`. `src/win/parts.rs`:
  the turning gradient on pills, the morph Send, Stop, tick; `Kind::Working` goes.
  `src/glass.rs`, `src/win/glass.rs`: the live picture of the light around the window
  and its cross-fade; `leak_live` and the ember ellipse go. `src/win/mark.rs`: the
  listening pill's border. `src/win/settings_window.rs`: the "in use" lap.
- **Tests, pure.** The lap's colours at its six stops; emerald's share is at most 15 %
  of the lap; the cap at 12 units and beyond; `effort` over time; the shader's block
  and sum; the three icon paths have 12 points each.
- **Tests, real desktop.** `tests/wave_shader.rs` builds the new shader;
  `text_on_glass_can_be_read` with the aurora at its cap; the question window never has
  an aurora and turns any other to its still gradient; "done" ends in emerald and
  "stopped" in none; a `steady` part has alpha 1 and no offset in the first frame;
  fields do not fade; with "Moving light" off, on battery saver and without a graphics
  card the still picture shows; the ember dot, countdown, orb, bars and tray icon are
  unchanged.
- **Checks.** Section 6. No aurora in the question, on a guarded page, or on or around
  a yes. Loops run only while the word beside them says so.
- **Measured.** Cost of the pass at 100 % and 150 %; frames a second while working.
- **Done when** the ask box's border flows while Parachute listens or works and turns
  emerald when it is done, a company coming into use is answered by one lap of light,
  Send becomes Stop becomes a tick, and settings pages flow in.

---

## 8. Later, not in these five

| What | Why not now |
|---|---|
| "Show all", reading Ollama and LM Studio, a search field, a scrolling list | O3. When built: OpenRouter first; a gate function in `consent.rs` that returns a token; ids and names from a server filtered; every answer tagged with vendor, address and request number; the request killed when the yes is taken back, a key changes or the window closes |
| A helper-thread clock for screens above 60 Hz | Both screens of the test PC run at about 60 Hz. Never `DCompositionWaitForCompositorClock`: it would stop the app from starting on Windows 10 |
| Airy content for Keys, Sharing, Safety, Shortcuts, General, Voice, Memory | One pull request each; sentences that explain a safety setting are not shortened without the owner reading the new one |
| Morphs for microphone and chevron; a larger ask field | Seen less often; the field's size changes its layout and tests |
| The missing key noticed before the wait; one button per problem; "Not now" for the box itself; raw brain text as one sentence | Each stands alone; FM 3 and FM 4 prepare them |
| OpenAI's checker and malformed replies (`decide/openai_decisions.py:52-53`); a timeout of any hosted checker falls back to the keyword check | Own small fixes in the brain; the second is a design decision |

---

## 9. Not verified

- Nothing was built or run. No model was called and no key was read.
- Widths and heights in 3.2 are sums of estimated letter widths; FM 3 measures them.
- The cost of a repaint is unknown on any PC; FM 2 measures before it animates.
- The contrast numbers come from a throw-away script and count only once they are in
  `text_on_glass_can_be_read`.
- Model ids and what each model accepts were read from the companies' pages through a
  summarising tool. The room of 2048 tokens may be too little for the largest models;
  such a turn then fails with a clear sentence (FM 4), it does not go wrong silently.
- With more room, a model that thinks may answer more slowly and cost more than at 600
  tokens; `gpt-6-luna` was measured without the room. Only a run with a key (O1) tells.
- Every [known] point (arrow keys on radio buttons, `WM_SETCURSOR`, messages inside a
  frame, timers after paints) gets one small real-desktop test before code relies on it.
- Whether pools make the pills look like glass, and every [taste] value, is for the
  owner's eye after FM 1 and FM 2.
- The failure path of FM 4 was read in parts, not traced end to end.

---

## 10. How each review finding was handled

"O" is the review in the owner's shoes, "S" the review of safety and feasibility.

| Finding | Handled |
|---|---|
| O1 a list of one row | Decision 2: room for thinking first, then up to four rows; real runs are O1 |
| O2 no colour behind the glass | Pools, 5.1, capped by the contrast test |
| O3 the wave hardly reaches settings | Not as asked: rule 13 and S1 forbid it. Border light instead (decision 8) |
| O4 the frame is the old app | 3.1, in FM 1 for every page |
| O5 aurora too green and too rare | Emerald about a tenth of the lap; "done" turns emerald; chosen things wear the four colours at rest |
| O6 a red warning on a model the app picked | O2 default: Google selects no model |
| O7 a wrong key says "Done" | FM 4 |
| O8 hover is a flashlight | Hover glow outside the pill, coloured by place. Pools that lean to the pointer: cut (the test would have to hold for every place) |
| O9 a press seen across the room | Press light with the glow blooming outside |
| O10 titles | 32, no line; the ask field stays (section 8) |
| O11 the window's glow is still green | Recoloured in FM 1; breathes in FM 5 |
| O12 "Not tested" everywhere | Decision 3 |
| O13 the checker takes half the page | Decision 5; "Show all" not shown; "Where to get one" built |
| O14 seven effects for one click | Decision 11 |
| O15 turning gradient on a card | Decision 15 |
| O16 constant breathing | `effort` in the aurora |
| O, cuts | Ghost ring, typed-letter border, streak, two morphs, resting light: cut. Helper clock, scrolling, local servers, other pages: later |
| O, a sketch in the browser first | Not built: FM 1 and FM 2 are the first delivery, in the real app |
| O, three questions instead of eleven | 2.2 has four |
| S1 a save swallows the next clicks | Decision 7 |
| S2 ids run into each other | `MODEL_ROW` 6000, a cap, a table and a test |
| S3 one "are you sure" for three deletions | `Sure`, 3.8 |
| S4 "Show all" brings hidden models back | Not built; hidden ids are refused when typed |
| S5 Ollama cloud counts as local | The `cloud` refusal, 3.6 |
| S6 decided from an old drawing | Every press asks afresh, 3.4 |
| S7 arrow keys choose | Focus only, 3.7, tried first |
| S8 a server's text on screen | No server text; typed names limited and cleaned |
| S9 to S12 list requests | Not built; the rules are kept in section 8 |
| S13 models that may not see | Typed and failed names never count at once |
| S14 "Go back" undoes too much | Only provider, checker, addresses, 3.8 |
| S15 the key field opens by itself | Only on a press; closes on deactivation, 3.5 |
| S16 the search field's hotkey | No search field |
| S17 "Not in use yet" shown as "Saved" | Three kinds of note, `String` labels |
| S18 the receiver sentence is squeezed | The strip has the full width, 3.1 |
| S19 order and store | The note says the key was saved; key answers kept |
| S20 Anthropic as checker | Off until A, B and E, section 4 |
| S21 tests that must change | Named in FM 3 and FM 4; none loosened |
| S22 scrolling breaks click areas | Nothing scrolls |
| S23 "no light while live" in settings | The process-wide flags, 5.8 |
| S24 borrow panics | The draw order and wake rule, 5.8 |
| S25 lost graphics card | One struct of device caches, with a test |
| S26 one thread | One clock, one sheet at a time, still for the question and the microphone |
| S27 the resting light | Decision 12; `TrackMouseEvent` |
| S28 timers left running | `MOVE` stops on hide, restyle, destroy; tested |
| S29 text without its field | Fields and areas are always `steady` |
| S30 guarded pages named too narrowly | Derived, section 6 |
| S31 battery saver wipes a key | The notice only works out `Calm` |
| S32 first frame and rest | `dt = 0` after sleep; two rest thresholds |
| S33 150 % | 2 units at most; end values snap |
| S34 wave and springs | Springs go to their goals when a wave starts |
