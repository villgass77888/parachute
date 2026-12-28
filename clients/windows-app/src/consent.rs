//! The user's yes: who may receive the screen, what is typed and speech. The
//! app keeps its own list, apart from the terminal client's, in
//! `%APPDATA%\Parachute\consent.json`.
//!
//! [`Cleared`] is the only thing the supervisor starts a brain from, and only
//! [`Consent::clear`] makes one. So no path in the app can start a brain, or
//! open a session, before the yes.

use std::path::{Path, PathBuf};

use freefall_client_core::consent::{Answer, Gate, Request};
use freefall_windows::brain::Launch;

use crate::settings::Settings;
use crate::supervisor;

/// `app_data` is `%APPDATA%`.
pub fn path(app_data: &Path) -> PathBuf {
    app_data.join(crate::FOLDER).join("consent.json")
}

/// A launch whose every recipient the user has accepted.
#[derive(Debug, Clone)]
pub struct Cleared(Launch);

impl Cleared {
    pub fn launch(self) -> Launch {
        self.0
    }

    #[cfg(test)]
    pub fn for_tests(launch: Launch) -> Cleared {
        Cleared(launch)
    }
}

/// Everyone the app would send to with these settings. Nobody while no model
/// is picked.
pub fn recipients(settings: &Settings) -> Vec<String> {
    supervisor::named(settings, PathBuf::new())
        .map(|l| l.recipients())
        .unwrap_or_default()
}

pub struct Consent(Gate);

impl Consent {
    pub fn new(path: PathBuf) -> Consent {
        Consent(Consent::gate(path))
    }

    /// For a session (`Hooks::consent`). It never asks: the app does, with no
    /// session open.
    pub fn gate(path: PathBuf) -> Gate {
        Gate::with_dialog(path, Box::new(|_| Answer::NoOne))
    }

    /// What still needs a yes. Reads the file each time, so a yes taken back
    /// counts at once.
    pub fn pending(&self, recipients: &[String]) -> Option<Request> {
        self.0.pending(recipients)
    }

    /// The launch, if the user has accepted everyone in it.
    pub fn clear(&self, launch: Launch) -> Result<Cleared, Request> {
        match self.pending(&launch.recipients()) {
            Some(request) => Err(request),
            None => Ok(Cleared(launch)),
        }
    }

    pub fn record(&self, recipients: &[String]) -> Result<(), String> {
        self.0.record(recipients)
    }

    pub fn forget(&self) -> Result<(), String> {
        self.0.forget()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_launch_whose_every_recipient_was_accepted_is_cleared() {
        let folder = std::env::temp_dir().join(format!("parachute-consent-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let consent = Consent::new(path(&folder));
        let mut s = Settings::default();
        assert_eq!(recipients(&s), Vec::<String>::new(), "no model, nobody");
        s.provider = Some("anthropic:a-model".into());
        let named = |s: &Settings| supervisor::named(s, PathBuf::new()).unwrap();
        assert!(consent.clear(named(&s)).unwrap_err().first_time);
        consent.record(&recipients(&s)).unwrap();
        assert_eq!(consent.clear(named(&s)).unwrap().launch().planner, "anthropic:a-model");
        // The same company checks as well: nobody new.
        s.decider = "structured:anthropic:claude-haiku-5-5".into();
        assert!(consent.clear(named(&s)).is_ok());
        // It checks for another one: that is one more company.
        let openai = Settings {
            provider: Some("openai:a-model".into()),
            ..s.clone()
        };
        assert_eq!(recipients(&openai), ["OpenAI", "Anthropic"]);
        assert_eq!(consent.clear(named(&openai)).unwrap_err().new, ["OpenAI"]);
        // A hosted safety check is one more company.
        s.decider = "openai:a-check".into();
        let request = consent.clear(named(&s)).unwrap_err();
        assert_eq!((request.new, request.first_time), (vec!["OpenAI".to_string()], false));
        consent.record(&recipients(&s)).unwrap();
        assert!(consent.clear(named(&s)).is_ok());
        consent.forget().unwrap();
        assert!(consent.clear(named(&s)).is_err(), "taken back");
        std::fs::remove_dir_all(&folder).unwrap();
    }
}
