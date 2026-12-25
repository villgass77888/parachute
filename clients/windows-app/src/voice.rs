//! Talking to Parachute: who turns speech into text, the user's yes to that,
//! and the page that asks for it. Pure; [`crate::shell`] has the rules for the
//! microphone, `win::mark` shows that it is open.
//!
//! This yes is not the one for the screen ([`crate::consent`]): a company that
//! may see the screen may not hear a voice yet.

use freefall_client_core::disclosure::{self, Speech};
use freefall_client_core::owner;
use freefall_windows::secret::Secret;
use serde_json::{Value, json};

use crate::secrets::SecretStore;

/// A service that turns speech into text.
#[derive(Debug, PartialEq, Eq)]
pub struct Engine {
    pub label: &'static str,
    /// As the brain takes it.
    pub stt: &'static str,
    /// The name its key is saved under.
    pub key: &'static str,
}

pub const ENGINES: [Engine; 2] = [
    Engine {
        label: "OpenAI",
        stt: "openai:gpt-4o-mini-transcribe",
        key: "OPENAI_API_KEY",
    },
    Engine {
        label: "Google Gemini",
        stt: "gemini:gemini-3.5-flash-lite",
        key: "GEMINI_API_KEY",
    },
];

/// The key that seals the voice settings, in Credential Manager.
const SEAL: &str = "state-seal";

/// What the user chose about their voice.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Voice {
    pub on: bool,
    /// Speech-to-text, `vendor:model`.
    pub stt: String,
    /// Who the user agreed may hear them; None: they were not asked.
    pub agreed: Option<Speech>,
}

impl Default for Voice {
    fn default() -> Self {
        Voice {
            on: false,
            stt: ENGINES[0].stt.into(),
            agreed: None,
        }
    }
}

impl Voice {
    /// Where the user's voice goes. None: the microphone stays closed. `base_url`
    /// names the address of a server the user runs.
    pub fn goes_to(&self, base_url: &dyn Fn(&str) -> Option<String>) -> Option<Speech> {
        let to = disclosure::speech_to(&self.stt, base_url);
        (self.on && to != Speech::Off && self.agreed.as_ref() == Some(&to)).then_some(to)
    }

    /// The speech-to-text the brain starts with.
    pub fn engine(&self, base_url: &dyn Fn(&str) -> Option<String>) -> Option<String> {
        self.goes_to(base_url).map(|_| self.stt.clone())
    }

    /// As the settings file has it, without its seal.
    fn plain(&self) -> Value {
        let agreed = match &self.agreed {
            None | Some(Speech::Off) => Value::Null,
            Some(Speech::Here) => json!({ "here": true }),
            Some(Speech::To(name)) => json!({ "to": name }),
        };
        json!({ "on": self.on, "stt": self.stt, "agreed": agreed })
    }

    fn from_plain(v: &Value) -> Voice {
        let agreed = match (&v["agreed"]["here"], v["agreed"]["to"].as_str()) {
            (Value::Bool(true), _) => Some(Speech::Here),
            (_, Some(name)) => Some(Speech::To(name.into())),
            _ => None,
        };
        let stt = v["stt"].as_str().map(str::trim).filter(|s| !s.is_empty());
        let usual = Voice::default();
        Voice {
            on: v["on"] == json!(true),
            stt: stt.map_or(usual.stt, str::to_string),
            agreed,
        }
    }

    /// For the settings file. A yes is written with a seal: a program that only
    /// types into the file, as the agent could, cannot make one.
    pub fn to_json(&self, keys: &dyn SecretStore) -> Result<Value, String> {
        let mut v = self.plain();
        if self.on || self.agreed.is_some() {
            let key = match keys.read(SEAL)? {
                Some(key) => key,
                None => {
                    let key = Secret::new(owner::random_hex()?)?;
                    keys.save(SEAL, &key)?;
                    key
                }
            };
            v["seal"] = owner::seal(key.expose(), &self.plain().to_string()).into();
        }
        Ok(v)
    }

    /// Out of the settings file. A yes without its seal is none, and the second
    /// value says so.
    pub fn from_json(v: &Value, keys: &dyn SecretStore) -> (Voice, Option<String>) {
        let voice = Voice::from_plain(v);
        if !voice.on && voice.agreed.is_none() {
            return (voice, None);
        }
        let key = keys.read(SEAL).ok().flatten();
        let sealed = key.is_some_and(|key| {
            let seal = owner::seal(key.expose(), &voice.plain().to_string());
            v["seal"].as_str().is_some_and(|s| owner::matches(s, &seal))
        });
        if sealed {
            return (voice, None);
        }
        let off = Voice {
            on: false,
            agreed: None,
            ..voice
        };
        let why = "The voice settings were changed outside Parachute, so voice is off. Turn it on again in Settings.";
        (off, Some(why.into()))
    }
}

/// The page before the first use of the microphone: its title, and what it says.
pub fn question(to: &Speech) -> (&'static str, Vec<String>) {
    let goes = match to {
        Speech::To(name) => format!(
            "While you hold the talk keys, Parachute records your microphone. When you let go, it sends the recording \
             to {name}, which turns it into text."
        ),
        Speech::Here | Speech::Off => "While you hold the talk keys, Parachute records your microphone. Your voice \
             stays on this PC."
            .into(),
    };
    (
        "Let Parachute use your microphone?",
        vec![
            goes,
            "The Talk button in the box does the same: it records until you press Done. At all other times the \
             microphone is closed, and a mark on the screen shows whenever it is open."
                .into(),
            "Recordings are not saved on this PC. Speaking never answers Parachute's questions: a risky step still \
             needs your click."
                .into(),
        ],
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::secrets::Fake;
    use freefall_windows::brain::key_names;

    fn none(_: &str) -> Option<String> {
        None
    }

    fn yes() -> Voice {
        Voice {
            on: true,
            agreed: Some(Speech::To("OpenAI".into())),
            ..Voice::default()
        }
    }

    #[test]
    fn a_voice_goes_nowhere_without_a_yes_for_that_very_company() {
        assert_eq!(Voice::default().goes_to(&none), None);
        assert_eq!(yes().goes_to(&none), Some(Speech::To("OpenAI".into())));
        assert_eq!(yes().engine(&none).as_deref(), Some(ENGINES[0].stt));
        let with = |change: fn(&mut Voice)| {
            let mut v = yes();
            change(&mut v);
            (v.goes_to(&none), v.engine(&none))
        };
        assert_eq!(with(|v| v.on = false), (None, None));
        assert_eq!(with(|v| v.agreed = None), (None, None));
        assert_eq!(
            with(|v| v.stt = ENGINES[1].stt.into()),
            (None, None),
            "Google was not agreed to"
        );
        assert_eq!(with(|v| v.stt = "off".into()), (None, None));
        assert_eq!(with(|v| v.agreed = Some(Speech::Here)), (None, None));
    }

    #[test]
    fn a_yes_that_was_typed_into_the_file_does_not_count() {
        let keys = Fake::default();
        let kept = yes().to_json(&keys).unwrap();
        assert_eq!(Voice::from_json(&kept, &keys), (yes(), None));
        // Everything the agent could type, with the seal of another state or none.
        let mut wrong = vec![yes().plain(), json!({"on": true}), json!({"agreed": {"here": true}})];
        for (name, value) in [
            ("stt", json!("gemini:a-model")),
            ("agreed", json!({"to": "Google"})),
            ("seal", json!("0".repeat(64))),
        ] {
            let mut v = kept.clone();
            v[name] = value;
            wrong.push(v);
        }
        for v in wrong {
            let (voice, why) = Voice::from_json(&v, &keys);
            assert!(!voice.on && voice.agreed.is_none() && why.is_some(), "{v}");
        }
        // Another computer's key, or none.
        assert!(Voice::from_json(&kept, &Fake::default()).1.is_some());
        // Off needs no seal, and makes no key.
        let keys = Fake::default();
        let off = Voice::default().to_json(&keys).unwrap();
        assert_eq!(Voice::from_json(&off, &keys), (Voice::default(), None));
        assert_eq!(Voice::from_json(&Value::Null, &keys), (Voice::default(), None));
        assert!(keys.names().unwrap().is_empty());
    }

    #[test]
    fn the_page_names_who_hears_the_user() {
        for engine in &ENGINES {
            assert_eq!(key_names(engine.stt).first(), Some(&engine.key));
            let Speech::To(name) = disclosure::speech_to(engine.stt, &none) else {
                panic!("{engine:?}");
            };
            let said = question(&Speech::To(name.clone())).1.join(" ");
            assert!(said.contains(&name) && said.contains("not saved"), "{said}");
        }
        assert!(question(&Speech::Here).1[0].contains("stays on this PC"));
    }
}
