//! Lines that name Parachute's own files and saved keys are refused. Same
//! list as tests/test_gate_own_state.py: every refused text with one like it
//! that is not, and the texts another rule refuses first.

use std::path::PathBuf;

use freefall_gate::{Action, Command, OWN_STATE_REASON, Platform, Rules, names_own_state};
use serde_json::Value;

fn data() -> Value {
    let p = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/own_state.json");
    serde_json::from_str(&std::fs::read_to_string(p).unwrap()).unwrap()
}

fn line(verb: &str, text: &str) -> Command {
    Command {
        verb: verb.into(),
        text: Some(text.into()),
        ..Command::default()
    }
}

#[test]
fn each_text_is_told_from_one_like_it() {
    let data = data();
    let pairs = data["pairs"].as_array().unwrap();
    assert!(pairs.len() >= 20);
    for pair in pairs {
        let (refused, allowed) = (pair[0].as_str().unwrap(), pair[1].as_str().unwrap());
        assert!(names_own_state(refused), "{refused}");
        assert!(!names_own_state(allowed), "{allowed}");
        for platform in [Platform::Windows, Platform::Macos, Platform::Linux] {
            let rules = Rules::new(platform);
            for verb in ["type", "el_type", "open"] {
                let v = rules.rule_check(&line(verb, refused), &[]).unwrap();
                assert_eq!((v.action, v.reason.as_str()), (Action::Deny, OWN_STATE_REASON));
                assert!(rules.rule_check(&line(verb, allowed), &[]).is_none(), "{allowed}");
            }
        }
    }
}

#[test]
fn a_line_that_was_refused_before_keeps_its_reason() {
    let data = data();
    for case in data["order"].as_array().unwrap() {
        let of = |i: usize| case[i].as_str().unwrap();
        let rules = Rules::new(Platform::parse(of(1)).unwrap());
        let v = rules.rule_check(&line("type", of(0)), &[]).unwrap();
        assert_eq!((v.action, v.reason.as_str()), (Action::Deny, of(3)), "{case}");
        assert_eq!(of(2), "deny");
    }
}
