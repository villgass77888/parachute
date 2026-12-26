# Parachute for Windows: the new look ("Canopy glass")

> **Newer:** colours, the light in and around a card, corner radii, the sizes of titles and
> the frame of the settings are those of `docs/windows-flow-motion-plan.md`, section 5, and of
> `assets/parachute/tokens.json`. Where this file says otherwise, they are right.

Written on 25 December 2026. This is a design and a build plan. Nothing in
it is built yet. Read `CLAUDE.md`, `docs/windows-progress.md` and
`docs/windows-phase1-plan.md` first: their rules hold here too.

The pictures and the page that made them are local notes, not committed:
`.scratch\design\overview.png` (look at this one first), one PNG for each
surface (`ask-idle.png`, `consent.png`, ..., each also as `-light.png`), and
`.scratch\design\mock.html`. Open the page in Edge with
`?s=ask-idle&theme=light&glass=live&compact=1` to see one surface; the
comment at its top lists the choices. Where this text and a picture differ,
this text is right.

Words used here:

- **Card**: the rounded dark sheet that is the window.
- **Frost**: the look of the card (tint, soft light, fine grain).
- **Painted frost**: frost that Parachute paints itself. It does not show
  what is behind the window.
- **Live blur**: the card also shows a blurred picture of what is behind it.
- **Unit**: one pixel at 100 % scale (96 DPI). Every size below is in units
  and is multiplied by the screen's scale, as `theme::scale` does today
  (`clients/windows-app/src/theme.rs:133-135`).

All code paths below are under `clients/windows-app/` unless they start
with another folder. Line numbers are those of commit `73ae025`. While this
was written, another session had voice work open in the same folder that
was not committed (`src/settings.rs` and `src/lib.rs` among others), so in
those files the lines may have moved by now.

---

## 1. The idea in one minute

A dark, emerald-tinted frosted card with a large radius floats on the
desktop. A soft emerald light leaks from behind its top-left corner. Inside:
one clear title, roomy rows (a tinted icon tile, a title, a grey line under
it), quiet pill-shaped buttons, and **one** bright green button for the main
action. Orange (ember) appears only while Parachute is live: listening or
working. Then the light behind the card turns warm too, so "it is doing
something" can be seen from across the room. Words always say the same
thing as the colour.

Three choices carry the design:

1. **The frost is painted by Parachute, on every PC.** Direct2D paints the
   tint, the light, the grain, the edge and the shadow. It looks the same on
   Windows 10 and 11, with transparency effects off, on battery saver and
   when the window is not the active one. Live blur is an extra for later
   (section 8.6) and needs a check on a real desktop before it is promised.
2. **Windows' own controls stay underneath as the "skeleton".** Text fields
   are real edit controls. Buttons, switches and choices are real button
   controls that Parachute paints over. So Tab, Enter, Esc, screen readers
   and every safety rule that hangs on a real button press keep working.
3. **Safety text gets the best place, not the smallest type.** Who receives
   data, what the mode does and how to stop are in normal text colour on
   their own strip, never in a tooltip and never below a fold.

Why not the tilted, fanned cards of reference pictures 1 and 2: tilted text
is harder to read and a tilted button has no honest click area. Their
material (frost, glow, white icon tiles, a nested inner card) is used; their
perspective is not.

---

## 2. Decisions for the owner

Each has a recommendation. Until the owner answers, the recommendation is
what the briefs in section 12 assume.

| # | Decision | Recommended | Why, and what the other answer costs |
|---|---|---|---|
| U1 | Dark look first | **Yes. Dark is the default. Settings, General gets "Look: Dark / Light / As Windows".** | The plan says "Light theme only in Phase 1" (`docs/windows-phase1-plan.md`, "The look") and so does `assets/parachute/tokens.json` (`about`). This design changes that. Dark frost keeps text readable over any wallpaper more easily. "As Windows" as default would give a light-mode PC the light card first. |
| U2 | Painted frost everywhere, live blur later | **Yes.** | Microsoft's own frosted backdrop needs Windows 11 build 22621, cannot be tinted or shaped by the app, only rounds corners a little, and turns into a solid colour when the window is not active (sources in section 8.6). The question window is never active (`src/win/pill.rs:84`). So it cannot be the base of the look. |
| U3 | No undocumented Windows calls for blur | **Never use them.** | `SetWindowCompositionAttribute` gives blur on Windows 10, but Microsoft does not document it and may change it. Windows 10 gets painted frost. |
| U4 | Lists become rows, check boxes become switches | **Yes.** | The plan says "Text fields, lists and check boxes stay standard controls". Fields stay real edit controls. A drop-down list cannot be styled dark without undocumented calls, and its drop-down is a separate desktop window that the code must keep out of captures by hand (`src/win/controls.rs:295-301`). Rows and segments built on real radio and check-box controls are still standard controls for the keyboard and for screen readers. |
| U5 | Settings: a side list, window 760 x 560 | **Yes.** | Today five tabs of 88 units sit in a 560-unit window (`src/win/settings_window.rs:45-46`, `:273`). Voice and Memory make seven. On a small screen the side list shrinks to icons (section 6.6). |
| U6 | A second, click-through "light" window around each card | **Yes, if probe P3 passes. Otherwise no outer light and no outer shadow.** | The soft light and the shadow lie outside the card. A window cannot let clicks through only in its transparent parts to other apps, so the light gets its own click-through window, built like the overlay's (`src/win/overlay.rs:502-520`). |
| U7 | Ember also means "the microphone is on" | **Yes.** | `tokens.json` says ember is "Only for live or active". An open microphone is the most "live" thing the app does. It is still never on a button that says yes. |
| U8 | The tray menu stays Windows' own menu | **Yes, for now.** | A painted menu is a new window with its own keyboard and screen-reader work. Low value. Its words do not change (`src/shell.rs:646-681`). |
| U9 | New and changed words (section 9) | **Yes to the list as written.** | No consent sentence changes. New words are marked "new". |
| U10 | "You asked: ..." in the working state | **Yes.** | The ask box clears the field when a request is sent (`src/win/ask_box.rs:205-209`) and the view has no request text (`src/ask_box.rs:13-26`). The shell keeps the text while the task runs (`src/shell.rs:175-178`), so showing it needs one new field in the view. It is shown only in Parachute's own window, which is in no capture. |
| U11 | A screen reader may read the question before a risky step | **Yes: the window's name becomes the title plus the summary.** | Today only "Parachute asks" is exposed (`src/win/pill.rs:82`); the text is painted. Reading it changes no rule: a yes still needs a real click. |
| U12 | Voice and memory surfaces | **Design here, behaviour in `docs/windows-voice-memory-plan.md`.** | Where the two files differ on behaviour or on fixed words, that file is right. |
| U13 | The wave (7.1), and a switch for it | **Yes. Settings, General gets the switch "Moving light" (first called "Wave of light"), on by default.** | It is the first motion that hides text for a moment (at most 1.06 s at one place). Windows' own "animation effects" switch turns it off too. Without the switch a user who dislikes it has to turn off all animations in Windows. |
| U14 | Buttons wait until they are sharp | **Yes.** | During the wave the picture is behind the controls. Without the wait a press could land on a button that is not drawn yet. With it, Send, Copy and Retry do not answer for 0.8 to 1.06 s after a change. Stop never waits. |

---

## 3. What exists today (checked in the code)

| Fact | Where |
|---|---|
| The app's windows are painted with GDI: a memory bitmap, `FillRect`, `RoundRect`, `DrawTextW`, then `BitBlt` | `src/win/paint.rs:135-193`, `:272-294` |
| Fonts are GDI fonts made with `CreateFontW`, four sizes | `src/win/paint.rs:86-119` |
| Text, buttons, fields, lists and check boxes are Windows controls (`STATIC`, `BUTTON`, `EDIT`, `COMBOBOX`); buttons are owner-drawn | `src/win/controls.rs:1-2`, `:174`, `:180`, `:190`, `:229`, `:276`, `:309` |
| Tab, Enter and Esc come from `IsDialogMessageW` | `src/win/controls.rs:466-476` |
| Only the drawing overlay uses Direct2D, DirectWrite, a swap chain with see-through pixels and DirectComposition | `src/win/overlay.rs:522-600` |
| The overlay falls back from the graphics card to WARP (software) | `src/win/overlay.rs:475-499` |
| The overlay already reads "show animations in Windows" | `src/win/overlay.rs:397-416` |
| High contrast swaps every colour for the system's | `src/win/paint.rs:23-50`, `src/theme.rs:167-185` |
| Every top-level window is made by one function that sets `WDA_EXCLUDEFROMCAPTURE` and reads it back; a window that is not excluded is not shown while a task captures | `src/win/window.rs:61-88`, `:188-203`, `src/lib.rs:59-61` |
| The pinned `windows` crate already has the Direct2D, DirectWrite, DirectComposition, Dxgi and Accessibility features switched on | `Cargo.toml:25-50` |
| `windows-implement` is already in the lock file, so `#[implement]` adds no package | `clients/Cargo.lock:1439` |
| Colours and sizes come from `assets/parachute/tokens.json` at build time. `emerald_bright` is in the file but is not read. `space` must have exactly five sizes and a test pins them | `src/theme.rs:8`, `:45-69`, `:68`, `:212` |
| A test checks 4.5:1 for every text on every fill | `src/theme.rs:226-246` |
| Sizes today: ask box 400 wide, 16 margin, 12 from the screen edge, answer at most 220 high | `src/win/ask_box.rs:38-43` |
| Consent window 480 x 440, grows with its text; buttons 104 x 34 | `src/win/pages.rs:36-38`, `:169` |
| Question window 420 wide, 24 from the top of the screen, buttons 34 high, bar 4 high | `src/win/pill.rs:33-38` |
| Settings 560 x 500, five pages | `src/win/settings_window.rs:45-46`, `:98-104` |
| Window styles: ask box `WS_POPUP, WS_CAPTION, WS_SYSMENU, WS_CLIPCHILDREN` with `WS_EX_TOPMOST, WS_EX_TOOLWINDOW`; consent and settings the same style, no extended style; question `WS_POPUP` with `WS_EX_NOACTIVATE, WS_EX_TOPMOST, WS_EX_TOOLWINDOW` | `src/win/ask_box.rs:36`, `:141`; `src/win/pages.rs:34`, `:90`; `src/win/settings_window.rs:43`; `src/win/pill.rs:83-84` |
| "I agree" does not count in the first 0.7 s after its page appeared; the clock starts when the page is laid out | `src/first_run.rs:20`, `:103-106`; `src/win/pages.rs:197`, `:221-228` |
| On the page with "I agree", the keyboard starts on "Not now" | `src/first_run.rs:265`; `src/win/pages.rs:136-139` |
| The question's two buttons are painted, not controls. A yes needs: not the agent's mark, the button really down, a press the input hooks saw at most 0.5 s ago, and 0.5 s on screen | `src/win/pill.rs:1-3`, `:277-312`; `src/pill.rs:15-17`, `:117-143`; `clients/core/src/confirm.rs:15` |
| The question never takes the keyboard | `src/win/pill.rs:84`, `:387` |
| The tests ask the question window where its buttons are | `src/win/pill.rs:120-133` |
| The ask box tells the shell whether the agent made a press; all but Send and Stop are dropped then | `src/win/ask_box.rs:229-233`, `:495-519` |
| Drive cannot be chosen in the ask box | `src/win/ask_box.rs:476-480` |
| The ask box remembers that the user moved it | `src/win/ask_box.rs:598`, `:290-317` |
| What the ask box says comes from the shell | `src/shell.rs:699-727`, `:740-756` |
| The tray menu is `TrackPopupMenu`; the app finds the menu window to keep it out of captures | `src/win/tray.rs:148`; `src/win/app.rs:157` |
| The app is per-monitor DPI aware (version 2) | `parachute-app.manifest` |
| Speech is off: "Off. Talking to Parachute comes later." | `src/win/settings_window.rs:337`; `src/settings.rs:77` |

So the frost is not a new colour set. It needs a new painter for the app's
windows. The overlay shows that the painter's parts already work in this
program on this PC, in a window that is in no capture.

---

## 4. Tokens

They go into `assets/parachute/tokens.json` under a new key `glass`. The old
keys stay until the last window has moved (section 12), so no test breaks on
the way. `theme.rs` reads hex colours as `#RRGGBB` only (`src/theme.rs:14-18`),
so every see-through value is a colour plus a separate whole number in
percent.

### 4.1 Colours

`over white / over black` is how the colour is used: a see-through white on
the dark card, a see-through ink on the light card.

| Token | Dark | Light | Use |
|---|---|---|---|
| `tint` | `#0B1512` | `#F6FBF8` | The card's fill |
| `text` | `#F3F7F5` | `#10231B` | Titles, body, safety lines |
| `muted` | `#C4CFC9` | `#44594F` | Sub-lines, captions, placeholders |
| `emerald_text` | `#7EEBC0` | `#065F46` | "Saved", ticks, icon ink in tiles |
| `ember_text` | `#F9C4B2` | `#712B13` | Words about live things, waveform |
| `waiting_text` | `#F5CB8E` | `#7A4708` | The question's icon |
| `stopped_text` | `#FAC3C3` | `#982727` | Stopped, refused, failed |
| `primary` / `primary_ink` | `#34D399` / `#052E22` | `#047857` / `#FFFFFF` | The one main button |
| `ember` | `#E8693C` | `#D85A30` | Live dot, countdown bar, listening ring |
| `well` | `#0A120F` | `#FFFFFF` | Behind typed text. Always solid |
| `well_line` | white 11 % | `#A9C7B8` | Around a well |
| `panel` | white 5 % | white 55 % | Inner card, strips |
| `panel_strong` | white 9 % | white 85 % | Selected side-list entry, selected segment (dark). Light selected segment: `#D1FAE5` with `#064E3B` text |
| `line` | white 8 % | ink 9 % | Hairlines between rows |
| `quiet` / `quiet_line` | white 6 % / white 12 % | white 60 % / ink 14 % | Quiet buttons, chips, key caps |
| `tile` / `tile_ink` | `#34D399` at 14 % / `#7EEBC0` | `#D1FAE5` / `#047857` | Icon tiles |
| `tile_wait` | `#F2C078` at 16 % | `#FBEBD0` | The question's tile |
| `tile_stop` | `#F5A3A3` at 14 % | `#FBE3E3` | A row with a problem |
| `tile_plain` | white 7 % | ink 6 % | A row that is not available |
| `edge` / `edge_top` | white 9 % / white 26 % | ink 10 % / white 90 % | The card's inner 1-unit line, and its top line |
| `rim` | `#6EE7B7` at 95 %, then 22 %, then nothing | `#047857` at 55 %, then 12 %, then nothing | A 1.5-unit line on the card's edge, lit from the top-left: the three stops are at 0 %, 20 % and 44 % along the diagonal from the top-left corner to the bottom-right |
| `dash` | white 16 % | ink 14 % | Step dashes not reached yet |
| `focus` | `#7EEBC0` | `#047857` | Keyboard focus ring |

Ember rules stay as in `tokens.json`: only for live things, never on a
button that says yes. Colour never carries meaning alone: every state also
has a word or a mark.

### 4.2 The frost

| Token | Dark | Light | Meaning |
|---|---|---|---|
| `tint_alpha_painted` | 100 | 100 | Painted frost is not see-through. At 97 % a white window behind it showed through as sharp ghost text in the mock, so it is 100 |
| `tint_alpha_live` | 80 | 80 | Only with live blur |
| `scrim` | backdrop x 0.30 | 0.70 + backdrop x 0.30 | Only with live blur: limits how bright (dark look) or dark (light look) the picture behind can get, before the tint |
| `blur_sigma` | 36 | 36 | Only with live blur. Standard deviation |
| `saturation` | 1.5 | 1.4 | Only with live blur |
| `leak` | `#34D399` at 24 % (16 % with live blur) | `#34D399` at 14 % (12 % with live blur) | Light inside the card: a radial fade, centre at the card's top-left corner, radius x 90 % of the width, radius y 70 % of the height, gone at 62 % of the radius. These are the highest values that keep every text at 4.5:1 (section 10); do not raise them without the test |
| `leak_live` | `#E8693C` at 13 % | same | Added while live: centre bottom-right, 70 % x 55 %, gone at 64 % |
| `sheen` | white 4.5 % | white 50 % | A top-down fade over the top 34 % of the card |
| `grain` | 5 % | 3.5 % | A 128 x 128 tile of grey noise, repeated |
| `shadow_1` | black 62 %, down 30, blur sigma 35, pulled in 12 | `#063C2D` 35 %, down 30, sigma 35, in 14 | Far shadow, in the light window |
| `shadow_2` | black 35 %, down 10, sigma 12, in 6 | `#063C2D` 18 %, down 10, sigma 12, in 8 | Near shadow |
| `halo_alpha` | 80 | 50 | The whole light window |
| `halo_sigma` | 32 | 32 | Blur of the light shapes |

The light behind the card ("halo"), in a box 72 units larger than the card
on each side (so 100 % width = card width + 144):

1. An ellipse, `#34D399` at 95 %, centre at 18 % / 14 % of the box, radii
   40 % / 30 %, fading to nothing at 72 %.
2. An ellipse, `#D1FAE5` at 45 %, centre 8 % / 36 %, radii 26 % / 24 %.
3. An ellipse, `#34D399` at 45 %, centre 46 % / 8 %, radii 30 % / 16 %.
4. A beam: a rounded bar 64 % wide and 72 high, at left 0, top 24 %, turned
   32 degrees up to the right around the point 18 % along it; filled left to
   right: nothing, `#6EE7B7` at 90 % (30 % along), `#D1FAE5` at 75 % (58 %),
   nothing.
5. While live: an ellipse, `#E8693C` at 70 %, 36 % x 30 %, 6 % from the
   right and 8 % from the bottom.

All of it is blurred with sigma 32 and shown at `halo_alpha`. Nothing of it
is painted inside the card's own shape. The question window uses half the
`halo_alpha`.

The colours of the wave (7.1) are the group `wave` under `glass`; its warm fringe
is `ember`.

### 4.3 Radii, lines, spacing

| Token | Units |
|---|---|
| Card radius | 28 (question 24; in compact 22; listening mark: half its height) |
| Inner panel | 20 (strips 16) |
| Field, segment bar | 14 (segment inside 10); the ask field 18 |
| Icon tile | 40 x 40 radius 12; small 32 x 32 radius 10; hero 56 x 56 radius 16 |
| Button | height 40, radius 20, side padding 20, gap to an icon 8; small: 32, 16, 14 |
| Icon button | 36 x 36 radius 12; small 32 x 32 radius 10 |
| Chip | height 24, radius 12, side padding 10 |
| Key cap | height 22, radius 6, side padding 6, at least 24 wide |
| Switch | 44 x 24, knob 18, 3 from the edge |
| Step dash | 28 x 4, radius 2, 8 apart |
| Lines | 1 unit, never thinner than 1 pixel |
| Focus ring | 2 units, 2 units outside the control, same radius plus 2 |

Spacing scale: **4, 8, 12, 16, 20, 24, 28, 32**. Rules:

- Card padding: consent 28 top and bottom, 32 sides. Ask box 20 / 24.
  Question 20 top, 24 sides and bottom. Settings: side list 20 / 12, page
  24 top, 32 sides.
- Title to sub-line 4 to 8. Sub-line to content 16 to 24. Between groups 24.
  Label to its group 8. Between rows inside a panel: a line, no gap.
- A row is at least 60 high (10 above and below); in a panel 52 to 56.
  Tile to text 16 (12 for small tiles).
- Buttons in a row are 8 apart. The main button is the right-most.

### 4.4 Type

Font family: "Segoe UI Variable Display" for 20 units and more, "Segoe UI
Variable Text" below, on Windows 11. If DirectWrite's system collection has
no such family (`IDWriteFontCollection::FindFamilyName`), use "Segoe UI"
(Windows 10). Typed text in fields is "Segoe UI" on both, because the edit
control draws it with GDI.

| Style | Size / line height | Weight | Extra | Use |
|---|---|---|---|---|
| Display | 26 / 32 | 600 | tracking -0.2 | "Welcome" |
| Title | 22 / 28 | 600 | tracking -0.1 | A window's or page's title |
| Heading | 15 / 20 | 600 | | Row titles, the app's name, the question's title |
| Body | 14 / 20 | 400 | | Text to read; the question's summary; answers |
| Field | 15 / 22 | 400 | | The ask field. Other fields 14 / 20 |
| Sub | 13 / 18 | 400 | `muted`, or `text` on safety strips | Row sub-lines, mode meaning, who receives |
| Caption | 12 / 16 | 400 | `muted` | Hints, countdown, "Learned 3 days ago" |
| Label | 12 / 16 | 600 | `muted`, tracking +0.3 | Group names |
| Button | 14 / 20 (small 13 / 18) | 600 | | Buttons, segments 13 / 18 |

No text is smaller than 12. Body text moves from 13 (`tokens.json`,
`font.body`) to 14.

### 4.5 Icons

Font "Segoe Fluent Icons" (Windows 11), else "Segoe MDL2 Assets" (Windows
10). Both are part of Windows; no file is shipped. The code points below are
the same in both fonts and were seen to draw in the mock on Windows 11.
**On Windows 10 they must be looked at once** (section 13). Size: 18 in a
40 tile, 15 in a 32 tile, 14 in buttons and icon buttons.

| Meaning | Code | Meaning | Code |
|---|---|---|---|
| Dry-run, sharing, "who receives" (eye) | E890 | Close | E8BB |
| Background, one app (window) | E737 | Settings, General (gear) | E713 |
| Guide (pointing hand) | E7C9 | Microphone | E720 |
| Drive (mouse) | E962 | Mute | E74F |
| Lock ("not available", consent) | E72E | Send (arrow up) | E74A |
| Company (globe) | E774 | Next (arrow right) | E72A |
| Safety (shield) | EA18 | Opens something (chevron) | E76C |
| Key | E8D7 | Stop | E71A |
| Model (robot) | E99A | Copy | E8C8 |
| Memory (bulb) | EA80 | Delete | E74D |
| Shortcut (lightning) | E945 | Edit | E70F |
| App (list) | E71D | Pin / pinned | E718 / E840 |
| Person (about you) | E77B | | |
| The question (warning triangle) | E7BA | Tick | E73E |

The Parachute mark is `assets/parachute/parachute.svg`, drawn as Direct2D
geometry (a rounded square `#047857`, radius 15 of 64, the white canopy and
lines), at 28 in headers and 56 on the welcome page.

---

## 5. Parts

Each part is painted by Parachute at the place of a real control (section
8.3). "Control" names the Windows control underneath.

| Part | Control | Normal | Pointer over | Pressed | Keyboard focus | Cannot be used |
|---|---|---|---|---|---|---|
| Main button | `BUTTON`, owner-drawn | `primary` fill, `primary_ink` text | 8 % white over it | 8 % black over it, text 1 down | focus ring | `panel` fill, `muted` text |
| Quiet button | same | `quiet` fill, `quiet_line` inside line, `text` | `panel_strong` fill | `panel` fill, 1 down | focus ring | 55 % opacity |
| Icon button | same; its name is a word ("Close") | no fill, `muted` icon | `quiet` fill, `text` icon | `panel` | focus ring | 55 % |
| Field | `EDIT` (section 8.3) in a `well` | `well_line` 1 | same | | line becomes `focus` 2 | `muted` text |
| Segments | radio `BUTTON`s in one group | bar: `well` with `well_line`; chosen: `panel_strong` plate with `quiet_line`; others `muted` text | `quiet` plate | | ring around the segment | 55 %, with a lock icon when it cannot be chosen |
| Switch | check-box `BUTTON` | off: `quiet` track, `muted` knob left; on: `primary` track, `primary_ink` knob right | lighter track | | ring around the track | 55 % |
| Row | none (text), or a quiet button at its right end | tile, Heading, Sub | | | | |
| Chip | none (text) | `quiet` fill, `muted` text; "on" chip: `tile` fill, `tile_ink` text | | | | |
| Filter chip | radio `BUTTON` | as chip | `panel_strong` | | focus ring | |
| Step dashes | none; the window title says "step 2 of 4" | reached: `primary`; not yet: `dash` | | | | |

"Cannot be used" at 55 % or 60 % opacity is for controls only (a disabled
control needs no 4.5:1). Text that informs is never dimmed with opacity: it
uses `muted`, which passes. A segment that cannot be chosen is at 60 %.

The live dot is 8 across, `ember`, with a 4-unit ring of `ember` at 22 %.
The ready dot is `emerald_text`, no ring.

---

## 6. Surfaces

Every surface follows the frost recipe of section 8. Heights are what the
mock measured at 100 %.

**Compact rule (all surfaces):** a surface uses its compact measures when
its normal height plus 24 is more than the height of the work area (the
screen without the taskbar) in units. Compact: card radius 22; gaps of 24
and 28 become 10, gaps of 16 and 20 become 8, 12 becomes 6; buttons 36 high;
hero tiles and the ask box's title are not shown. If a surface still does
not fit, its content scrolls between its fixed header and its fixed row of
buttons, and Tab scrolls the control with the keyboard into view. Checked in
the mock: on 1024 x 768 at 100 % every surface fits without compact; on
1920 x 1080 at 150 % too; on 1024 x 768 at 150 % (683 x 464 units of work
area) welcome, consent, the answer and settings fit in compact.

### 6.1 The ask box (`src/win/ask_box.rs`)

440 wide (today 400). Place and moving are unchanged: 12 from the tray
corner (`src/ask_box.rs:99-111`), or where the user put it. The title bar
goes; the top 56 units of the card answer `HTCAPTION` to `WM_NCHITTEST`, so
dragging and `WM_EXITSIZEMOVE` (`src/win/ask_box.rs:598`) work as before.

From the top, with the gap after each:

| Part | Size | Gap after |
|---|---|---|
| Header: mark 28, "Parachute" (Heading), state chip, Settings icon button, Close icon button | 36 high | 20 |
| Title "What should Parachute do?" (Title) | 28 | 12 |
| Ask field: a well 56 high, radius 18, text from 18 left; inside at the right a microphone icon button (once voice exists) and the round Send button, 40 across, `primary`, arrow up | 56 | 16 |
| Mode segments: Dry-run, Background, Guide, Drive. Drive is shown off with a lock and cannot be chosen (as today) | 40 | 12 |
| What the mode does (Sub, `muted`) | 18 or 36 | 16 |
| Who-receives strip: panel radius 16, padding 12 / 16, eye tile 32, the sentence in Sub size and `text` colour | 56 or more | 16 |
| Foot: state sentence (Caption) left; shortcut as key caps and "opens this box" right | 22 | |

Height when idle: 388.

The order of the controls for Tab and for screen readers stays as today's
`plan` makes them (`src/win/ask_box.rs:320-429`): title, field, Send, mode,
Settings, meaning, who, state, Stop, answer, Copy, problem, Retry, shortcut.
Close is new and comes last.

States:

| State | What changes |
|---|---|
| Ready | Chip: green dot and the word from the shell ("Ready", "Done" or "Stopped": `src/shell.rs:598-602`, `:717`). Field has the keyboard, with a `focus` line |
| Working | Chip: live dot, "Working". Title is the state sentence ("Working on your request", "Starting Parachute's brain", "Waiting for your answer", "Stopping": `src/shell.rs:710-715`). Send is gone and the field is full width, as today (`src/win/ask_box.rs:346-351`); its placeholder is "One request at a time", because a request sent now is refused with "A request is still running. Stop it first." (`src/shell.rs:212`, `:482-483`). A panel "You asked" shows the request (U10). Height 444. The mode is a chip, not segments (as today, `:354-356`). Foot: key caps "Esc Esc stops it too" left, quiet button "Stop" with the stop icon right. A 3-unit ember line moves along the card's top edge. The light turns warm. Reminder: in a mode that works in windows the box hides while the task runs (`README.md`, "The ask box"); this state is seen in Dry-run and Guide, or when the user opens the box in between |
| Answer | Below the who strip: label "Parachute says" left and the state sentence right; then the answer in a well (radius 20, padding 16 / 18, Body, at most 220 high, then it scrolls; a real read-only edit control so it can be selected and copied, as today `src/win/controls.rs:216-235`); foot: key caps left, small quiet button "Copy" (then "Copied") right. Height 530 with a three-line answer, at most about 700. The answer's scroll bar is painted by the card (section 8.3) |
| Problem | Under the answer, or in its place: a row with a `tile_stop` tile, the problem in `stopped_text`, and the small quiet button "Retry" when the shell offers it (`src/win/ask_box.rs:409-422`) |
| No model yet | The state sentence "No model yet. Choose Settings to pick one." (`src/shell.rs:716`) is shown as a row with a quiet button "Settings" at its right end, in place of the who strip's neighbour; Send stays |
| Listening | Section 6.4 |

### 6.2 The question before a risky step (`src/win/pill.rs`)

460 wide (today 420), 24 below the top of the work area, centred, as today
(`src/win/pill.rs:172-173`). Card radius 24. No keyboard, no controls: the
two buttons stay painted shapes with rectangular click areas, and
`pill::buttons()` returns those rectangles as today.

| Part | Size | Gap after |
|---|---|---|
| Row: `tile_wait` tile 40 with the warning icon; 16; title "Parachute asks before it does this" (Heading) and, 4 below, the summary (Body, `text`, wraps, all of what `pill::readable` gives) | at least 44 | 20 |
| Row: countdown sentence (Sub, `muted`) left; quiet "Cancel" and main "Do it now" right, 8 apart, 40 high | 40 | 24 to the card's edge |
| Bar: 4 high along the bottom edge, inside the card's shape; track `line`, the part left in `ember` | 4 | |

Height with a one-line summary: 148. "Do it now" is `primary` green,
never ember. The countdown sentence and the bar keep today's meaning
(`src/win/pill.rs:353-365`). While the pointer rests on the card the bar
stands still and the sentence is "Waiting while you point here".

### 6.3 First run and consent (`src/win/pages.rs`)

480 wide, centred on the screen with the pointer, as today. The title bar
goes; the top 56 units drag the window; Esc, Alt+F4 and "Not now" all mean
no, as today (`src/win/pages.rs:284-289`).

Every page:

| Part | Size | Gap after |
|---|---|---|
| Step dashes, centred. Four at the first run (What, Shares, Stopping, Checks). None when the window only asks about a new company | 4 | 24 |
| Hero: the mark (welcome) or a tile 56 with the page's icon (lock, stop, tick) | 56 | 16 |
| Title, centred (Display on the welcome page, Title on the others) | 28 to 32 | 8 |
| Lead text, centred, at most 380 wide (Body, `muted`) | | 16 to 24 |
| The page's rows (below) | | 12 to 24 |
| Buttons: "Not now" left; "Back" and the main button right. 40 high | 40 | 28 to the edge |

The words are exactly those of `src/first_run.rs:156-267`. The blocks map
like this: the first Title block is the title; a Body block right after the
title is the lead; each Heading block with the Body block after it is one
row (Heading, Sub); a Muted block is a centred caption; a Problem block is
a row with a `tile_stop` tile and `stopped_text`.

- **Welcome** (`Page::What`): four rows, one for each mode, with the icons
  of section 4.5. The Drive row uses `tile_plain`; its words stay "Drive (not available yet)". **The rows are text,
  not buttons**: nothing can be chosen here. Then the caption "It starts in
  Dry-run.". Height 632. The Drive row's title is in `muted`, not dimmed.
- **What is shared** (`Page::Shares`): the label "Who receives it" and a
  panel with one row for each company (globe tile 32, the name in Heading,
  and a chip "new" in `tile` colours where the code adds " (new)"). With no
  company the heading reads "Who receives it: nobody yet" and the panel
  holds the sentence under it. Then the caption about their own terms. Then
  a line with a shield icon and, in Sub size and `text` colour, "Nothing is
  captured or sent before you agree.". Buttons: "Not now" (it has the
  keyboard and shows the focus ring), "Back" at the first run, "I agree"
  (main). Height 550 with two companies.
- **How to stop it** (`Page::Stopping`): three rows. The first has the key
  caps "Esc" "Esc" at its right end.
- **Can this computer do it?** (`Page::Checks`): one row for each line;
  good lines have a `tile` tile with a tick, bad lines a `tile_stop` tile.
  While it checks: the lead "Checking...". One button, "Done".

Rules that keep the consent as strong as it is:

1. **The list of companies is never below a fold next to "I agree".** If
   the page must scroll (compact and still too high), the label, the panel
   with the companies and the "Nothing is captured..." line do not scroll:
   they stay fixed right above the buttons, and only the lead text scrolls.
2. The 0.7 s guard, the page counter and the posted press stay as they are
   (`src/first_run.rs:103-106`; `src/win/pages.rs:196-197`, `:221-228`,
   `:290-293`). The page fades in (section 7) but nothing moves, so a
   button is never under the pointer by surprise.
3. "I agree" looks the same in its first 0.7 s. A press then does nothing,
   as today.
4. No "Skip". No way to "I agree" other than its own page.

### 6.4 Voice (with `docs/windows-voice-memory-plan.md`)

That plan fixes the behaviour and the words of each state: "Starting
microphone", "Listening", "Transcribing", "Heard: ...", and the blocked
reasons (its sections 3.2 and 3.9). This section only gives them a look.

Three facts from that plan shape the look:

- With push to talk, **no audio leaves the app until the keys are let go**
  (its section 3.4). So the hint "Nothing is sent until you let go" is true
  there, and only there.
- With a speech company, **no words can be shown while the user speaks**:
  the heard text comes once, after letting go, as "Heard: ..." (its section
  3.6). Words that grow while speaking exist only with speech on this PC or
  in Live mode, in later steps. The look has a place for both.
- **The voice goes to the speech company of the voice consent**, which may
  be another company than the one that plans (its section 3.10). The
  who-receives strip must name both, each with what it gets.

**In the ask box** (click the microphone, or hold the talk shortcut while
the box is open). Height 450.

- Chip: live dot and the state word. Title: the state word.
- The ask field becomes the listening well: radius 18, a 2-unit `ember`
  line, padding 16 / 18. First row: the orb (40 across, an ember ball with a
  6-unit ring of `ember` at 18 % and a soft ember glow, microphone icon in
  white), the level as 44 bars (3 wide, 3 apart, `ember_text`, at most 32
  high), the time as "0:06" (Caption). 12 below, one line in Field size:
  - Listening, speech company: "What Parachute heard shows here when you
    let go." in `muted`.
  - Listening, speech on this PC or Live mode: the words so far; sure words
    in `text`, words that may still change in `muted`.
  - Transcribing: "Transcribing" in `muted`; the bars are still and the
    orb's ring is gone (the microphone is closed).
  - Heard: "Heard: open my budget sheet ..." in `text`.
  - Blocked: the reason in `stopped_text`, and where the plan names one, a
    small quiet button (for example "Open Windows' microphone settings").
- Under it, 12 below: small quiet buttons "Mute" and "Cancel" left; the hint
  right: "Let go of the keys to send" for the shortcut, "Click the
  microphone again to send" for the button.
- The who strip has two sentences, from the code that knows the recipients:
  the voice one first ("Your voice goes to OpenAI to become text." or "Your
  voice stays on this PC."), then today's sentence. Both in `text` colour.
- The foot, push to talk only: "The microphone is on. Nothing is sent until
  you let go."
- The light is warm (ember) exactly as long as the microphone is open.

**As built** (branch `windows/ui-12-listening`): 41 bars, because the time
keeps its room; the line under them in Body size, so that it is one line.
"Done" is a button beside "Cancel" and is there only when a button began it:
while the keys are held no button has the keyboard, so that letting go of Space
presses nothing. The mode is said but cannot be changed while the user speaks.
No "Mute" yet, as in the mark. "Transcribing" and "Heard" are the title and the
answer of the working box, as before.

**The listening mark** (the plan's rule V-1: the microphone is open only
while this is on screen). A small card, 400 x 56, radius 28, bottom centre
of the work area, 24 above the taskbar. Like the question it never takes
the keyboard, is above other windows and is in no capture. From the left,
12 apart: orb 32, the state word (Heading), the level as 30 bars, a small
icon button "Mute", a small icon button "Stop listening". It is shown
whenever the microphone is open, also while the ask box shows its own
listening state. When it shows "Transcribing" or "Heard: ..." it grows to
at most 520 wide and the words take the place of the bars; it leaves 2 s
after "Heard" unless hands-free keeps it.

**As built** (branch `windows/ui-10-mark`): the state word and under it how
to finish ("Let go to send" or "Press Done to send"), the bars, and one
button, "Stop listening". Before the microphone is open the orb is grey,
without a ring, and there are no bars. "Mute" comes with hands-free: with
push to talk there is nothing to mute. "Transcribing" and "Heard" are said
in the ask box, not here, because the mark goes when the microphone does.

**Hands-free** (that plan's section 3.5; off by default; a later step). The
mark is the main surface then, because the ask box is usually closed:

| State | The mark shows |
|---|---|
| Listening | "Listening (hands-free)", the bars, Mute, Stop listening. The orb's ring is on for as long as the microphone is open |
| Heard, about to start | The mark grows to 520 x 88. First line: "Heard: ..." (Body, up to two lines). Second line: "Starts in 2 s" (Caption) left and a small quiet button "Cancel" right. A 3-unit `ember` bar along the bottom runs out in the 2 s. There is **no** "Start now" button: waiting is the only yes, and Esc, Stop, Cancel and the word "stop" are the no |
| Heard while sound was playing | "Heard while sound was playing" (Heading), the heard words under it, and two small buttons: quiet "Drop it" and quiet "Start it". "Start it" counts only from the user's own click or the talk shortcut; a press with the agent's mark is dropped, as everywhere. Neither is green: this is not the main action of anything |

Two things the look must never suggest: that a spoken word can answer the
question before a risky step (it cannot; the question has no microphone
sign, and pressing talk while it waits answers no), and that the microphone
is off when it is on (the mark cannot be minimised or moved off screen).

**Settings, Voice page:** rows in the pattern of section 6.6: a switch
"Talk to Parachute", which opens the plan's consent page before it turns
on; a row "Who hears your voice" with the company and a quiet button
"Change"; "Microphone" with the device's name and a level bar; the talk
shortcut as a field, like the two shortcuts in General today; later a row
"Hands-free" with its own consent page.

### 6.5 Memory (with `docs/windows-voice-memory-plan.md`, section 4.9)

A page of the settings window.

| Part | Details |
|---|---|
| Top | Title "Memory". Sub: "What Parachute learned, so it gets faster for you. It is kept on this computer." |
| Switches | Two panels side by side, 12 apart, each with a Heading, a Caption and a switch: "Use memory" ("A small part goes with each request.") and "Learn new things" ("Switch it off to pause learning."). Turning "Use memory" on goes through that plan's consent page first |
| Filter | Chips in one line, 6 apart: "All 9", "About you", "Apps", "Shortcuts", "Tasks and routines", "Preferences". They are one group of radio buttons |
| Groups | For each group that has entries: its Label, then one panel. Group names: About you (class `about`), Apps (`app`), Shortcuts and tricks (`shortcut` and `lesson`), Tasks and routines (`task`, and routines when they exist), Preferences (`preference`) |
| Entry row | Small tile with the group's icon; the entry (Body, wraps to two lines, then "..."); under it a Caption "Learned 3 days ago · used 5 times"; at the right: Pin (a chip "Pinned" when on, else an icon button), Edit, Delete as small icon buttons. They are always there, so the keyboard reaches them. A paused entry is at 62 % with a chip "Paused" |
| Edit | The row's text becomes a field with small buttons "Save" (main) and "Cancel", as a key is typed in on the Keys page |
| Add | A quiet button "Add something" at the end of each group opens the same field, empty |
| Delete | Asks in the row itself: "Delete this?" with "Delete" and "Keep" |
| Foot (fixed) | Left: "Kept in one file on this computer." Right: quiet buttons "Open the file" and "Forget everything". "Forget everything" turns the foot into a question, as "Delete all saved keys" does today (`src/win/settings_window.rs:421-430`): "Forget everything Parachute learned? This cannot be undone." with "Forget it all" and "Keep it". Neither is the main (green) button |
| What was sent | A quiet row above the foot's line when memory is used: "See what went with the last request" opens the exact text in a read-only well |
| Empty | The mark's tile, "Nothing learned yet", and "As you use Parachute it notes shortcuts and how you like things done." |

Pinned entries come first in their group. The pin is emerald, not ember:
nothing about it is live.

### 6.6 Settings (`src/win/settings_window.rs`)

760 x 560 (today 560 x 500), centred. A card with two parts:

- **Side list**, 208 wide, a 1-unit `line` at its right, a little darker
  than the card (black 10 % at the top to 18 % at the bottom; light look:
  white 35 %). Padding 20 / 12. Top: the mark 28 and "Settings" (Heading),
  18 below it the entries: Model, Keys, Sharing, Safety, Voice, Memory,
  General. Each 40 high, radius 12, icon 15 and name 14, 12 apart, 2 between
  entries. The open one: `panel_strong` fill, `text`, weight 600, and a
  3 x 16 `primary` bar at its left. They are one group of radio buttons, so
  the arrow keys move and Tab leaves the list. Bottom: the version
  (Caption).
- **Page**: top (title, sub-line and a Close icon button; padding 24 / 32),
  body (padding 20 / 32, scrolls when needed), and a fixed foot 72 high with
  a `line` above it.

When the work area is less than 800 units wide, or in compact: the window
is 620 x min(560, work height - 24); the side list is 64 wide and shows
only icons (their names stay for screen readers and show as tooltips).

**Model page** (the words are today's, `src/win/settings_window.rs:302-362`):

| Part | Details |
|---|---|
| Label "Who plans the steps" | |
| Provider row in a panel | Tile 40 (robot), the provider's label (Heading), a Sub line ("Runs at Anthropic. Its key is saved." / "... Its key is not set." / "Runs on this computer."), a small quiet button "Change" with a chevron. "Change" replaces the page's body with the provider list (below) |
| "Model" | Label at the left (Body, 112 wide), a field 44 high |
| "Address" | The same, only for a provider with an address |
| Label "Who checks each step" | 24 above it |
| Segments | "On this computer", "OpenAI", "Google Gemini" (`src/models.rs:112-116`) |
| Caption | "It looks at each step before the step happens. The rules on this computer always apply too." |
| Foot | Eye tile 32; the who-receives sentence in Sub size and `text` colour; the main button "Save" |

**Provider list** (in place of the drop-down): the page's title becomes
"Who plans the steps" with a quiet "Back" button; the nine providers
(`src/models.rs:55-95`) are rows in one panel, 52 high, each a radio button
with a tile, the label and a Sub line. Choosing one goes back. No extra
window opens, so nothing new has to be kept out of captures.

**Keys page** (`src/win/settings_window.rs:373-433`): sub-line "A saved key
is never shown again. It stays in Windows, on this computer only." One
panel, one row for each key (`src/models.rs:99-109`), 56 high: key tile 32;
the name (Heading); a Caption: "Saved" with a tick in `emerald_text`, "Not
set" in `muted`, or "Cannot be read" in `stopped_text` with a `tile_stop`
tile; at the right "Add" or "Replace", and a Delete icon button when a key
is saved. While a key is typed its row grows: Caption "Type the new key,
then save. Nobody sees it again.", a field 40 high that shows dots, small
buttons "Save" (main) and "Cancel". Foot: "Parachute does not try a key out
when you save it." and the quiet button "Delete all saved keys" with its
two-step question as today.

**Sharing, Safety, General** keep their words and their order
(`:435-634`). Each heading becomes a Label with one panel under it. Each
check box becomes a row with a switch at its right end. The two round
buttons of Sharing become two radio rows. "Which screen" and "Only this
app" become a row with "Change" that opens a list like the provider list.
"Wait for my answer" becomes a stepper: a quiet "-" and "+" (icon buttons)
around "3 s", from 1 to 10 (`src/settings.rs:23`). The Drive consent page
(`:569-594`) becomes a page in the consent pattern of section 6.3 inside
the settings card, with "Not now" and the main button "Yes, allow Drive";
it keeps its guard and its words. General gains "Look" (U1) as segments.

**As built** (branch `windows/ui-09-settings`). `src/settings_page.rs` says
where everything is; the window shows it. What differs from the above:

- UI 8 and UI 9 were built in one step: Windows does not show a control that
  is painted the old way in a window on glass, so the old pages could not
  stay for a while inside the new frame.
- **Shortcuts is a page of its own**, between Safety and General. With the
  look and the wave, General would not have fitted in 560.
- **No page scrolls.** One that does not fit on a low screen is cut between
  two rows, and "More" and "Go back up" (or the mouse wheel) turn to the
  next part. A yes is only on the last part of its question, so nobody can
  give it before the end was on the screen; the no is on every part.
- Rows of keys and of the lists are 48 high, so that all of them show.
- What came of a press ("The OpenAI key is saved.") takes the place of the
  line under the title. After Save the button has a tick and says "Saved"
  until something is changed, and a short light leaves it (7.1).
- Voice is there, with the words of its own plan. Memory comes with its page.

### 6.7 The tray menu and the drawing overlay

The tray menu does not change (U8). The overlay's drawing rules do not
change. Only its label plates may take the frost's colours later: fill
`tint` at 92 %, text `text`, radius 10. That is not part of this plan's
pull requests.

---

## 7. Motion

Two curves: **out** = cubic-bezier(0.2, 0, 0, 1) for things that arrive or
change; **linear** for things that show time or level.

| What | How | Time |
|---|---|---|
| A window appears | Opacity 0 to 1. **Nothing moves or grows**, so click areas are in place from the first frame. It never gets the wave (7.1) | 120 ms, out |
| A window goes | It is hidden at once | 0 |
| A consent page changes | The new page's content fades in. Between "How to stop it" and "Can this computer do it?" the wave may run instead (7.1). To and from the page that names who receives data: only the fade | 120 ms, out |
| Pointer over a part | Its fill changes | 80 ms, out |
| Pressed | At once; text 1 unit down, as today (`src/win/paint.rs:263`) | 0 |
| Focus ring | At once | 0 |
| Switch | Knob slides, track colour fades | 120 ms, out |
| Segment chosen | The plate slides to it | 160 ms, out |
| Light turns warm or cool | Cross-fade of the light window and of `leak_live` | 300 ms, out |
| A request is sent, a task ends, settings are saved, speech was heard | The wave (7.1) | 1.3 to 2.3 s, once |
| Working line | A 42 %-wide ember glow travels along the top edge, left to right, again and again | 1600 ms each, linear |
| Live dot | Its ring grows from 2 to 5 units and back | 1200 ms each, out both ways |
| Level bars, orb glow | Follow the microphone level | 30 times a second |
| Countdown bar | Follows the time left, on the 50 ms tick that exists (`src/win/pill.rs:43`) | linear |

The clocks that guard a yes are not touched by motion. The 0.7 s of "I
agree" starts when the page is laid out and the question's 0.5 s when its
window is shown (`src/win/pill.rs:177-181`); both fades are shorter and
change no position. The wave runs on no page and in no window that has such a
clock. It adds a short wait of its own for buttons (7.1, "Presses"); it never
shortens one.

**When Windows says "no animations"** (`SPI_GETCLIENTAREAANIMATION` is
false, read as the overlay does, `src/win/overlay.rs:397-416`): no fades and
no slides; the working line is a still ember line across the whole top
edge; the live dot is still; the level is one bar that still shows the
level (it is information); the countdown bar still moves (it is
information). **On battery saver**: the same, but fades stay; the level is
drawn 15 times a second. In both cases there is no wave: the page changes at
once.

Nothing in the app loops while no window is visible, and a visible window
that shows nothing live paints only when something changes. A wave is no loop:
it runs once.

### 7.1 The wave

When something the user started comes true, light crosses the card once,
from the place where it happened, and the new page comes out of it. It is
the only large motion in the app. It is paint only: the page, its controls
and their click areas change at once, as today, and the shell never waits.

**What is seen** (times for the ask box, from the press):

| Part | From, to | What happens |
|---|---|---|
| A. Pull | 0 to 0.30 s | The old page leans to the source by up to 5 units, with a ripple of 1.4 units. Red and blue part by up to 2.2 units. A soft glow of 70 units grows at the source. The first sparks leave it |
| B. Front | 0.30 to 0.84 s | A ring of light leaves the source and crosses the card, fast at first, then slower. Outside a thin warm fringe, then a white crest, then mint, emerald, sky blue and a little violet. The page under the front is pushed outward by up to 16 units, split by 7 and blurred |
| C. Focus | from the crest, 0.08 + 0.42 s at each place | Behind the crest the new page is there: blurred by 14 units, half as bright, 10 units nearer the source. It gets sharp and bright, first near the source |
| D. Edge | 0.6 to 2.3 s | Light stays on the inside of the card's edge as five or so coloured blobs. They drift along the edge, get smaller and are gone at the end |

At the end the picture is exactly the new page, pixel for pixel.

**The curves.** `t` is the time since the start in seconds. `d` is the
distance of a place from the source in units, plus an unevenness of at most
14 units so that the ring is not a perfect circle. Lengths are units at
96 DPI and are multiplied by the scale.

| Name | Formula | Notes |
|---|---|---|
| `far` | distance from the source to the card's farthest corner | ask box: about 560 |
| `band` | `clamp(0.16 * far, 28, 56)` | width of the band |
| `span` | `far + 2 * band` | how far the front goes |
| `TA` | 0.30 (send), 0.22 (done), 0.12 (stopped), 0.10 (saved) | length of the pull |
| `TB` | `clamp(0.26 + far / 2000, 0.36, 0.60)` | ask box 0.54; listening mark 0.43 |
| `TF` | 0.42 (0.30 for stopped and saved) | focus |
| `end` | `TA + TB + tail`; tail 1.45 (0.60 stopped, 1.30 saved) | the picture is the new page from here |
| pull | `smoothstep(0, 1, t / TA)` | 0 to 1, then stays |
| front radius | `R(t) = span * (1 - (1 - u)^3)`, `u = clamp((t - TA) / TB, 0, 1)` | ease out, cubic |
| the crest is at a place at | `passed(d) = TA + TB * (1 - (1 - d / span)^(1/3))` | the inverse of `R` |
| place in the band | `x = (d - R) / band` | above 0: ahead of the crest |
| crest | `exp(-(x / 0.15)^2)`, strength 0.60 | white |
| warm fringe | `(1 - x / 1.4)^2` for `0 < x < 1.4`, strength 0.60 | outside |
| cool tail | `exp(x / 1.1)` for `x < 0`, strength 0.85 | inside; colour by depth: mint at 0.1, emerald at 0.4, sky at 0.85, violet from 1.45 band widths |
| old to new | `1 - smoothstep(-0.45, 0.15, x)`, and 0 before `TA` | hidden under the crest |
| push | `16 * exp(-((x - 0.35) / 0.6)^2)` units, away from the source | the old page, at the front |
| blur of the old page | `1.6 * pull * near + 11 * exp(-(max(x, 0) / 0.8)^2)` | `near = exp(-d / 280)` |
| focus | `f = 1 - smoothstep(0.08, 0.08 + TF, t - passed(d))` | 1 at the crest, 0 when sharp |
| the new page | blur `14 f`, moved `10 f^2` to the source, split `5 f`, brightness `1 - 0.5 f` (light look: 35 % towards white instead) | |
| edge light | `(0.95 * exp(-s / a) + 0.32 * exp(-s / b)) * blob * rise * fall` | `s`: units inside the edge; `a` 9 to 5 and `b` 30 to 14 as it shrinks; `rise = smoothstep(-0.02, 0.15, t - passed(d))`; `fall = 1 - smoothstep(TA + TB + 0.30, end, t)` |
| blobs | two slow sines around the card (2 and 3 lobes, 0.9 and 1.4 rad/s); their floor rises to 55 % so they shrink | colour goes once round the palette, drifting 0.10 turns a second |
| sparks | 28 points, radius 0.7 to 1.5 units, born between 0 and `TA + TB + 0.4`, each lives 0.5 to 0.9 s, travels 66 to 256 units from the source and 14 up, twinkles | none for "stopped", 8 for "saved" |

Blur is not computed for each frame. Each page is painted once, sharp, and
blurred twice (3 and 12 units); the wave mixes the three.

**Colour.** The clip's prism, with Parachute's own colours leading:

| Role | Dark | Light |
|---|---|---|
| Crest | `#F3F7F5` | `#FFFFFF` |
| Mint | `#7EEBC0` | `#34D399` |
| Emerald | `#34D399` | `#059669` |
| Sky | `#38BDF8` | `#0EA5E9` |
| Violet (little) | `#A78BFA` | `#7C3AED` |
| Warm fringe, "send" | `ember` `#E8693C` | `#D85A30` |
| Warm fringe, "done" and "saved" | `#D1FAE5` | `#6EE7B7` |
| "Stopped": crest at half strength, the rest `#C4CFC9` with `stopped` `#FAC3C3` deep inside | | `#7A8C84`, `#C24141` |

On the dark card light is added as on a screen (`1 - (1 - page) * (1 -
light)`). On the light card it tints the page (55 % at most) and the crest
whitens it. Ember is in the wave only when something goes live (Send); it is
on no button. No frame is all white: the crest is 60 % and about 17 units
wide.

**Where it runs.**

| Moment | Kind | Source | Runs when |
|---|---|---|---|
| Send, and the box stays (Dry-run, Guide) | send: full, warm fringe in ember | the Send button; with Enter the same place | the ask box is visible and stays |
| A task ends well | done: full, no ember | the state chip | the ask box is visible at that moment |
| A task was stopped, was refused or failed | stopped: half strength, grey with a little rose, no pull, no sparks, an even rim, 1.3 s | the state chip | same |
| Settings saved | saved: light only. Nothing moves, splits or blurs; 60 % strength, 8 sparks | the Save button | the page stays the same page |
| The listening mark hears the end of speech | done, from left to right | the dot | after UI 10 |
| First run: "How to stop it" to "Can this computer do it?" and back | done | the pressed button | both pages have no guard |

**Where it never runs.**

- The question before a risky step. It is readable and its buttons are in
  place from the first moment, it hides at once, and nothing but its fade
  and its countdown bar ever moves. When it appears, a wave that runs in any
  other window ends at once.
- The page that names who receives data ("I agree"), and Drive's own
  consent page: no wave to them, on them or from them.
- A window that appears or goes, and in its first 0.15 s. A window that hides
  ends its wave.
- While a field holds an unfinished input-method composition.
- With "no animations" in Windows, battery saver, remote desktop, software
  drawing (WARP), high contrast, a graphics device below feature level
  10_0, or the setting "Wave of light" off (U13). Then the page changes at
  once, as before this section.

**Presses.** The controls are the new page's from the first moment, but the
picture is not. So (`Sheet::takes`):

- A place is *settled* when the crest has passed it and its focus is over:
  `t >= passed(d + 14) + 0.08 + TF`. In the ask box after Send that is 0.8 s near
  the source and 1.06 s in the farthest corner.
- A press on a button, by pointer or by Enter or Space, counts only when
  the whole button is settled. Before that it is dropped; nothing else
  happens and the wave goes on. Send also needs the who-receives strip and
  the mode line settled, so that rule 7 of section 11 holds as written.
- **Stop always counts at once**, and so do Esc Esc, Esc, Close, Tab and
  every key typed into a field.
- No wait that exists is shortened. This one is new and is never longer
  than `end`.

**Fields.** A real edit control lies above the picture, so the wave cannot
bend it. At the start every field of the window becomes all but invisible
(alpha 1 of 255: with 0 a click would go through it) and the page pictures
show a painted stand-in of its text, line by line where Windows has them. A field comes back (100 ms fade) when its place is settled.
It comes back at once when a key is typed into it or it is clicked. A
password field's stand-in is the empty well: Parachute never paints a key
or its dots.

**When the page changes again** while it runs, the picture of the new page is
painted again and the wave goes on, also when the card gets another size.

**Cost.** One wave uses six pictures of the card for at most 2.3 s (about
13 MB at 150 %), draws up to 60 times a second on a timer, so that every other
message of the thread gets its turn, and frees everything at its end. Nothing
is drawn after the end until something changes.

The curves are in `src/wave.rs`, the pass in `src/win/wave.rs`, the shader in
`shaders/wave.hlsl`. The built `.cso` files beside it are written by a test
(`FREEFALL_WRITE_SHADER=1`, `tests/wave_shader.rs`); another test fails when
the text changed and they did not.

---

## 8. The frost, in Windows terms

### 8.1 The window

A new module `src/win/glass.rs` makes what `Sheet::on` makes for the overlay
(`src/win/overlay.rs:522-600`), for the app's own windows:

- The window is still made by `window::create` (`src/win/window.rs:61-88`),
  so it is excluded from capture and that is read back. Style: `WS_POPUP |
  WS_SYSMENU | WS_CLIPCHILDREN` (no `WS_CAPTION`); the extended styles of
  today plus `WS_EX_NOREDIRECTIONBITMAP`.
- A DXGI swap chain made with `CreateSwapChainForComposition`, format
  `B8G8R8A8_UNORM`, alpha `PREMULTIPLIED`, two buffers, flip sequential,
  the size of the client area in pixels. It is resized on `WM_SIZE` and
  `WM_DPICHANGED`.
- A Direct2D device context on the chain's surface, text antialiasing
  `GRAYSCALE` (colour fringes are wrong on see-through pixels; the overlay
  does the same, `:565-566`).
- A DirectComposition target with `CreateTargetForHwnd(hwnd, false)`:
  **false**, so the picture lies behind the window's child controls. (The
  overlay passes `true`; it has no children.)
- Devices come from the overlay's `devices()` (hardware, else WARP), moved
  to `glass.rs` and shared.
- `WM_NCHITTEST` answers `HTCAPTION` for the header band (top 56 units,
  not over a button) where the window may be dragged, else `HTCLIENT`.
- The four corner areas outside the radius are see-through but still belong
  to the window: a click there goes to Parachute and does nothing. They are
  about 170 square pixels each at 100 %.

### 8.2 Painting a card, in order

1. `Clear` to fully see-through.
2. Fill the rounded rectangle (card radius) with `tint` at
   `tint_alpha_painted`.
3. Inside a layer clipped to the same rounded rectangle
   (`PushLayer` with the geometry as mask):
   a. `leak` (and `leak_live` when live) as radial gradient brushes;
   b. `sheen` as a linear gradient brush;
   c. `grain`: a bitmap brush with wrap in x and y over a 128 x 128 bitmap
      that `src/glass.rs` fills once with a fixed-seed generator (white,
      alpha noise 0 to 230), drawn at the `grain` opacity. A bitmap, not
      the Turbulence effect: it is the same on every PC and costs nothing
      per frame.
4. The edge: a 1-unit rounded rectangle line just inside the shape in
   `edge`, and over its top part a 1-unit line in `edge_top` that fades out
   at 28 units below the top.
5. Panels, wells, tiles and lines as filled rounded rectangles; then text
   with DirectWrite layouts; then icons (text in the icon font).
6. `EndDraw`, `Present(1, 0)`, and `Commit` when the tree changed.

No blend modes and no blur are used inside the card. Everything in the mock
is one of: solid fill, gradient fill, bitmap fill, rounded shape, text.

### 8.3 Controls under the paint

`WS_EX_NOREDIRECTIONBITMAP` means the window has no GDI surface. Child
controls can therefore not draw themselves. The design uses that:

- **Buttons, switches, segments, list rows, filter chips** stay real
  `BUTTON` controls made by `Controls` (`src/win/controls.rs`). They are
  invisible. They still take the keyboard focus, Tab order, clicks,
  `BN_CLICKED`, and give their name, kind and state to screen readers. The
  window paints each part at its control's rectangle from the control's
  state: focus from `GetFocus`, pressed and checked from `BM_GETSTATE` /
  `BM_GETCHECK`, pointer-over from `WM_SETCURSOR` (it names the child under
  the pointer) plus `TrackMouseEvent` for leaving. Every state change
  repaints.
- **Text that is only read** stays a `STATIC` control with the same words
  (so a screen reader finds it), invisible, painted by DirectWrite at its
  rectangle.
- **Text fields and the answer** must draw themselves (caret, selection,
  the input-method window). They are `EDIT` controls with the extended
  style `WS_EX_LAYERED` (allowed on child windows since Windows 8) and
  `SetLayeredWindowAttributes(alpha 255)`, which gives them a surface of
  their own above the DirectComposition picture. Their background is the
  solid `well` colour through `WM_CTLCOLOREDIT`, as today
  (`src/win/controls.rs:433-445`); the well's rounded frame around them is
  painted by the card. That is why wells are solid in section 4.
- **Placeholders** are not `EM_SETCUEBANNER`: Windows draws that text in
  its own grey, which cannot be set and is too weak on the dark well. Each
  field is subclassed with `SetWindowSubclass` (feature `Win32_UI_Shell`,
  already on): after the control's own `WM_PAINT`, when it holds no text,
  the placeholder is drawn with GDI in `muted` on `well`. `EN_CHANGE`
  repaints the field without it (see below).
- **The answer's scroll bar** is not Windows' own (it would be a light bar
  on a dark well). The answer's edit control has no `WS_VSCROLL` and is 12
  units narrower than its well. In that 12-unit strip the card paints a
  thumb 4 wide in `quiet_line` (`muted` at 60 % while the pointer is over
  the strip), placed from `EM_GETFIRSTVISIBLELINE`, `EM_GETLINECOUNT` and
  the lines that fit. The wheel over the answer sends `EM_LINESCROLL` by 3
  lines; a click in the strip above or below the thumb scrolls one page;
  the arrow keys, Page Up and Page Down work in the control as always.
  Scrolling lists of rows (settings, memory) use the same thumb.
- The key field keeps `ES_PASSWORD` and the wiping of its text
  (`src/win/controls.rs:381-391`, `settings_window.rs` `wipe_entry`).

Both halves were tried on 25 December 2026 (probes P1 and P2, section 12;
results in `docs/windows-progress.md`) and hold, with two rules that come
from the probes:

- **An invisible button needs `WS_EX_TRANSPARENT`.** Without it Windows cuts
  a black hole into the picture where the button is, owner-drawn or not.
- **The placeholder is wiped by `EN_CHANGE`.** The control repaints only
  where its own letters are, so the window invalidates the whole field on
  every `EN_CHANGE`; otherwise a part of the placeholder stays.

The fallbacks, should another Windows behave differently:

- If P2 fails (an invisible button does not get clicks or is not named for
  screen readers): buttons become painted shapes with a hand-written UI
  Automation provider (`#[implement]`, `WM_GETOBJECT`,
  `UiaReturnRawElementProvider`). Stop and ask before building that: it is
  a larger piece of work.
- If P1 fails (a layered child edit does not show above the picture): each
  field becomes a small owned pop-up window (made by `window::create`, so
  excluded from capture) placed over its well and moved with the card. Stop
  and ask before building that.

### 8.4 The light window

One for each card, made by `window::create` with the overlay's styles:
`WS_POPUP` and `WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_NOACTIVATE |
WS_EX_TOOLWINDOW | WS_EX_NOREDIRECTIONBITMAP` (`src/win/overlay.rs:505-515`),
and **owned by the card** (the card's handle as the owner in
`CreateWindowExW`; `Spec` gains an `owner` field). Windows keeps an owned
window above its owner, so it is right above the card and below everything
that is above the card. It is click-through as the overlay is. Its
rectangle is the card's, 152 units larger on each side: the 72 of the
light's own box and 80 for its blur to fade out, so that no straight edge
is seen; it follows the card
on `WM_WINDOWPOSCHANGED` and is shown and hidden with it.

It paints, once for each size, look and live state: the two shadows (the
Shadow effect, `CLSID_D2D1Shadow`, on the card's shape), then the halo
shapes of section 4.2 drawn into a bitmap and passed through the Gaussian
blur effect (`CLSID_D2D1GaussianBlur`, standard deviation `halo_sigma`
times the scale, border mode soft). Before each blur the context is flushed:
without that an NVIDIA driver (RTX 3060) gave the light more than half as
strong again in most pictures. Then it clears the card's own rounded
shape to see-through (primitive blend `COPY`), so nothing lies over the
card.

A card whose light window is not excluded from capture, or cannot be made,
is shown without it, and with a 1-unit outer line in black at 40 % (dark)
or ink at 14 % (light) so its edge still reads.

### 8.5 Which look is used, and how it is found out

`src/glass.rs` gets a pure function from facts to a `Look`; `src/win/` only
collects the facts. Checked from the top; the first row that is true
decides ("No animations" only changes motion and never ends the search):

| Fact | How it is read | Result |
|---|---|---|
| High contrast is on | `SPI_GETHIGHCONTRAST`, as today (`src/win/paint.rs:23-50`) | **Plain**: the system's Window colour as a solid fill, radius 8, a 2-unit line in WindowText, no leak, sheen, grain, shadow or light window. Main button: Highlight with HighlightText. Focus ring: Highlight. Tiles have no fill; icons in WindowText. Disabled: GrayText |
| No Direct3D device, not even WARP | `devices()` fails | The window is not shown; the tray tooltip and the log say why. (Today's GDI painter is removed in the last pull request; until then that window keeps it.) |
| Remote desktop session | `GetSystemMetrics(SM_REMOTESESSION)` | **Painted frost**, no light window, no loops |
| Software drawing (WARP) | the device kind `devices()` returned | **Painted frost**, no light window |
| Battery saver | `GetSystemPowerStatus`, `SystemStatusFlag == 1`; again on `WM_POWERBROADCAST` / `PBT_APMPOWERSTATUSCHANGE` | **Painted frost** with the light window; motion as in section 7; never live blur |
| Transparency effects off | `UISettings::AdvancedEffectsEnabled()` is false; again on `WM_SETTINGCHANGE` (handled today: `src/win/ask_box.rs:609`, `pages.rs:314`) | **Painted frost** with the light window; never live blur. Painted frost shows nothing through, so it respects the setting |
| "No animations" | `SPI_GETCLIENTAREAANIMATION` | Motion as in section 7 |
| Windows 11 build 22000 and later, and live blur is built and its probe passed | `RtlGetVersion` build number | **Live blur** (section 8.6), with the light window |
| Anything else: Windows 10 build 19041 and later, Windows 11 | | **Painted frost** with the light window |

New crate features this needs: `Win32_Graphics_Dwm` is **not** needed.
`Win32_System_Power` (battery saver) and `UI_ViewManagement` (transparency)
are new features of the pinned crate (built with `Win32_System_Power` and the
registry value below, so `UI_ViewManagement` was not needed); by the plan's rule a feature adds no
package, but check `clients/Cargo.lock` stays unchanged. If
`UI_ViewManagement` pulls in anything, read the registry value
`EnableTransparency` under
`HKCU\Software\Microsoft\Windows\CurrentVersion\Themes\Personalize`
instead (the Registry feature is already on).

Dark or light when "As Windows" is chosen: the registry value
`AppsUseLightTheme` under the same key (0 = dark); again on
`WM_SETTINGCHANGE`.

### 8.6 Live blur (optional, last)

What Microsoft documents, read on 25 December 2026:

- `DWMWA_SYSTEMBACKDROP_TYPE` with `DWMSBT_TRANSIENTWINDOW` draws
  "Desktop Acrylic" behind the whole window. It needs Windows 11 build
  22621. The app cannot set its tint, blur or shape.
  (learn.microsoft.com: `dwmapi/ne-dwmapi-dwmwindowattribute`,
  `dwmapi/ne-dwmapi-dwm_systembackdrop_type`)
- Background acrylic becomes a solid colour when the window is not active,
  on battery saver, with transparency effects off and in high contrast.
  (learn.microsoft.com: `windows/apps/design/style/acrylic`)
- Windows 11 rounds window corners only by its own small radii
  (`DWMWCP_ROUND`, `DWMWCP_ROUNDSMALL`), and a window that uses per-pixel
  see-through pixels or a window region "cannot ever be rounded".
  (learn.microsoft.com: `windows/apps/desktop/modernize/ui/apply-rounded-corners`)
- `DWMWA_USE_HOSTBACKDROPBRUSH` (Windows 11 build 22000) lets a desktop
  program build its own blur of what is behind the window with
  `Windows.UI.Composition` and `Compositor.CreateHostBackdropBrush`.

So the system backdrop cannot give a 28-unit card that stays frosted while
it is not active. The only documented way to the look in the mock's "live"
picture is the last one: the card's picture moves from DirectComposition to
a `Windows.UI.Composition` tree (`ICompositorDesktopInterop::
CreateDesktopWindowTarget`; the swap chain wrapped with `ICompositorInterop::
CreateCompositionSurfaceForSwapChain`), with a sprite under it that shows
the host backdrop through blur (`blur_sigma`), saturation, the `scrim` and
the tint at `tint_alpha_live`, clipped to the card's rounded shape. All of
these exist in the pinned crate (`UI_Composition`, `UI_Composition_Desktop`,
`Graphics_Effects`, `System`, `Win32_System_WinRT`,
`Win32_System_WinRT_Composition`, `Win32_System_WinRT_Graphics_Direct2D`,
`Win32_Graphics_Dwm`); the effect description needs `#[implement]`.

**Not tried, and not promised:** whether that backdrop keeps drawing for a
window that is never active, for a window that is excluded from capture,
and under child windows. Probe P6 answers it. This document gives no brief
for building it: after the probe, the planning session writes one. Until
then the mock's "live" picture is a goal, not a promise.

**Never** capture the screen to blur it ourselves. "Between requests it
captures nothing" is a promise of the consent page (`src/first_run.rs:193`).

---

## 9. Words

Plain, short, the same word for the same thing. Sentences of the consent
pages, the mode meanings, the who-receives sentence, the countdown and the
question's title are **unchanged**; they are listed in section 6 with where
they come from.

New or changed (U9):

| Where | Words | Note |
|---|---|---|
| Ask field, empty | "Type what you want" (before voice); "Type it, or press the microphone" (with voice) | New. Painted as section 8.3 says. The title above stays "What should Parachute do?" |
| Ask field, while a task runs | "One request at a time" | New. Enter then gives today's "A request is still running. Stop it first." (`src/shell.rs:212`) |
| State chip | "Ready", "Done", "Stopped" (the shell's own word, `src/shell.rs:598-602`); "Working", "Starting", "Waiting", "Stopping" (the first word of the state sentence); the voice plan's state word while the microphone is open | New. The full sentence stays in the box |
| Working | "You asked" (label), "Esc Esc stops it too" | New (U10) |
| Answer | "Parachute says" (label) | New |
| Ask box buttons for screen readers | "Send", "Stop", "Copy", "Retry", "Settings", "Close", "Talk" | "Close" and "Talk" are new |
| Question | Unchanged: "Parachute asks before it does this", "Cancels in 3 s", "Waiting while you point here", "Cancel", "Do it now" | `src/win/pill.rs:39`, `:354-357`, `:367-368` |
| Consent | Chip "new" next to a company | Replaces " (new)" in the same row; the screen-reader text keeps "(new)" |
| Settings, Model | "Who plans the steps", "Who checks each step" (labels); "Change"; "Runs at X. Its key is saved." / "Runs at X. Its key is not set." / "Runs on this computer." | Replace the labels "Provider" and "Safety check" |
| Settings, Keys | "A saved key is never shown again. It stays in Windows, on this computer only."; "Saved"; "Type the new key, then save. Nobody sees it again."; "Cancel" | "Saved" is new; "Not set" and "Cannot be read" are today's |
| Settings, General | "Look": "Dark", "Light", "As Windows" | New (U1) |
| Memory | All of section 6.5 | New |
| Voice | The state words and the consent pages are the voice plan's. New here: "Let go of the keys to send", "Click the microphone again to send", "The microphone is on. Nothing is sent until you let go." (push to talk only), "What Parachute heard shows here when you let go.", "Your voice goes to X to become text.", "Your voice stays on this PC.", "Starts in 2 s", "Drop it", "Start it" | The two "Your voice" sentences must say what that plan's consent says; if they differ, use the plan's |

Rules for new words: say what happens, not how it works; no "please", no
"oops", no exclamation marks; a button says what it does ("Delete them",
"Keep them"); a question that deletes names what goes and that it cannot be
undone.

---

## 10. Accessibility

- **Contrast.** Every text colour of section 4.1 reaches at least 4.5:1 on
  every fill it can stand on. The sum is in `.scratch\design\contrast.py`
  and takes the worst case each time: the card, the card under the
  brightest point of the leak, plus the sheen, plus a panel or a strong
  panel on top; also text on tiles, chips, wells and the main button. For
  painted frost the lowest value is **4.76** (`muted` on a strong panel at
  the leak's brightest point, dark look). For live blur, with the picture
  behind at its worst (pure white or black before the scrim), the lowest is
  **4.84**. Earlier values of this design failed here (live blur at tint
  72 % gave 3.8), which is why the leak, the scrim and the tint are fixed
  numbers. Wells are solid: `text` on `well` is 17.6 (dark) and 16.4
  (light). Main button: 7.7 (dark), 5.5 (light). `src/theme.rs` gets a test
  that does the same sum for every pair (extend
  `text_on_every_fill_can_be_read`, `:226-246`, with the `over` helper), so
  a later change of a tint or a leak cannot break it unseen.
- **Keyboard.** Everything that can be clicked is a real control with a tab
  stop, in reading order. Enter presses the control with the keyboard,
  never another (`src/win/controls.rs:87-88` stays). Esc closes the ask
  box, means "Not now" on consent pages, and closes settings. Segments,
  the side list and filter chips are radio groups: arrow keys move, Tab
  leaves. The focus ring is always visible when the keyboard has moved
  focus (2 units, `focus` colour: 12.9:1 against the dark card and 5.2:1
  against the light one).
  Dragging the header has a keyboard way too: Alt+Space, M still works
  because the window keeps `WS_SYSMENU` (P2 saw the menu there; moving by
  keyboard was not tried).
- **Names for screen readers.** A control's name is its window text. Rules:
  an icon button's name is a word; a row's button names its row ("Change
  provider", "Add the OpenRouter key", "Delete the OpenAI key", "Pin: In
  Excel, Ctrl+Shift+L ..."); a switch's name is its row's title and its
  state is checked or not; a segment's name is its label; step dashes are
  not controls: the window title is "Parachute: Welcome, step 1 of 4"
  (today "Parachute: Welcome", `src/win/pages.rs:190-195`).
- **Changes are said.** The state sentence, a problem and "Copied" are
  marked as live regions: `IAccPropServices::SetHwndProp` with
  `UIA_LiveSettingPropertyId` (polite) on their `STATIC` controls, then
  `NotifyWinEvent(EVENT_OBJECT_LIVEREGIONCHANGED)` when the text changes.
  Both exist in the pinned crate. **Must be heard once with Narrator.**
- **The question before a risky step** stays without controls on purpose:
  no program, and no screen-reader "invoke", can say yes. With U11 its
  window name carries the title and the summary so it can be read. A user
  who cannot use a pointer can still only say no (Esc, or waiting). That is
  today's rule, not new, and it is written in the README.
- **High contrast** uses only the system's colours (section 8.5).
- **Scale.** 100 % to 150 % and more: every size goes through
  `theme::scale`; lines are at least one pixel; the swap chain is made
  again on `WM_DPICHANGED`. Text never truncates a safety sentence: rows
  grow, and the compact rule and scrolling handle what does not fit.
- **Pointer targets** are at least 32 x 32 units; main actions 40 high.
- **Motion** follows section 7. Nothing flashes.

---

## 11. What must not change

Every pull request of section 12 says in its text that it checked this
list, next to rule 1 of the plan's section 3.

1. The consent pages' words, their order, the 0.7 s guard, first focus on
   "Not now", and "closing means no" (`src/first_run.rs`, all of it; its
   tests are not edited).
2. No frame and no brain before the yes. The glass painter starts no
   capture and reads nothing from the screen.
3. `src/pill.rs` is not edited. The question never takes the keyboard, its
   buttons are not controls, its click areas are the rectangles
   `pill::buttons()` returns, and the yes needs every rule of `Pill::down`
   and `Pill::up`.
4. Every top-level window, the light windows included, is made by
   `window::create`, and none is shown during a capture unless Windows
   confirmed it is excluded (`src/lib.rs:59-61`).
5. Input that carries the agent's mark is dropped before any window sees
   it; the ask box still reports `by_agent` and still drops all but Send
   and Stop for it (`src/win/ask_box.rs:495-519`).
6. Drive cannot be chosen in the ask box and its consent keeps its own
   page and guard.
7. Who receives data and what the mode does are always on screen in the
   ask box, in full, before Send.
8. A key is typed into a password field, wiped after use, never painted by
   Parachute (the edit control draws its own dots) and never logged.
9. Ember is never on a button that says yes.
10. No new package in `clients/Cargo.lock`. No WebView. No undocumented
    Windows call. No pin is loosened.
11. The pure halves (`src/*.rs`) keep building and passing on macOS and
    Linux; everything that calls Windows stays under `src/win/`.
12. The wave is paint only. No press that counts, no capture, no step of the
    agent and no message to the shell waits for it, and it moves no control.
13. No wave in the question window, and none to, on or from a page with a
    guard clock.

---

## 12. Build order

Small pull requests, one branch each (`windows/ui-NN-slug`), stacked. The
rules of `docs/windows-phase1-plan.md` section 3 hold: run the commands of
its rule 4 (`dev.ps1 lint`, `lint-linux`, `test`, `python`), commit only
when the owner asks, tell the owner before a test opens windows on the real
desktop, and end with an entry in `docs/windows-progress.md`. A brief that
turns out wrong: stop and say so.

| PR | What | Depends on | Size |
|---|---|---|---|
| UI 1 | Probes | | S |
| UI 2 | Tokens and the pure look | | S |
| UI 3 | The glass painter and the light window | 1, 2 | M |
| UI 4 | Parts painted over real controls | 3 | M |
| UI 5 | The question window | 3 | S |
| UI 6 | The ask box | 4 | M |
| UI 7 | The consent pages | 4 | M |
| UI 8 | Settings: frame, Model, Keys | 4 | M |
| UI 9 | Settings: Sharing, Safety, General; the "Look" setting; the old painter goes | 8 | M |
| UI 10 | Voice surfaces | 6, and the voice plan's V1 | S |
| UI 11 | Memory page | 8, and the voice plan's M3 | M |
| UI 12 | Live blur | 1 (P6), and a new brief | L |
| UI 13 | The wave (7.1). Built eighth, right after UI 7; its switch comes with UI 9, "saved" with UI 8, the listening mark after UI 10 | 6, 7 | M |

### UI 1: probes (tests only)

Goal: learn the five things this plan assumes. Like PR 7's overlay probe.

- New: `tests/probe_glass.rs` (`#![cfg(windows)]`, returns unless
  `FREEFALL_WINDOWS_E2E=1`, one process for each test). Helpers stay in the
  test file. Nothing under `src/` changes.
- Each probe makes a small window through `window::create` with
  `WS_EX_NOREDIRECTIONBITMAP`, a composition swap chain and
  `CreateTargetForHwnd(hwnd, false)`, filled with one opaque colour, for
  about two seconds.
  - **P1** A child `EDIT` with `WS_EX_LAYERED` and alpha 255: does a
    capture of the test's own window area (made by the test with the
    window's exclusion switched off for the probe window only) show the
    edit's text above the fill? Does `WM_CHAR` change its text? Does the
    placeholder painted by the subclass show while it is empty and go with
    the first character? Does `EM_LINESCROLL` move a many-line read-only
    edit that has no scroll bar?
  - **P2** A child `BUTTON` without the layered style: the capture must
    *not* show it; a real click at its place (the hands of the tests) gives
    `BN_CLICKED`; Tab moves focus to it; UI Automation
    (`IUIAutomation::ElementFromHandle`) gives its name, the Button control
    type and "is not offscreen".
  - **P3** An owned window with the light window's styles around the probe
    window: it is above its owner and below a third window raised over
    both; a click on it lands on the window under it; it never becomes the
    foreground window; it is in no capture when excluded.
  - **P4** The probe window, its layered edit and the owned window are all
    absent from a frame of the capture session when excluded (as
    `probe_overlay` checks today).
  - **P5** The same window on a WARP device.
  - **P6** (may fail; only reported) A window with
    `DWMWA_USE_HOSTBACKDROPBRUSH` and a host backdrop sprite, never
    activated and excluded from capture: is the sprite's area different
    from the solid fallback colour in a frame taken by the test of its own
    probe window with exclusion off? Needs the feature list of section
    8.6 in `[target.'cfg(windows)'.dev-dependencies.windows]` only.
- Tell the owner first: the tests open small coloured windows, click on
  them and take pictures of *those windows only*; no picture is saved.
- Result table goes into `docs/windows-progress.md`.
- **Decision rules:** P1 fails: stop, the fallback of section 8.3 needs the
  owner's yes. P2 fails: stop, same. P3 fails: UI 3 builds no light
  window (U6's "otherwise"). P4 fails for a kind of window: that kind is
  not used. P5 fails: stop and report. P6 fails: UI 12 is dropped.
- Must not change: anything under `src/`; the pins; `Cargo.lock`.

### UI 2: tokens and the pure look

- `assets/parachute/tokens.json`: add `glass` with `dark` and `light`
  (every row of 4.1 and 4.2 as `"#RRGGBB"` or a whole number), `radius`,
  `space` (the eight sizes), `type` (size, line, weight for each style of
  4.4). Change `about` to say that the glass look has a dark and a light
  theme. The old keys stay.
- `src/theme.rs`: read `emerald_bright` and `glass`; `struct Glass`,
  `enum Theme { Dark, Light }`, `struct Paint { rgb, alpha }`;
  `fn over(top: Rgb, alpha_percent: u8, under: Rgb) -> Rgb`.
- New `src/glass.rs` (pure): `enum Look { Plain, Painted { halo: bool,
  loops: bool }, Live }`; `struct Facts { high_contrast, device: Hardware |
  Warp | None, remote, battery_saver, transparency, animations, build,
  live_built }`; `fn look(&Facts) -> Option<Look>` by the table of 8.5;
  `fn grain(seed) -> [u8; 128 * 128]`; `fn halo(card: (i32, i32), live:
  bool) -> Vec<Shape>` with the numbers of 4.2; `fn compact(normal_height,
  work_height) -> bool`.
- `src/settings.rs`: `look: Dark | Light | System`, default `Dark`, read
  and written like the other values; an unknown value gives the default.
- Tests (any OS): the tokens read; every text/fill pair of section 10 is
  at least 4.5:1 in both themes, for painted frost over white and black
  and for live blur with the scrim; the look table row by row; the grain is
  the same for the same seed and has both dark and light cells; the compact
  rule at 720, 672 and 464 units of work height for each surface's height;
  the settings round trip.
- Must not change: the old token keys and their test (`src/theme.rs:207-216`);
  the settings file's version; defaults that keep the user safe.

### UI 3: the glass painter and the light window

- New `src/win/glass.rs`: `devices()` moved here from `overlay.rs` and used
  by both; `struct Surface` (swap chain, device context, composition
  target with `false`, resize, `frame(|dc| ...)`); `fn card(...)` painting
  steps 1 to 4 of 8.2; `struct Halo` (the owned click-through window of
  8.4); `fn facts() -> Facts`; a DirectWrite text helper with the styles of
  4.4 and the font fallback; icon text.
- `src/win/window.rs`: `Spec` gains `owner: Option<HWND>`.
- `src/win/overlay.rs`: uses the shared `devices()`. Nothing else changes.
- `Cargo.toml`: features `Win32_System_Power` and `UI_ViewManagement` (or
  the registry way of 8.5), each with the `Checked:` comment the file's
  header asks for. `clients/Cargo.lock` must not change.
- Tests: pure ones from UI 2 cover the decisions. Real desktop
  (`tests/e2e_glass.rs`): a card with its light window is in no frame; the
  light window lets a click through to a test window; with high contrast
  faked through `Facts` the card paints with system colours (pixel check of
  one point); the overlay tests still pass.
- Must not change: `window::create`'s exclusion and read-back; the
  overlay's behaviour and styles.

### UI 4: parts painted over real controls

- `src/win/controls.rs`: the controls stay; `field` and `area` add
  `WS_EX_LAYERED` (P1); new kinds made from `BUTTON`: `segment` and `chip`
  (radio, grouped), `switch` (check box), `icon_button` (owner-drawn with a
  name), `row_button`; `list` (the `COMBOBOX`) stays only until UI 9;
  pointer-over tracking; `fn states() -> Vec<PartState>` (rectangle, kind,
  label, focus, pressed, checked, over, disabled) for the painter.
- New `src/win/parts.rs`: paints each `PartState` as section 5 says, and
  the read-only parts (row, tile, chip, key caps, dashes, panel, strip).
- New pure `src/layout.rs`: stacks parts with the gaps of 4.3 and 6, gives
  rectangles in units, knows compact. It measures text through a trait,
  `Measure { fn size(&self, style, text, max_width) -> (i32, i32) }`: the
  real one asks a DirectWrite layout (`src/win/glass.rs`), the one for
  tests counts characters by a fixed width for each style and wraps on
  spaces. Tested on any OS: the ask box idle,
  answer and working layouts at 100 %, 125 % and 150 % have no overlap, no
  part outside the card, every clickable part at least 32 x 32.
- Tests on the real desktop: a test window with one of each part: Tab
  visits them in order; Space and Enter press the focused one; a click
  presses the one under it; UI Automation names match the labels.
- Must not change: `Controls::takes`, `told`, the Enter rule
  (`src/win/controls.rs:82-94`, `:466-476`); the key field's wiping.

### UI 5: the question window

The smallest surface and it has no controls, so it goes first.

- `src/win/pill.rs` only: `Surface` and `Halo` in place of the GDI paint;
  `lay_out` with the measures of 6.2 (the same fields in `Places`); `draw`
  with DirectWrite; the fade of section 7. With U11: `SetWindowTextW` with
  the title and `pill::readable(summary)` in `ask`, and back to "Parachute
  asks" in `hide`.
- Tests: the `session` tests that answer a question still pass unchanged
  (they click the rectangles from `pill::buttons()`); the question is in no
  frame; it never becomes the foreground window; a program's click still
  cannot say yes.
- Must not change: `src/pill.rs`; the window's styles other than adding
  `WS_EX_NOREDIRECTIONBITMAP`; `WM_MOUSEACTIVATE`; the 50 ms tick; where
  the clock starts (`:177-181`).

### UI 6: the ask box

- `src/win/ask_box.rs`: style without `WS_CAPTION`; `plan` gives the parts
  of 6.1 in today's order plus Close; the mode list becomes four segments
  (Drive disabled); header drag; states. `src/ask_box.rs`: `View` gains
  `asked: Option<String>` (U10) and `chip: &'static str`; `src/shell.rs`
  fills them (the request text is the one it already sends).
- Tests: pure: the chip word for each task state; `asked` is there only
  while a task runs or waits and is gone after it. Real desktop: the
  existing `e2e_app` ask box tests; typed text survives a refresh; Send by
  the agent is reported as the agent's; the box is in no frame; moving it
  by its header is remembered.
- Must not change: what `pressed` does for each id and for the agent
  (`:495-519`); `leave`, `give_back`, `remember`; that Drive cannot be
  chosen; `ask_box::corner` and `keep_inside`.

### UI 7: the consent pages

- `src/win/pages.rs`: the layout of 6.3 from the same `View`; step dashes
  from `Pages::page()` and whether it is the first run; the fixed block of
  rule 1 in 6.3 when the page scrolls; window title with the step.
  `src/first_run.rs`: **no change**. (The chip "new" is drawn where the
  block's text ends with " (new)"; the control's text keeps it.)
- Tests: `src/first_run.rs` tests unchanged and passing; pure layout test:
  for 0 to 4 companies and work heights 464 to 1040, the companies' block
  and "I agree" are both fully inside the window and the block does not
  scroll; real desktop: the existing consent tests; first focus is "Not
  now"; a double click on "Next" does not agree.
- Must not change: everything in section 11, points 1 and 2.

### UI 8: settings frame, Model, Keys

- `src/win/settings_window.rs`: window 760 x 560 and the narrow form; side
  list (radio group) in place of the tab row (`:271-276`); Model and Keys
  as in 6.6; the provider list page (a new `asks_provider` cell, in the
  pattern of `asks_drive`, `:282`). Sharing, Safety and General keep their
  old controls inside the new frame until UI 9 (they are painted with the
  new parts where the control kind exists already: buttons, fields,
  text). Voice and Memory entries are not shown until their pages exist.
- `src/models.rs`: a pure `fn sub_line(provider, key_saved) -> String`.
- Tests: pure: `sub_line`; real desktop: the existing settings tests with
  their ids (`PROVIDER`, `MODEL`, `SAVE`, `KEY_SET`, `ENTRY`, ...): the ids
  stay, `PROVIDER` now names the "Change" button and the list's rows get
  `PROVIDER_ROW + n`; a key being typed is in no frame; the saved key never
  comes back into a control.
- Must not change: `Form::apply` and its errors; when consent is asked
  again; `wipe_entry` and `leave_key`.

### UI 9: the other pages, the look setting, the old painter goes

- Sharing, Safety (with the Drive page), General as in 6.6; the `COMBOBOX`
  and `Controls::list` go; "Look" segments in General; `paint.rs`'s GDI
  canvas, `Look` fonts and `button` go once nothing uses them
  (`palette()` and `high_contrast()` stay); the old token keys that nothing
  reads go, with their test lines; README and `clients/windows-app/README.md`
  updated (sizes, "Look", no title bars).
- Tests: the Drive consent tests unchanged; pure: the stepper stays inside
  1 to 10; the look setting changes the theme of open windows on
  `SettingsChanged`.
- Must not change: Drive's consent flow and its words; defaults.

### UI 10: voice surfaces

With the voice plan's PR V1 (it owns the microphone, the states and the
words). This PR owns only what they look like: the listening well and the
microphone button in the ask box, the listening mark window (made like the
question window: `WS_EX_NOACTIVATE | WS_EX_TOPMOST | WS_EX_TOOLWINDOW`,
through `window::create`), the warm light.

- Tests: the mark is in no frame and never takes the keyboard; a pure test
  that the mark's layout has no button named or shaped as a yes; the voice
  plan's own test of rule V-1 uses this window.
- Must not change: no path from the mark or the microphone button to an
  answer of the question window.

### UI 11: Memory page

With the voice plan's PR M3 (it owns the data and the commands of its
section 4.9). This PR owns the page of 6.5.

As built: the list of 6.5 is behind "Show" on the Memory page (see PR M3 in the
plan). A lit pin and the word "Pinned" take the place of the chip.

- Tests: pure layout with 0, 1 and 200 entries (scrolls, no overlap); the
  two-step "Forget everything" cannot be done with one press, and the
  keyboard starts on "Keep it"; every command is dropped when the press
  carries the agent's mark.
- Must not change: the plan's rule that the agent cannot change memory or
  its switches.

### UI 12: live blur

Only if P6 passed and the owner still wants it. No brief here (8.6).

---

## 13. Not verified

- **Nothing was built or run in the app.** The pictures are a web page
  drawn to look like what Direct2D can paint. Small differences in text
  shaping and in blur softness are to be expected.
- **P1 to P5** (section 12, UI 1) held on one PC, with Windows 11 build
  26300. Of **P6** only half is known: what is behind a card that is never
  active does show through. The probe has one plain colour behind it, so it
  does not show that the picture is blurred, or how it looks.
- **Windows 10 (build 19041 to 19045)** was not seen. This PC runs Windows
  11 build 26300 and GitHub's Windows machines are servers. Needed once on
  a Windows 10 PC or virtual machine: the icon code points of 4.5 in
  "Segoe MDL2 Assets", the "Segoe UI" fallback, and a card with its light
  window.
- **Narrator, high contrast and 125 % / 150 % on a real second screen**
  were not tried; the progress log says the same of today's windows.
  The mock was drawn at 100 %, 125 % and 150 %.
- **`UISettings::AdvancedEffectsEnabled` from a desktop program without a
  package identity** is believed to work but was not tried; the registry
  value is the fallback (8.5).
- **Whether `UI_ViewManagement` and `Win32_System_Power` leave
  `clients/Cargo.lock` unchanged** was reasoned from the plan's "a feature
  adds no package", not run.
- **The working folder had another session's changes** (voice work under
  `clients/`, not committed) while this was written. This design changed
  none of them. Line numbers here are those of commit `73ae025`.
- **Voice and memory behaviour** is the other plan's. This document was
  aligned with `docs/windows-voice-memory-plan.md` as it stood on
  25 December 2026 (states, rule V-1, the classes, the page's commands). If
  that plan changes, section 6.4 and 6.5 follow it.
- **The wave on integrated graphics and at 150 % or 200 %** was not measured.
  On this PC's graphics card at 100 % it keeps 60 pictures a second.
- The numbers of the halo (4.2) were tuned by eye in the mock on two
  wallpapers. They may need one more pass on real desktops.
