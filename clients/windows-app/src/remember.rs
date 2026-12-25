//! What the user chose about their memory: two switches, who may get a part of
//! it with a request, and the apps nothing is learned in. All are off, and
//! none, until the user says so on a page of Parachute.
//!
//! What is remembered is in [`crate::memory`].

use freefall_client_core::disclosure::{self, Goes};
use freefall_client_core::memory::entry::app_name;
use freefall_client_core::memory::select::LONGEST;
use serde_json::{Value, json};

use crate::seal;
use crate::secrets::SecretStore;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Remember {
    /// A part of it goes with each request.
    pub on: bool,
    /// New things are learned from requests.
    pub learn: bool,
    /// Who the user agreed may get it; None: they were not asked.
    pub agreed: Option<Goes>,
    /// Programs, as `--private` takes them.
    pub not_in: Vec<String>,
}

impl Remember {
    /// Nothing is learned in this app, and nothing goes along there.
    pub fn left_out(&self, app: &str) -> bool {
        self.not_in.iter().any(|other| app_name(other) == app_name(app))
    }

    pub fn leave_out(&mut self, app: &str, on: bool) {
        self.not_in.retain(|other| app_name(other) != app_name(app));
        if on {
            self.not_in.push(app.into());
        }
    }

    /// Where it goes with this model. None: nothing is sent.
    pub fn goes_to(&self, provider: Option<&str>, base_url: &dyn Fn(&str) -> Option<String>) -> Option<Goes> {
        let to = disclosure::planner_to(provider?, base_url);
        (self.on && to != Goes::Off && self.agreed.as_ref() == Some(&to)).then_some(to)
    }

    fn plain(&self) -> Value {
        let agreed = match &self.agreed {
            None | Some(Goes::Off) => Value::Null,
            Some(Goes::Here) => json!({ "here": true }),
            Some(Goes::To(name)) => json!({ "to": name }),
        };
        json!({ "use": self.on, "learn": self.learn, "agreed": agreed, "not_in": self.not_in })
    }

    fn from_plain(v: &Value) -> Remember {
        let agreed = match (&v["agreed"]["here"], v["agreed"]["to"].as_str()) {
            (Value::Bool(true), _) => Some(Goes::Here),
            (_, Some(name)) => Some(Goes::To(name.into())),
            _ => None,
        };
        let not_in = v["not_in"].as_array().map(Vec::as_slice).unwrap_or_default();
        Remember {
            on: v["use"] == json!(true),
            learn: v["learn"] == json!(true),
            agreed,
            not_in: not_in.iter().filter_map(Value::as_str).map(str::to_string).collect(),
        }
    }

    fn any_yes(&self) -> bool {
        self.on || self.learn || self.agreed.is_some()
    }

    /// No other seal of the same key can stand for this one.
    fn sealed(&self) -> String {
        format!("memory\0{}", self.plain())
    }

    /// For the settings file. A yes is written with a seal.
    pub fn to_json(&self, keys: &dyn SecretStore) -> Result<Value, String> {
        let mut v = self.plain();
        if self.any_yes() {
            v["seal"] = seal::make(keys, &self.sealed())?;
        }
        Ok(v)
    }

    /// Out of the settings file. A yes without its seal is none, and the second
    /// value says so.
    pub fn from_json(v: &Value, keys: &dyn SecretStore) -> (Remember, Option<String>) {
        let kept = Remember::from_plain(v);
        if !kept.any_yes() || seal::fits(keys, &kept.sealed(), &v["seal"]) {
            return (kept, None);
        }
        let off = Remember {
            not_in: kept.not_in,
            ..Remember::default()
        };
        let why = "The memory settings were changed outside Parachute, so memory is off. Turn it on again in Settings.";
        (off, Some(why.into()))
    }
}

/// The page before a part of the memory goes to `to`: its title, and what it
/// says.
pub fn question(to: &Goes) -> (&'static str, Vec<String>) {
    let most = format!("{},{:03}", LONGEST / 1000, LONGEST % 1000);
    let goes = match to {
        Goes::To(name) => format!(
            "With each request, Parachute sends a part of your memory to {name}, together with the request. It picks \
             what fits, and never more than {most} characters."
        ),
        Goes::Here | Goes::Off => format!(
            "With each request, a part of your memory goes to the model on this PC. It picks what fits, and never more \
             than {most} characters. Nothing of it leaves this computer."
        ),
    };
    (
        "Let Parachute use its memory?",
        vec![
            goes,
            "You can read the exact text afterwards, on the Memory page. If you pick a model from another company, \
             nothing is sent until you agree again."
                .into(),
            "Memory only helps to plan. Parachute still asks you before risky steps.".into(),
        ],
    )
}

/// The page before anything is learned.
pub const LEARNING: (&str, [&str; 3]) = (
    "Let Parachute learn from your requests?",
    [
        "It keeps what you ask and how it went, what you like, and which shortcuts and steps work in an app that you \
         share alone. It keeps no text from the screen, none that it typed and none that a model writes.",
        "It does not keep a request that seems to hold a password, a key or a long number. If the one app you share is \
         a password manager, it learns nothing there.",
        "All of it is in one file on this computer. The file is not encrypted: you can read it, and so can programs \
         that run as you. You can delete it here at any time.",
    ],
);

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::Fake;

    fn none(_: &str) -> Option<String> {
        None
    }

    fn yes() -> Remember {
        Remember {
            on: true,
            learn: true,
            agreed: Some(Goes::To("Anthropic".into())),
            not_in: vec!["winword".into()],
        }
    }

    #[test]
    fn it_goes_nowhere_without_a_yes_for_that_very_company() {
        let to = |r: &Remember, provider| r.goes_to(provider, &none);
        assert_eq!(to(&Remember::default(), Some("anthropic:a-model")), None);
        assert_eq!(
            to(&yes(), Some("anthropic:a-model")),
            Some(Goes::To("Anthropic".into()))
        );
        for other in [Some("openai:a-model"), Some("ollama:a-model"), Some(""), None] {
            assert_eq!(to(&yes(), other), None, "{other:?}");
        }
        for r in [Remember { on: false, ..yes() }, Remember { agreed: None, ..yes() }] {
            assert_eq!(to(&r, Some("anthropic:a-model")), None);
        }
        let here = Remember {
            agreed: Some(Goes::Here),
            ..yes()
        };
        assert_eq!(to(&here, Some("ollama:a-model")), Some(Goes::Here));
        // The same model, at an address of another computer.
        let elsewhere = |_: &str| Some("http://192.0.2.7:11434".to_string());
        assert_eq!(here.goes_to(Some("ollama:a-model"), &elsewhere), None);
    }

    #[test]
    fn the_question_names_who_gets_it_and_how_much() {
        let said = |to: Goes| question(&to).1.join(" ");
        let cloud = said(Goes::To("Anthropic".into()));
        assert!(
            cloud.contains("to Anthropic") && cloud.contains("1,500 characters"),
            "{cloud}"
        );
        let here = said(Goes::Here);
        assert!(here.contains("Nothing of it leaves this computer"), "{here}");
    }

    #[test]
    fn a_yes_that_was_typed_into_the_file_does_not_count() {
        let keys = Fake::default();
        let kept = yes().to_json(&keys).unwrap();
        assert_eq!(Remember::from_json(&kept, &keys), (yes(), None));
        let mut wrong = vec![yes().plain(), json!({"use": true}), json!({"learn": true})];
        for (name, value) in [
            ("agreed", json!({"to": "OpenAI"})),
            ("not_in", json!([])),
            ("seal", json!("0".repeat(64))),
            // Of something else, by the same key.
            ("seal", seal::make(&keys, &yes().plain().to_string()).unwrap()),
        ] {
            let mut v = kept.clone();
            v[name] = value;
            wrong.push(v);
        }
        for v in wrong {
            let (r, why) = Remember::from_json(&v, &keys);
            assert!(!r.any_yes() && why.is_some(), "{v}");
        }
        // Off needs no seal, and makes no key.
        let keys = Fake::default();
        let off = Remember::default().to_json(&keys).unwrap();
        for v in [off, Value::Null] {
            assert_eq!(Remember::from_json(&v, &keys), (Remember::default(), None));
        }
        assert!(keys.names().unwrap().is_empty());
    }
}
