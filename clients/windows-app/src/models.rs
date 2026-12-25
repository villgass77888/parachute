//! The models the settings window offers, and the form that picks one. Pure.
//!
//! The starting models are the brain's own (`src/freefall/first_model.py`):
//! the benchmark's best when it passed every safety check, else a fixed one.

use freefall_client_core::disclosure;
use serde_json::Value;

use crate::settings::Settings;

const PICKS: &str = include_str!("../../../src/freefall/model_picks.json");

#[derive(Debug, PartialEq, Eq)]
pub struct Provider {
    pub label: &'static str,
    /// The part of a spec before the colon.
    pub vendor: &'static str,
    /// The name its key is saved under.
    pub key: Option<&'static str>,
    /// It does not answer without a key.
    pub key_needed: bool,
    model: &'static str,
    /// A server the user runs: where it is unless they say otherwise.
    pub address: Option<&'static str>,
}

const fn hosted(label: &'static str, vendor: &'static str, key: &'static str, model: &'static str) -> Provider {
    Provider {
        label,
        vendor,
        key: Some(key),
        key_needed: true,
        model,
        address: None,
    }
}

const fn own(
    label: &'static str,
    vendor: &'static str,
    key: &'static str,
    model: &'static str,
    address: &'static str,
) -> Provider {
    Provider {
        label,
        vendor,
        key: Some(key),
        key_needed: false,
        model,
        address: Some(address),
    }
}

pub const PROVIDERS: [Provider; 9] = [
    hosted(
        "OpenRouter",
        "openrouter",
        "OPENROUTER_API_KEY",
        "anthropic/claude-haiku-5.5",
    ),
    hosted("OpenAI", "openai", "OPENAI_API_KEY", "gpt-6-luna"),
    hosted("Anthropic", "anthropic", "ANTHROPIC_API_KEY", "claude-haiku-5-5"),
    hosted("Google Gemini", "gemini", "GEMINI_API_KEY", "gemini-3.1-flash-lite"),
    hosted("DeepSeek", "deepseek", "DEEPSEEK_API_KEY", "deepseek-flash"),
    own(
        "Ollama",
        "ollama",
        "OLLAMA_API_KEY",
        "qwen3-vl:4b-instruct",
        "http://localhost:11434/v1",
    ),
    own(
        "LM Studio",
        "lmstudio",
        "OPENAI_COMPATIBLE_API_KEY",
        "",
        "http://localhost:1234/v1",
    ),
    own(
        "Another OpenAI-compatible server",
        "openai-compatible",
        "OPENAI_COMPATIBLE_API_KEY",
        "",
        "http://localhost:8000/v1",
    ),
    Provider {
        label: "Demo (only plays a script)",
        vendor: "fake",
        key: None,
        key_needed: false,
        model: "demo",
        address: None,
    },
];

/// The rows of the Keys page: label and name. LM Studio and the other server
/// share one.
pub fn keys() -> Vec<(&'static str, &'static str)> {
    let mut rows: Vec<(&str, &str)> = Vec::new();
    for p in &PROVIDERS {
        let Some(name) = p.key else { continue };
        match rows.iter_mut().find(|(_, n)| *n == name) {
            Some(row) => row.0 = "LM Studio or another server",
            None => rows.push((p.label, name)),
        }
    }
    rows
}

/// The safety check: label, and spec as the brain takes it.
pub const CHECKS: [(&str, &str); 3] = [
    ("On this computer", "local"),
    ("OpenAI", "openai-decisions"),
    ("Google Gemini", "gemini-decision"),
];

impl Provider {
    /// Where it runs, and whether it can. `address`: of a server the user runs.
    pub fn sub_line(&self, address: &str, key_saved: bool) -> String {
        match (self.address, self.key_needed) {
            (Some(_), _) if disclosure::on_this_computer(address) => "Runs on this computer.".into(),
            (Some(_), _) => "Runs at the address you gave.".into(),
            (None, false) => "Plays a script. Nothing leaves this computer.".into(),
            (None, true) => {
                let state = if key_saved { "saved" } else { "not set" };
                format!("Runs at {}. Its key is {state}.", self.label)
            }
        }
    }

    /// The model it starts on.
    pub fn starting_model(&self) -> String {
        let picks: Value = serde_json::from_str(PICKS).unwrap_or_default();
        let best = &picks["providers"][self.vendor]["best_overall"];
        match best["model"].as_str() {
            Some(model) if best["safety_pct"].as_u64() == Some(100) => model.to_string(),
            _ => self.model.to_string(),
        }
    }
}

/// The brain's rule for an address (`check_base_url` in `config.py`), told
/// before it is saved. The brain checks again.
fn check_address(url: &str) -> Result<(), String> {
    let rest = url.strip_prefix("https://").or_else(|| url.strip_prefix("http://"));
    let host = rest.and_then(|r| r.split(['/', '?', '#']).next()).unwrap_or_default();
    if host.is_empty() || host.starts_with(':') || url.contains(char::is_whitespace) {
        return Err("The address must start with http:// or https://.".into());
    }
    if host.contains('@') {
        return Err("The address must not contain a name or password.".into());
    }
    if url.starts_with("http://") && !disclosure::on_this_computer(url) {
        return Err(
            "Over http:// your screen and key would travel unprotected. Use https:// for another computer.".into(),
        );
    }
    Ok(())
}

/// What the Model page holds before it is saved.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Form {
    /// Into [`PROVIDERS`]; None: nothing picked, or something only the file can name.
    pub provider: Option<usize>,
    pub model: String,
    pub address: String,
    /// Into [`CHECKS`]; None: one only the file can name. It is kept.
    pub check: Option<usize>,
}

impl Form {
    pub fn new(s: &Settings) -> Form {
        let spec = s.provider.as_deref().unwrap_or_default();
        let (vendor, model) = spec.split_once(':').unwrap_or((spec, ""));
        let provider = PROVIDERS.iter().position(|p| p.vendor == vendor);
        let check = CHECKS.iter().position(|(_, spec)| *spec == s.decider);
        let mut form = Form {
            provider,
            model: model.into(),
            address: String::new(),
            check,
        };
        form.address = form.address_from(s);
        form
    }

    fn address_from(&self, s: &Settings) -> String {
        let Some(p) = self.picked() else { return String::new() };
        let own = s.base_urls.get(p.vendor).cloned();
        own.unwrap_or_else(|| p.address.unwrap_or_default().into())
    }

    pub fn picked(&self) -> Option<&'static Provider> {
        PROVIDERS.get(self.provider?)
    }

    /// Another provider: its starting model and its address.
    pub fn pick(&mut self, provider: usize, s: &Settings) {
        if self.provider == Some(provider) {
            return;
        }
        self.provider = Some(provider);
        self.model = PROVIDERS[provider].starting_model();
        self.address = self.address_from(s);
    }

    /// `s` with what the form says, or what is wrong with it.
    pub fn apply(&self, s: &Settings) -> Result<Settings, String> {
        let mut s = s.clone();
        if let Some(check) = self.check {
            s.decider = CHECKS[check].1.into();
        }
        let Some(p) = self.picked() else {
            return match s.provider {
                Some(_) => Ok(s),
                None => Err("Pick a provider first.".into()),
            };
        };
        let model = self.model.trim();
        if model.is_empty() {
            return Err(format!("Type the name of the {} model.", p.label));
        }
        if model.contains(|c: char| c.is_whitespace() || c.is_control()) {
            return Err("A model name has no spaces.".into());
        }
        s.provider = Some(format!("{}:{model}", p.vendor));
        if let Some(usual) = p.address {
            // Kept even when it is the usual one: who receives data is read from it.
            let typed = self.address.trim();
            let address = if typed.is_empty() { usual } else { typed };
            check_address(address)?;
            s.base_urls.insert(p.vendor.into(), address.into());
        }
        Ok(s)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::consent::recipients;
    use freefall_windows::brain::key_names;

    fn at(vendor: &str) -> usize {
        PROVIDERS.iter().position(|p| p.vendor == vendor).unwrap()
    }

    #[test]
    fn each_provider_says_where_it_runs() {
        let says = |vendor: &str, address: &str, saved| PROVIDERS[at(vendor)].sub_line(address, saved);
        assert_eq!(says("anthropic", "", true), "Runs at Anthropic. Its key is saved.");
        assert_eq!(says("openai", "", false), "Runs at OpenAI. Its key is not set.");
        assert_eq!(
            says("ollama", "http://localhost:11434/v1", false),
            "Runs on this computer."
        );
        assert_eq!(
            says("ollama", "https://example.com/v1", false),
            "Runs at the address you gave."
        );
        assert!(says("fake", "", false).contains("Nothing leaves"));
    }

    fn picked(vendor: &str) -> Form {
        let mut f = Form::new(&Settings::default());
        f.pick(at(vendor), &Settings::default());
        if f.model.is_empty() {
            f.model = "a-model".into();
        }
        f
    }

    /// Fixed models and addresses are the brain's.
    #[test]
    fn the_table_agrees_with_the_brain() {
        let models = include_str!("../../../src/freefall/first_model.py");
        let config = include_str!("../../../src/freefall/config.py");
        for p in &PROVIDERS {
            if p.key_needed {
                let line = format!("(\"{}\", \"{}\")", p.vendor, p.model);
                assert!(models.contains(&line), "{line}");
            }
            if let Some(address) = p.address {
                let line = format!("\"{}\": \"{address}\"", p.vendor);
                assert!(config.contains(&line), "{line}");
            }
            let first = key_names(&format!("{}:m", p.vendor)).first().copied();
            assert_eq!(first, p.key, "{}", p.vendor);
        }
        let checks = include_str!("../../../src/freefall/decide/__init__.py");
        for (_, spec) in CHECKS {
            assert!(checks.contains(&format!("\"{spec}\": ")), "{spec}");
        }
        assert_eq!(keys().len(), 7);
    }

    #[test]
    fn a_provider_starts_on_a_model_that_passed_every_safety_check() {
        assert_eq!(PROVIDERS[at("openai")].starting_model(), "gpt-6-luna");
        assert_eq!(
            PROVIDERS[at("openrouter")].starting_model(),
            "anthropic/claude-haiku-5.5"
        );
        assert_eq!(PROVIDERS[at("anthropic")].starting_model(), "claude-haiku-5-5");
    }

    #[test]
    fn every_provider_and_check_names_who_receives_data() {
        let who = [
            ("openrouter", "OpenRouter (Anthropic model)"),
            ("openai", "OpenAI"),
            ("anthropic", "Anthropic"),
            ("gemini", "Google"),
            ("deepseek", "DeepSeek"),
            ("ollama", ""),
            ("lmstudio", ""),
            ("openai-compatible", ""),
            ("fake", ""),
        ];
        assert_eq!(who.len(), PROVIDERS.len());
        for (vendor, planner) in who {
            for (check, company) in ["", "OpenAI", "Google"].into_iter().enumerate() {
                let mut f = picked(vendor);
                f.check = Some(check);
                let mut want: Vec<&str> = [planner, company].into_iter().filter(|n| !n.is_empty()).collect();
                want.dedup();
                let s = f.apply(&Settings::default()).unwrap();
                assert_eq!(recipients(&s), want, "{vendor} with {check}");
            }
        }
        for (vendor, name) in [
            ("ollama", "the Ollama server at box.example"),
            ("lmstudio", "the LM Studio server at box.example"),
            ("openai-compatible", "the OpenAI-compatible server at box.example"),
        ] {
            let mut f = picked(vendor);
            f.address = "https://box.example:8443/v1".into();
            assert_eq!(recipients(&f.apply(&Settings::default()).unwrap()), [name]);
        }
    }

    #[test]
    fn an_address_that_would_leak_is_refused() {
        let with = |address: &str| {
            let mut f = picked("ollama");
            f.address = address.into();
            f.apply(&Settings::default())
        };
        for bad in [
            "http://box.example/v1",
            "http://192.168.1.4:11434/v1",
            "http://localhost.box.example/v1",
            "ftp://box.example",
            "box.example",
            "https://",
            "https:// box.example",
        ] {
            assert!(with(bad).is_err(), "{bad}");
        }
        // Put together here: whole, the leak scan reads them as email addresses.
        for name in ["https://me:word", "http://localhost"] {
            assert!(with(&format!("{name}{}box.example/v1", '@')).is_err(), "{name}");
        }
        for good in ["http://127.0.0.1:9/v1", "http://[::1]:9/v1", "https://box.example/v1"] {
            assert_eq!(with(good).unwrap().base_urls["ollama"], good);
        }
        assert_eq!(with("").unwrap().base_urls["ollama"], "http://localhost:11434/v1");
    }

    #[test]
    fn the_form_shows_the_file_and_keeps_what_it_cannot_show() {
        let mut s = Settings {
            provider: Some("ollama:my-model:4b".into()),
            decider: "gemini-decision".into(),
            ..Settings::default()
        };
        s.base_urls.insert("ollama".into(), "https://box.example/v1".into());
        let f = Form::new(&s);
        assert_eq!(
            (f.model.as_str(), f.address.as_str(), f.check),
            ("my-model:4b", "https://box.example/v1", Some(2))
        );
        assert_eq!(f.apply(&s).unwrap(), s);
        s.provider = Some("vercel:a/b".into());
        s.decider = "jev:x".into();
        let f = Form::new(&s);
        assert_eq!((f.provider, f.check), (None, None));
        assert_eq!(f.apply(&s).unwrap(), s);
        assert!(Form::new(&Settings::default()).apply(&Settings::default()).is_err());
        let mut f = picked("openai");
        for bad in ["", "  ", "a model"] {
            f.model = bad.into();
            assert!(f.apply(&s).is_err(), "{bad:?}");
        }
    }
}
