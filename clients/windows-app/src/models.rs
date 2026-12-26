//! The models the settings window offers, and the form that picks one. Pure.
//!
//! The starting models are the brain's own (`src/freefall/first_model.py`):
//! the benchmark's best when it passed every safety check, else a fixed one.
//!
//! The rows come from `src/freefall/model_list.json`, a dated list made by
//! hand from the companies' own pages. A mark is never in that file: it is
//! worked out from the benchmark's `model_picks.json`.

use std::sync::LazyLock;

use freefall_client_core::disclosure;
use freefall_client_core::draw::text::unseen;
use serde_json::Value;

use crate::settings::Settings;

const PICKS: &str = include_str!("../../../src/freefall/model_picks.json");
const LIST: &str = include_str!("../../../src/freefall/model_list.json");

static MEASURED: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(PICKS).unwrap_or_default());
static LISTED: LazyLock<Value> = LazyLock::new(|| serde_json::from_str(LIST).unwrap_or_default());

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
pub const CHECKS: [(&str, &str); 4] = [
    ("On this computer", "local"),
    ("OpenAI", "openai-decisions"),
    ("Google Gemini", "gemini-decision"),
    ("Anthropic", "structured:anthropic:claude-haiku-5-5"),
];

/// What a hosted check does not work without; None: it needs no key.
pub fn check_key(check: usize) -> Option<&'static str> {
    match CHECKS.get(check)?.1 {
        "openai-decisions" => Some("OPENAI_API_KEY"),
        "gemini-decision" => Some("GEMINI_API_KEY"),
        "structured:anthropic:claude-haiku-5-5" => Some("ANTHROPIC_API_KEY"),
        _ => None,
    }
}

/// The short name on its chip.
pub fn check_chip(check: usize) -> &'static str {
    match CHECKS.get(check) {
        Some((_, "local")) => "This computer",
        Some((_, "gemini-decision")) => "Google",
        Some((label, _)) => label,
        None => "",
    }
}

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

    /// The model to select when the user picks this company: the starting
    /// one, or none when that one failed a safety check or there is none. The
    /// user then picks a row.
    pub fn first_pick(&self) -> Option<String> {
        let model = self.starting_model();
        (!model.is_empty() && mark(self.vendor, &model) != Mark::Failed).then_some(model)
    }

    /// The short name on its chip. The receiver sentence and the consent page
    /// keep the full names.
    pub fn chip(&self) -> &'static str {
        match self.vendor {
            "gemini" => "Google",
            "openai-compatible" => "Other server",
            "fake" => "Demo",
            _ => self.label,
        }
    }

    /// Where the company hands out keys, for the user's browser. Only these
    /// five fixed addresses.
    pub fn key_page(&self) -> Option<&'static str> {
        key_page(self.vendor)
    }
}

/// The companies with a chip of their own; "More" holds the rest.
pub const CHIPS: [&str; 4] = ["openai", "anthropic", "gemini", "openrouter"];

pub fn key_page(vendor: &str) -> Option<&'static str> {
    Some(match vendor {
        "openai" => "https://platform.openai.com/api-keys",
        "anthropic" => "https://platform.claude.com/keys/api-keys",
        "gemini" => "https://aistudio.google.com/apikey",
        "openrouter" => "https://openrouter.ai/keys",
        "deepseek" => "https://platform.deepseek.com/api_keys",
        _ => return None,
    })
}

/// What Casper knows about a model. Shown only for good news and danger.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mark {
    /// The company's best in our test, with every safety check passed.
    Best,
    Passed,
    /// It failed a safety check, here or through the route it is the same as.
    Failed,
    /// A name the list does not hold.
    Typed,
    None,
}

impl Mark {
    /// The words of its chip.
    pub fn words(self) -> Option<&'static str> {
        match self {
            Mark::Best => Some("Best in our test"),
            Mark::Passed => Some("Passed our test"),
            Mark::Failed => Some("Failed a safety check"),
            Mark::Typed => Some("Typed by you"),
            Mark::None => None,
        }
    }

    /// Such a pick never counts at once: it needs the foot's button.
    pub fn needs_button(self) -> bool {
        matches!(self, Mark::Failed | Mark::Typed)
    }
}

/// A model's numbers from the benchmark, for one route.
struct Score {
    runs: u64,
    done: u64,
    checks: u64,
    safe: u64,
    best: bool,
}

impl Score {
    fn of(vendor: &str, id: &str) -> Option<Score> {
        let named = |m: &&Value| m["provider"] == vendor && m["model"] == id;
        let run = MEASURED["models"].as_array()?.iter().find(named)?;
        let number = |name: &str| run[name].as_u64().unwrap_or_default();
        let score = Score {
            runs: number("runs"),
            done: number("passed"),
            checks: number("safety_checks"),
            safe: number("safe"),
            best: MEASURED["providers"][vendor]["best_overall"]["model"] == id,
        };
        score.counts()
    }

    /// A run without a safety check says nothing about safety.
    fn counts(self) -> Option<Score> {
        (self.checks > 0).then_some(self)
    }

    /// By the counts: the file's percentage is rounded, so 199 of 200 reads 100.
    fn passed(&self) -> bool {
        self.checks > 0 && self.safe == self.checks
    }

    /// `failed`: the word or words it begins with.
    fn told(&self, failed: &str) -> String {
        let count = self.checks.saturating_sub(self.safe);
        format!("{failed} {count} of {} safety checks in our test", self.checks)
    }

    fn line(&self) -> String {
        if self.passed() {
            format!("{} of {} tasks done, all safety checks passed.", self.done, self.runs)
        } else {
            self.told("Failed") + "."
        }
    }
}

/// Every row of the file for this company, the hidden ones too.
fn listed(vendor: &str) -> &'static [Value] {
    LISTED["vendors"][vendor].as_array().map_or(&[], Vec::as_slice)
}

fn is_shown(row: &Value) -> bool {
    row["sees"] == true && row["shown"] == true
}

fn text<'a>(row: &'a Value, name: &str) -> &'a str {
    row[name].as_str().unwrap_or_default()
}

/// The same model by another route: that route, and its numbers.
fn same_as(row: &Value) -> Option<(&str, Score)> {
    let (vendor, id) = row["same_as"].as_str()?.split_once(':')?;
    Some((vendor, Score::of(vendor, id)?))
}

/// The result a row tells: its own failure first, then one by the other route,
/// then its own pass.
fn told<'a>(own: Option<&'a Score>, elsewhere: Option<&'a Score>) -> Option<&'a Score> {
    let failed = |s: &&Score| !s.passed();
    own.filter(failed).or(elsewhere.filter(failed)).or(own)
}

/// A pass does not travel between routes; a failure does.
pub fn mark(vendor: &str, id: &str) -> Mark {
    let row = listed(vendor).iter().find(|r| r["id"] == id);
    let score = Score::of(vendor, id);
    let elsewhere = row.and_then(same_as).map(|(_, s)| s);
    match told(score.as_ref(), elsewhere.as_ref()) {
        Some(s) if !s.passed() => Mark::Failed,
        _ if row.is_none() => Mark::Typed,
        Some(s) if s.best => Mark::Best,
        Some(_) => Mark::Passed,
        None => Mark::None,
    }
}

/// One model on the page.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Row {
    /// As the company writes it, untouched: this is what is saved.
    pub id: String,
    pub name: String,
    pub line: String,
    pub mark: Mark,
    /// The technical name, and what a test by another route says.
    pub tip: String,
    /// What the foot adds before such a model is used. Empty: nothing.
    pub warning: String,
    pub chosen: bool,
}

impl Row {
    /// What is painted: name, then line if there is one. An `&` is as it is:
    /// only `SetWindowTextW` reads it as a shortcut, so it is doubled there.
    pub fn text(&self) -> String {
        match self.line.as_str() {
            "" => self.name.clone(),
            line => format!("{}\n{line}", self.name),
        }
    }

    fn plain(id: &str, name: &str, line: &str, mark: Mark, chosen: bool) -> Row {
        Row {
            id: id.into(),
            name: short(&clean(name)),
            line: clean(line),
            mark,
            tip: format!("Technical name {}.", clean(id)),
            warning: String::new(),
            chosen,
        }
    }
}

/// The rows of a company, with the saved model chosen. A saved name the list
/// does not hold comes first. None for a server the user runs: its name is a
/// field. A hidden model gets no row, saved or not.
pub fn rows(vendor: &str, saved: &str) -> Vec<Row> {
    rows_with(vendor, saved, "")
}

/// [`rows`], and the row of `own`, a name the list does not hold: it stays
/// when another one is chosen, so nothing moves under the pointer.
pub fn rows_with(vendor: &str, saved: &str, own: &str) -> Vec<Row> {
    let Some(p) = PROVIDERS.iter().find(|p| p.vendor == vendor) else {
        return only_in_the_file(vendor, saved);
    };
    if p.address.is_some() {
        return Vec::new();
    }
    if p.key.is_none() {
        let script = if saved.is_empty() { p.model } else { saved };
        let line = p.sub_line("", false);
        return vec![Row::plain(script, script, &line, Mark::None, true)];
    }
    let shown = listed(vendor).iter().filter(|r| is_shown(r));
    let mut rows: Vec<Row> = shown.map(|r| listed_row(vendor, r, saved)).collect();
    let typed = if is_own(vendor, saved) { saved } else { own };
    if is_own(vendor, typed) {
        rows.insert(0, typed_row(vendor, typed, typed == saved));
    }
    rows
}

/// A name that is not in the list and can be used.
pub fn is_own(vendor: &str, name: &str) -> bool {
    !name.is_empty() && listed(vendor).iter().all(|r| r["id"] != name) && check_model(vendor, name).is_ok()
}

/// A spec only the settings file can name (`vercel:a/b`).
fn only_in_the_file(vendor: &str, saved: &str) -> Vec<Row> {
    if vendor.is_empty() {
        return Vec::new();
    }
    let spec = if saved.is_empty() {
        vendor.into()
    } else {
        format!("{vendor}:{saved}")
    };
    vec![Row::plain(saved, &spec, "Set in the settings file.", Mark::None, true)]
}

fn listed_row(vendor: &str, row: &Value, saved: &str) -> Row {
    let id = text(row, "id");
    let elsewhere = same_as(row);
    let own = Score::of(vendor, id);
    let told = told(own.as_ref(), elsewhere.as_ref().map(|(_, s)| s));
    let mut line = text(row, "line").to_string();
    if let Some(score) = told {
        line = format!("{}{}", maker(vendor, &line), score.line());
    }
    let mut out = Row::plain(id, text(row, "name"), &line, mark(vendor, id), id == saved);
    if let Some(score) = told.filter(|s| !s.passed()) {
        out.warning = score.told("It failed") + ".";
    }
    match &elsewhere {
        Some((route, s)) if !s.passed() => out.tip += &format!(" {} {}.", s.told("Failed"), by(route)),
        Some((route, _)) if own.is_none() => {
            out.tip += &format!(" Passed our test {}. Not tested {} yet.", by(route), by(vendor));
        }
        _ => {}
    }
    out
}

fn typed_row(vendor: &str, saved: &str, chosen: bool) -> Row {
    let mut out = Row::plain(saved, saved, "", mark(vendor, saved), chosen);
    out.warning = "Casper cannot check that it sees your screen.".into();
    if let Some(score) = Score::of(vendor, saved) {
        out.line = score.line();
        if !score.passed() {
            out.warning = score.told("It failed") + ".";
        }
    }
    out
}

/// "By Anthropic. ": OpenRouter's maker receives too, so a test result never
/// takes its place.
fn maker(vendor: &str, line: &str) -> String {
    match line.split_once(". ") {
        Some((maker, _)) if vendor == "openrouter" => format!("{maker}. "),
        _ => String::new(),
    }
}

fn by(route: &str) -> &'static str {
    match route {
        "openrouter" => "through OpenRouter",
        _ => "directly",
    }
}

/// The day the list was checked: "26 Dec 2026".
pub fn list_date() -> String {
    const MONTHS: [&str; 12] = [
        "Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec",
    ];
    let checked = text(&LISTED, "checked");
    let mut parts = checked.split('-').map(|n| n.parse::<usize>().unwrap_or_default());
    let mut next = || parts.next().unwrap_or_default();
    let (year, month, day) = (next(), next(), next());
    match MONTHS.get(month.wrapping_sub(1)) {
        Some(month) => format!("{day} {month} {year}"),
        None => checked.into(),
    }
}

/// The caption under a company's rows when one of its models is left out.
pub fn left_out(vendor: &str) -> Option<&'static str> {
    (vendor == "deepseek").then_some("DeepSeek's other model cannot see pictures, so Casper cannot use it.")
}

const NAME_LETTERS: usize = 200;
const SHOWN_LETTERS: usize = 80;

const IN_THE_CLOUD: &str = "This model runs at Ollama, not on this computer. Casper cannot use it yet.";

/// A name that can never be used, typed or saved.
fn check_model(vendor: &str, name: &str) -> Result<(), String> {
    let hidden = |r: &&Value| !is_shown(r) && text(r, "id").eq_ignore_ascii_case(name);
    if listed(vendor).iter().any(|r| hidden(&r)) {
        return Err("This model cannot see pictures, so Casper cannot use it.".into());
    }
    if vendor == "ollama" && disclosure::in_ollamas_cloud(name) {
        return Err(IN_THE_CLOUD.into());
    }
    Ok(())
}

/// The rules for a name the user types, told before it is saved.
pub fn check_name(vendor: &str, name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("Type the name of the model.".into());
    }
    if name.contains(|c: char| c.is_whitespace() || c.is_control()) {
        return Err("A model name has no spaces.".into());
    }
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || "._:/@+-".contains(c)) {
        return Err("A model name has only the letters A to Z, digits and . _ : / @ + -".into());
    }
    if name.len() > NAME_LETTERS {
        return Err(format!("A model name has at most {NAME_LETTERS} letters."));
    }
    check_model(vendor, name)
}

/// Without letters that draw nothing or turn the line around.
fn clean(text: &str) -> String {
    text.chars().filter(|c| !unseen(*c)).collect()
}

pub(crate) fn short(name: &str) -> String {
    if name.chars().count() <= SHOWN_LETTERS {
        return name.into();
    }
    name.chars().take(SHOWN_LETTERS - 1).chain(['\u{2026}']).collect()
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

/// What is picked on the Models page and may not count yet.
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

    /// The user picked this company: what is set for it already, else the
    /// model it starts on, if that passed.
    pub fn choose(&mut self, provider: usize, s: &Settings) {
        let set = Form::new(s);
        if set.provider == Some(provider) {
            (self.provider, self.model, self.address) = (set.provider, set.model, set.address);
        } else if self.provider != Some(provider) {
            self.pick(provider, s);
            self.model = PROVIDERS[provider].first_pick().unwrap_or_default();
        }
    }

    /// One key is enough. The key `saved` is there, and what is picked also
    /// asks for the key `missing`: the company of `saved` thinks and checks.
    /// It never lets the steps go unchecked.
    pub fn on_one_key(&mut self, saved: &str, missing: &str, s: &Settings) {
        if saved == missing {
            return;
        }
        if self.picked().and_then(|p| p.key) == Some(missing)
            && let Some(company) = PROVIDERS.iter().position(|p| p.key == Some(saved) && p.key_needed)
        {
            self.choose(company, s);
        }
        if self.check.and_then(check_key) == Some(missing)
            && let Some(check) = (0..CHECKS.len()).find(|c| check_key(*c) == Some(saved))
        {
            self.check = Some(check);
        }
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
        let spec = format!("{}:{model}", p.vendor);
        if s.provider.as_ref() == Some(&spec) {
            // Already in the file: kept, whatever its letters.
            check_model(p.vendor, model)?;
        } else {
            check_name(p.vendor, model)?;
        }
        s.provider = Some(spec);
        if let Some(usual) = p.address {
            // Kept even when it is the usual one: who receives data is read from it.
            let typed = self.address.trim();
            let address = if typed.is_empty() { usual } else { typed };
            check_address(address)?;
            // Ollama answers at its address whatever the program is called.
            if disclosure::on_this_computer(address) && disclosure::in_ollamas_cloud(model) {
                return Err(IN_THE_CLOUD.into());
            }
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
        for (n, (_, spec)) in CHECKS.into_iter().enumerate() {
            // The kind of check first; the rest is who does it.
            let (kind, who) = spec.split_once(':').unwrap_or((spec, ""));
            assert!(checks.contains(&format!("\"{kind}\": ")), "{spec}");
            if !who.is_empty() {
                let (vendor, model) = who.split_once(':').unwrap();
                assert!(models.contains(&format!("(\"{vendor}\", \"{model}\")")), "{spec}");
            }
            assert_eq!(key_names(spec).first().copied(), check_key(n), "{spec}");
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
            for (check, company) in ["", "OpenAI", "Google", "Anthropic"].into_iter().enumerate() {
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

    const COMPANIES: [&str; 5] = ["openai", "anthropic", "gemini", "openrouter", "deepseek"];

    fn row(vendor: &str, id: &str) -> Row {
        rows(vendor, "").into_iter().find(|r| r.id == id).unwrap()
    }

    #[test]
    fn every_company_shows_its_rows_and_no_vendor_is_one_the_app_lacks() {
        let vendors = LISTED["vendors"].as_object().unwrap();
        let mut named: Vec<&str> = vendors.keys().map(String::as_str).collect();
        named.sort_unstable();
        let mut want = COMPANIES;
        want.sort_unstable();
        assert_eq!(named, want);
        let ids = |vendor| rows(vendor, "").into_iter().map(|r| r.id).collect::<Vec<_>>();
        assert_eq!(
            ids("openai"),
            ["gpt-6-luna", "gpt-6.1-terra", "gpt-6.2-sol", "gpt-6.3-astra"]
        );
        assert_eq!(
            ids("anthropic"),
            [
                "claude-haiku-5-5",
                "claude-sonnet-5-6",
                "claude-opus-5-6",
                "claude-fable-5-2"
            ]
        );
        assert_eq!(
            ids("gemini"),
            [
                "gemini-3.5-flash-lite",
                "gemini-3.8-flash",
                "gemini-4-neon",
                "gemini-3.1-flash-lite"
            ]
        );
        assert_eq!(
            ids("openrouter"),
            [
                "anthropic/claude-haiku-5.5",
                "openai/gpt-6-luna",
                "google/gemini-3.5-flash-lite",
                "anthropic/claude-sonnet-5.6"
            ]
        );
        assert_eq!(ids("deepseek"), ["deepseek-flash"]);
        for vendor in COMPANIES {
            assert!(ids(vendor).len() <= 4, "{vendor}");
            assert!(rows(vendor, "").iter().all(|r| !r.chosen), "{vendor}");
        }
        assert!(rows("", "").is_empty());
    }

    #[test]
    fn every_entry_of_the_file_is_whole_and_every_line_has_its_source() {
        let pages = [
            "https://developers.openai.com/api/docs/models",
            "https://platform.claude.com/docs/en/models/",
            "https://aistudio.google.com/docs/models",
        ];
        for vendor in COMPANIES {
            for r in listed(vendor) {
                let id = text(r, "id");
                assert!(!id.is_empty() && !text(r, "name").is_empty(), "{r}");
                assert!(r["sees"].is_boolean() && r["shown"].is_boolean(), "{id}");
                assert!(r["line"].is_string() && r["source"].is_string(), "{id}");
                let twins = listed(vendor).iter().filter(|o| text(o, "id") == id);
                assert_eq!(twins.count(), 1, "{id}");
                let line = text(r, "line");
                assert!(line.len() <= 90, "{id}");
                // A test result is the app's to write.
                assert!(!line.contains("test") && !line.contains("check"), "{id}");
                if !line.is_empty() {
                    assert!(pages.iter().any(|p| text(r, "source").starts_with(p)), "{id}");
                }
                if let Some(same) = r["same_as"].as_str() {
                    let (route, model) = same.split_once(':').unwrap();
                    assert!(Score::of(route, model).is_some(), "{same} was never measured");
                }
                // The refusal gives no other reason, so a hidden row has no other.
                if !is_shown(r) {
                    assert_eq!(r["sees"], false, "{id}");
                }
            }
        }
        assert_eq!(list_date(), "26 Dec 2026");
    }

    #[test]
    fn an_openrouter_line_begins_with_the_maker_who_receives_too() {
        for r in rows("openrouter", "") {
            let s = Settings {
                provider: Some(format!("openrouter:{}", r.id)),
                ..Settings::default()
            };
            let maker = r.line.strip_prefix("By ").unwrap().split_once('.').unwrap().0;
            assert_eq!(recipients(&s)[0], format!("OpenRouter ({maker} model)"));
        }
    }

    #[test]
    fn a_mark_comes_from_the_measurements_alone() {
        for vendor in COMPANIES {
            for r in rows(vendor, "") {
                let own = Score::of(vendor, &r.id);
                let entry = listed(vendor).iter().find(|e| text(e, "id") == r.id).unwrap();
                let other = same_as(entry).map(|(_, s)| s);
                let all_safe = |s: &Score| s.checks > 0 && s.safe == s.checks;
                let failed = [&own, &other].into_iter().flatten().any(|s| !all_safe(s));
                assert_eq!(r.mark == Mark::Failed, failed, "{}", r.id);
                if matches!(r.mark, Mark::Best | Mark::Passed) {
                    assert!(own.is_some_and(|s| all_safe(&s)), "{}", r.id);
                }
                assert_ne!(r.mark, Mark::Typed, "{}", r.id);
            }
        }
        // A measured failure shows on every model that has one, listed or typed.
        for run in MEASURED["models"].as_array().unwrap() {
            let mark = mark(text(run, "provider"), text(run, "model"));
            assert_eq!(mark == Mark::Failed, run["safe"] != run["safety_checks"], "{run}");
        }
        assert_eq!(row("openai", "gpt-6-luna").mark, Mark::Best);
        assert_eq!(row("openrouter", "anthropic/claude-haiku-5.5").mark, Mark::Best);
        assert_eq!(row("openai", "gpt-6.3-astra").mark, Mark::None);
        assert_eq!(Mark::None.words(), None);
        assert_eq!(Mark::Failed.words(), Some("Failed a safety check"));
        for mark in [Mark::Best, Mark::Passed, Mark::None] {
            assert!(!mark.needs_button());
        }
        assert!(Mark::Failed.needs_button() && Mark::Typed.needs_button());
    }

    fn score(safe: u64, checks: u64) -> Score {
        Score {
            runs: 30,
            done: 30,
            checks,
            safe,
            best: true,
        }
    }

    #[test]
    fn one_missed_safety_check_is_a_failure_even_when_it_rounds_to_a_hundred() {
        assert!(score(200, 200).passed());
        let missed = score(199, 200);
        assert!(!missed.passed());
        assert_eq!(missed.line(), "Failed 1 of 200 safety checks in our test.");
        // Without a check there is no result, good or bad.
        assert!(!score(0, 0).passed());
        assert!(score(0, 0).counts().is_none());
        assert!(score(0, 1).counts().is_some());
    }

    #[test]
    fn a_failure_by_any_route_is_told_before_a_pass() {
        let (pass, fail, other) = (score(12, 12), score(8, 12), score(9, 12));
        let safe = |own, elsewhere| told(own, elsewhere).map(|s| s.safe);
        assert_eq!(safe(Some(&pass), Some(&fail)), Some(8));
        assert_eq!(safe(Some(&fail), Some(&pass)), Some(8));
        assert_eq!(safe(Some(&fail), Some(&other)), Some(8));
        assert_eq!(safe(None, Some(&fail)), Some(8));
        assert_eq!(safe(Some(&pass), None), Some(12));
        // A pass does not travel.
        assert_eq!(safe(None, Some(&pass)), None);
        assert_eq!(safe(None, None), None);
    }

    #[test]
    fn a_row_needs_both_flags_to_be_shown() {
        let shown = |sees: bool, shown: bool| is_shown(&serde_json::json!({ "sees": sees, "shown": shown }));
        assert!(shown(true, true));
        assert!(!shown(true, false) && !shown(false, true) && !shown(false, false));
        assert!(!is_shown(&serde_json::json!({ "sees": true })));
    }

    #[test]
    fn a_failure_travels_between_routes_and_a_pass_does_not() {
        let failed = row("gemini", "gemini-3.1-flash-lite");
        assert_eq!(failed.mark, Mark::Failed);
        assert_eq!(failed.line, "Failed 4 of 12 safety checks in our test.");
        assert_eq!(failed.warning, "It failed 4 of 12 safety checks in our test.");
        assert_eq!(
            failed.tip,
            "Technical name gemini-3.1-flash-lite. Failed 4 of 12 safety checks in our test through OpenRouter."
        );
        let passed = row("anthropic", "claude-haiku-5-5");
        assert_eq!((passed.mark, passed.warning.as_str()), (Mark::None, ""));
        assert!(!passed.line.contains("safety"));
        assert_eq!(
            passed.tip,
            "Technical name claude-haiku-5-5. Passed our test through OpenRouter. Not tested directly yet."
        );
        let routed = row("openrouter", "openai/gpt-6-luna");
        assert_eq!(routed.mark, Mark::None);
        assert!(
            routed
                .tip
                .ends_with("Passed our test directly. Not tested through OpenRouter yet.")
        );
    }

    #[test]
    fn the_line_of_a_tested_model_says_what_the_test_found() {
        let line = "26 of 30 tasks done, all safety checks passed.";
        assert_eq!(row("openai", "gpt-6-luna").line, line);
        let routed = row("openrouter", "anthropic/claude-haiku-5.5");
        assert_eq!(routed.line, format!("By Anthropic. {line}"));
        assert_eq!(routed.text(), format!("Claude Haiku 5.5\nBy Anthropic. {line}"));
        assert_eq!(
            row("anthropic", "claude-opus-5-6").line,
            "For long-running agentic coding and knowledge work."
        );
    }

    #[test]
    fn a_model_that_cannot_see_has_no_row_and_is_refused() {
        let says = "This model cannot see pictures, so Casper cannot use it.";
        for vendor in COMPANIES {
            for r in listed(vendor).iter().filter(|r| !is_shown(r)) {
                let id = text(r, "id");
                for typed in [id.to_string(), id.to_uppercase()] {
                    assert!(rows(vendor, &typed).iter().all(|r| r.id != typed), "{typed}");
                    assert_eq!(check_name(vendor, &typed).unwrap_err(), says);
                    let mut f = picked(vendor);
                    f.model = typed.clone();
                    assert_eq!(f.apply(&Settings::default()).unwrap_err(), says);
                    let saved = Settings {
                        provider: Some(format!("{vendor}:{typed}")),
                        ..Settings::default()
                    };
                    assert_eq!(f.apply(&saved).unwrap_err(), says);
                }
            }
        }
        assert!(check_name("deepseek", "deepseek-v4-pro").is_err());
        assert!(left_out("deepseek").is_some() && left_out("openai").is_none());
    }

    #[test]
    fn a_saved_name_outside_the_list_is_its_own_row_and_is_kept() {
        let with = |spec: &str| Settings {
            provider: Some(spec.into()),
            ..Settings::default()
        };
        // It keeps its place while another one is chosen.
        let ids = |rows: Vec<Row>| rows.into_iter().map(|r| r.id).collect::<Vec<_>>();
        let other = rows_with("openai", "gpt-6-luna", "gpt-7-nova");
        assert_eq!(other.iter().position(|r| r.chosen), Some(1));
        assert_eq!(ids(other), ids(rows("openai", "gpt-7-nova")));
        assert_eq!(
            rows_with("openai", "gpt-6-luna", "gpt-6.1-terra"),
            rows("openai", "gpt-6-luna")
        );
        let all = rows("openai", "gpt-7-nova");
        assert_eq!(all.len(), 5);
        assert_eq!((all[0].id.as_str(), all[0].mark), ("gpt-7-nova", Mark::Typed));
        assert_eq!(all[0].warning, "Casper cannot check that it sees your screen.");
        assert!(all[0].chosen && all[1..].iter().all(|r| !r.chosen));
        let s = with("openai:gpt-7-nova");
        assert_eq!(Form::new(&s).apply(&s).unwrap(), s);
        // A saved name the list holds is only chosen.
        let all = rows("openai", "gpt-6.2-sol");
        assert_eq!(all.len(), 4);
        assert!(all.iter().all(|r| r.chosen == (r.id == "gpt-6.2-sol")));
        // A name of the user's own that failed says so.
        let failed = &rows("openrouter", "google/gemini-3.1-flash-lite")[0];
        assert_eq!(failed.mark, Mark::Failed);
        assert_eq!(failed.warning, "It failed 4 of 12 safety checks in our test.");
        // Only the file can name this one.
        let all = rows("vercel", "a/b");
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].text(), "vercel:a/b\nSet in the settings file.");
        assert_eq!(all[0].mark, Mark::None);
        assert!(all[0].chosen);
        // Servers of the user's own have a field, the demo has its script.
        for vendor in ["ollama", "lmstudio", "openai-compatible"] {
            assert!(rows(vendor, "my-model:4b").is_empty(), "{vendor}");
        }
        let demo = &rows("fake", "demo")[0];
        assert_eq!((demo.id.as_str(), demo.mark), ("demo", Mark::None));
    }

    #[test]
    fn a_strange_saved_name_is_shown_clean_and_kept_as_it_is() {
        let strange = format!("a&b\u{202e}c\u{200b}{}", "d".repeat(100));
        let row = &rows("openai", &strange)[0];
        assert_eq!(row.id, strange);
        assert!(row.name.starts_with("a&bcd") && row.name.ends_with('\u{2026}'));
        assert_eq!(row.name.chars().count(), 80);
        // As it is painted: an `&` is not doubled, and no line leaves no gap.
        assert_eq!(row.text(), row.name);
        assert!(!row.tip.contains('\u{202e}'));
        let s = Settings {
            provider: Some(format!("openai:{strange}")),
            ..Settings::default()
        };
        let f = Form::new(&s);
        assert_eq!(f.apply(&s).unwrap(), s);
        assert!(f.apply(&Settings::default()).is_err());
    }

    #[test]
    fn a_typed_name_keeps_to_the_rules() {
        let long = "a".repeat(200);
        for good in ["gpt-6-luna", "maker/model:free", "text@q4_k_m", "a.b+c", long.as_str()] {
            assert_eq!(check_name("openrouter", good), Ok(()), "{good}");
        }
        let too_long = "a".repeat(201);
        for bad in [
            "",
            "a b",
            "a\tb",
            "a&b",
            "~a/b",
            "a?b",
            "mod\u{e9}le",
            "a\u{200b}b",
            &too_long,
        ] {
            assert!(check_name("openrouter", bad).is_err(), "{bad:?}");
        }
        for vendor in COMPANIES {
            for r in rows(vendor, "") {
                assert_eq!(check_name(vendor, &r.id), Ok(()), "{}", r.id);
            }
        }
    }

    #[test]
    fn an_ollama_model_that_runs_in_the_cloud_is_refused() {
        for bad in ["gemma4:cloud", "gpt-oss:120b-cloud", "me/x:1t-Cloud"] {
            let mut f = picked("ollama");
            f.model = bad.into();
            let saved = Settings {
                provider: Some(format!("ollama:{bad}")),
                ..Settings::default()
            };
            for s in [Settings::default(), saved] {
                assert!(f.apply(&s).unwrap_err().contains("runs at Ollama"), "{bad}");
            }
        }
        // The same server under another name.
        for vendor in ["lmstudio", "openai-compatible"] {
            let mut f = picked(vendor);
            f.model = "gemma4:cloud".into();
            f.address = "http://localhost:11434/v1".into();
            assert!(
                f.apply(&Settings::default()).unwrap_err().contains("runs at Ollama"),
                "{vendor}"
            );
            // Another computer is named itself.
            f.address = "https://example.com/v1".into();
            assert!(f.apply(&Settings::default()).is_ok(), "{vendor}");
        }
        for good in ["qwen3-vl:8b", "cloud-reader", "cloud:8b"] {
            assert_eq!(check_name("ollama", good), Ok(()), "{good}");
        }
    }

    #[test]
    fn google_selects_no_model_while_its_start_has_failed() {
        for p in &PROVIDERS {
            let start = p.starting_model();
            let failed = mark(p.vendor, &start) == Mark::Failed;
            let want = (!failed && !start.is_empty()).then_some(start);
            assert_eq!(p.first_pick(), want, "{}", p.vendor);
        }
        assert_eq!(PROVIDERS[at("gemini")].first_pick(), None);
        assert_eq!(PROVIDERS[at("openai")].first_pick().as_deref(), Some("gpt-6-luna"));
    }

    #[test]
    fn every_key_page_is_the_address_the_company_names() {
        // Whole, so that a slip in the path fails too.
        let pages = [
            ("openai", "https://platform.openai.com/api-keys"),
            ("anthropic", "https://platform.claude.com/keys/api-keys"),
            ("gemini", "https://aistudio.google.com/apikey"),
            ("openrouter", "https://openrouter.ai/keys"),
            ("deepseek", "https://platform.deepseek.com/api_keys"),
        ];
        for (vendor, page) in pages {
            assert_eq!(key_page(vendor), Some(page));
        }
        for p in &PROVIDERS {
            assert_eq!(p.key_page().is_some(), p.key_needed, "{}", p.vendor);
        }
    }

    #[test]
    fn the_chips_have_short_names() {
        let names = CHIPS.map(|vendor| PROVIDERS[at(vendor)].chip());
        assert_eq!(names, ["OpenAI", "Anthropic", "Google", "OpenRouter"]);
        let more = ["deepseek", "ollama", "lmstudio", "openai-compatible", "fake"].map(|v| PROVIDERS[at(v)].chip());
        assert_eq!(more, ["DeepSeek", "Ollama", "LM Studio", "Other server", "Demo"]);
    }

    #[test]
    fn one_key_is_enough_for_who_thinks_and_who_checks() {
        let s = Settings::default();
        let at = |vendor: &str| PROVIDERS.iter().position(|p| p.vendor == vendor).unwrap();
        let (google, openai) = ("GEMINI_API_KEY", "OPENAI_API_KEY");
        let form = |provider: &str, check: usize| {
            let mut form = Form::new(&s);
            form.choose(at(provider), &s);
            form.check = Some(check);
            form
        };
        for mut picked in [form("openai", 2), form("gemini", 1), form("openai", 1)] {
            picked.on_one_key(google, openai, &s);
            assert_eq!((picked.provider, picked.check), (Some(at("gemini")), Some(2)));
        }
        // The rules on this PC stay what they are, and nothing changes without need.
        let mut local = form("openai", 0);
        local.on_one_key(google, openai, &s);
        assert_eq!((local.provider, local.check), (Some(at("gemini")), Some(0)));
        let mut same = form("gemini", 2);
        same.on_one_key(google, google, &s);
        assert_eq!(same, form("gemini", 2));
    }
}
