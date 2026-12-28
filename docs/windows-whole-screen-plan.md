# Drive on the whole screen: plan

Planned in a Fable session on 28 December 2026, from reading the code; nothing
was run for it. The owner asked for Drive that works everywhere, by voice or
text, and fast. No brief is started before its decisions are made.

**Decided on 28 December 2026: O1, O2 and O3 yes. O4 was not put to the owner and
is not built. O5 and O6 are open.** W1 is built without O4.

## What is so today

- **Drive without a picked app is refused** in `plan()`
  (`clients/windows-app/src/session.rs`). The consent text speaks of one app.
- **On a full screen every typed line, Return and Space asks.** Without a bound
  app no focus is read, so it could be a password field, and that rule fails
  closed (`types_into_secure` in `clients/core/src/session.rs`). Clicks only
  get a risk score: there is no table of elements, so a button called "Delete"
  or "Pay" has no floor of its own.
- **Approved lines die for two reasons:** three pointer moves in 0.25 s
  (`InputArbiter`), or a press or scroll while it types (`TypingWatch`). Moves
  made just before the line arrived count too.
- The entry of 28 December explains `interrupted: user input while typing` by
  a moving hand. Moves alone cannot give that message; a second click or key
  is likely. Open.
- **Time:** one frame a second and none right after an act; the brain waits up
  to 1.5 s for a changed frame; the checker takes up to 2.5 s per line. The
  planner's time has not been measured.
- **While a task runs** new text is refused and speech can only stop it.

## Decisions of the owner

| # | Question | Proposed | What it risks |
|---|---|---|---|
| O1 | Drive on a full screen, with a yes of its own in Settings (reverses D12) | Yes | Clicks rely on the risk score alone; Esc may not arrive over administrator windows |
| O2 | After a yes, wait until the hand has rested for 300 ms, at most 1.5 s, before the answer is sent | Yes | Up to 1.5 s more per question |
| O3 | At that limit: send the yes, or make it a no | Send it; takeover applies as today | A hand that never rests still loses lines |
| O4 | Judge only input that comes after a line has arrived | Yes | Moves in the last 50 ms before it stop counting |
| O5 | Read role and password flag of the focused field, never its text, so ordinary fields need no question; a failed read still asks | Yes, in W4 | Name and role of the field reach the checker |
| O6 | New words during a task: replace it, queue, or refuse | Replace, after showing what was heard; an open question becomes a no | A misheard phrase ends a good task |

Not offered: no questions at all, a yes by voice or key, a looser takeover.

## Briefs, in order

**W1. Drive on a full screen (O1 to O3).** Files: `windows-app/src/session.rs`,
`settings.rs`, `settings_page.rs`, `shell.rs`; `core/src/session.rs`,
`confirm.rs`; `windows/src/win/input.rs`, `keys.rs`, `capability.rs`; READMEs,
`SECURITY.md`, D12.

1. Setting `drive_screen_consent`, off, given only on its own page with the
   0.7 s rule. `plan()` allows a full screen only with it. Background stays
   with one app.
2. `answer_confirm(yes)` marks the question approved; it closes as yes once no
   untagged event has come for 300 ms, or at 1.5 s. Every other end is a no.
3. Not built (O4): in `handle(Commands)`, poll the user before the queue grows.
4. Refuse pointer and keys on windows of password managers, and while an
   elevated window is in front. Unknown means refused. Prefix `off_target_window`.
5. Log the kind of event that ended a line, never the text.

Tests: hold, limit, Esc and deadline during the hold, both refusals; on the
desktop `a_hand_that_leaves_after_a_yes` and `by_hand_ten_approvals`, each scope.
Accept: played hand 10 of 10 in both scopes; real hand at least 9 of 10 in each;
stop times as in PR 25. Do not touch `InputArbiter`, `on_user_event`,
`TypingWatch`, the pill's rules, `ConfirmPolicy`, the headless refusal.

**W2. Measure a step** (needs the owner's key and yes). Ten steps on the
fixture: age of the frame, planner, checker, post, next changed frame, human.
No number for speed is promised before this.

**W3. A look right after every act.** `core/src/driver.rs`: a frame about 150 ms
after the results, four a second during a task, one at rest. Accept: median from
act to changed frame at most 300 ms; no frame before consent.

**W4. Fewer questions for typing (O5).** Accept: the fixture's Name field asks 0
of 10 times, a password field 10 of 10, a failed read asks.

**W5. Open an app by name.** Needs a design first: which names resolve, never a
path or a command, and how the gate judges it.

**W6. Words while it works (O6).** Not checked: how the brain's stop and the next
start meet.

**W7.** Casper's own box and ghost move away from a planned click, and Drive
follows the front window to the other monitor. Needs a design.

## Not promised

The speed of a native agent; no questions for passwords, payments, sending and
deleting; administrator windows, UAC and the lock screen; both monitors at once;
a yes by voice.
