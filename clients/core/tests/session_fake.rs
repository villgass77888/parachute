//! A whole client session against a scripted brain in memory, with the fake
//! OS backends. Nothing on this machine is captured or touched.

use std::cell::{Cell, RefCell};
use std::rc::Rc;
use std::time::{Duration, Instant};

use freefall_client_core::backend::{AxAction, Backends, Capture, DISPLAY_GONE, Frame, Input};
use freefall_client_core::confirm::{self, End};
use freefall_client_core::fakes::{self, FakeHandles, OverlayHandles, Shown};
use freefall_client_core::media;
use freefall_client_core::plan::PlannedEvent;
use freefall_client_core::privacy::{self, AxNode, CapturePlan, CaptureScope, TargetBinding, WindowInfo};
use freefall_client_core::protocol::*;
use freefall_client_core::safety::{self, ConfirmPolicy, Decision, UserEvent, UserEventKind};
use freefall_client_core::transport::{Incoming, MemTransport, Transport, mem_pair};
use freefall_client_core::{Client, ClientConfig};
use serde_json::{Value, json};

const APP: TargetBinding = TargetBinding {
    pid: 4242,
    start_time: 1,
};
const T: Duration = Duration::from_millis(200);

struct Brain(MemTransport);

impl Brain {
    fn say(&mut self, kind: &str, data: Value) {
        let env = json!({"type": kind, "id": "evt_b", "session": "s_1", "ts": 1.0, "data": data});
        self.0.send_text(env.to_string()).unwrap();
    }
    /// The next text event from the client (binary frames are returned as `media`).
    fn next(&mut self) -> (String, Value) {
        match self.0.recv(T).unwrap().expect("client sent nothing") {
            Incoming::Text(t) => {
                let v: Value = serde_json::from_str(&t).unwrap();
                (v["type"].as_str().unwrap().to_string(), v["data"].clone())
            }
            Incoming::Binary(b) => {
                let (kind, ts, seq, _) = media::decode(&b).unwrap();
                ("media".into(), json!({"kind": kind as u8, "ts": ts, "seq": seq}))
            }
            Incoming::Closed => panic!("closed"),
        }
    }
    /// The report of a drive session comes by the clock, between anything, so
    /// it is passed over unless it is what is waited for.
    fn expect(&mut self, kind: &str) -> Value {
        let (mut k, mut d) = self.next();
        while k == ev::CLIENT_STATE && kind != ev::CLIENT_STATE {
            (k, d) = self.next();
        }
        assert_eq!(k, kind, "{d}");
        d
    }
    fn idle(&mut self) -> bool {
        loop {
            match self.0.recv(Duration::from_millis(20)).unwrap() {
                Some(Incoming::Text(t)) if t.contains(ev::CLIENT_STATE) => {}
                other => return other.is_none(),
            }
        }
    }
    /// Not even a report.
    fn silent(&mut self) -> bool {
        self.0.recv(Duration::from_millis(20)).unwrap().is_none()
    }
}

fn session(mode: Mode, private: bool) -> (Client<MemTransport>, Brain, FakeHandles) {
    session_with(mode, private, |_| {})
}

fn session_with(
    mode: Mode,
    private: bool,
    tweak: impl FnOnce(&mut ClientConfig),
) -> (Client<MemTransport>, Brain, FakeHandles) {
    let (client_end, brain_end) = mem_pair();
    let (backends, handles) = fakes::backends(private.then_some(APP));
    let mut cfg = ClientConfig::new("freefall-test/0.1");
    cfg.mode = mode;
    if private {
        cfg.scope = CaptureScope::Private {
            display: 1,
            binding: APP,
            name: "FixtureApp".into(),
        };
    }
    tweak(&mut cfg);
    let mut brain = Brain(brain_end);
    brain.say("session.created", json!({"session": "s_1", "brain": "freefall/0.2"}));
    let mut c = Client::new(cfg, client_end, backends);
    c.start(Duration::from_secs(1)).unwrap();
    let create = brain.expect("session.create");
    assert_eq!(create["mode"], json!(mode.as_str()));
    (c, brain, handles)
}

fn command(brain: &mut Brain, c: &mut Client<MemTransport>, cmds: Value) -> Vec<Value> {
    brain.say("computer.commands", json!({ "cmds": cmds }));
    c.pump(T).unwrap();
    brain.expect("computer.command.results")["results"]
        .as_array()
        .unwrap()
        .clone()
}

fn button(title: &str, rect: [i64; 4], enabled: bool) -> AxNode {
    AxNode {
        role: "button".into(),
        title: Some(title.into()),
        enabled,
        owner: Some(APP),
        rect,
        ..Default::default()
    }
}

#[test]
fn password_manager_windows_are_hidden_from_every_frame_unless_turned_off() {
    // A 1Password-like window over the FixtureApp window, and one off the display.
    let vault = [200.0, 150.0, 300.0, 200.0];
    for private in [false, true] {
        let (mut c, mut brain, h) = session(Mode::DryRun, private);
        h.password_managers
            .borrow_mut()
            .extend([vault, [5000.0, 0.0, 10.0, 10.0]]);
        assert!(c.capture_once().unwrap());
        brain.expect("media");
        assert_eq!(h.plans.borrow().last().unwrap().hide, vec![vault], "private={private}");
    }
    let (mut c, mut brain, h) = session_with(Mode::DryRun, false, |cfg| cfg.hide_password_managers = false);
    h.password_managers.borrow_mut().push(vault);
    h.opens_during_grab.borrow_mut().push([0.0, 0.0, 50.0, 50.0]);
    assert!(c.capture_once().unwrap());
    brain.expect("media");
    assert!(h.plans.borrow().last().unwrap().hide.is_empty());
    assert!(
        h.hidden.borrow().last().unwrap().is_empty(),
        "turned off: nothing read after the grab either"
    );
}

#[test]
fn a_password_manager_that_opens_during_the_grab_is_hidden_too() {
    // The list is read before the grab and again after it: a window that
    // came up in between is blacked out in this frame, not the next one.
    let (vault, prompt) = ([200.0, 150.0, 300.0, 200.0], [600.0, 100.0, 200.0, 120.0]);
    let (mut c, mut brain, h) = session(Mode::DryRun, false);
    h.password_managers.borrow_mut().push(vault);
    h.opens_during_grab.borrow_mut().push(prompt);
    assert!(c.capture_once().unwrap());
    brain.expect("media");
    assert_eq!(h.plans.borrow().last().unwrap().hide, vec![vault]);
    assert_eq!(*h.hidden.borrow().last().unwrap(), vec![vault, vault, prompt]);
}

#[test]
fn frames_say_they_were_captured_after_the_inputs_before_them() {
    // The brain's settle counts a frame captured after a command's `at` as
    // showing that command, even when the frame beats the acknowledgement.
    let (mut c, mut brain, _h) = session(Mode::DryRun, false);
    assert!(c.capture_once().unwrap());
    brain.expect("media");
    let first = brain.expect("media.frame.meta")["captured"].as_f64().unwrap();
    let r = command(
        &mut brain,
        &mut c,
        json!([{"cmd_id": "c1", "line": "click 640 360", "frame_seq": 1, "mode": "dry-run"}]),
    );
    let at = r[0]["at"].as_f64().unwrap();
    assert!(first <= at);
    std::thread::sleep(Duration::from_millis(2));
    assert!(c.capture_once().unwrap());
    let ts = brain.expect("media")["ts"].as_f64().unwrap();
    let captured = brain.expect("media.frame.meta")["captured"].as_f64().unwrap();
    assert!(at < captured && captured <= ts, "{at} < {captured} <= {ts}");
}

#[test]
fn commands_inherit_the_batch_frame_unless_they_name_their_own() {
    let (mut c, mut brain, h) = session(Mode::DryRun, false);
    assert!(c.capture_once().unwrap());
    assert_eq!(brain.expect("media")["seq"], 1);
    brain.expect(ev::FRAME_META);
    let mut send = |batch| {
        brain.say(ev::COMMANDS, batch);
        c.pump(T).unwrap();
        brain.expect(ev::COMMAND_RESULTS)["results"].take()
    };

    let results = send(json!({"frame_seq": 1, "cmds": [
        {"cmd_id": "batch", "line": "click 10 20"},
        {"cmd_id": "legacy", "line": "click 10 20", "seq": 99},
        {"cmd_id": "own", "line": "click 10 20", "frame_seq": 0, "seq": 1}
    ]}));
    assert_eq!(results[0]["ok"], true, "{results}");
    assert_eq!(results[0]["observed"]["planned"][0], "mouse_move 10.5 20.5");
    assert_eq!(results[1]["ok"], true);
    assert_eq!(results[2]["error"], "no_frame_mapping");

    let results = send(json!({"frame_seq": 99, "cmds": [
        {"cmd_id": "override", "line": "click 10 20", "frame_seq": 1},
        {"cmd_id": "unavailable", "line": "click 10 20", "seq": 1}
    ]}));
    assert_eq!(results[0]["ok"], true);
    assert_eq!(results[1]["error"], "no_frame_mapping");

    let results = send(json!({"cmds": [
        {"cmd_id": "legacy", "line": "click 10 20", "seq": 1},
        {"cmd_id": "missing", "line": "click 10 20"}
    ]}));
    assert_eq!(results[0]["ok"], true);
    assert_eq!(results[1]["error"], "no_frame_mapping");
    assert!(h.posted.borrow().is_empty());
}

#[test]
fn full_screen_dry_run_plans_and_posts_nothing() {
    let (mut c, mut brain, h) = session(Mode::DryRun, false);
    assert!(c.capture_once().unwrap());
    assert_eq!(brain.expect("media")["seq"], json!(1));
    let meta = brain.expect("media.frame.meta");
    assert_eq!((meta["width"].clone(), meta.get("region")), (json!(1280), None));
    assert!(brain.idle(), "no element table without a bound target");
    let r = command(
        &mut brain,
        &mut c,
        json!([
            {"cmd_id": "c1", "line": "click 640 360", "frame_seq": 1, "mode": "dry-run"},
            {"cmd_id": "c2", "line": "type \"hello\"", "frame_seq": 1, "mode": "dry-run"},
            {"cmd_id": "c3", "line": "say \"hi\"", "frame_seq": 1, "mode": "dry-run"},
            {"cmd_id": "c4", "line": "click 640 360", "frame_seq": 99, "mode": "dry-run"},
            {"cmd_id": "c5", "line": "click 640 360", "frame_seq": 1, "mode": "drive"},
            {"cmd_id": "c6", "line": "press #1", "frame_seq": 1, "mode": "dry-run", "element": {"table": "t1", "n": 1}},
        ]),
    );
    assert_eq!(r[0]["observed"]["via"], json!("dry-run"));
    assert_eq!(
        r[0]["observed"]["planned"],
        json!(["mouse_move 640.5 360.5", "mouse_down left", "mouse_up left"])
    );
    assert_eq!(r[1]["observed"]["planned"], json!(["unicode 5 chars"]));
    assert_eq!(r[2]["observed"]["via"], json!("noop"));
    assert_eq!(r[3]["error"], json!("no_frame_mapping"));
    assert!(r[4]["error"].as_str().unwrap().starts_with("bad_command: mode drive"));
    assert_eq!(r[5]["error"], json!("no_target_app"));
    assert!(h.posted.borrow().is_empty(), "dry-run never posts");
    assert!(h.ax_reads.borrow().is_empty(), "no app is read without a target");
}

#[test]
fn confirmations_are_denied_and_queries_never_read_other_apps() {
    let (mut c, mut brain, h) = session(Mode::DryRun, false);
    assert_eq!(c.cfg.confirm, ConfirmPolicy::Deny);
    brain.say(
        "confirm.request",
        json!({"confirm_id": "k1", "cmd_id": "c1", "summary": "press return (send)", "countdown_s": 60}),
    );
    c.pump(T).unwrap();
    assert_eq!(
        brain.expect("confirm.reply"),
        json!({"confirm_id": "k1", "approved": false})
    );
    brain.say("ax.query", json!({"query_id": "q1"}));
    c.pump(T).unwrap();
    assert_eq!(
        brain.expect("ax.result"),
        json!({"query_id": "q1", "app": null, "elements": []})
    );
    assert!(h.ax_reads.borrow().is_empty());
}

#[test]
fn private_background_session_acts_on_the_target_without_the_pointer() {
    let (mut c, mut brain, h) = session(Mode::Background, true);
    h.tree.borrow_mut().extend([
        button("Search", [600, 300, 80, 30], true),
        button("Later", [100, 100, 80, 30], false),
    ]);
    assert!(c.capture_once().unwrap());
    brain.expect("media");
    let meta = brain.expect("media.frame.meta");
    assert_eq!(meta["region"], json!([92.0, 92.0, 816.0, 516.0]));
    assert_eq!(meta["windows"], json!(1));
    let table = brain.expect("ax.elements");
    assert_eq!(table["table"], json!("t1"));
    assert_eq!(table["elements"][0]["title"], json!("Search"));
    assert_eq!(table["elements"][1]["enabled"], json!(false));
    assert!(c.capture_once().unwrap());
    brain.expect("media");
    brain.expect("media.frame.meta");
    assert_eq!(brain.expect("ax.elements")["unchanged"], json!(true));

    let el = |n| json!({"table": "t1", "n": n});
    let r = command(
        &mut brain,
        &mut c,
        json!([
            {"cmd_id": "c1", "line": "press #1", "frame_seq": 2, "mode": "background", "element": el(1)},
            {"cmd_id": "c2", "line": "type #1 \"Jev\"", "frame_seq": 2, "mode": "background", "element": el(1)},
            {"cmd_id": "c3", "line": "press #2", "frame_seq": 2, "mode": "background", "element": el(2)},
            {"cmd_id": "c4", "line": "press #1", "frame_seq": 2, "mode": "background", "element": {"table": "t9", "n": 1}},
            {"cmd_id": "c5", "line": "click 10 10", "frame_seq": 2, "mode": "background"},
        ]),
    );
    assert_eq!(r[0]["observed"]["via"], json!("ax-press"));
    assert_eq!(r[1]["observed"]["via"], json!("ax-insert"));
    assert_eq!(r[2]["error"], json!("element_disabled"));
    assert_eq!(r[3]["error"], json!("stale_target"));
    assert_eq!(r[4]["observed"]["via"], json!("pid-events"));
    assert_eq!(h.acted.borrow().len(), 2);
    assert!(h.posted.borrow().iter().all(|(m, _)| *m == Mode::Background));

    // The element moved: the old table no longer holds.
    h.tree.borrow_mut()[0].rect = [10, 10, 80, 30];
    let r = command(
        &mut brain,
        &mut c,
        json!([{"cmd_id": "c6", "line": "press #1", "frame_seq": 2, "mode": "background", "element": el(1)}]),
    );
    assert_eq!(r[0]["error"], json!("stale_target"));
    // Queries answer with the target's elements only.
    brain.say("ax.query", json!({"query_id": "q1"}));
    c.pump(T).unwrap();
    let res = brain.expect("ax.result");
    assert_eq!(res["app"], json!("FixtureApp"));
    assert_eq!(res["elements"].as_array().unwrap().len(), 2);
    assert!(h.ax_reads.borrow().iter().all(|b| *b == APP));
}

#[test]
fn background_refuses_focus_stealing_element_lines_and_says_why() {
    // #747: in Background mode a focus line, or a press on a text field (which
    // focuses it), would pull the target to the front. The client refuses it
    // before the backend is called, and the refusal goes back to the brain as
    // a failed result with a reason, never dropped.
    let (mut c, mut brain, h) = session(Mode::Background, true);
    let field = AxNode {
        role: "field".into(),
        title: Some("Name".into()),
        enabled: true,
        owner: Some(APP),
        rect: [300, 400, 200, 30],
        ..Default::default()
    };
    h.tree
        .borrow_mut()
        .extend([button("Search", [600, 300, 80, 30], true), field]);
    assert!(c.capture_once().unwrap());
    brain.expect("media");
    brain.expect("media.frame.meta");
    let table = brain.expect("ax.elements");
    assert_eq!(table["elements"][0]["title"], json!("Search"));
    assert_eq!(table["elements"][1]["role"], json!("field"));

    let el = |n| json!({"table": "t1", "n": n});
    let r = command(
        &mut brain,
        &mut c,
        json!([
            {"cmd_id": "c1", "line": "focus #1", "frame_seq": 1, "mode": "background", "element": el(1)},
            {"cmd_id": "c2", "line": "press #2", "frame_seq": 1, "mode": "background", "element": el(2)},
            {"cmd_id": "c3", "line": "focus #2", "frame_seq": 1, "mode": "background", "element": el(2)},
            {"cmd_id": "c4", "line": "press #1", "frame_seq": 1, "mode": "background", "element": el(1)},
            {"cmd_id": "c5", "line": "type #2 \"Ada\"", "frame_seq": 1, "mode": "background", "element": el(2)},
        ]),
    );
    assert_eq!(r.len(), 5, "every line gets a result: {r:?}");
    for (i, id) in ["c1", "c2", "c3"].iter().enumerate() {
        assert_eq!(r[i]["cmd_id"], json!(id));
        assert_eq!(r[i]["ok"], json!(false), "{id} is refused: {}", r[i]);
        let why = r[i]["error"].as_str().expect("a refusal carries its reason");
        assert!(why.starts_with("background_focus: "), "{why}");
        assert!(why.contains("Drive mode"), "the reason says what to do instead: {why}");
    }
    // Pressing a button and typing into a field still run in Background.
    assert_eq!(r[3]["observed"]["via"], json!("ax-press"));
    assert_eq!(r[4]["observed"]["via"], json!("ax-insert"));
    let acted = h.acted.borrow();
    assert_eq!(acted.len(), 2, "the refused lines never reached the backend: {acted:?}");
    assert!(acted.iter().all(|(_, a)| *a != AxAction::Focus));
}

#[test]
fn private_capture_stops_for_good_when_the_pid_is_reused() {
    let (mut c, mut brain, h) = session(Mode::DryRun, true);
    assert!(c.capture_once().unwrap());
    while !brain.idle() {}
    h.alive.borrow_mut().insert(APP.pid, 999); // same pid, another process
    assert!(!c.capture_once().unwrap());
    h.alive.borrow_mut().insert(APP.pid, APP.start_time);
    assert!(!c.capture_once().unwrap(), "latched");
    assert!(brain.idle(), "nothing sent after the guard tripped");
    assert_eq!(*h.grabs.borrow(), 2);
    assert!(c.log.iter().any(|l| l.contains("pid was reused")));
}

#[test]
fn escape_twice_nacks_and_stops_every_later_command() {
    let (mut c, mut brain, h) = session(Mode::Background, true);
    c.capture_once().unwrap();
    while !brain.idle() {}
    let esc = |t| UserEvent {
        kind: UserEventKind::KeyDown { escape: true },
        tag: 0,
        t,
    };
    assert_eq!(c.on_user_event(esc(1.0)).unwrap(), Decision::Ignore);
    assert_eq!(c.on_user_event(esc(1.4)).unwrap(), Decision::KillAll);
    assert_eq!(
        brain.expect("computer.input.nack"),
        json!({"scope": "escape", "cmd_ids": [], "released": []})
    );
    assert!(c.stopped());
    let r = command(
        &mut brain,
        &mut c,
        json!([{"cmd_id": "c1", "line": "click 10 10", "frame_seq": 1, "mode": "background"}]),
    );
    assert_eq!(r[0]["ok"], json!(false));
    assert!(h.posted.borrow().is_empty());
    assert!(!c.capture_once().unwrap());
}

#[test]
fn guide_mode_refuses_every_acting_command_and_posts_nothing() {
    let (mut c, mut brain, h) = session(Mode::Guide, true);
    h.tree.borrow_mut().push(button("Search", [600, 300, 80, 30], true));
    assert!(c.capture_once().unwrap());
    while !brain.idle() {}
    let el = json!({"table": "t1", "n": 1});
    // A brain (buggy or compromised) sending acting lines in guide: every one refused here.
    let r = command(
        &mut brain,
        &mut c,
        json!([
            {"cmd_id": "c1", "line": "click 10 10", "frame_seq": 1, "mode": "guide"},
            {"cmd_id": "c2", "line": "press return", "frame_seq": 1},
            {"cmd_id": "c3", "line": "type \"hi\"", "frame_seq": 1, "mode": "guide"},
            {"cmd_id": "c4", "line": "press #1", "frame_seq": 1, "mode": "guide", "element": el},
            {"cmd_id": "c5", "line": "focus #1", "frame_seq": 1, "mode": "guide", "element": el},
            {"cmd_id": "c6", "line": "scroll 10 10 0 3", "frame_seq": 1, "mode": "guide"},
            {"cmd_id": "c7", "line": "say \"It is the blue button\"", "frame_seq": 1, "mode": "guide"},
        ]),
    );
    for res in &r[..6] {
        assert_eq!(res["ok"], json!(false), "{res}");
        assert_eq!(res["error"], json!("bad_command: guide mode never acts"), "{res}");
    }
    assert_eq!(r[6]["observed"]["via"], json!("noop"), "say is not input");
    assert!(h.posted.borrow().is_empty(), "nothing posted in guide");
    assert!(h.acted.borrow().is_empty(), "no accessibility action in guide");
}

/// Three screens: the main one, one right of it, and one left of it and higher.
fn three_screens() -> Rc<RefCell<Vec<DisplayInfo>>> {
    let at = [(1, [0.0, 0.0]), (3, [1280.0, 0.0]), (7, [-1280.0, -200.0])];
    Rc::new(RefCell::new(at.map(|(id, origin)| fakes::screen(id, origin)).to_vec()))
}

#[test]
fn a_full_screen_session_announces_its_display_first_and_clicks_on_it() {
    let (client_end, brain_end) = mem_pair();
    let mut brain = Brain(brain_end);
    brain.say("session.created", json!({"session": "s_1", "brain": "test"}));
    let (mut backends, h) = fakes::backends(None);
    backends.capture = Box::new(fakes::FakeCapture {
        displays: three_screens(),
        ..Default::default()
    });
    let mut cfg = ClientConfig::new("freefall-windows/0.1");
    cfg.scope = CaptureScope::FullScreen { display: 7 };
    let mut c = Client::new(cfg, client_end, backends);
    c.start(T).unwrap();
    let create: SessionCreate = serde_json::from_value(brain.expect("session.create")).unwrap();
    assert_eq!(create.displays.iter().map(|d| d.id).collect::<Vec<_>>(), [7, 1, 3]);
    assert!(c.capture_once().unwrap());
    brain.expect("media");
    assert_eq!(brain.expect("media.frame.meta")["display"], 7);
    let r = command(
        &mut brain,
        &mut c,
        json!([{"cmd_id": "p", "line": "click 10 10", "frame_seq": 1, "mode": "dry-run"}]),
    );
    assert_eq!(r[0]["observed"]["planned"][0], "mouse_move -1269.5 -189.5");
    assert!(h.posted.borrow().is_empty());
}

#[test]
fn a_display_that_is_gone_ends_the_session_and_no_other_is_shown() {
    let (client_end, brain_end) = mem_pair();
    let mut brain = Brain(brain_end);
    brain.say("session.created", json!({"session": "s_1", "brain": "test"}));
    let (mut backends, _h) = fakes::backends(None);
    let displays = three_screens();
    let all = displays.borrow().clone();
    let moved = vec![all[0].clone(), fakes::screen(7, [-1280.0, 0.0])];
    let capture = fakes::FakeCapture {
        displays,
        // It moves, and then it is unplugged.
        layouts: Rc::new(RefCell::new([all.clone(), moved, all[..2].to_vec()].into())),
        ..Default::default()
    };
    let (plans, grabs) = (capture.plans.clone(), capture.grabs.clone());
    backends.capture = Box::new(capture);
    let mut cfg = ClientConfig::new("freefall-windows/0.1");
    cfg.scope = CaptureScope::FullScreen { display: 7 };
    let mut c = Client::new(cfg, client_end, backends);
    c.start(T).unwrap();
    for origin in [[-1280.0, -200.0], [-1280.0, 0.0]] {
        assert!(c.capture_once().unwrap());
        let region = plans.borrow().last().unwrap().region;
        assert_eq!(region, [origin[0], origin[1], 1280.0, 800.0]);
    }
    assert_eq!(c.capture_once(), Err(DISPLAY_GONE.to_string()));
    assert_eq!(*grabs.borrow(), 2, "no other screen instead");
}

#[test]
fn windows_private_session_announces_the_selected_display_before_the_first_frame() {
    let (client_end, brain_end) = mem_pair();
    let mut brain = Brain(brain_end);
    brain.say("session.created", json!({"session": "s_1", "brain": "test"}));
    let (mut backends, h) = fakes::backends(Some(APP));
    backends.capture = Box::new(fakes::FakeCapture {
        displays: three_screens(),
        windows: vec![WindowInfo {
            owner: APP,
            rect: [-1280.0, -200.0, 1280.0, 800.0],
            on_screen: true,
        }],
        owner: Some(APP),
        ..Default::default()
    });
    let mut cfg = ClientConfig::new("freefall-windows/0.1");
    cfg.scope = CaptureScope::Private {
        display: 7,
        binding: APP,
        name: "FixtureApp".into(),
    };
    let mut c = Client::new(cfg, client_end, backends);
    c.start(T).unwrap();
    let create: SessionCreate = serde_json::from_value(brain.expect("session.create")).unwrap();
    assert_eq!(create.displays.iter().map(|d| d.id).collect::<Vec<_>>(), [7, 1, 3]);
    assert!(c.capture_once().unwrap());
    brain.expect("media");
    let meta = brain.expect("media.frame.meta");
    assert_eq!(meta["display"], 7);
    assert_eq!(meta["region"], json!([-1280.0, -200.0, 1280.0, 800.0]));
    brain.expect("ax.elements");
    let r = command(
        &mut brain,
        &mut c,
        json!([{"cmd_id": "p", "line": "click 10 10", "frame_seq": 1, "mode": "dry-run"}]),
    );
    assert_eq!(r[0]["observed"]["planned"][0], "mouse_move -1269.5 -189.5");
    assert!(h.posted.borrow().is_empty());
}

#[test]
fn each_capture_cycle_reads_the_live_display_layout() {
    // Public #748: a monitor moved after startup. The session refreshes the
    // layout before it reads bounds, so the frame's region follows the
    // monitor instead of the startup coordinates (Private mode found no
    // target window there before).
    struct Moving {
        inner: fakes::FakeCapture,
        /// Where the OS has the monitor now; `live` catches up on refresh.
        os: Rc<Cell<[f64; 2]>>,
        live: [f64; 2],
    }

    impl Capture for Moving {
        fn refresh(&mut self) {
            self.live = self.os.get();
        }
        fn displays(&self) -> Vec<DisplayInfo> {
            vec![fakes::screen(1, self.live)]
        }
        fn display_bounds(&self, _display: u32) -> Option<[f64; 4]> {
            Some([self.live[0], self.live[1], 1280.0, 800.0])
        }
        fn windows(&self) -> Vec<WindowInfo> {
            // Windows are always read live, as on Windows.
            let o = self.os.get();
            vec![WindowInfo {
                owner: APP,
                rect: [o[0] + 10.0, o[1] + 10.0, 400.0, 300.0],
                on_screen: true,
            }]
        }
        fn grab(&mut self, display: u32, plan: &CapturePlan) -> Result<Frame, String> {
            self.inner.grab(display, plan)
        }
    }

    let os = Rc::new(Cell::new([0.0, 0.0]));
    let (client_end, brain_end) = mem_pair();
    let mut brain = Brain(brain_end);
    brain.say("session.created", json!({"session": "s_1", "brain": "test"}));
    let (mut backends, _h) = fakes::backends(Some(APP));
    backends.capture = Box::new(Moving {
        inner: fakes::FakeCapture {
            owner: Some(APP),
            ..Default::default()
        },
        os: os.clone(),
        live: [0.0, 0.0],
    });
    let mut cfg = ClientConfig::new("freefall-windows/0.1");
    cfg.scope = CaptureScope::Private {
        display: 1,
        binding: APP,
        name: "FixtureApp".into(),
    };
    let mut c = Client::new(cfg, client_end, backends);
    c.start(T).unwrap();
    brain.expect("session.create");
    assert!(c.capture_once().unwrap());
    brain.expect("media");
    assert_eq!(
        brain.expect("media.frame.meta")["region"],
        json!([2.0, 2.0, 416.0, 316.0])
    );
    brain.expect("ax.elements");

    // The user moves the monitor 1280 points right and 200 down. The
    // window keeps its place on it; the region (8 points of padding)
    // follows.
    os.set([1280.0, 200.0]);
    assert!(c.capture_once().unwrap());
    brain.expect("media");
    assert_eq!(
        brain.expect("media.frame.meta")["region"],
        json!([1282.0, 202.0, 416.0, 316.0])
    );
}

#[test]
fn session_create_carries_the_platform() {
    let (client_end, brain_end) = mem_pair();
    let mut brain = Brain(brain_end);
    brain.say("session.created", json!({"session": "s_1", "brain": "freefall/0.2"}));
    let mut c = Client::new(
        ClientConfig::new("freefall-windows/0.1"),
        client_end,
        fakes::backends(None).0,
    );
    c.start(Duration::from_secs(1)).unwrap();
    assert_eq!(brain.expect("session.create")["platform"], json!("windows"));
    let (_, mut brain2) = {
        let (client_end, brain_end) = mem_pair();
        let mut b = Brain(brain_end);
        b.say("session.created", json!({"session": "s_2", "brain": "freefall/0.2"}));
        let mut c = Client::new(
            ClientConfig::new("freefall-test/0.1"),
            client_end,
            fakes::backends(None).0,
        );
        c.start(Duration::from_secs(1)).unwrap();
        (c, b)
    };
    assert_eq!(
        brain2.expect("session.create").get("platform"),
        None,
        "absent means macos"
    );
}

fn drive_session() -> (Client<MemTransport>, Brain, FakeHandles) {
    let (client_end, brain_end) = mem_pair();
    let (backends, handles) = fakes::backends(None);
    let mut cfg = ClientConfig::new("freefall-test/0.1");
    cfg.mode = Mode::Drive;
    cfg.drive_consent = true;
    let mut brain = Brain(brain_end);
    brain.say("session.created", json!({"session": "s_1", "brain": "freefall/0.2"}));
    let mut c = Client::new(cfg, client_end, backends);
    c.start(Duration::from_secs(1)).unwrap();
    brain.expect("session.create");
    assert!(c.capture_once().unwrap());
    while !brain.idle() {}
    (c, brain, handles)
}

fn cmd(id: &str, line: &str) -> Value {
    json!({"cmd_id": id, "line": line, "frame_seq": 1, "mode": "drive"})
}

/// A monitor that hands out one batch of user events per poll, in order.
fn monitor(polls: Vec<Vec<UserEvent>>) -> Box<dyn FnMut() -> Vec<UserEvent>> {
    let mut polls = polls.into_iter();
    Box::new(move || polls.next().unwrap_or_default())
}

const CLICK: UserEvent = UserEvent {
    kind: UserEventKind::MouseDown,
    tag: 0,
    t: 1.0,
};

fn esc(t: f64) -> UserEvent {
    UserEvent {
        kind: UserEventKind::KeyDown { escape: true },
        tag: 0,
        t,
    }
}

#[test]
fn escape_twice_releases_what_the_agent_holds() {
    let (mut c, mut brain, h) = drive_session();
    let r = command(
        &mut brain,
        &mut c,
        json!([cmd("c1", "hold control"), cmd("c2", "hold mouse")]),
    );
    assert!(r.iter().all(|r| r["ok"] == json!(true)), "{r:?}");
    assert_eq!(h.held.borrow().names(), ["control", "mouse_left"]);
    c.on_user_event(esc(1.0)).unwrap();
    // The first Esc while the agent holds keys is already a takeover: it lets go.
    let first = brain.expect("computer.input.nack");
    assert_eq!(first["scope"], json!("user-input"));
    assert_eq!(first["released"], json!(["control", "mouse_left"]));
    assert_eq!(c.on_user_event(esc(1.3)).unwrap(), Decision::KillAll);
    assert_eq!(brain.expect("computer.input.nack")["scope"], json!("escape"));
    assert!(h.held.borrow().is_empty());
    let posted = h.posted.borrow();
    let tail: Vec<String> = posted.iter().rev().take(2).map(|(_, e)| e.to_string()).collect();
    assert_eq!(
        tail,
        ["key_up control", "mouse_up left"],
        "button up, then the key, actually posted"
    );
}

#[test]
fn a_stop_mid_drag_lets_go_where_the_button_went_down() {
    // Esc twice, a takeover or exit while the agent drags: letting go over
    // whatever the pointer was dragged onto would fire it.
    let lines = ["move 10 72", "hold mouse", "move 640 360"];
    for stop in ["esc", "exit"] {
        let (mut c, mut brain, h) = drive_session();
        let batch: Vec<Value> = lines
            .iter()
            .enumerate()
            .map(|(i, l)| cmd(&format!("c{i}"), l))
            .collect();
        let r = command(&mut brain, &mut c, json!(batch));
        assert!(r.iter().all(|r| r["ok"] == json!(true)), "{r:?}");
        let down = h.posted.borrow()[0].1.to_string(); // the move before the button went down
        if stop == "esc" {
            c.on_user_event(esc(1.0)).unwrap();
        } else {
            drop(c);
        }
        let posted = h.posted.borrow();
        let tail: Vec<String> = posted.iter().rev().take(2).rev().map(|(_, e)| e.to_string()).collect();
        assert_eq!(tail, [down.as_str(), "mouse_up left"], "{stop}");
        assert!(h.held.borrow().is_empty());
    }
    // The brain's own `release all` ends the drag where the pointer is.
    let (mut c, mut brain, h) = drive_session();
    let mut batch: Vec<Value> = lines
        .iter()
        .enumerate()
        .map(|(i, l)| cmd(&format!("c{i}"), l))
        .collect();
    batch.push(cmd("c9", "release all"));
    command(&mut brain, &mut c, json!(batch));
    let posted: Vec<String> = h.posted.borrow().iter().map(|(_, e)| e.to_string()).collect();
    assert_eq!(posted.len(), 4, "{posted:?}"); // no move back
    assert_eq!(posted[3], "mouse_up left");
}

#[test]
fn takeover_fires_while_a_batch_runs_and_the_rest_never_runs() {
    let (mut c, mut brain, h) = drive_session();
    // Nothing before c1; the user clicks before c2.
    c.set_user_monitor(monitor(vec![vec![], vec![CLICK]]));
    brain.say(
        "computer.commands",
        json!({"cmds": [cmd("c1", "hold shift"), cmd("c2", "press a"), cmd("c3", "press b")]}),
    );
    c.pump(T).unwrap();
    let nack = brain.expect("computer.input.nack");
    assert_eq!(
        nack,
        json!({"scope": "user-input", "cmd_ids": ["c2", "c3"], "released": ["shift"]})
    );
    let results = brain.expect("computer.command.results")["results"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(results[0]["ok"], json!(true));
    for r in &results[1..] {
        assert_eq!(r["error"], json!("bad_command: interrupted by the user"));
    }
    let keys: Vec<String> = h.posted.borrow().iter().map(|(_, e)| e.to_string()).collect();
    assert_eq!(
        keys,
        ["key_down shift", "key_up shift"],
        "c2 and c3 never posted, shift let go"
    );
}

#[test]
fn escape_twice_mid_batch_stops_before_the_next_command_in_any_mode() {
    // Background: takeover is off, Esc twice still stops the batch at once.
    let (mut c, mut brain, h) = session(Mode::Background, true);
    c.capture_once().unwrap();
    while !brain.idle() {}
    c.set_user_monitor(monitor(vec![vec![], vec![esc(1.0), esc(1.2)]]));
    let bg = |id: &str, n: u32| json!({"cmd_id": id, "line": format!("click {n} {n}"), "frame_seq": 1, "mode": "background"});
    brain.say(
        "computer.commands",
        json!({"cmds": [bg("c1", 10), bg("c2", 20), bg("c3", 30)]}),
    );
    c.pump(T).unwrap();
    assert_eq!(
        brain.expect("computer.input.nack"),
        json!({"scope": "escape", "cmd_ids": ["c2", "c3"], "released": []})
    );
    let results = brain.expect("computer.command.results")["results"]
        .as_array()
        .unwrap()
        .clone();
    assert_eq!(
        results.iter().map(|r| r["ok"].as_bool().unwrap()).collect::<Vec<_>>(),
        [true, false, false]
    );
    assert!(c.stopped());
    assert_eq!(h.posted.borrow().len(), 3, "only c1's move, down and up");
    // Every later batch is refused.
    let r = command(&mut brain, &mut c, json!([bg("c4", 40)]));
    assert_eq!(r[0]["error"], json!("bad_command: stopped by the user"));
    assert_eq!(h.posted.borrow().len(), 3);
}

#[test]
fn the_runner_loop_sees_takeover_while_the_agent_holds_a_key() {
    // Between brain messages nothing is in flight; a held key still makes the agent busy.
    let (mut c, mut brain, h) = drive_session();
    command(&mut brain, &mut c, json!([cmd("c1", "hold control")]));
    c.set_user_monitor(monitor(vec![vec![CLICK]]));
    assert_eq!(c.poll_user().unwrap(), Decision::Interrupt);
    assert_eq!(brain.expect("computer.input.nack")["released"], json!(["control"]));
    assert!(h.held.borrow().is_empty());
    // Nothing held, nothing in flight: a click is the user's own business.
    c.set_user_monitor(monitor(vec![vec![CLICK]]));
    assert_eq!(c.poll_user().unwrap(), Decision::Ignore);
}

#[test]
fn background_mode_never_takes_over_but_esc_twice_still_stops() {
    let (mut c, mut brain, h) = session(Mode::Background, true);
    c.capture_once().unwrap();
    while !brain.idle() {}
    c.set_user_monitor(monitor(vec![vec![], vec![CLICK], vec![CLICK]]));
    let bg = |id: &str, line: &str| json!({"cmd_id": id, "line": line, "frame_seq": 1, "mode": "background"});
    let r = command(
        &mut brain,
        &mut c,
        json!([bg("c1", "click 10 10"), bg("c2", "click 20 20")]),
    );
    assert!(
        r.iter().all(|r| r["ok"] == json!(true)),
        "the user keeps working elsewhere: {r:?}"
    );
    assert_eq!(h.posted.borrow().len(), 6);
    c.set_user_monitor(monitor(vec![vec![esc(2.0), esc(2.2)]]));
    assert_eq!(c.poll_user().unwrap(), Decision::KillAll);
    assert!(c.stopped());
}

#[test]
fn a_failed_post_releases_and_so_do_release_all_and_exit() {
    let (mut c, mut brain, h) = drive_session();
    // Windows cuts the post short after the first event of `press control+c`.
    *h.fail_after.borrow_mut() = Some(1);
    let r = command(&mut brain, &mut c, json!([cmd("c1", "press control+c")]));
    assert_eq!(r[0]["ok"], json!(false));
    assert!(h.held.borrow().is_empty(), "control was let go");
    assert!(
        h.released.borrow().contains(&vec!["control".to_string()]),
        "{:?}",
        h.released.borrow()
    );
    assert_eq!(h.posted.borrow().last().unwrap().1.to_string(), "key_up control");
    // `release all` lets go of everything.
    command(&mut brain, &mut c, json!([cmd("c2", "hold shift")]));
    let r = command(&mut brain, &mut c, json!([cmd("c3", "release all")]));
    assert_eq!(r[0]["observed"]["released"], json!(["shift"]));
    // Exit (or an error unwinding the client) lets go too.
    command(&mut brain, &mut c, json!([cmd("c4", "hold option")]));
    drop(c);
    assert_eq!(h.released.borrow().last().unwrap(), &vec!["option".to_string()]);
    assert!(h.held.borrow().is_empty());
}

#[test]
fn open_is_planned_in_dry_run_and_never_leaves_the_target() {
    let open = |name: &str, mode: &str| json!([{"cmd_id": "c1", "line": format!("open \"{name}\""), "frame_seq": 1, "mode": mode}]);
    let (mut c, mut brain, _) = session(Mode::DryRun, false);
    let r = command(&mut brain, &mut c, open("Notepad", "dry-run"));
    assert_eq!(r[0]["observed"], json!({"via": "dry-run", "planned": ["open"]}));
    let (mut c, mut brain, h) = session(Mode::Background, true);
    let r = command(&mut brain, &mut c, open("Notepad", "background"));
    assert_eq!(r[0]["error"], json!("off_target_app"));
    let r = command(&mut brain, &mut c, open("fixtureapp.exe", "background"));
    assert_eq!(
        r[0]["error"],
        json!("bad_command: this client cannot open apps or folders yet")
    );
    assert!(h.posted.borrow().is_empty());
}

#[test]
fn client_state_never_names_another_app() {
    let (mut c, mut brain, _) = session(Mode::DryRun, true);
    let other = TargetBinding { pid: 7, start_time: 7 };
    c.send_state(vec![], Point { x: 1.0, y: 2.0 }, Some(other)).unwrap();
    assert_eq!(brain.expect("client.state")["frontmost_app"], Value::Null);
    c.send_state(vec![], Point { x: 1.0, y: 2.0 }, Some(APP)).unwrap();
    assert_eq!(brain.expect("client.state")["frontmost_app"], json!("FixtureApp"));
}

/// The brain's gate counts the keys it is told are down, so a drive session
/// tells it, as the Mac app does.
#[test]
fn a_drive_session_reports_what_it_holds_when_that_changes() {
    let (mut c, mut brain, h) = session_with(Mode::Drive, true, |cfg| cfg.drive_consent = true);
    let look = |c: &mut Client<MemTransport>| {
        std::thread::sleep(Duration::from_millis(510));
        c.pump(Duration::ZERO).unwrap();
    };
    h.pointer.replace(Some(Point { x: 100.0, y: 200.0 }));
    h.frontmost.replace(Some(APP));
    look(&mut c);
    assert!(brain.silent(), "no picture yet, so no line can run");
    assert!(c.capture_once().unwrap());
    while !brain.silent() {}
    look(&mut c);
    let state = brain.expect("client.state");
    assert_eq!((&state["held"], &state["drive_consent"]), (&json!([]), &json!(true)));
    assert_eq!(state["frontmost_app"], json!("FixtureApp"));
    assert_eq!(state["pointer"], json!({"x": 100.0, "y": 200.0}));
    // A small move is nothing new; another app in front is, without its name.
    h.pointer.replace(Some(Point { x: 110.0, y: 190.0 }));
    look(&mut c);
    assert!(brain.silent());
    h.frontmost.replace(Some(TargetBinding { pid: 7, start_time: 7 }));
    look(&mut c);
    assert_eq!(brain.expect("client.state")["frontmost_app"], Value::Null);
    let r = command(&mut brain, &mut c, json!([cmd("c1", "hold ctrl")]));
    assert_eq!(r[0]["ok"], json!(true), "{r:?}");
    look(&mut c);
    assert_eq!(brain.expect("client.state")["held"], json!(["ctrl"]));
    command(&mut brain, &mut c, json!([cmd("c2", "release ctrl")]));
    look(&mut c);
    assert_eq!(brain.expect("client.state")["held"], json!([]));
    c.stop().unwrap();
    while !brain.silent() {}
    h.pointer.replace(Some(Point { x: 900.0, y: 900.0 }));
    look(&mut c);
    assert!(brain.silent(), "nothing after a stop");
    // The other modes hold nothing and say nothing.
    for mode in [Mode::DryRun, Mode::Guide, Mode::Background] {
        let (mut c, mut brain, h) = session(mode, true);
        h.pointer.replace(Some(Point { x: 1.0, y: 2.0 }));
        assert!(c.capture_once().unwrap());
        while !brain.silent() {}
        look(&mut c);
        assert!(brain.silent(), "{mode:?}");
    }
}

/// Without the consent no acting line runs, whatever the brain sends.
#[test]
fn drive_without_the_consent_acts_on_no_line() {
    let (mut c, mut brain, h) = session_with(Mode::Drive, true, |cfg| cfg.drive_consent = false);
    let lines = [
        "click 10 20",
        "type \"a\"",
        "press return",
        "hold shift",
        "scroll 10 20 0 1",
        "move 1 2",
    ];
    for line in lines {
        let r = command(&mut brain, &mut c, json!([cmd("c1", line)]));
        assert_eq!(r[0]["error"], json!("bad_command: drive needs consent"), "{line}");
    }
    assert!(h.posted.borrow().is_empty());
}

#[test]
fn a_wait_holds_back_later_commands_and_the_session_stays_responsive() {
    let (mut c, mut brain, _) = session(Mode::DryRun, false);
    let ids = |v: Value| -> Vec<Value> {
        let results = v["results"].as_array().unwrap();
        results.iter().map(|r| r["cmd_id"].clone()).collect()
    };
    let start = Instant::now();
    let line = |id: &str, line: &str| json!({"cmd_id": id, "line": line});
    brain.say(
        "computer.commands",
        json!({"cmds": [line("c1", "say \"a\""), line("c2", "wait 150"), line("c3", "say \"b\"")]}),
    );
    c.pump(T).unwrap();
    assert_eq!(ids(brain.expect("computer.command.results")), ["c1"]);
    // Frames, queries and more commands are handled while it waits.
    assert!(c.capture_once().unwrap());
    brain.expect("media");
    brain.expect("media.frame.meta");
    brain.say("ax.query", json!({"query_id": "q1"}));
    c.pump(T).unwrap();
    brain.expect("ax.result");
    brain.say("computer.commands", json!({"cmds": [line("c4", "say \"c\"")]}));
    c.pump(T).unwrap();
    assert!(brain.idle(), "c4 keeps its place in the queue");
    while c.results.len() < 4 {
        c.pump(Duration::from_secs(5)).unwrap(); // returns when the wait is over, not after 5 s
    }
    let took = start.elapsed();
    assert!(
        took >= Duration::from_millis(150) && took < Duration::from_secs(3),
        "{took:?}"
    );
    assert_eq!(ids(brain.expect("computer.command.results")), ["c2", "c3", "c4"]);
}

#[test]
fn stop_cuts_a_wait_short_and_drops_what_follows() {
    let batch = json!({"cmds": [cmd("c1", "hold shift"), cmd("c2", "wait 60"), cmd("c3", "press a")]});
    let (mut c, mut brain, h) = drive_session();
    brain.say("computer.commands", batch.clone());
    c.pump(T).unwrap();
    brain.expect("computer.command.results");
    assert_eq!(c.on_user_event(CLICK).unwrap(), Decision::Interrupt);
    assert_eq!(
        brain.expect("computer.input.nack"),
        json!({"scope": "user-input", "cmd_ids": ["c2", "c3"], "released": ["shift"]})
    );
    let refused = brain.expect("computer.command.results")["results"].clone();
    assert_eq!(refused[1]["error"], json!("bad_command: interrupted by the user"));

    // The brain ends the task: nothing is sent back, and Shift comes up.
    brain.say("computer.commands", batch);
    c.pump(T).unwrap();
    brain.expect("computer.command.results");
    brain.say("computer.label.updated", json!({"label": "Paused"}));
    std::thread::sleep(Duration::from_millis(80)); // the wait is over too, but the task ended first
    c.pump(T).unwrap();
    c.pump(Duration::ZERO).unwrap();
    assert!(brain.idle());
    let posted: Vec<String> = h.posted.borrow().iter().map(|(_, e)| e.to_string()).collect();
    let once = ["key_down shift", "key_up shift"];
    assert_eq!(posted, [once, once].concat(), "never `press a`");
}

/// Accept a move between refusals. Leave input classification to the session.
struct OffTargetInput {
    inner: Box<dyn Input>,
    error: &'static str,
}

impl Input for OffTargetInput {
    fn name(&self) -> &'static str {
        self.inner.name()
    }

    fn post(
        &mut self,
        events: &[PlannedEvent],
        mode: Mode,
        target: Option<TargetBinding>,
    ) -> Result<&'static str, String> {
        if matches!(events, [PlannedEvent::MouseMove { .. }]) {
            self.inner.post(events, mode, target)
        } else {
            Err(self.error.into())
        }
    }

    fn release_all(&mut self) -> Result<Vec<String>, String> {
        self.inner.release_all()
    }
}

fn off_target_session(client: &str, mode: Mode, error: &'static str) -> (Client<MemTransport>, Brain, FakeHandles) {
    let (client_end, brain_end) = mem_pair();
    let (mut backends, h) = fakes::backends(Some(APP));
    backends.input = Box::new(OffTargetInput {
        inner: backends.input,
        error,
    });
    let mut cfg = ClientConfig::new(client);
    cfg.mode = mode;
    cfg.drive_consent = mode == Mode::Drive;
    cfg.scope = CaptureScope::Private {
        display: 1,
        binding: APP,
        name: "FixtureApp".into(),
    };
    let mut brain = Brain(brain_end);
    brain.say("session.created", json!({"session": "s_1", "brain": "freefall/0.2"}));
    let mut c = Client::new(cfg, client_end, backends);
    c.start(T).unwrap();
    brain.expect("session.create");
    assert!(c.capture_once().unwrap());
    while !brain.idle() {}
    (c, brain, h)
}

#[test]
fn background_off_target_window_refusals_get_distinct_local_hints() {
    let (mut c, mut brain, h) = off_target_session("freefall-windows/0.1", Mode::Background, "off_target_window");
    let bg = |id: &str, line: &str| json!({"cmd_id": id, "line": line, "frame_seq": 1, "mode": "background"});
    let r = command(
        &mut brain,
        &mut c,
        json!([
            bg("p1", "click 10 20"),
            bg("ok", "move 30 40"),
            bg("k1", r#"type "search words""#),
            bg("k2", "press return"),
            bg("p2", "scroll 20 30 0 1"),
        ]),
    );
    assert_eq!(r.len(), 5);
    for (res, id) in r.iter().zip(["p1", "ok", "k1", "k2", "p2"]) {
        assert_eq!(res["cmd_id"], id);
        assert_eq!(res["ok"], id == "ok");
        if id == "ok" {
            assert_eq!(res["observed"]["via"], "pid-events");
        } else {
            assert_eq!(res["error"], "off_target_window");
            assert!(res.get("observed").is_none());
        }
    }
    let pointer = "Background pointer input refused. Check that the requested point is inside the target window and unobstructed.";
    let keyboard = "Background keyboard/text input refused. Check that the target window is still open and the intended field is selected.";
    assert_eq!(
        c.refusal_hints().collect::<Vec<_>>(),
        [
            format!("p1: {pointer}"),
            format!("k1: {keyboard}"),
            format!("k2: {keyboard}"),
            format!("p2: {pointer}")
        ]
    );
    assert!(c.log.is_empty() && c.said.is_empty());
    assert_eq!(h.posted.borrow().len(), 1);
    assert_eq!(h.released.borrow().len(), 4);
}

#[test]
fn off_target_window_hints_stay_gated_to_exact_windows_background_post_failures() {
    let windows = "freefall-windows/0.1";
    for (client, mode, error) in [
        ("freefall-linux/0.1", Mode::Background, "off_target_window"),
        (windows, Mode::Drive, "off_target_window"),
        (
            windows,
            Mode::Background,
            "off_target_window: the target app is not in front",
        ),
        (windows, Mode::Background, "input: blocked part way (fake)"),
    ] {
        let (mut c, mut brain, _) = off_target_session(client, mode, error);
        let r = command(
            &mut brain,
            &mut c,
            json!([{"cmd_id": "c1", "line": "click 10 10", "frame_seq": 1}]),
        );
        assert_eq!(r[0]["error"], error);
        assert!(c.refusal_hints().next().is_none());
    }

    let (mut c, mut brain, _) = off_target_session(windows, Mode::Background, "off_target_window");
    let r = command(
        &mut brain,
        &mut c,
        json!([
            {"cmd_id": "c1", "line": "click 10 10", "frame_seq": 99},
            {"cmd_id": "c2", "line": "press #1", "frame_seq": 1, "element": {"table": "t9", "n": 1}},
        ]),
    );
    assert_eq!(r[0]["error"], "no_frame_mapping");
    assert_eq!(r[1]["error"], "stale_target");
    assert!(c.refusal_hints().next().is_none());

    c.cfg.scope = CaptureScope::FullScreen { display: 1 };
    let r = command(
        &mut brain,
        &mut c,
        json!([{"cmd_id": "c3", "line": "press return", "frame_seq": 1}]),
    );
    assert_eq!(r[0]["error"], "no_target_app");
    assert!(c.refusal_hints().next().is_none());
}

fn login_tree() -> Vec<AxNode> {
    let field = |title: &str, rect| AxNode {
        role: "field".into(),
        title: Some(title.into()),
        enabled: true,
        owner: Some(APP),
        rect,
        ..Default::default()
    };
    let mut password = field("Password", [100, 200, 200, 30]);
    password.secure = true;
    password.value = Some("hunter2".into());
    vec![
        field("User", [100, 100, 200, 30]),
        password,
        button("Sign in", [100, 300, 80, 30], true),
    ]
}

#[test]
fn a_password_field_is_listed_by_role_and_frame_and_never_typed_into_without_a_yes() {
    let (mut c, mut brain, h) = session(Mode::Background, true);
    h.tree.borrow_mut().extend(login_tree());
    assert!(c.capture_once().unwrap());
    brain.expect("media");
    brain.expect("media.frame.meta");
    let table = brain.expect("ax.elements");
    assert_eq!(
        table["elements"][1],
        json!({"n": 2, "role": "password", "x": 100, "y": 200, "w": 200, "h": 30}),
        "role and frame only"
    );
    assert!(!table.to_string().contains("hunter2") && !table.to_string().contains("Password"));

    let bg = |id: &str, line: &str| json!({"cmd_id": id, "line": line, "frame_seq": 1, "mode": "background"});
    let yes = |id: &str, line: &str| json!({"cmd_id": id, "line": line, "frame_seq": 1, "mode": "background", "confirmed": true});
    let el = |n| json!({"table": "t1", "n": n});
    let posted = |h: &FakeHandles| h.posted.borrow().len();

    // Click into the password field, then type: refused until the yes.
    let r = command(&mut brain, &mut c, json!([bg("c1", "click 150 215")]));
    assert_eq!(r[0]["ok"], json!(true), "{r:?}");
    let before = posted(&h);
    let r = command(&mut brain, &mut c, json!([bg("c2", "type \"hunter2\"")]));
    assert_eq!(
        (r[0]["ok"].clone(), r[0]["error"].clone()),
        (json!(false), json!("secure_field"))
    );
    assert_eq!(posted(&h), before, "nothing typed");
    let r = command(
        &mut brain,
        &mut c,
        // Return in the password field submits it: it needs its own yes.
        json!([yes("c3", "type \"hunter2\""), yes("c4", "press return")]),
    );
    assert_eq!(
        (r[0]["ok"].clone(), r[1]["ok"].clone()),
        (json!(true), json!(true)),
        "{r:?}"
    );
    assert!(posted(&h) > before, "typed after the yes");

    // A click into the user field: typing there runs unasked.
    let r = command(
        &mut brain,
        &mut c,
        json!([bg("c5", "click 150 115"), bg("c6", "type \"ada\"")]),
    );
    assert_eq!(
        (r[0]["ok"].clone(), r[1]["ok"].clone()),
        (json!(true), json!(true)),
        "{r:?}"
    );

    // Any element line on the password row, with or without the yes, is
    // refused first in Background: it would focus the field and steal the
    // foreground. So the brain never asks for a line that cannot run, and
    // the hint says how: click it, then type.
    let before = posted(&h);
    let r = command(
        &mut brain,
        &mut c,
        json!([
            {"cmd_id": "c7", "line": "type #2 \"x\"", "frame_seq": 1, "mode": "background", "element": el(2)},
            {"cmd_id": "c8", "line": "type #2 \"x\"", "frame_seq": 1, "mode": "background", "element": el(2), "confirmed": true},
            {"cmd_id": "c9", "line": "press #2", "frame_seq": 1, "mode": "background", "element": el(2)},
            {"cmd_id": "c9b", "line": "focus #2", "frame_seq": 1, "mode": "background", "element": el(2)},
        ]),
    );
    for res in &r {
        assert_eq!(res["error"], json!(privacy::SECURE_BACKGROUND_FOCUS), "{r:?}");
    }
    assert!(privacy::SECURE_BACKGROUND_FOCUS.ends_with("click it, then type"));
    assert_eq!(posted(&h), before, "nothing typed");
    assert!(h.acted.borrow().is_empty(), "not focused");

    // A click into the user field: typing runs unasked.
    let r = command(
        &mut brain,
        &mut c,
        json!([bg("c10", "click 150 115"), bg("c11", "type \"y\"")]),
    );
    assert_eq!(
        (r[0]["ok"].clone(), r[1]["ok"].clone()),
        (json!(true), json!(true)),
        "{r:?}"
    );

    // The OS reports the password field focused (Tab, autofocus): refused.
    h.tree.borrow_mut()[1].focused = true;
    let r = command(
        &mut brain,
        &mut c,
        json!([bg("c12", "type \"y\""), yes("c13", "type \"y\"")]),
    );
    assert_eq!(r[0]["error"], json!("secure_field"));
    assert_eq!(r[1]["ok"], json!(true));
}

fn login_session(mode: Mode) -> (Client<MemTransport>, Brain, FakeHandles) {
    let (mut c, mut brain, h) = session(mode, true);
    h.tree.borrow_mut().extend(login_tree());
    assert!(c.capture_once().unwrap());
    brain.expect("media");
    brain.expect("media.frame.meta");
    brain.expect("ax.elements");
    (c, brain, h)
}

#[test]
fn a_confirmed_type_into_a_password_row_focuses_it_and_types_keys_in_drive() {
    let (mut c, mut brain, h) = login_session(Mode::Drive);
    c.cfg.drive_consent = true;
    let drive = |id: &str, line: &str, confirmed: bool| json!({"cmd_id": id, "line": line, "frame_seq": 1, "mode": "drive", "element": {"table": "t1", "n": 2}, "confirmed": confirmed});
    let before = h.posted.borrow().len();
    let r = command(&mut brain, &mut c, json!([drive("d1", "type #2 \"x\"", false)]));
    assert_eq!(r[0]["error"], json!("secure_field"), "{r:?}");
    assert!(h.acted.borrow().is_empty(), "not even focused");
    let r = command(
        &mut brain,
        &mut c,
        json!([
            drive("d2", "type #2 \"x\"", true),
            {"cmd_id": "d3", "line": "type \"more\"", "frame_seq": 1, "mode": "drive"},
        ]),
    );
    assert_eq!(r[0]["ok"], json!(true), "{r:?}");
    assert_eq!(
        *h.acted.borrow(),
        vec![(String::new(), AxAction::Focus)],
        "focused by role and frame only, never an AX value"
    );
    assert!(h.posted.borrow().len() > before, "typed as keys");
    assert_eq!(r[1]["error"], json!("secure_field"), "focus is there now");
}

fn bg(id: &str, line: &str) -> Value {
    json!({"cmd_id": id, "line": line, "frame_seq": 1, "mode": "background"})
}

fn yes(id: &str, line: &str) -> Value {
    json!({"cmd_id": id, "line": line, "frame_seq": 1, "mode": "background", "confirmed": true})
}

/// Found in review: Return and Space into a focused password field were
/// posted without a yes.
#[test]
fn return_or_space_into_a_password_field_needs_a_yes() {
    let (mut c, mut brain, h) = login_session(Mode::Background);
    h.tree.borrow_mut()[1].focused = true;
    let before = h.posted.borrow().len();
    let lines = [
        "press return",
        "press enter",
        "press space",
        "press shift+return",
        "press cmd+return",
        "hold return",
        "hold space",
    ];
    for (i, line) in lines.iter().enumerate() {
        let r = command(&mut brain, &mut c, json!([bg(&format!("c{i}"), line)]));
        assert_eq!(r[0]["error"], json!("secure_field"), "{line}: {r:?}");
    }
    assert_eq!(h.posted.borrow().len(), before, "nothing posted");
    let r = command(&mut brain, &mut c, json!([yes("y1", "press return")]));
    assert_eq!(r[0]["ok"], json!(true), "{r:?}");
    // Other keys are not refused for the field: Tab moves on, Cmd+Space is a shortcut.
    for (i, line) in ["press tab", "press cmd+space", "press escape"].iter().enumerate() {
        let r = command(&mut brain, &mut c, json!([bg(&format!("o{i}"), line)]));
        assert_eq!(r[0]["ok"], json!(true), "{line}: {r:?}");
    }
}

/// Found in review: a focus read that fails (a timeout, a dead bus) counted as "not a
/// password field", so the keys went out. It counts as one now.
#[test]
fn a_focus_read_that_fails_counts_as_a_password_field() {
    let (mut c, mut brain, h) = login_session(Mode::Background);
    *h.ax_fail.borrow_mut() = Some("probe: AX read timed out".into());
    let before = h.posted.borrow().len();
    for (i, line) in ["type \"hunter2\"", "press return", "press space"].iter().enumerate() {
        let r = command(&mut brain, &mut c, json!([bg(&format!("c{i}"), line)]));
        assert_eq!(r[0]["error"], json!("secure_field"), "{line}: {r:?}");
    }
    assert_eq!(h.posted.borrow().len(), before, "nothing posted");
    let r = command(&mut brain, &mut c, json!([yes("y1", "type \"hunter2\"")]));
    assert_eq!(r[0]["ok"], json!(true), "{r:?}");
    assert!(h.posted.borrow().len() > before);
}

/// Found in review: the client reads focus once, before it types, so a Tab inside the
/// line moves into a field it never checked (the password field). Such a
/// line needs a yes; Tab at the end, with nothing after it, does not.
#[test]
fn a_tab_then_more_text_in_one_line_needs_a_yes() {
    let (mut c, mut brain, h) = login_session(Mode::Background);
    let r = command(&mut brain, &mut c, json!([bg("c1", "click 150 115")]));
    assert_eq!(r[0]["ok"], json!(true), "{r:?}");
    let before = h.posted.borrow().len();
    for (i, line) in [
        "type \"ada\\thunter2\"",
        "type \"ada\\thunter2\\n\"",
        "type \"ada\\t \"",
    ]
    .iter()
    .enumerate()
    {
        let r = command(&mut brain, &mut c, json!([bg(&format!("t{i}"), line)]));
        assert_eq!(r[0]["error"], json!("secure_field"), "{line}: {r:?}");
    }
    assert_eq!(h.posted.borrow().len(), before, "nothing typed");
    let r = command(&mut brain, &mut c, json!([yes("y1", "type \"ada\\thunter2\"")]));
    assert_eq!(r[0]["ok"], json!(true), "{r:?}");
    let r = command(
        &mut brain,
        &mut c,
        json!([bg("c2", "click 150 115"), bg("c3", "type \"ada\\t\"")]),
    );
    assert_eq!(
        (r[0]["ok"].clone(), r[1]["ok"].clone()),
        (json!(true), json!(true)),
        "{r:?}"
    );
}

#[test]
fn dry_run_types_nothing_so_it_is_never_refused() {
    let (mut c, mut brain, h) = session(Mode::DryRun, true);
    h.tree.borrow_mut().extend(login_tree());
    h.tree.borrow_mut()[1].focused = true;
    assert!(c.capture_once().unwrap());
    brain.expect("media");
    brain.expect("media.frame.meta");
    brain.expect("ax.elements");
    let r = command(
        &mut brain,
        &mut c,
        json!([{"cmd_id": "c1", "line": "type \"x\"", "frame_seq": 1, "mode": "dry-run"}]),
    );
    assert_eq!(r[0]["observed"]["via"], json!("dry-run"));
    assert!(h.posted.borrow().is_empty());
}

#[test]
fn show_lines_are_acknowledged_in_every_mode_and_post_nothing() {
    // The spec's lines for a client without the `draw` capability. A refused
    // `point` stops the brain's whole task.
    let lines = [
        "point 40, 18: 'Here'",
        "point #1 \"Search\"",
        "circle 100 80 24",
        "arrow 10 20 30 40",
        "highlight 10 20 300 40",
        "clear",
    ];
    for mode in [Mode::DryRun, Mode::Background, Mode::Drive, Mode::Guide] {
        let (mut c, mut brain, h) = session_with(mode, true, |cfg| cfg.drive_consent = mode == Mode::Drive);
        let cmds: Vec<Value> = lines
            .iter()
            .enumerate()
            .map(|(i, line)| json!({"cmd_id": format!("c{i}"), "line": line, "mode": mode}))
            .collect();
        for (res, line) in command(&mut brain, &mut c, json!(cmds)).iter().zip(lines) {
            assert_eq!(res["ok"], json!(true), "{mode:?} {line}: {res}");
            assert_eq!(res["observed"], json!({"via": "noop"}), "{mode:?} {line}");
        }
        assert!(h.posted.borrow().is_empty(), "{mode:?}: a show line never posts input");
        assert!(h.acted.borrow().is_empty(), "{mode:?}: nor acts through accessibility");

        // Esc twice stops these like any other line.
        for at in [1.0, 1.1] {
            c.on_user_event(esc(at)).unwrap();
        }
        assert!(c.stopped());
        while !brain.idle() {}
        for res in command(&mut brain, &mut c, json!(cmds)) {
            assert_eq!(res["error"], json!("bad_command: stopped by the user"), "{mode:?}");
        }
    }
}

#[test]
fn malformed_show_lines_are_refused() {
    let (mut c, mut brain, h) = session(Mode::Guide, true);
    let r = command(
        &mut brain,
        &mut c,
        json!([
            {"cmd_id": "c1", "line": "point 5"},
            {"cmd_id": "c2", "line": "circle 1 2"},
            {"cmd_id": "c3", "line": "box 1 2 3 4"},
        ]),
    );
    for res in &r {
        assert_eq!(res["ok"], json!(false), "{res}");
        assert!(res["error"].as_str().unwrap().starts_with("bad_command: "), "{res}");
    }
    assert!(h.posted.borrow().is_empty());
}

// ---- an overlay (Client::set_overlay) ----

/// A session with an overlay and one frame sent. The owner proof has tests of
/// its own; here the token only allows the overlay.
fn drawing(mode: Mode, private: bool) -> (Client<MemTransport>, Brain, FakeHandles, OverlayHandles) {
    drawing_with(mode, private, |_, _| {})
}

fn drawing_with(
    mode: Mode,
    private: bool,
    tweak: impl FnOnce(&mut Backends, &FakeHandles),
) -> (Client<MemTransport>, Brain, FakeHandles, OverlayHandles) {
    let (client_end, brain_end) = mem_pair();
    let (mut backends, handles) = fakes::backends(private.then_some(APP));
    tweak(&mut backends, &handles);
    let mut cfg = ClientConfig::new("freefall-test/0.1");
    cfg.mode = mode;
    cfg.drive_consent = mode == Mode::Drive;
    cfg.owner_token = Some("k".repeat(64));
    if private {
        cfg.scope = CaptureScope::Private {
            display: 1,
            binding: APP,
            name: "FixtureApp".into(),
        };
    }
    let (overlay, shown) = fakes::overlay();
    let mut c = Client::new(cfg, client_end, backends);
    c.set_overlay(overlay);
    c.cfg.owner_token = None;
    let mut brain = Brain(brain_end);
    brain.say("session.created", json!({"session": "s_1", "brain": "freefall/0.2"}));
    c.start(T).unwrap();
    handles
        .tree
        .borrow_mut()
        .push(button("Search", [40, 40, 200, 60], true));
    assert!(c.capture_once().unwrap());
    while !brain.idle() {}
    (c, brain, handles, shown)
}

fn lines(brain: &mut Brain, c: &mut Client<MemTransport>, lines: &[&str]) -> Vec<Value> {
    let cmds: Vec<Value> = lines
        .iter()
        .map(|line| {
            json!({"cmd_id": line, "line": line, "frame_seq": 1,
                   "element": line.contains('#').then(|| json!({"table": "t1", "n": 1}))})
        })
        .collect();
    command(brain, c, json!(cmds))
}

/// The frame shows the window at [100, 100] with 8 points around it, wider
/// than high: a place in it, in points of the screen.
fn on_screen(x: f64, y: f64) -> (f64, f64) {
    let middle = |p: f64| p + 0.5;
    (92.0 + middle(x) * 816.0 / 1280.0, 92.0 + middle(y) * 516.0 / 800.0)
}

#[test]
fn show_lines_are_drawn_in_guide_mode_and_act_on_nothing() {
    let (mut c, mut brain, h, o) = drawing(Mode::Guide, true);
    let shapes = ["circle 100 80 24", "arrow 10 20 300 40", "highlight 10 20 300 40"];
    for r in lines(&mut brain, &mut c, &shapes) {
        assert_eq!(r["observed"], json!({"via": "overlay"}), "{r}");
    }
    let shown = o.shown.take();
    assert_eq!(shown.len(), 3);
    let Shown::Item(circle) = &shown[0] else {
        panic!("{shown:?}")
    };
    let (x, y) = on_screen(100.0, 80.0);
    let [left, top, w, high] = circle.placed.rect;
    assert!((left + w / 2.0 - x).abs() < 0.01 && (top + high / 2.0 - y).abs() < 0.01);

    let r = lines(
        &mut brain,
        &mut c,
        &["point 100 80: 'Here'", "point #1 \"Search\"", "click 5 5", "clear"],
    );
    assert_eq!(r[0]["observed"]["via"], json!("overlay"));
    assert_eq!(r[1]["observed"]["via"], json!("overlay"));
    assert_eq!(r[2]["error"], json!("bad_command: guide mode never acts"));
    let shown = o.shown.take();
    assert_eq!(shown[0], Shown::Point((x, y)));
    assert!(matches!(&shown[1], Shown::Item(i) if i.drawing.text.as_deref() == Some("Here")));
    assert!(matches!(shown[2], Shown::Point(_)));
    assert_eq!(shown.last(), Some(&Shown::Clear));
    assert!(c.pointed.is_empty(), "the label is on the screen");
    assert!(h.posted.borrow().is_empty() && h.acted.borrow().is_empty());
}

#[test]
fn a_full_screen_session_shows_only_the_pointer() {
    let (mut c, mut brain, _, o) = drawing(Mode::Guide, false);
    let shapes = [
        "circle 100 80 24",
        "arrow 10 20 300 40",
        "highlight 10 20 300 40",
        "clear",
    ];
    for r in lines(&mut brain, &mut c, &shapes) {
        assert_eq!(r["observed"], json!({"via": "noop"}), "{r}");
    }
    assert!(o.shown.borrow().is_empty());
    let r = lines(&mut brain, &mut c, &["point 100 80: 'Here'"]);
    assert_eq!(r[0]["ok"], json!(true));
    assert_eq!(o.shown.take(), [Shown::Point((100.5, 80.5))]);
    assert_eq!(c.pointed, ["Here"], "read in the ask box");
}

#[test]
fn a_point_fails_only_without_a_place() {
    let (mut c, mut brain, h, o) = drawing(Mode::Guide, true);
    let point = |line: &str, seq: u32, n: u32| json!([{"cmd_id": "c", "line": line, "frame_seq": seq, "element": {"table": "t1", "n": n}}]);
    let r = command(&mut brain, &mut c, point("point 5 5", 9, 1));
    assert_eq!(r[0]["error"], json!("no_frame_mapping"));
    // Many labels: the limit takes the oldest away and refuses nothing.
    for _ in 0..40 {
        assert_eq!(lines(&mut brain, &mut c, &["point 5 5: 'Here'"])[0]["ok"], json!(true));
    }
    // A label that asks for a password: the pointer alone.
    o.shown.take();
    let r = lines(&mut brain, &mut c, &["point 5 5: 'Type your password here'"]);
    assert_eq!(r[0]["ok"], json!(true));
    assert!(matches!(o.shown.take()[..], [Shown::Point(_)]));
    // The element moved, or the read fails.
    h.tree.borrow_mut()[0].rect[0] += 300;
    let r = command(&mut brain, &mut c, point("point #1", 1, 1));
    assert_eq!(r[0]["error"], json!("stale_target"));
    *h.ax_fail.borrow_mut() = Some("timed out".into());
    let r = command(&mut brain, &mut c, point("point #1", 1, 1));
    assert_eq!(r[0]["error"], json!("stale_target"));
    assert!(o.shown.borrow().is_empty());
}

#[test]
fn while_drawing_is_paused_a_point_is_acknowledged_and_shows_nothing() {
    let (mut c, mut brain, _, o) = drawing(Mode::Guide, true);
    lines(&mut brain, &mut c, &["circle 100 80 24"]);
    c.pause_drawing(true).unwrap();
    assert_eq!(news(&mut brain).0, "paused");
    assert_eq!(o.shown.take().last(), Some(&Shown::Clear));
    assert_eq!(lines(&mut brain, &mut c, &["point 5 5: 'Here'"])[0]["ok"], json!(true));
    assert!(o.shown.borrow().is_empty());
    c.pause_drawing(false).unwrap();
    assert_eq!(news(&mut brain).0, "resumed");
    lines(&mut brain, &mut c, &["point 5 5"]);
    assert!(matches!(o.shown.take()[..], [Shown::Point(_)]));
}

#[test]
fn a_stop_clears_the_screen_and_ends_show_lines() {
    let (mut c, mut brain, _, o) = drawing(Mode::Guide, true);
    lines(&mut brain, &mut c, &["circle 100 80 24"]);
    for at in [1.0, 1.1] {
        c.on_user_event(esc(at)).unwrap();
    }
    assert_eq!(o.shown.take().last(), Some(&Shown::Clear));
    while !brain.idle() {}
    for r in lines(&mut brain, &mut c, &["point 5 5", "circle 100 80 24"]) {
        assert_eq!(r["error"], json!("bad_command: stopped by the user"));
    }
    assert!(o.shown.borrow().is_empty());
}

#[test]
fn a_brain_nobody_vouches_for_draws_nothing() {
    let (client_end, brain_end) = mem_pair();
    let (overlay, shown) = fakes::overlay();
    let mut c = Client::new(
        ClientConfig::new("freefall-test/0.1"),
        client_end,
        fakes::backends(None).0,
    );
    c.set_overlay(overlay);
    let mut brain = Brain(brain_end);
    brain.say("session.created", json!({"session": "s_1", "brain": "freefall/0.2"}));
    c.start(T).unwrap();
    c.capture_once().unwrap();
    while !brain.idle() {}
    let r = lines(&mut brain, &mut c, &["point 100 80"]);
    assert_eq!(r[0]["observed"], json!({"via": "noop"}));
    assert!(shown.shown.borrow().is_empty());
}

/// The kind, ids and `by` of the next `draw.event`.
fn news(brain: &mut Brain) -> (String, Vec<String>, String) {
    let d = brain.expect("draw.event");
    let word = |v: &Value| v.as_str().unwrap_or_default().to_string();
    let ids = d["ids"].as_array().into_iter().flatten().map(word).collect();
    (word(&d["kind"]), ids, word(&d["by"]))
}

fn one(brain: &mut Brain, c: &mut Client<MemTransport>, line: &str) -> Value {
    lines(brain, c, &[line]).remove(0)
}

fn password(rect: [i64; 4]) -> AxNode {
    AxNode {
        role: "field".into(),
        secure: true,
        enabled: true,
        owner: Some(APP),
        rect,
        ..Default::default()
    }
}

/// Send a frame, and drop what goes out with it but a `draw.event`.
fn frame(brain: &mut Brain, c: &mut Client<MemTransport>) -> Vec<Value> {
    c.capture_once().unwrap();
    let mut events = Vec::new();
    while let Some(message) = brain.0.recv(Duration::from_millis(20)).unwrap() {
        let Incoming::Text(t) = message else { continue };
        let v: Value = serde_json::from_str(&t).unwrap();
        if v["type"] == "draw.event" {
            events.push(v["data"].clone());
        }
    }
    events
}

#[test]
fn the_draw_capability_needs_an_overlay_an_app_and_a_proven_brain() {
    for (overlay, private, token) in (0..8).map(|n| (n & 1 != 0, n & 2 != 0, n & 4 != 0)) {
        let (client_end, brain_end) = mem_pair();
        let mut cfg = ClientConfig::new("freefall-test/0.1");
        cfg.owner_token = token.then(|| "k".repeat(64));
        if private {
            cfg.scope = CaptureScope::Private {
                display: 1,
                binding: APP,
                name: "FixtureApp".into(),
            };
        }
        let mut c = Client::new(cfg, client_end, fakes::backends(private.then_some(APP)).0);
        if overlay {
            c.set_overlay(fakes::overlay().0);
        }
        let mut brain = Brain(brain_end);
        brain.say("session.created", json!({"session": "s_1", "brain": "freefall/0.2"}));
        let _ = c.start(T); // with a token it fails without the proof, after session.create
        let mut want = vec!["ax.query"];
        want.extend(private.then_some("ax.elements"));
        want.extend((overlay && private && token).then_some("draw"));
        assert_eq!(brain.expect("session.create")["capabilities"], json!(want));
    }
}

#[test]
fn draw_lines_say_why_they_are_refused() {
    let (mut c, mut brain, h, o) = drawing(Mode::Guide, true);
    for line in [
        "box #1 \"Press this\" @save keep",
        "card 300 200 \"Two\\nlines\" keep",
        "answer \"# Done\"",
    ] {
        assert_eq!(
            one(&mut brain, &mut c, line)["observed"],
            json!({"via": "overlay"}),
            "{line}"
        );
    }
    assert_eq!(o.shown.take().len(), 3);
    assert_eq!(c.pointed, ["Done"], "the answer is read in the ask box");
    let refused = |brain: &mut Brain, c: &mut _, line: &str| {
        let r = one(brain, c, line);
        r["error"].as_str().unwrap_or_else(|| panic!("{line}: {r}")).to_string()
    };
    assert!(refused(&mut brain, &mut c, "box 1 2 3").starts_with("bad_command: "));
    // With the answer that is 8, all there may be.
    for n in 0..5 {
        let line = format!("box 300 {} 40 40 keep", 100 + n * 50);
        assert_eq!(one(&mut brain, &mut c, &line)["ok"], json!(true));
    }
    assert!(refused(&mut brain, &mut c, "box 600 300 40 40 keep").starts_with("draw_limit"));
    one(&mut brain, &mut c, "erase @save");
    assert!(matches!(o.shown.borrow().last(), Some(Shown::Remove(_))));
    h.tree.borrow_mut().clear();
    assert_eq!(refused(&mut brain, &mut c, "box #1"), "stale_target");
    o.shown.take();
    c.pause_drawing(true).unwrap();
    assert_eq!(news(&mut brain), ("paused".into(), vec![], "user".into()));
    assert!(refused(&mut brain, &mut c, "box 600 300 40 40").starts_with("draw_paused"));
    c.pause_drawing(false).unwrap();
    assert_eq!(news(&mut brain), ("resumed".into(), vec![], "user".into()));
    assert_eq!(o.shown.take(), [Shown::Clear]);
    assert!(h.posted.borrow().is_empty() && h.acted.borrow().is_empty());
}

#[test]
fn nothing_is_drawn_over_a_password_field() {
    let (mut c, mut brain, h, o) = drawing(Mode::Guide, true);
    // Past the end of the element table, and deep in the tree.
    let mut deep = password([600, 400, 200, 40]);
    for _ in 0..5 {
        deep = AxNode {
            children: vec![deep],
            ..button("group", [0, 0, 1280, 800], true)
        };
    }
    let mut tree: Vec<AxNode> = (0..200)
        .map(|n| button(&n.to_string(), [5, n * 3, 9, 3], true))
        .collect();
    tree.push(deep);
    *h.tree.borrow_mut() = tree;
    for line in [
        "box 590 390 220 60",
        "arrow 100 100 700 420",
        "stroke 500 420 900 420",
        "label 610 370 \"Type here\"",
        "card 560 330 \"A long card that reaches down over the field below it\"",
        "step 1 700 420",
    ] {
        let r = one(&mut brain, &mut c, line);
        let error = r["error"].as_str().unwrap_or_default();
        assert!(error.starts_with("draw_secure_field"), "{line}: {r}");
    }
    // A point is never refused: no pointer on the field, no label over it.
    assert_eq!(one(&mut brain, &mut c, "point 700 420: 'Here'")["ok"], json!(true));
    assert!(o.shown.borrow().is_empty());
    assert_eq!(
        one(&mut brain, &mut c, "point 700 350: 'Just above'")["ok"],
        json!(true)
    );
    assert!(matches!(o.shown.take()[..], [Shown::Point(_)]));
    assert_eq!(one(&mut brain, &mut c, "box 100 600 50 50")["ok"], json!(true));

    // A read that fails counts as a password field everywhere.
    *h.ax_fail.borrow_mut() = Some("timed out".into());
    o.shown.take();
    let r = one(&mut brain, &mut c, "box 100 100 50 50");
    assert!(r["error"].as_str().unwrap().starts_with("draw_secure_field"), "{r}");
    assert_eq!(one(&mut brain, &mut c, "point 5 5")["ok"], json!(true));
    assert!(o.shown.borrow().is_empty());
}

#[test]
fn nothing_is_drawn_over_another_window() {
    let (mut c, mut brain, _, o) = drawing(Mode::Guide, true);
    // Another app covers the right half of the window.
    *o.visible.borrow_mut() = Some(vec![[100.0, 100.0, 400.0, 500.0]]);
    let r = one(&mut brain, &mut c, "box 800 100 100 100");
    assert!(r["error"].as_str().unwrap().starts_with("off_target_window"), "{r}");
    let r = one(&mut brain, &mut c, "arrow 100 100 900 300");
    assert!(r["error"].as_str().unwrap().starts_with("off_target_window"), "{r}");
    let r = one(
        &mut brain,
        &mut c,
        "label 600 100 \"This label is long enough to reach it\"",
    );
    assert!(r["error"].as_str().unwrap().starts_with("off_target_window"), "{r}");
    assert_eq!(one(&mut brain, &mut c, "point 900 300: 'There'")["ok"], json!(true));
    assert!(o.shown.borrow().is_empty());
    assert_eq!(c.pointed, ["There"], "read in the ask box instead");
    assert_eq!(
        one(&mut brain, &mut c, "box 100 100 100 100 @a keep")["ok"],
        json!(true)
    );
    // Then it covers all of it.
    *o.visible.borrow_mut() = Some(vec![]);
    assert_eq!(
        frame(&mut brain, &mut c),
        [json!({"kind": "cleared", "ids": ["a"], "by": "client"})]
    );
}

#[test]
fn drawings_stay_inside_the_window_at_its_edges() {
    let (mut c, mut brain, _, o) = drawing(Mode::Guide, true);
    *o.visible.borrow_mut() = Some(vec![[100.0, 100.0, 800.0, 500.0]]);
    // Round the whole window, and words that start at its right edge.
    for line in [
        "box 13 13 1254 774 \"All of it\"",
        "label 1240 700 \"At the edge\"",
        "step 3 20 20 \"First\"",
    ] {
        let r = one(&mut brain, &mut c, line);
        assert_eq!(r["ok"], json!(true), "{line}: {r}");
    }
}

#[test]
fn a_drawing_goes_when_its_place_is_no_longer_sure() {
    let (os, (mut c, mut brain, h, o)) = moving();
    let draw = |c: &mut _, brain: &mut Brain| {
        for line in ["box 100 300 50 50 @a keep", "box 900 300 50 50 @b keep"] {
            let r = one(brain, c, line);
            assert_eq!(r["ok"], json!(true), "{r}");
        }
    };
    draw(&mut c, &mut brain);
    assert!(frame(&mut brain, &mut c).is_empty(), "nothing changed");
    // A password field appears under one of them.
    h.tree.borrow_mut().push(password([90, 290, 100, 60]));
    assert_eq!(
        frame(&mut brain, &mut c),
        [json!({"kind": "dismissed", "ids": ["a"], "by": "client"})]
    );
    h.tree.borrow_mut().clear();
    // The window moves: what is left goes.
    os.set(Some([140.0, 100.0]));
    assert_eq!(
        frame(&mut brain, &mut c),
        [json!({"kind": "cleared", "ids": ["b"], "by": "client"})]
    );
    os.set(Some([100.0, 100.0]));
    let all = json!({"kind": "cleared", "ids": ["a", "b"], "by": "client"});
    // It is minimised or closed: no frame.
    frame(&mut brain, &mut c);
    draw(&mut c, &mut brain);
    os.set(None);
    assert_eq!(frame(&mut brain, &mut c), std::slice::from_ref(&all));
    os.set(Some([100.0, 100.0]));
    // The monitors change.
    frame(&mut brain, &mut c);
    draw(&mut c, &mut brain);
    o.screens.borrow_mut()[0].scale = 1.5;
    assert_eq!(frame(&mut brain, &mut c), std::slice::from_ref(&all));
    // Between tasks no frame goes out, and it is still checked.
    draw(&mut c, &mut brain);
    os.set(Some([140.0, 100.0]));
    let grabs = *h.grabs.borrow();
    std::thread::sleep(Duration::from_millis(1600));
    c.pump(Duration::from_millis(1)).unwrap();
    assert_eq!(
        news(&mut brain),
        ("cleared".into(), vec!["a".into(), "b".into()], "client".into())
    );
    assert!(brain.idle());
    assert_eq!(*h.grabs.borrow(), grabs, "without a capture");
}

/// A drawing session whose window the test moves; None: it is not on screen.
#[allow(clippy::type_complexity)]
fn moving() -> (
    Rc<Cell<Option<[f64; 2]>>>,
    (Client<MemTransport>, Brain, FakeHandles, OverlayHandles),
) {
    struct Window(fakes::FakeCapture, Rc<Cell<Option<[f64; 2]>>>);
    impl Capture for Window {
        fn displays(&self) -> Vec<DisplayInfo> {
            self.0.displays()
        }
        fn display_bounds(&self, display: u32) -> Option<[f64; 4]> {
            self.0.display_bounds(display)
        }
        fn windows(&self) -> Vec<WindowInfo> {
            let at = self.1.get();
            at.map(|[x, y]| WindowInfo {
                owner: APP,
                rect: [x, y, 800.0, 500.0],
                on_screen: true,
            })
            .into_iter()
            .collect()
        }
        fn grab(&mut self, display: u32, plan: &CapturePlan) -> Result<Frame, String> {
            self.0.grab(display, plan)
        }
    }
    let os = Rc::new(Cell::new(Some([100.0, 100.0])));
    let session = drawing_with(Mode::Guide, true, |b, h| {
        let inner = fakes::FakeCapture {
            owner: Some(APP),
            grabs: h.grabs.clone(),
            displays: three_screens(),
            ..Default::default()
        };
        b.capture = Box::new(Window(inner, os.clone()));
    });
    (os, session)
}

#[test]
fn with_one_app_shared_the_frames_follow_it_to_the_other_display() {
    let (os, (mut c, mut brain, h, o)) = moving();
    let frames = |c: &mut Client<MemTransport>, brain: &mut Brain| {
        assert!(c.capture_once().unwrap());
        brain.expect("media");
        let meta = brain.expect("media.frame.meta");
        (meta["display"].clone(), meta["region"].clone(), meta["seq"].clone())
    };
    c.cfg.follow_target_display = true;
    one(&mut brain, &mut c, "box 100 300 50 50 @a keep");
    o.shown.take();
    // Mostly on the left one, which is higher than the main one.
    os.set(Some([-700.0, -150.0]));
    let (display, region, seq) = frames(&mut c, &mut brain);
    assert_eq!((display, region[0].as_f64()), (json!(7), Some(-708.0)));
    let removed = o.shown.take();
    assert!(
        matches!(&removed[..], [Shown::Remove(_)]),
        "no drawing stays behind: {removed:?}"
    );
    while !brain.idle() {
        brain.next();
    }
    // A point of the new frame is on the new display.
    let r = command(
        &mut brain,
        &mut c,
        json!([{"cmd_id": "p", "line": "point 0 0", "frame_seq": seq, "mode": "guide"}]),
    );
    let shown = o.shown.take();
    assert!(
        matches!(shown[..], [Shown::Point((x, y))] if (x + 707.7).abs() < 0.1 && (y + 157.7).abs() < 0.1),
        "{shown:?} {r:?}"
    );

    // Gone from every display: no frame, and never one of another display.
    let grabs = *h.grabs.borrow();
    for nowhere in [None, Some([5000.0, 5000.0])] {
        os.set(nowhere);
        assert!(!c.capture_once().unwrap());
    }
    assert_eq!(*h.grabs.borrow(), grabs);
    os.set(Some([1400.0, 100.0]));
    assert_eq!(frames(&mut c, &mut brain).0, json!(3));

    // The programs without a window choose once.
    c.cfg.follow_target_display = false;
    os.set(Some([-700.0, -150.0]));
    assert!(!c.capture_once().unwrap());
}

#[test]
fn one_escape_clears_the_drawings_and_the_second_stops() {
    let (mut c, mut brain, _, o) = drawing(Mode::Guide, true);
    one(&mut brain, &mut c, "box 100 300 50 50 @a keep");
    // The agent's own key is no wish of the user.
    let own = UserEvent {
        tag: safety::EVENT_TAG,
        ..esc(0.5)
    };
    c.on_user_event(own).unwrap();
    assert!(brain.idle());
    assert_eq!(c.on_user_event(esc(1.0)).unwrap(), Decision::Ignore);
    assert_eq!(news(&mut brain), ("cleared".into(), vec!["a".into()], "user".into()));
    assert_eq!(o.shown.take().last(), Some(&Shown::Clear));
    assert_eq!(c.on_user_event(esc(1.2)).unwrap(), Decision::KillAll);
    brain.expect("computer.input.nack");
    assert!(brain.idle(), "nothing about drawings after a stop");
    c.clear_by_user().unwrap();
    c.pause_drawing(true).unwrap();
    assert!(brain.idle());

    // An Esc with nothing on the screen tells the brain nothing.
    let (mut c, mut brain, _, _) = drawing(Mode::Guide, true);
    c.on_user_event(esc(1.0)).unwrap();
    assert!(brain.idle());
}

// ---- confirmations (ConfirmPolicy::Ask) ----

/// A session that asks its user, with the shortest wait there is (1 s).
fn asking(mode: Mode) -> (Client<MemTransport>, Brain, FakeHandles) {
    session_with(mode, false, |cfg| {
        cfg.confirm = ConfirmPolicy::Ask;
        cfg.confirm_wait = Duration::ZERO;
        cfg.drive_consent = mode == Mode::Drive;
    })
}

fn question(brain: &mut Brain, c: &mut Client<MemTransport>, id: &str) {
    brain.say(
        "confirm.request",
        json!({"confirm_id": id, "cmd_id": "c1", "summary": "type \"hunter2\"", "countdown_s": 60}),
    );
    c.pump(T).unwrap();
}

fn escape(tag: i64, t: f64) -> UserEvent {
    UserEvent {
        kind: UserEventKind::KeyDown { escape: true },
        tag,
        t,
    }
}

fn no(id: &str) -> Value {
    json!({"confirm_id": id, "approved": false})
}

/// The question `id` closed once with `end`, as a no.
fn closed(c: &mut Client<MemTransport>, id: &str, end: End) {
    let closed: Vec<_> = std::mem::take(&mut c.confirms)
        .into_iter()
        .filter(|e| matches!(e, confirm::Event::Closed { .. }))
        .collect();
    let want = confirm::Event::Closed {
        id: id.into(),
        approved: false,
        end,
    };
    assert_eq!(closed, [want]);
}

#[test]
fn a_question_waits_for_the_user_and_a_yes_after_the_settle_time_counts() {
    let (mut c, mut brain, _h) = asking(Mode::DryRun);
    question(&mut brain, &mut c, "k1");
    assert!(brain.idle(), "nothing is answered for the user");
    let asked = confirm::Event::Asked {
        id: "k1".into(),
        summary: "type \"hunter2\"".into(),
        wait: Duration::from_secs(1),
    };
    assert_eq!(std::mem::take(&mut c.confirms), [asked]);
    // Too soon, and another question's id: ignored, and still open.
    c.answer_confirm("k1", true).unwrap();
    std::thread::sleep(confirm::SETTLE);
    c.answer_confirm("k0", true).unwrap();
    c.answer_confirm("k0", false).unwrap();
    assert!(brain.idle());
    c.answer_confirm("k1", true).unwrap();
    assert_eq!(
        brain.expect("confirm.reply"),
        json!({"confirm_id": "k1", "approved": true})
    );
    // Closed: a second answer does nothing.
    c.answer_confirm("k1", false).unwrap();
    c.answer_confirm("k1", true).unwrap();
    assert!(brain.idle());
    assert_eq!(c.confirms.len(), 1);
    assert!(!c.log.join("\n").contains("hunter2"), "{:?}", c.log);
}

#[test]
fn a_yes_too_soon_and_then_silence_is_a_no() {
    let (mut c, mut brain, _h) = asking(Mode::DryRun);
    question(&mut brain, &mut c, "k1");
    c.answer_confirm("k1", true).unwrap();
    // `pump` comes back when the question ends, with the no already sent.
    let before = Instant::now();
    c.pump(Duration::from_secs(20)).unwrap();
    assert!(before.elapsed() < Duration::from_secs(5));
    assert_eq!(brain.expect("confirm.reply"), no("k1"));
    closed(&mut c, "k1", End::TimedOut);
}

#[test]
fn a_yes_after_the_time_is_up_is_a_no_even_before_the_next_pump() {
    let (mut c, mut brain, _h) = asking(Mode::DryRun);
    question(&mut brain, &mut c, "k1");
    std::thread::sleep(Duration::from_millis(1050));
    c.answer_confirm("k1", true).unwrap();
    assert_eq!(brain.expect("confirm.reply"), no("k1"));
    closed(&mut c, "k1", End::TimedOut);
}

#[test]
fn a_no_counts_at_once() {
    let (mut c, mut brain, _h) = asking(Mode::DryRun);
    question(&mut brain, &mut c, "k1");
    c.answer_confirm("k1", false).unwrap();
    assert_eq!(brain.expect("confirm.reply"), no("k1"));
    closed(&mut c, "k1", End::Answered);
}

#[test]
fn a_held_question_outlives_its_countdown() {
    let (mut c, mut brain, _h) = asking(Mode::DryRun);
    question(&mut brain, &mut c, "k1");
    c.hold_confirm(true).unwrap();
    std::thread::sleep(Duration::from_millis(1100));
    c.pump(Duration::ZERO).unwrap();
    assert!(brain.idle());
    c.hold_confirm(false).unwrap();
    c.answer_confirm("k1", true).unwrap();
    assert_eq!(brain.expect("confirm.reply")["approved"], json!(true));
    // Holding a question that is over does not bring it back.
    question(&mut brain, &mut c, "k2");
    std::thread::sleep(Duration::from_millis(1050));
    c.hold_confirm(true).unwrap();
    assert_eq!(brain.expect("confirm.reply"), no("k2"));
}

#[test]
fn a_stop_the_end_of_a_task_and_a_new_question_are_a_no() {
    let (mut c, mut brain, _h) = asking(Mode::DryRun);
    question(&mut brain, &mut c, "k1");
    question(&mut brain, &mut c, "k2");
    assert_eq!(brain.expect("confirm.reply"), no("k1"), "the older one closes first");
    closed(&mut c, "k1", End::Replaced);
    for label in ["Paused", "Listening"] {
        question(&mut brain, &mut c, label);
        c.confirms.clear();
        while !brain.idle() {}
        brain.say("computer.label.updated", json!({"label": label}));
        c.pump(T).unwrap();
        assert_eq!(brain.expect("confirm.reply"), no(label));
        closed(&mut c, label, End::TaskEnded);
    }
    question(&mut brain, &mut c, "k5");
    c.stop().unwrap();
    brain.expect("computer.input.nack");
    assert_eq!(brain.expect("confirm.reply"), no("k5"));
    closed(&mut c, "k5", End::Stopped);
    // Stopped: the next one is a no without asking.
    question(&mut brain, &mut c, "k6");
    assert_eq!(brain.expect("confirm.reply"), no("k6"));
    assert!(c.confirms.is_empty());
}

#[test]
fn a_stop_button_pressed_before_the_yes_wins() {
    let (mut c, mut brain, _h) = asking(Mode::DryRun);
    let flag = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(false));
    c.set_stop_flag(flag.clone());
    question(&mut brain, &mut c, "k1");
    std::thread::sleep(confirm::SETTLE);
    flag.store(true, std::sync::atomic::Ordering::SeqCst);
    c.answer_confirm("k1", true).unwrap();
    brain.expect("computer.input.nack");
    assert_eq!(brain.expect("confirm.reply"), no("k1"));
    closed(&mut c, "k1", End::Stopped);
}

#[test]
fn a_dropped_client_answers_no() {
    let (mut c, mut brain, _h) = asking(Mode::DryRun);
    question(&mut brain, &mut c, "k1");
    drop(c);
    assert_eq!(brain.expect("confirm.reply"), no("k1"));
}

#[test]
fn one_escape_is_a_no_and_still_counts_toward_two() {
    for mode in [Mode::DryRun, Mode::Drive] {
        let (mut c, mut brain, _h) = asking(mode);
        question(&mut brain, &mut c, "k1");
        // The agent's own Esc is not the user's.
        c.on_user_event(escape(safety::EVENT_TAG, 1.0)).unwrap();
        assert!(brain.idle());
        assert_eq!(c.on_user_event(escape(0, 1.0)).unwrap(), Decision::Ignore);
        assert_eq!(brain.expect("confirm.reply"), no("k1"));
        closed(&mut c, "k1", End::Escape);
        assert!(!c.stopped());
        assert_eq!(c.on_user_event(escape(0, 1.4)).unwrap(), Decision::KillAll);
        assert!(c.stopped());
    }
}

#[test]
fn fewer_confirmations_are_asked_only_of_a_brain_this_launch_started() {
    for (confirmations, token, want) in [
        (true, false, None),
        (true, true, None),
        (false, false, None),
        (false, true, Some(false)),
    ] {
        let (client_end, brain_end) = mem_pair();
        let mut brain = Brain(brain_end);
        let mut cfg = ClientConfig::new("freefall-test/0.1");
        assert!(cfg.confirmations, "on by default");
        cfg.confirmations = confirmations;
        cfg.owner_token = token.then(|| "k".repeat(64));
        brain.say("session.created", json!({"session": "s_1", "brain": "freefall/0.2"}));
        let mut c = Client::new(cfg, client_end, fakes::backends(None).0);
        let _ = c.start(Duration::from_secs(1)); // no owner proof: refused, after session.create
        let create = brain.expect("session.create");
        assert_eq!(create.get("confirmations").and_then(Value::as_bool), want);
    }
}
